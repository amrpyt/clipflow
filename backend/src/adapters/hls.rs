//! Strict RFC 8216 VOD MPEG-TS HLS parser and bounded adaptive segment downloader.
//!
//! Only supports clear (unencrypted), muxed VOD MPEG-TS playlists (`#EXT-X-ENDLIST` present).
//! Any unsupported HLS feature returns a typed [`HlsFallbackReason`] so callers fall back safely.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::domain::error::{AppResult, DomainError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HlsSegment {
    pub sequence: u64,
    pub url: String,
    pub start_us: i64,
    pub duration_us: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HlsFallbackReason {
    Encrypted,
    LivePlaylist,
    Discontinuity,
    ByteRange,
    InitMap,
    SeparateAudio,
    EmptyOrInvalid,
}

impl std::fmt::Display for HlsFallbackReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Encrypted => write!(f, "encrypted HLS playlist (#EXT-X-KEY)"),
            Self::LivePlaylist => write!(f, "live/incomplete HLS playlist (no #EXT-X-ENDLIST)"),
            Self::Discontinuity => write!(f, "HLS discontinuity (#EXT-X-DISCONTINUITY)"),
            Self::ByteRange => write!(f, "HLS byte-range playlist (#EXT-X-BYTERANGE)"),
            Self::InitMap => write!(f, "fMP4 init map (#EXT-X-MAP)"),
            Self::SeparateAudio => write!(f, "separate audio rendition (#EXT-X-MEDIA)"),
            Self::EmptyOrInvalid => write!(f, "empty or non-VOD playlist"),
        }
    }
}

/// Resolve a relative or root-relative URI against a base playlist URL.
fn resolve_uri(base_url: &str, candidate: &str) -> String {
    let c = candidate.trim();
    if c.starts_with("http://") || c.starts_with("https://") {
        return c.to_string();
    }
    if c.starts_with('/') {
        // Extract scheme + authority: https://host[:port]
        if let Some(scheme_end) = base_url.find("://") {
            let after_scheme = &base_url[scheme_end + 3..];
            let host_end = after_scheme.find('/').map(|i| scheme_end + 3 + i).unwrap_or(base_url.len());
            return format!("{}{c}", &base_url[..host_end]);
        }
    }
    let base_no_query = base_url.split('?').next().unwrap_or(base_url);
    if let Some(slash) = base_no_query.rfind('/') {
        format!("{}/{c}", &base_no_query[..slash])
    } else {
        c.to_string()
    }
}

/// Parse a clear, muxed VOD MPEG-TS media playlist per RFC 8216 subset rules.
pub fn parse_vod_ts_playlist(playlist_url: &str, body: &str) -> Result<Vec<HlsSegment>, HlsFallbackReason> {
    let mut has_endlist = false;
    let mut media_seq: u64 = 0;
    let mut next_dur_us: Option<i64> = None;
    let mut cur_us: i64 = 0;
    let mut segs = Vec::new();

    for raw in body.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("#EXT-X-KEY") && !line.contains("METHOD=NONE") {
            return Err(HlsFallbackReason::Encrypted);
        }
        if line.starts_with("#EXT-X-DISCONTINUITY") {
            return Err(HlsFallbackReason::Discontinuity);
        }
        if line.starts_with("#EXT-X-BYTERANGE") {
            return Err(HlsFallbackReason::ByteRange);
        }
        if line.starts_with("#EXT-X-MAP") {
            return Err(HlsFallbackReason::InitMap);
        }
        if line.starts_with("#EXT-X-MEDIA:") || line.starts_with("#EXT-X-STREAM-INF:") {
            return Err(HlsFallbackReason::SeparateAudio);
        }
        if line == "#EXT-X-ENDLIST" {
            has_endlist = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            if let Ok(seq) = rest.trim().parse::<u64>() {
                media_seq = seq;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let secs = rest
                .split(',')
                .next()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .unwrap_or(0.0);
            if secs.is_finite() && secs > 0.0 {
                next_dur_us = Some((secs * 1_000_000.0).round() as i64);
            }
            continue;
        }
        if !line.starts_with('#')
            && let Some(dur_us) = next_dur_us.take()
        {
            let seq = media_seq + segs.len() as u64;
            segs.push(HlsSegment {
                sequence: seq,
                url: resolve_uri(playlist_url, line),
                start_us: cur_us,
                duration_us: dur_us,
            });
            cur_us += dur_us;
        }
    }

    if !has_endlist {
        return Err(HlsFallbackReason::LivePlaylist);
    }
    if segs.is_empty() {
        return Err(HlsFallbackReason::EmptyOrInvalid);
    }
    Ok(segs)
}

