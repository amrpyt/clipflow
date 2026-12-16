//! Strict RFC 8216 VOD MPEG-TS HLS parser and bounded adaptive segment downloader.
//!
//! Only supports clear (unencrypted), muxed VOD MPEG-TS playlists (`#EXT-X-ENDLIST` present).
//! Any unsupported HLS feature returns a typed [`HlsFallbackReason`] so callers fall back safely.

use futures_util::{StreamExt, stream::FuturesUnordered};
use std::io::Write;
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
    /// True when this segment follows an HLS timestamp/decoder discontinuity.
    pub discontinuity_before: bool,
    /// RFC 8216 discontinuity sequence value for this segment.
    pub discontinuity_sequence: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HlsFallbackReason {
    Encrypted,
    LivePlaylist,
    ByteRange,
    SeparateAudio,
    EmptyOrInvalid,
}

impl std::fmt::Display for HlsFallbackReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Encrypted => write!(f, "encrypted HLS playlist (#EXT-X-KEY)"),
            Self::LivePlaylist => write!(f, "live/incomplete HLS playlist (no #EXT-X-ENDLIST)"),
            Self::ByteRange => write!(f, "HLS byte-range playlist (#EXT-X-BYTERANGE)"),
            Self::SeparateAudio => write!(f, "separate audio rendition (#EXT-X-MEDIA)"),
            Self::EmptyOrInvalid => write!(f, "empty or non-VOD playlist"),
        }
    }
}

/// Resolve a relative or root-relative URI against a base playlist URL.
fn resolve_uri(base_url: &str, candidate: &str) -> Result<String, HlsFallbackReason> {
    let url = reqwest::Url::parse(base_url)
        .and_then(|base| base.join(candidate.trim()))
        .map_err(|_| HlsFallbackReason::EmptyOrInvalid)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(HlsFallbackReason::EmptyOrInvalid);
    }
    Ok(url.into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedVodPlaylist {
    pub init_map_url: Option<String>,
    pub segments: Vec<HlsSegment>,
}

/// Bound playlist metadata independently from the on-disk segment budget, retrying transient
/// DNS/TLS/5xx blips up to 3 times before failing.
pub async fn fetch_playlist(
    http: &reqwest::Client,
    url: &str,
    cancel: &AtomicBool,
) -> AppResult<(String, String)> {
    const LIMIT: usize = 8 * 1024 * 1024;
    let abort = AtomicBool::new(false);
    let mut last_err = String::new();
    for attempt in 1..=3u32 {
        let resp_res = tokio::select! {
            biased;
            _ = wait_for_stop(cancel, &abort) => return Err(DomainError::Tool("Cancelled by user".into())),
            response = http.get(url).send() => response,
        };
        let mut response = match resp_res {
            Ok(r) if r.status().is_success() => r,
            Ok(r)
                if (r.status().as_u16() == 429 || r.status().is_server_error()) && attempt < 3 =>
            {
                last_err = format!("Playlist HTTP {}", r.status());
                tokio::select! {
                    _ = wait_for_stop(cancel, &abort) => return Err(DomainError::Tool("Cancelled by user".into())),
                    _ = tokio::time::sleep(std::time::Duration::from_secs(u64::from(attempt))) => continue,
                }
            }
            Ok(_) => {
                return Err(DomainError::Tool(
                    "Playlist HTTP error or size limit exceeded".into(),
                ));
            }
            Err(e) if attempt < 3 => {
                last_err = format!("playlist fetch failed: {e}");
                tokio::select! {
                    _ = wait_for_stop(cancel, &abort) => return Err(DomainError::Tool("Cancelled by user".into())),
                    _ = tokio::time::sleep(std::time::Duration::from_secs(u64::from(attempt))) => continue,
                }
            }
            Err(e) => return Err(DomainError::Tool(format!("playlist fetch failed: {e}"))),
        };
        if response.content_length().is_some_and(|n| n > LIMIT as u64) {
            return Err(DomainError::Tool(
                "Playlist HTTP error or size limit exceeded".into(),
            ));
        }
        let final_url = response.url().to_string();
        let mut body = Vec::new();
        let mut read_failed = None;
        loop {
            let chunk = tokio::select! {
                biased;
                _ = wait_for_stop(cancel, &abort) => return Err(DomainError::Tool("Cancelled by user".into())),
                chunk = response.chunk() => chunk,
            };
            match chunk {
                Ok(Some(bytes)) => {
                    if bytes.len() > LIMIT - body.len() {
                        return Err(DomainError::Tool("Playlist size limit exceeded".into()));
                    }
                    body.extend_from_slice(&bytes);
                }
                Ok(None) => break,
                Err(e) => {
                    read_failed = Some(format!("playlist body error: {e}"));
                    break;
                }
            }
        }
        if let Some(err) = read_failed {
            last_err = err;
            if attempt < 3 {
                tokio::select! {
                    _ = wait_for_stop(cancel, &abort) => return Err(DomainError::Tool("Cancelled by user".into())),
                    _ = tokio::time::sleep(std::time::Duration::from_secs(u64::from(attempt))) => continue,
                }
            }
            return Err(DomainError::Tool(last_err));
        }
        let text = String::from_utf8(body)
            .map_err(|_| DomainError::Tool("Invalid UTF-8 playlist".into()))?;
        return Ok((final_url, text));
    }
    Err(DomainError::Tool(last_err))
}

/// Parse a clear VOD HLS media playlist (supports both MPEG-TS and fMP4 `#EXT-X-MAP:URI="..."`).
pub fn parse_vod_playlist(
    playlist_url: &str,
    body: &str,
) -> Result<ParsedVodPlaylist, HlsFallbackReason> {
    let mut has_endlist = false;
    let mut media_seq: u64 = 0;
    let mut next_dur_us: Option<i64> = None;
    let mut cur_us: i64 = 0;
    let mut init_map_url: Option<String> = None;
    let mut next_discontinuity = false;
    let mut discontinuity_sequence = 0u64;
    let mut segs = Vec::new();

    for raw in body.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("#EXT-X-KEY") && !line.contains("METHOD=NONE") {
            return Err(HlsFallbackReason::Encrypted);
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-DISCONTINUITY-SEQUENCE:") {
            if !segs.is_empty() || next_discontinuity {
                return Err(HlsFallbackReason::EmptyOrInvalid);
            }
            discontinuity_sequence = rest
                .trim()
                .parse::<u64>()
                .map_err(|_| HlsFallbackReason::EmptyOrInvalid)?;
            continue;
        }
        if line == "#EXT-X-DISCONTINUITY" {
            if next_discontinuity {
                return Err(HlsFallbackReason::EmptyOrInvalid);
            }
            discontinuity_sequence = discontinuity_sequence
                .checked_add(1)
                .ok_or(HlsFallbackReason::EmptyOrInvalid)?;
            next_discontinuity = true;
            continue;
        }
        if line.starts_with("#EXT-X-BYTERANGE") {
            return Err(HlsFallbackReason::ByteRange);
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri_start) = rest.find("URI=\"") {
                let after = &rest[uri_start + 5..];
                if let Some(uri_end) = after.find('"') {
                    init_map_url = Some(resolve_uri(playlist_url, &after[..uri_end])?);
                }
            }
            continue;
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
            if !secs.is_finite() || !(0.000001..=86400.0).contains(&secs) {
                return Err(HlsFallbackReason::EmptyOrInvalid);
            }
            next_dur_us = Some((secs * 1_000_000.0).round() as i64);
            continue;
        }
        if !line.starts_with('#')
            && let Some(dur_us) = next_dur_us.take()
        {
            let seq = media_seq
                .checked_add(segs.len() as u64)
                .ok_or(HlsFallbackReason::EmptyOrInvalid)?;
            segs.push(HlsSegment {
                sequence: seq,
                url: resolve_uri(playlist_url, line)?,
                start_us: cur_us,
                duration_us: dur_us,
                discontinuity_before: std::mem::take(&mut next_discontinuity),
                discontinuity_sequence,
            });
            cur_us = cur_us
                .checked_add(dur_us)
                .ok_or(HlsFallbackReason::EmptyOrInvalid)?;
        }
    }

    if !has_endlist {
        return Err(HlsFallbackReason::LivePlaylist);
    }
    if segs.is_empty() || next_discontinuity || next_dur_us.is_some() {
        return Err(HlsFallbackReason::EmptyOrInvalid);
    }
    Ok(ParsedVodPlaylist {
        init_map_url,
        segments: segs,
    })
}