/// Select segments overlapping the half-open request `[req_start_us, req_end_us)`.
///
/// Uses strict overlap (`seg_end > req_start && seg_start < req_end`) so edge-only segments
/// are rejected, and returns `(selected_segments, first_segment_origin_us)`.
pub fn select_overlapping_segments(segs: &[HlsSegment], req_start_us: i64, req_end_us: i64) -> (Vec<HlsSegment>, i64) {
    if req_end_us <= req_start_us {
        return (Vec::new(), 0);
    }
    let selected: Vec<HlsSegment> = segs
        .iter()
        .filter(|s| {
            let seg_end = s.start_us + s.duration_us;
            seg_end > req_start_us && s.start_us < req_end_us
        })
        .cloned()
        .collect();
    let origin = selected.first().map(|s| s.start_us).unwrap_or(0);
    (selected, origin)
}

/// Validate that a downloaded payload looks like valid MPEG-TS (contains 0x47 sync byte at 0 and 188 if >= 189 bytes).
fn is_valid_mpeg_ts(bytes: &[u8]) -> bool {
    if bytes.len() < 188 || bytes[0] != 0x47 {
        return false;
    }
    if bytes.len() >= 376 && bytes[188] != 0x47 {
        return false;
    }
    true
}

/// Bounded worker-pool downloader for HLS MPEG-TS segments.
///
/// - Never spawns unbounded tasks: runs a fixed pool of `<= 12` workers pulling from an atomic cursor.
/// - Respects `Retry-After` on HTTP 429/5xx, applies exponential backoff, and dynamically caps active
///   concurrency when throttled.
/// - Streams to `<seg>.part`, validates MPEG-TS sync bytes, then atomically renames to `<seg>.ts`.
/// - On cancellation or error, joins every worker cleanly before returning so no orphaned tasks or `.part` files remain.
pub async fn download_segments_to_dir(
    segs: &[HlsSegment],
    work_dir: &Path,
    cancel: Arc<AtomicBool>,
    on_progress: Arc<dyn Fn(f32, String) + Send + Sync>,
) -> AppResult<Vec<PathBuf>> {
    if segs.is_empty() {
        return Err(DomainError::InvalidInput("no HLS segments selected".into()));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(DomainError::Tool("Cancelled by user".into()));
    }
    std::fs::create_dir_all(work_dir)?;

    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| DomainError::Tool(format!("http client error: {e}")))?;

    let total = segs.len();
    let worker_count = total.clamp(1, 12);
    let cursor = Arc::new(AtomicUsize::new(0));
    let completed = Arc::new(AtomicUsize::new(0));
    let total_bytes = Arc::new(AtomicUsize::new(0));
    let throttled = Arc::new(AtomicBool::new(false));
    let abort_flag = Arc::new(AtomicBool::new(false));
    let started = std::time::Instant::now();
    let clip_dur_sec: f64 = segs.iter().map(|s| s.duration_us as f64 / 1_000_000.0).sum::<f64>().max(1.0);

    let segs_arc = Arc::new(segs.to_vec());
    let work_dir_arc = Arc::new(work_dir.to_path_buf());

    let mut handles = Vec::with_capacity(worker_count);
    for worker_id in 0..worker_count {
        let http = http.clone();
        let segs_arc = segs_arc.clone();
        let work_dir = work_dir_arc.clone();
        let cursor = cursor.clone();
        let completed = completed.clone();
        let total_bytes = total_bytes.clone();
        let throttled = throttled.clone();
        let abort_flag = abort_flag.clone();
        let cancel = cancel.clone();
        let on_progress = on_progress.clone();

        handles.push(tokio::spawn(async move {
            loop {
                if cancel.load(Ordering::Relaxed) || abort_flag.load(Ordering::Relaxed) {
                    return Ok::<(), DomainError>(());
                }
                // Adaptive admission: when throttled, workers 6..12 retire immediately so active concurrency drops to 6.
                if throttled.load(Ordering::Relaxed) && worker_id >= 6 {
                    return Ok(());
                }
                let idx = cursor.fetch_add(1, Ordering::Relaxed);
                if idx >= total {
                    return Ok(());
                }
                let seg = &segs_arc[idx];
                let part_path = work_dir.join(format!("seg_{idx:05}.part"));
                let final_path = work_dir.join(format!("seg_{idx:05}.ts"));

                let mut attempt = 0u8;
                loop {
                    if cancel.load(Ordering::Relaxed) || abort_flag.load(Ordering::Relaxed) {
                        let _ = tokio::fs::remove_file(&part_path).await;
                        return Ok(());
                    }
                    attempt += 1;
                    let mut retry_after_ms: Option<u64> = None;
                    let mut fatal_bad_body = false;

                    match http.get(&seg.url).send().await {
                        Ok(resp) if resp.status().is_success() => {
                            if let Ok(bytes) = resp.bytes().await {
                                if is_valid_mpeg_ts(&bytes) {
                                    tokio::fs::write(&part_path, &bytes).await?;
                                    tokio::fs::rename(&part_path, &final_path).await?;
                                    let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                                    let b = total_bytes.fetch_add(bytes.len(), Ordering::Relaxed) + bytes.len();
                                    if done == total || done.is_multiple_of(4) {
                                        let elapsed = started.elapsed().as_secs_f64().max(0.1);
                                        let mb_s = (b as f64 / (1024.0 * 1024.0)) / elapsed;
                                        let pct = (done as f32 / total as f32).clamp(0.05, 0.96);
                                        let x = (clip_dur_sec * f64::from(pct)) / elapsed;
                                        on_progress(
                                            pct,
                                            format!("تحميل سريع: {done}/{total} • {mb_s:.1} MB/s • سرعة {x:.1}x"),
                                        );
                                    }
                                    break;
                                } else {
                                    fatal_bad_body = true;
                                }
                            }
                        }
                        Ok(resp) if resp.status().as_u16() == 429 || resp.status().is_server_error() => {
                            throttled.store(true, Ordering::Relaxed);
                            retry_after_ms = resp
                                .headers()
                                .get(reqwest::header::RETRY_AFTER)
                                .and_then(|v| v.to_str().ok())
                                .and_then(|s| s.trim().parse::<u64>().ok())
                                .map(|secs| secs.min(10) * 1000);
                        }
                        Ok(resp) => {
                            abort_flag.store(true, Ordering::Relaxed);
                            return Err(DomainError::Tool(format!(
                                "HLS segment {idx} rejected with HTTP {}",
                                resp.status()
                            )));
                        }
                        Err(_) => {
                            throttled.store(true, Ordering::Relaxed);
                        }
                    }

                    if fatal_bad_body {
                        abort_flag.store(true, Ordering::Relaxed);
                        return Err(DomainError::Tool(format!(
                            "HLS segment {idx} returned invalid non-MPEG-TS payload"
                        )));
                    }
                    if attempt >= 4 {
                        abort_flag.store(true, Ordering::Relaxed);
                        return Err(DomainError::Tool(format!("HLS segment {idx} failed after retries")));
                    }
                    let backoff = retry_after_ms.unwrap_or(300 * u64::from(attempt));
                    if backoff > 0 {
                        tokio::time::sleep(std::time::Duration::from_millis(backoff)).await;
                    }
                }
            }
        }));
    }

    // Structured concurrency: ALWAYS join every worker before inspecting outcome or cleaning up.
    let mut first_err: Option<DomainError> = None;
    for h in handles {
        match h.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(DomainError::Tool(format!("worker join error: {e}")));
                }
            }
        }
    }

    if cancel.load(Ordering::Relaxed) {
        return Err(DomainError::Tool("Cancelled by user".into()));
    }
    if let Some(e) = first_err {
        return Err(e);
    }

    let ordered: Vec<PathBuf> = (0..total).map(|idx| work_dir.join(format!("seg_{idx:05}.ts"))).collect();
    if ordered.iter().any(|p| !p.exists()) {
        return Err(DomainError::Tool("missing HLS segment after download".into()));
    }
    Ok(ordered)
}