/// Select segments overlapping the half-open request `[req_start_us, req_end_us)`.
///
/// Uses strict overlap (`seg_end > req_start && seg_start < req_end`) so edge-only segments
/// are rejected, and returns `(selected_segments, first_segment_origin_us)`.
pub fn select_overlapping_segments(
    segs: &[HlsSegment],
    req_start_us: i64,
    req_end_us: i64,
) -> (Vec<HlsSegment>, i64) {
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

/// Validate that a downloaded payload is a valid media segment (MPEG-TS, fMP4 box, or ADTS AAC)
/// and NOT an HTML/JSON error page from a CDN.
fn is_valid_media_segment(bytes: &[u8]) -> bool {
    if bytes.len() < 16 {
        return false;
    }
    // Reject obvious HTML/XML/JSON error bodies immediately
    let head = &bytes[..bytes.len().min(32)];
    if head.starts_with(b"<") || head.starts_with(b"{") || head.starts_with(b"<!") {
        return false;
    }
    // MPEG-TS sync byte 0x47
    if bytes.len() >= 188 && bytes[0] == 0x47 && (bytes.len() < 376 || bytes[188] == 0x47) {
        return true;
    }
    // ISO BMFF / fMP4 box header (4-byte size + 4-byte ASCII FourCC: ftyp, styp, moof, moov, sidx, mdat, free, prft)
    let fourcc = &bytes[4..8];
    if matches!(
        fourcc,
        b"ftyp" | b"styp" | b"moof" | b"moov" | b"sidx" | b"mdat" | b"free" | b"prft" | b"emsg"
    ) {
        return true;
    }
    // ADTS AAC frame sync (0xFFFx) or RFC 8216 Packed Audio ID3 timestamp header ("ID3")
    if (bytes[0] == 0xFF && (bytes[1] & 0xF0) == 0xF0) || bytes.starts_with(b"ID3") {
        return true;
    }
    false
}

#[derive(Debug)]
enum SegmentBodyError {
    Network(reqwest::Error),
    Invalid(DomainError),
    Stopped,
}

const MAX_SEGMENT_BYTES: u64 = 128 * 1024 * 1024;
const MAX_INIT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_HLS_JOB_BYTES: usize = 16 * 1024 * 1024 * 1024;

struct DiskReservation<'a> {
    budget: Option<(&'a AtomicUsize, usize)>,
    bytes: usize,
    committed: bool,
}
impl DiskReservation<'_> {
    fn reserve(&mut self, count: usize) -> Result<(), SegmentBodyError> {
        if let Some((used, limit)) = self.budget {
            used.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(count).filter(|&next| next <= limit)
            })
            .map_err(|_| {
                SegmentBodyError::Invalid(DomainError::Tool("HLS job disk budget exceeded".into()))
            })?;
            self.bytes += count;
        }
        Ok(())
    }
}
impl Drop for DiskReservation<'_> {
    fn drop(&mut self) {
        if !self.committed
            && let Some((used, _)) = self.budget
        {
            used.fetch_sub(self.bytes, Ordering::Relaxed);
        }
    }
}

struct PartCleanup<'a>(&'a Path, bool);
impl Drop for PartCleanup<'_> {
    fn drop(&mut self) {
        if self.1 {
            let _ = std::fs::remove_file(self.0);
        }
    }
}

async fn write_media_body(
    mut resp: reqwest::Response,
    dest: &Path,
    max_bytes: u64,
    cancel: &AtomicBool,
    abort: &AtomicBool,
    budget: Option<(&AtomicUsize, usize)>,
) -> Result<usize, SegmentBodyError> {
    let oversized = || {
        SegmentBodyError::Invalid(DomainError::Tool(format!(
            "HLS payload exceeds {max_bytes} bytes"
        )))
    };
    if resp.content_length().is_some_and(|len| len > max_bytes) {
        return Err(oversized());
    }
    let mut cleanup = PartCleanup(dest, true);
    let mut reservation = DiskReservation {
        budget,
        bytes: 0,
        committed: false,
    };
    // The file operations must finish before this future can be dropped; Tokio's
    // blocking filesystem jobs can otherwise create/write files after cleanup.
    let mut file = std::fs::File::create(dest).map_err(|e| SegmentBodyError::Invalid(e.into()))?;
    let mut prefix = Vec::with_capacity(376);
    let mut total = 0u64;
    loop {
        let chunk = tokio::select! {
            biased;
            _ = wait_for_stop(cancel, abort) => return Err(SegmentBodyError::Stopped),
            chunk = resp.chunk() => chunk.map_err(SegmentBodyError::Network)?,
        };
        let Some(chunk) = chunk else { break };
        total = total
            .checked_add(chunk.len() as u64)
            .ok_or_else(oversized)?;
        if total > max_bytes {
            return Err(oversized());
        }
        reservation.reserve(chunk.len())?;
        let take = (376 - prefix.len()).min(chunk.len());
        prefix.extend_from_slice(&chunk[..take]);
        file.write_all(&chunk)
            .map_err(|e| SegmentBodyError::Invalid(e.into()))?;
    }
    if !is_valid_media_segment(&prefix) {
        return Err(SegmentBodyError::Invalid(DomainError::Tool(
            "invalid HLS payload".into(),
        )));
    }
    file.flush()
        .map_err(|e| SegmentBodyError::Invalid(e.into()))?;
    drop(file);
    cleanup.1 = false;
    reservation.committed = true;
    Ok(total as usize)
}

#[cfg(test)]
#[tokio::test]
async fn regression_hls_body_limit_rejects_unknown_length_stream() {
    use axum::{
        Router,
        body::{Body, Bytes},
        routing::get,
    };
    let app = Router::new().route(
        "/segment",
        get(|| async {
            let mut bytes = vec![0u8; 376];
            bytes[0] = 0x47;
            bytes[188] = 0x47;
            Body::from_stream(tokio_stream::iter([
                Ok::<_, std::io::Error>(Bytes::copy_from_slice(&bytes[..188])),
                Ok(Bytes::copy_from_slice(&bytes[188..])),
            ]))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let resp = reqwest::get(format!("http://{addr}/segment"))
        .await
        .unwrap();
    assert!(resp.content_length().is_none());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("segment.part");
    let flag = AtomicBool::new(false);
    let result = write_media_body(resp, &path, 256, &flag, &flag, None).await;
    assert!(
        matches!(result, Err(SegmentBodyError::Invalid(_))),
        "oversized chunked response: {result:?}"
    );
    assert!(!path.exists());
    let resp = reqwest::get(format!("http://{addr}/segment"))
        .await
        .unwrap();
    let budget = AtomicUsize::new(100);
    let result = write_media_body(resp, &path, 1024, &flag, &flag, Some((&budget, 400))).await;
    assert!(matches!(result, Err(SegmentBodyError::Invalid(_))));
    assert_eq!(
        budget.load(Ordering::Relaxed),
        100,
        "failed reservations must be returned"
    );
    assert!(!path.exists());
    server.abort();
}

/// Download an optional `#EXT-X-MAP` initialization segment to `dest`, retrying transient errors.
pub async fn download_init_map(url: &str, dest: &Path, cancel: &AtomicBool) -> AppResult<PathBuf> {
    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(20))
        .timeout(std::time::Duration::from_secs(45))
        .build()
        .map_err(|e| DomainError::Tool(format!("http client error: {e}")))?;
    let abort = AtomicBool::new(false);
    let mut last_err = String::new();
    for attempt in 1..=3u32 {
        let resp_res = tokio::select! {
            biased;
            _ = wait_for_stop(cancel, &abort) => return Err(DomainError::Tool("Cancelled by user".into())),
            resp = http.get(url).send() => resp,
        };
        let resp = match resp_res {
            Ok(r) if r.status().is_success() => r,
            Ok(r)
                if (r.status().as_u16() == 429 || r.status().is_server_error()) && attempt < 3 =>
            {
                last_err = format!("init map HTTP {}", r.status());
                tokio::select! {
                    _ = wait_for_stop(cancel, &abort) => return Err(DomainError::Tool("Cancelled by user".into())),
                    _ = tokio::time::sleep(std::time::Duration::from_secs(u64::from(attempt))) => continue,
                }
            }
            Ok(r) => return Err(DomainError::Tool(format!("init map HTTP {}", r.status()))),
            Err(e) if attempt < 3 => {
                last_err = format!("init map fetch failed: {e}");
                tokio::select! {
                    _ = wait_for_stop(cancel, &abort) => return Err(DomainError::Tool("Cancelled by user".into())),
                    _ = tokio::time::sleep(std::time::Duration::from_secs(u64::from(attempt))) => continue,
                }
            }
            Err(e) => return Err(DomainError::Tool(format!("init map fetch failed: {e}"))),
        };
        let part = dest.with_extension("part");
        let _cleanup = PartCleanup(&part, true);
        match write_media_body(resp, &part, MAX_INIT_BYTES, cancel, &abort, None).await {
            Ok(_) => {
                std::fs::rename(&part, dest)?;
                return Ok(dest.to_path_buf());
            }
            Err(SegmentBodyError::Network(e)) if attempt < 3 => {
                last_err = format!("init map body error: {e}");
                tokio::select! {
                    _ = wait_for_stop(cancel, &abort) => return Err(DomainError::Tool("Cancelled by user".into())),
                    _ = tokio::time::sleep(std::time::Duration::from_secs(u64::from(attempt))) => continue,
                }
            }
            Err(SegmentBodyError::Network(e)) => {
                return Err(DomainError::Tool(format!("init map body error: {e}")));
            }
            Err(SegmentBodyError::Invalid(e)) => return Err(e),
            Err(SegmentBodyError::Stopped) => {
                return Err(DomainError::Tool("Cancelled by user".into()));
            }
        }
    }
    Err(DomainError::Tool(last_err))
}

/// Write a local `.m3u8` playlist referencing downloaded segments (and optional `init.seg`) for FFmpeg `-c copy`.
pub fn write_local_m3u8(
    work_dir: &Path,
    playlist_name: &str,
    init_path: Option<&Path>,
    segs: &[HlsSegment],
    seg_paths: &[PathBuf],
) -> AppResult<PathBuf> {
    let max_dur = segs
        .iter()
        .map(|s| ((s.duration_us as f64) / 1_000_000.0).ceil() as u64)
        .max()
        .unwrap_or(6)
        .max(1);
    let mut out = format!(
        "#EXTM3U\n#EXT-X-VERSION:6\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-TARGETDURATION:{max_dur}\n#EXT-X-MEDIA-SEQUENCE:0\n"
    );
    if let Some(first) = segs.first()
        && first.discontinuity_sequence > 0
    {
        out.push_str(&format!(
            "#EXT-X-DISCONTINUITY-SEQUENCE:{}\n",
            first.discontinuity_sequence
        ));
    }
    if let Some(init) = init_path
        && let Some(name) = init.file_name().and_then(|n| n.to_str())
    {
        out.push_str(&format!("#EXT-X-MAP:URI=\"{name}\"\n"));
    }
    for (index, (seg, path)) in segs.iter().zip(seg_paths.iter()).enumerate() {
        if index > 0 && seg.discontinuity_before {
            out.push_str("#EXT-X-DISCONTINUITY\n");
        }
        let secs = (seg.duration_us as f64) / 1_000_000.0;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("seg.ts");
        out.push_str(&format!("#EXTINF:{secs:.6},\n{name}\n"));
    }
    out.push_str("#EXT-X-ENDLIST\n");
    let m3u8_path = work_dir.join(playlist_name);
    std::fs::write(&m3u8_path, out)?;
    Ok(m3u8_path)
}

/// Bounded worker-pool downloader for HLS MPEG-TS segments.
///
/// - Runs a bounded pool of up to 16 workers pulling from an atomic cursor.
/// - Respects `Retry-After` on HTTP 429/5xx, applies exponential backoff, and dynamically caps active
///   concurrency when throttled.
/// - Streams to `<seg>.part`, validates MPEG-TS sync bytes, then atomically renames to `<seg>.ts`.
/// - On cancellation or error, joins every worker cleanly before returning so no orphaned tasks or `.part` files remain.
#[cfg(test)]
pub async fn download_segments_to_dir(
    segs: &[HlsSegment],
    work_dir: &Path,
    cancel: Arc<AtomicBool>,
    on_progress: Arc<dyn Fn(f32, String) + Send + Sync>,
) -> AppResult<Vec<PathBuf>> {
    download_segments_with_workers(
        segs,
        work_dir,
        8,
        Arc::new(AtomicUsize::new(0)),
        cancel,
        on_progress,
    )
    .await
}

pub async fn download_segments_with_workers(
    segs: &[HlsSegment],
    work_dir: &Path,
    max_workers: usize,
    shared_bytes: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    on_progress: Arc<dyn Fn(f32, String) + Send + Sync>,
) -> AppResult<Vec<PathBuf>> {
    download_segments_inner(
        segs,
        work_dir,
        max_workers,
        shared_bytes,
        cancel,
        Arc::new(AtomicBool::new(false)),
        on_progress,
    )
    .await
}

/// Acquire both streams before returning. A failed sibling stops the other stream.
pub async fn download_dual_streams(
    video: (&[HlsSegment], &Path),
    audio: (&[HlsSegment], &Path),
    shared_bytes: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    on_progress: Arc<dyn Fn(f32, String) + Send + Sync>,
) -> AppResult<(Vec<PathBuf>, Vec<PathBuf>)> {
    let abort = Arc::new(AtomicBool::new(false));
    let v = async {
        let result = download_segments_inner(
            video.0,
            video.1,
            8,
            shared_bytes.clone(),
            cancel.clone(),
            abort.clone(),
            on_progress,
        )
        .await;
        if result.is_err() {
            abort.store(true, Ordering::Relaxed);
        }
        result
    };
    let a = async {
        let result = download_segments_inner(
            audio.0,
            audio.1,
            4,
            shared_bytes.clone(),
            cancel.clone(),
            abort.clone(),
            Arc::new(|_, _| {}),
        )
        .await;
        if result.is_err() {
            abort.store(true, Ordering::Relaxed);
        }
        result
    };
    let (v, a) = tokio::join!(v, a);
    match (v, a) {
        (Ok(v), Ok(a)) => Ok((v, a)),
        (Err(v), Err(a)) if matches!(&v, DomainError::Tool(msg) if msg == "HLS sibling aborted") => {
            Err(a)
        }
        (Err(e), _) | (_, Err(e)) => Err(e),
    }
}

async fn wait_for_stop(cancel: &AtomicBool, abort: &AtomicBool) {
    while !cancel.load(Ordering::Relaxed) && !abort.load(Ordering::Relaxed) {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

async fn download_segments_inner(
    segs: &[HlsSegment],
    work_dir: &Path,
    max_workers: usize,
    shared_bytes: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    abort_flag: Arc<AtomicBool>,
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
        .connect_timeout(std::time::Duration::from_secs(15))
        .read_timeout(std::time::Duration::from_secs(25))
        .timeout(std::time::Duration::from_secs(180))
        .tcp_nodelay(true)
        .build()
        .map_err(|e| DomainError::Tool(format!("http client error: {e}")))?;

    let total = segs.len();
    let worker_count = total.clamp(1, max_workers.clamp(1, 16));
    let cursor = Arc::new(AtomicUsize::new(0));
    let completed = Arc::new(AtomicUsize::new(0));
    let total_bytes = shared_bytes;
    let throttled = Arc::new(AtomicBool::new(false));
    let started = std::time::Instant::now();
    let clip_dur_sec: f64 = segs
        .iter()
        .map(|s| s.duration_us as f64 / 1_000_000.0)
        .sum::<f64>()
        .max(1.0);

    let segs_arc = Arc::new(segs.to_vec());
    let work_dir_arc = Arc::new(work_dir.to_path_buf());

    let mut handles = FuturesUnordered::new();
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

        handles.push(async move {
            loop {
                if cancel.load(Ordering::Relaxed) || abort_flag.load(Ordering::Relaxed) {
                    return Ok::<(), DomainError>(());
                }
                // Adaptive admission: when throttled, half of workers retire to reduce congestion.
                let throttle_cap = (worker_count / 2).max(2);
                if throttled.load(Ordering::Relaxed) && worker_id >= throttle_cap {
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
                        let _ = std::fs::remove_file(&part_path);
                        return Ok(());
                    }
                    attempt += 1;
                    let mut retry_after_ms: Option<u64> = None;

                    let response = tokio::select! {
                        biased;
                        _ = wait_for_stop(&cancel, &abort_flag) => return Ok(()),
                        response = http.get(&seg.url).send() => response,
                    };
                    match response {
                        Ok(resp) if resp.status().is_success() => {
                            let _cleanup = PartCleanup(&part_path, true);
                            match write_media_body(resp, &part_path, MAX_SEGMENT_BYTES, &cancel, &abort_flag, Some((&total_bytes, MAX_HLS_JOB_BYTES))).await {
                                Ok(_) => {
                                if cancel.load(Ordering::Relaxed) || abort_flag.load(Ordering::Relaxed) {
                                    return Ok(());
                                }
                                    std::fs::rename(&part_path, &final_path)?;
                                    let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                                    let b = total_bytes.load(Ordering::Relaxed);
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
                                }
                                Err(SegmentBodyError::Stopped) => return Ok(()),
                                Err(SegmentBodyError::Invalid(e)) => {
                                    abort_flag.store(true, Ordering::Relaxed);
                                    return Err(e);
                                }
                                Err(SegmentBodyError::Network(e)) => {
                                    tracing::debug!("HLS segment {idx} body interrupted: {e}");
                                    throttled.store(true, Ordering::Relaxed);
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

                    if attempt >= 6 {
                        abort_flag.store(true, Ordering::Relaxed);
                        return Err(DomainError::Tool(format!("HLS segment {idx} failed after retries")));
                    }
                    let exp_ms = 500u64
                        .saturating_mul(1u64 << (attempt - 1).min(4))
                        .min(8_000);
                    let backoff = retry_after_ms.unwrap_or(exp_ms);
                    if backoff > 0 {
                        tokio::select! {
                            _ = wait_for_stop(&cancel, &abort_flag) => return Ok(()),
                            _ = tokio::time::sleep(std::time::Duration::from_millis(backoff)) => {}
                        }
                    }
                }
            }
        });
    }

    // Structured concurrency: ALWAYS join every worker before inspecting outcome or cleaning up.
    let mut first_err: Option<DomainError> = None;
    while let Some(result) = handles.next().await {
        match result {
            Ok(()) => {}
            Err(e) => {
                abort_flag.store(true, Ordering::Relaxed);
                if first_err.is_none() {
                    first_err = Some(e);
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

    let ordered: Vec<PathBuf> = (0..total)
        .map(|idx| work_dir.join(format!("seg_{idx:05}.ts")))
        .collect();
    if ordered.iter().any(|p| !p.exists()) {
        if abort_flag.load(Ordering::Relaxed) {
            return Err(DomainError::Tool("HLS sibling aborted".into()));
        }
        return Err(DomainError::Tool(
            "missing HLS segment after download".into(),
        ));
    }
    Ok(ordered)
}
