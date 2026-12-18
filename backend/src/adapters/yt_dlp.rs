//! `yt-dlp` + `ffmpeg` adapter implementing [`MediaSourcePort`].

use crate::adapters::process::{self, BoundedCommand};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use async_trait::async_trait;

use crate::adapters::tool_locator::{ToolPaths, bg_command, find_tool};
use crate::domain::clip::{TranscriptSegment, VideoMetadata, fmt_time};
use crate::domain::error::{AppResult, DomainError};
use crate::ports::media_source::{AcquisitionResult, MediaSourcePort, SectionDownloadRequest};

#[derive(Clone)]
pub struct YtDlpAdapter {
    tools: ToolPaths,
}

impl YtDlpAdapter {
    pub fn new(tools: ToolPaths) -> Self {
        Self { tools }
    }

    fn yt_dlp(&self) -> AppResult<PathBuf> {
        find_tool("yt-dlp")
            .or_else(|| self.tools.yt_dlp.clone())
            .ok_or_else(|| {
                DomainError::Tool("yt-dlp.exe not found yet — wait for first-run setup".into())
            })
    }

    fn ffmpeg(&self) -> AppResult<PathBuf> {
        self.tools
            .ffmpeg
            .clone()
            .or_else(|| find_tool("ffmpeg"))
            .ok_or_else(|| {
                DomainError::Tool("ffmpeg.exe not found yet — wait for first-run setup".into())
            })
    }

    fn ffprobe(&self) -> AppResult<PathBuf> {
        self.tools
            .ffprobe
            .clone()
            .or_else(|| find_tool("ffprobe"))
            .ok_or_else(|| {
                DomainError::Tool("ffprobe.exe not found yet — wait for first-run setup".into())
            })
    }
}

/// YouTube player clients tried automatically if default client hits bot-check / 403 / empty formats.
/// `web_embedded` (with Deno JS runtime) is tried first because YouTube's 2026 anti-bot checks allow it
/// even on VPN/datacenter IPs where `default`, `tv_simply`, and `mweb` require sign-in.
const BOT_FALLBACK_CLIENTS: &[&str] = &[
    "web_embedded",
    "mweb",
    "tv_simply",
    "web_safari",
    "android_vr",
];

fn build_yt_attempts(cookies: Option<&str>) -> Vec<(Option<&str>, Option<&str>)> {
    let mut attempts: Vec<(Option<&str>, Option<&str>)> = vec![(cookies, None)];
    if cookies.is_some() {
        attempts.push((None, None));
    }
    for &client in BOT_FALLBACK_CLIENTS {
        attempts.push((cookies, Some(client)));
        if cookies.is_some() && matches!(client, "web_embedded" | "mweb") {
            attempts.push((None, Some(client)));
        }
    }
    attempts
}

#[derive(Clone, Debug)]
struct CachedExtract {
    cached_at: std::time::Instant,
    caption_candidates: Vec<(String, String)>,
    waveform_stream_url: Option<String>,
}

static EXTRACT_CACHE: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, CachedExtract>>,
> = std::sync::OnceLock::new();

fn cache_extract(
    url: &str,
    caption_candidates: Vec<(String, String)>,
    waveform_stream_url: Option<String>,
) {
    let map = EXTRACT_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        let now = std::time::Instant::now();
        guard.retain(|_, v| now.duration_since(v.cached_at) < Duration::from_secs(300));
        if guard.len() >= 16
            && let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, v)| v.cached_at)
                .map(|(k, _)| k.clone())
        {
            guard.remove(&oldest_key);
        }
        guard.insert(
            url.trim().to_string(),
            CachedExtract {
                cached_at: now,
                caption_candidates,
                waveform_stream_url,
            },
        );
    }
}

fn get_cached_extract(url: &str) -> Option<CachedExtract> {
    let map = EXTRACT_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let guard = map.lock().ok()?;
    let entry = guard.get(url.trim())?;
    if entry.cached_at.elapsed() < Duration::from_secs(300) {
        Some(entry.clone())
    } else {
        None
    }
}

pub fn is_bot_or_format_error(stderr: &str) -> bool {
    let low = stderr.to_lowercase();
    low.contains("sign in to confirm")
        || low.contains("not a bot")
        || low.contains("http error 403")
        || low.contains("requested format is not available")
        || low.contains("only images are available")
        || low.contains("ffmpeg exited with code")
        || low.contains("cookies")
}

/// Detect transient DNS / Wi-Fi / TLS / rate-limit errors where retrying after a short backoff succeeds.
pub fn is_transient_network_error(stderr: &str) -> bool {
    let low = stderr.to_lowercase();
    low.contains("getaddrinfo failed")
        || low.contains("failed to resolve")
        || low.contains("temporary failure in name resolution")
        || low.contains("name or service not known")
        || low.contains("transporterror")
        || low.contains("connection reset")
        || low.contains("connection aborted")
        || low.contains("connection refused")
        || low.contains("remote end closed")
        || low.contains("timed out")
        || low.contains("timeout")
        || low.contains("ssl")
        || low.contains("http error 429")
        || low.contains("http error 502")
        || low.contains("http error 503")
        || low.contains("http error 504")
        || low.contains("unable to download api page")
        || low.contains("unable to download webpage")
        || low.contains("network is unreachable")
}

// A blocking task cannot be aborted by dropping its Tokio join handle.
// Signal its cancellation flag if its awaiting future is abandoned.
struct CancelOnDrop(Option<Arc<AtomicBool>>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(flag) = &self.0 {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

#[async_trait]
impl MediaSourcePort for YtDlpAdapter {
    async fn fetch_metadata(
        &self,
        url: &str,
        cookies_file: Option<&str>,
    ) -> AppResult<VideoMetadata> {
        let bin = self.yt_dlp()?.to_path_buf();
        let url = url.trim().to_string();
        let cookies = cookies_file.map(str::to_string);

        let cancel = Arc::new(AtomicBool::new(false));
        let _guard = CancelOnDrop(Some(cancel.clone()));
        tokio::task::spawn_blocking(move || {
            let eff_cookies = effective_cookies(cookies.as_deref());
            let attempts = build_yt_attempts(eff_cookies.as_deref());

            let mut last_err = String::new();
            let mut net_retries = 0u32;
            let mut idx = 0usize;
            while idx < attempts.len() {
                let (c_opt, client_opt) = attempts[idx];
                let mut cmd = bg_command(&bin);
                cmd.args([
                    "-J",
                    "--no-playlist",
                    "--no-warnings",
                    "--socket-timeout",
                    "20",
                    "--extractor-retries",
                    "5",
                    "--retries",
                    "5",
                    "--retry-sleep",
                    "exp=1:10",
                ]);
                apply_js_runtime(&mut cmd);
                if let Some(client) = client_opt {
                    cmd.args([
                        "--extractor-args",
                        &format!("youtube:player_client={client}"),
                    ]);
                }
                if let Some(c) = c_opt {
                    cmd.args(["--cookies", c]);
                }
                cmd.arg(&url);
                let out = process::output(
                    &mut cmd,
                    Duration::from_secs(90),
                    Some(&cancel),
                    64 * 1024 * 1024,
                )
                .map_err(|e| DomainError::Tool(format!("yt-dlp launch failed: {e}")))?;
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if (out.status.success() || out.stdout.contains(&b'{'))
                    && let Ok(parsed) = parse_yt_extract(&url, &out.stdout)
                    && (parsed.meta.duration_sec > 0.0 || parsed.meta.is_live)
                {
                    cache_extract(&url, parsed.captions, parsed.wave_url);
                    return Ok(parsed.meta);
                }
                last_err = stderr;
                if is_transient_network_error(&last_err) && net_retries < 2 {
                    net_retries += 1;
                    let delay = Duration::from_secs(u64::from(net_retries) * 2);
                    let until = std::time::Instant::now() + delay;
                    while std::time::Instant::now() < until {
                        if cancel.load(Ordering::Relaxed) {
                            return Err(DomainError::Tool("Cancelled by user".into()));
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    continue;
                }
                if !is_bot_or_format_error(&last_err) {
                    break;
                }
                idx += 1;
            }
            Err(DomainError::Tool(format!(
                "yt-dlp metadata failed: {last_err}"
            )))
        })
        .await
        .map_err(|e| DomainError::Tool(format!("task join error: {e}")))?
    }

    async fn fetch_transcript(
        &self,
        url: &str,
        cookies_file: Option<&str>,
    ) -> AppResult<Vec<TranscriptSegment>> {
        let url_trimmed = url.trim().to_string();

        // Fast path: fetch ONE best caption URL directly from the cached/fresh `-J` metadata JSON
        // (avoids spawning a second yt-dlp process and avoids HTTP 429 from multi-track downloads).
        let mut cached = get_cached_extract(&url_trimmed);
        if cached.is_none() {
            let _ = self.fetch_metadata(&url_trimmed, cookies_file).await;
            cached = get_cached_extract(&url_trimmed);
        }
        if let Some(entry) = cached
            && !entry.caption_candidates.is_empty()
            && let Some(segs) = download_caption_candidates(&entry.caption_candidates).await
        {
            return Ok(segs);
        }

        // Fallback path: invoke yt-dlp subtitle download across updated player clients,
        // trying one language group at a time to avoid YouTube timedtext 429 rate limits.
        let bin = self.yt_dlp()?.to_path_buf();
        let url = url_trimmed;
        let cookies = cookies_file.map(str::to_string);

        tokio::task::spawn_blocking(move || {
            let eff_cookies = effective_cookies(cookies.as_deref());
            let attempts = build_yt_attempts(eff_cookies.as_deref());

            let mut last_stderr = String::new();
            let mut last_ok = true;
            for (c_opt, client_opt) in attempts {
                for sub_lang in ["ar-orig,ar", "en-orig,en"] {
                    let work = crate::adapters::workspace::managed_tempdir(".tmp-sub-")?;
                    let tmp_dir = work.path();
                    let out_tpl = tmp_dir.join("sub");

                    let mut cmd = bg_command(&bin);
                    cmd.args([
                        "--skip-download",
                        "--no-playlist",
                        "--ignore-errors",
                        "--socket-timeout",
                        "20",
                        "--extractor-retries",
                        "4",
                        "--retries",
                        "4",
                        "--retry-sleep",
                        "exp=1:8",
                        "--write-subs",
                        "--write-auto-subs",
                        "--sub-langs",
                        sub_lang,
                        "--sub-format",
                        "json3/vtt/best",
                        "-o",
                        &out_tpl.to_string_lossy(),
                    ]);
                    apply_js_runtime(&mut cmd);
                    if let Some(client) = client_opt {
                        cmd.args([
                            "--extractor-args",
                            &format!("youtube:player_client={client}"),
                        ]);
                    }
                    if let Some(c) = c_opt {
                        cmd.args(["--cookies", c]);
                    }
                    cmd.arg(&url);

                    let out = cmd
                        .bounded_output(90)
                        .map_err(|e| DomainError::Tool(format!("yt-dlp transcript failed: {e}")))?;
                    if let Ok(segs) = read_sub_from_dir(tmp_dir)
                        && !segs.is_empty()
                    {
                        return Ok(segs);
                    }
                    last_ok = out.status.success();
                    last_stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    if is_bot_or_format_error(&last_stderr)
                        || is_transient_network_error(&last_stderr)
                    {
                        break;
                    }
                }
            }

            if !last_ok && !last_stderr.is_empty() {
                Err(DomainError::Tool(format!(
                    "yt-dlp transcript error: {last_stderr}"
                )))
            } else {
                Err(DomainError::NotFound(
                    "No Arabic or English transcript/auto-captions found for this video yet."
                        .into(),
                ))
            }
        })
        .await
        .map_err(|e| DomainError::Tool(format!("task join error: {e}")))?
    }

    async fn extract_frame_png(&self, source_url_or_path: &str, at_sec: f64) -> AppResult<Vec<u8>> {
        let ffmpeg = self.ffmpeg()?.to_path_buf();
        let src = source_url_or_path.to_string();
        let cancel = Arc::new(AtomicBool::new(false));
        let _guard = CancelOnDrop(Some(cancel.clone()));
        tokio::task::spawn_blocking(move || {
            let mut cmd = bg_command(&ffmpeg);
            cmd.args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-ss",
                &format!("{at_sec:.6}"),
                "-i",
                &src,
                "-frames:v",
                "1",
                "-f",
                "image2pipe",
                "-c:v",
                "png",
                "-",
            ]);
            let out = process::output(
                &mut cmd,
                Duration::from_secs(60),
                Some(&cancel),
                64 * 1024 * 1024,
            )
            .map_err(|e| DomainError::Tool(format!("ffmpeg frame extract failed: {e}")))?;
            if !out.status.success() || out.stdout.is_empty() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(DomainError::Tool(format!(
                    "Could not extract frame: {}",
                    err.trim()
                )));
            }
            Ok(out.stdout)
        })
        .await
        .map_err(|e| DomainError::Tool(format!("task join error: {e}")))?
    }

    async fn download_section(
        &self,
        req: SectionDownloadRequest,
        cancel: Arc<AtomicBool>,
        on_progress: Box<dyn Fn(f32, String) + Send + Sync>,
    ) -> AppResult<AcquisitionResult> {
        let bin = self.yt_dlp()?.to_path_buf();
        let ffmpeg_bin = self.ffmpeg().ok();
        let ffmpeg_dir = ffmpeg_bin
            .as_ref()
            .and_then(|p| p.parent().map(PathBuf::from));
        let on_progress: Arc<dyn Fn(f32, String) + Send + Sync> = Arc::from(on_progress);

        let req_start_us = (req.start_sec.max(0.0) * 1_000_000.0).round() as i64;
        let req_end_us = (req.end_sec.max(0.0) * 1_000_000.0).round() as i64;
        let mut fallback_reason: Option<String> = None;

        // Hardened Dual-Stream Parallel HLS fast-path (works for BOTH clipped sections AND full videos!).
        if let Some(ff) = ffmpeg_bin.as_deref() {
            match try_parallel_hls_download(&bin, ff, &req, cancel.clone(), on_progress.clone())
                .await
            {
                Ok(Ok(acq)) => return Ok(acq),
                Ok(Err(reason)) => {
                    tracing::info!("HLS fast-path fallback: {reason}");
                    fallback_reason = Some(reason);
                }
                Err(e) => {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(e);
                    }
                    fallback_reason = Some(e.to_string());
                }
            }
        }

        if cancel.load(Ordering::Relaxed) {
            return Err(DomainError::Tool("Cancelled by user".into()));
        }
        let mut abandoned = CancelOnDrop(Some(cancel.clone()));
        let output_dir = req.output_dir.clone();
        let result = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&req.output_dir)?;
            let eff_cookies = effective_cookies(req.cookies_file.as_deref());
            let clip_dur = if req.end_sec > req.start_sec {
                req.end_sec - req.start_sec
            } else {
                0.0
            };

            let attempts = build_yt_attempts(eff_cookies.as_deref());

            let mut last_err = String::from("yt-dlp failed");
            for (attempt_idx, (c_opt, client_opt)) in attempts.into_iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    return Err(DomainError::Tool("Cancelled by user".into()));
                }
                if attempt_idx > 0 {
                    on_progress(
                        0.04,
                        format!(
                            "إعادة محاولة التحميل تلقائياً ({})...",
                            client_opt.unwrap_or("بدون كوكيز")
                        ),
                    );
                }

                let safe_id = uuid::Uuid::new_v4().to_string();
                let attempt_dir = tempfile::Builder::new()
                    .prefix("download-")
                    .tempdir_in(&req.output_dir)?;
                let tpl = attempt_dir.path().join(format!("raw-{safe_id}.%(ext)s"));
                let mut args = build_download_args(
                    &req.url,
                    req.start_sec,
                    req.end_sec,
                    req.quality,
                    &tpl,
                    ffmpeg_dir.as_deref(),
                    c_opt,
                );
                if let Some(client) = client_opt {
                    args.insert(0, format!("youtube:player_client={client}"));
                    args.insert(0, "--extractor-args".into());
                }

                let mut cmd = bg_command(&bin);
                apply_js_runtime(&mut cmd);
                cmd.args(&args);
                let mut final_path: Option<PathBuf> = None;
                let mut last_line = String::new();
                let mut last_emit = std::time::Instant::now() - Duration::from_secs(1);
                let mut progress = |stderr: bool, line: &str| {
                    if let Some(pct) = parse_yt_progress(line) {
                        if last_emit.elapsed() >= Duration::from_millis(350) {
                            on_progress(pct, format!("جاري التحميل... {:.0}%", pct * 100.0));
                            last_emit = std::time::Instant::now();
                        }
                    } else if let Some((pct, msg)) = parse_ffmpeg_dl_progress(line, clip_dur) {
                        if last_emit.elapsed() >= Duration::from_millis(350) {
                            on_progress(pct, msg);
                            last_emit = std::time::Instant::now();
                        }
                    } else if stderr && !line.trim().is_empty() {
                        last_line = line.to_owned();
                    } else if !stderr && Path::new(line.trim()).is_file() {
                        final_path = Some(PathBuf::from(line.trim()));
                    }
                };
                let captured = process::capture(
                    &mut cmd,
                    Duration::from_secs(6 * 3600),
                    Some(&cancel),
                    64 * 1024 * 1024,
                    Some(&mut progress),
                )
                .map_err(|e| DomainError::Tool(format!("yt-dlp failed: {e}")))?;
                let status = captured.status;
                if status.success() {
                    if let Some(p) = final_path {
                        let canonical = p.canonicalize()?;
                        if canonical.parent() != Some(attempt_dir.path().canonicalize()?.as_path())
                        {
                            return Err(DomainError::Tool(
                                "download reported path outside its work directory".into(),
                            ));
                        }
                        return Ok((canonical, attempt_dir));
                    }
                    last_err = "yt-dlp finished without reporting output path".into();
                    break;
                }
                last_err = if last_line.is_empty() {
                    "yt-dlp failed".into()
                } else {
                    last_line
                };
                if !is_bot_or_format_error(&last_err) && !is_transient_network_error(&last_err) {
                    break;
                }
            }
            Err(DomainError::Tool(last_err))
        })
        .await;
        abandoned.0 = None;
        let (source, _attempt_dir) =
            result.map_err(|e| DomainError::Tool(format!("task join error: {e}")))??;
        let path = output_dir.join(
            source
                .file_name()
                .ok_or_else(|| DomainError::Tool("invalid download filename".into()))?,
        );
        std::fs::rename(source, &path)?;

        Ok(AcquisitionResult {
            file_path: path,
            // yt-dlp --download-sections returns a file already starting near req_start_us
            media_origin_us: if req_end_us > req_start_us {
                req_start_us
            } else {
                0
            },
            requested_start_us: req_start_us,
            requested_end_us: req_end_us,
            fallback_reason,
        })
    }

    async fn probe_duration(&self, media_path: &Path) -> AppResult<f64> {
        let ffprobe = self.ffprobe()?.to_path_buf();
        let path = media_path.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let out = bg_command(&ffprobe)
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "format=duration",
                    "-of",
                    "default=noprint_wrappers=1:nokey=1",
                ])
                .arg(&path)
                .bounded_output(60)
                .map_err(|e| DomainError::Tool(format!("ffprobe failed: {e}")))?;
            if !out.status.success() {
                return Err(DomainError::Tool(format!(
                    "ffprobe failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                )));
            }
            let text = String::from_utf8_lossy(&out.stdout);
            let duration = text.trim().parse::<f64>().map_err(|_| {
                DomainError::Tool(format!("invalid ffprobe duration: {}", text.trim()))
            })?;
            if !duration.is_finite() || duration <= 0.0 {
                return Err(DomainError::Tool(format!(
                    "invalid ffprobe duration: {duration}"
                )));
            }
            Ok(duration)
        })
        .await
        .map_err(|e| DomainError::Tool(format!("task join error: {e}")))?
    }
}

/// Adaptive parallel HLS section downloader (supports BOTH single muxed HLS and YouTube Dual-Stream
/// video + audio HLS v6 with `#EXT-X-MAP`).
async fn try_parallel_hls_download(
    yt_dlp: &Path,
    ffmpeg: &Path,
    req: &SectionDownloadRequest,
    cancel: Arc<AtomicBool>,
    on_progress: Arc<dyn Fn(f32, String) + Send + Sync>,
) -> AppResult<Result<AcquisitionResult, String>> {
    use crate::adapters::hls::{
        download_dual_streams, download_init_map, download_segments_with_workers, fetch_playlist,
        parse_vod_playlist, select_overlapping_segments, write_local_m3u8,
    };
    use std::sync::atomic::AtomicUsize;

    let yt = yt_dlp.to_path_buf();
    let url = req.url.clone();
    let fmt = req.quality.hls_format_arg().to_string();
    let cookies = effective_cookies(req.cookies_file.as_deref());

    let resolve_cancel = cancel.clone();
    let mut abandoned = CancelOnDrop(Some(cancel.clone()));
    let stream_urls: Vec<String> = tokio::task::spawn_blocking(move || {
        let attempts = build_yt_attempts(cookies.as_deref());

        for (c_opt, client_opt) in attempts {
            let mut cmd = bg_command(&yt);
            cmd.args([
                "--no-playlist",
                "--no-warnings",
                "--socket-timeout",
                "20",
                "--extractor-retries",
                "4",
                "--retries",
                "4",
                "--retry-sleep",
                "exp=1:6",
                "-g",
                "-f",
                &fmt,
            ]);
            apply_js_runtime(&mut cmd);
            if let Some(client) = client_opt {
                cmd.args([
                    "--extractor-args",
                    &format!("youtube:player_client={client}"),
                ]);
            }
            if let Some(c) = c_opt {
                cmd.args(["--cookies", c]);
            }
            cmd.arg(&url);
            if resolve_cancel.load(Ordering::Relaxed) {
                return None;
            }
            if let Ok(out) = process::output(
                &mut cmd,
                Duration::from_secs(90),
                Some(&resolve_cancel),
                1024 * 1024,
            ) && out.status.success()
            {
                let s = String::from_utf8_lossy(&out.stdout);
                let urls: Vec<String> = s
                    .lines()
                    .map(str::trim)
                    .filter(|l| l.starts_with("http"))
                    .map(str::to_string)
                    .collect();
                if !urls.is_empty()
                    && urls.len() <= 2
                    && urls.iter().all(|u| u.contains("m3u8") || u.contains("hls"))
                {
                    return Some(urls);
                }
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_default();
    abandoned.0 = None;

    if cancel.load(Ordering::Relaxed) {
        return Err(DomainError::Tool("Cancelled by user".into()));
    }
    if stream_urls.is_empty()
        || stream_urls.len() > 2
        || !stream_urls
            .iter()
            .all(|u| u.contains("m3u8") || u.contains("hls"))
    {
        return Ok(Err("no HLS m3u8 stream available".into()));
    }

    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| DomainError::Tool(format!("http client error: {e}")))?;

    let req_start_us = (req.start_sec.max(0.0) * 1_000_000.0).round() as i64;
    let req_end_us = (req.end_sec.max(0.0) * 1_000_000.0).round() as i64;
    std::fs::create_dir_all(&req.output_dir)?;
    let work_guard = tempfile::Builder::new()
        .prefix("clipflow-hls-")
        .tempdir_in(&req.output_dir)?;
    let work_dir = work_guard.path().to_path_buf();
    let v_dir = work_dir.join("v");
    let a_dir = work_dir.join("a");

    // 1. Fetch & parse primary (video or muxed) m3u8
    let (v_url, v_text) = match fetch_playlist(&http, &stream_urls[0], &cancel).await {
        Ok(value) => value,
        Err(e) => return Ok(Err(format!("video playlist error: {e}"))),
    };
    let v_parsed = match parse_vod_playlist(&v_url, &v_text) {
        Ok(p) => p,
        Err(reason) => return Ok(Err(reason.to_string())),
    };
    let (v_selected, media_origin_us) = if req_end_us > req_start_us {
        select_overlapping_segments(&v_parsed.segments, req_start_us, req_end_us)
    } else {
        let origin = v_parsed.segments.first().map(|s| s.start_us).unwrap_or(0);
        (v_parsed.segments.clone(), origin)
    };
    if v_selected.is_empty() {
        return Ok(Err(
            "requested interval outside HLS playlist duration".into()
        ));
    }

    // 2. If Dual-Stream HLS, also fetch & parse audio m3u8 aligned to video origin
    let audio_plan = if stream_urls.len() == 2 {
        let (a_url, a_text) = match fetch_playlist(&http, &stream_urls[1], &cancel).await {
            Ok(value) => value,
            Err(e) => return Ok(Err(format!("audio playlist error: {e}"))),
        };
        let a_parsed = match parse_vod_playlist(&a_url, &a_text) {
            Ok(p) => p,
            Err(reason) => return Ok(Err(format!("audio {reason}"))),
        };
        let (a_selected, _) = if req_end_us > req_start_us {
            select_overlapping_segments(&a_parsed.segments, req_start_us, req_end_us)
        } else {
            let origin = a_parsed.segments.first().map(|s| s.start_us).unwrap_or(0);
            (a_parsed.segments.clone(), origin)
        };
        if a_selected.is_empty() {
            return Ok(Err("requested interval outside audio HLS duration".into()));
        }
        Some((a_parsed.init_map_url, a_selected))
    } else {
        None
    };

    std::fs::create_dir_all(&v_dir)?;
    let v_init = match &v_parsed.init_map_url {
        Some(u) => match download_init_map(u, &v_dir.join("init.seg"), &cancel).await {
            Ok(p) => Some(p),
            Err(e) => return Ok(Err(e.to_string())),
        },
        None => None,
    };

    // Download video (8 workers) and audio (4 workers) CONCURRENTLY with shared byte counter
    // so we saturate the router cleanly without 32-connection timeout starvation!
    let shared_bytes = Arc::new(AtomicUsize::new(0));
    let (v_seg_paths, a_m3u8) = if let Some((a_init_url, a_selected)) = audio_plan {
        std::fs::create_dir_all(&a_dir)?;
        let a_init = match &a_init_url {
            Some(u) => match download_init_map(u, &a_dir.join("init.seg"), &cancel).await {
                Ok(p) => Some(p),
                Err(e) => return Ok(Err(e.to_string())),
            },
            None => None,
        };
        match download_dual_streams(
            (&v_selected, &v_dir),
            (&a_selected, &a_dir),
            shared_bytes.clone(),
            cancel.clone(),
            on_progress.clone(),
        )
        .await
        {
            Ok((vp, ap)) => {
                let am =
                    write_local_m3u8(&a_dir, "audio.m3u8", a_init.as_deref(), &a_selected, &ap)?;
                (vp, Some(am))
            }
            Err(e) => {
                if cancel.load(Ordering::Relaxed) {
                    return Err(e);
                }
                return Ok(Err(e.to_string()));
            }
        }
    } else {
        match download_segments_with_workers(
            &v_selected,
            &v_dir,
            12,
            Arc::clone(&shared_bytes),
            cancel.clone(),
            on_progress.clone(),
        )
        .await
        {
            Ok(vp) => (vp, None),
            Err(e) => {
                if cancel.load(Ordering::Relaxed) {
                    return Err(e);
                }
                return Ok(Err(e.to_string()));
            }
        }
    };
    let v_m3u8 = write_local_m3u8(
        &v_dir,
        "video.m3u8",
        v_init.as_deref(),
        &v_selected,
        &v_seg_paths,
    )?;

    std::fs::create_dir_all(&req.output_dir)?;
    let out_mp4 = req
        .output_dir
        .join(format!("raw-{}.mp4", uuid::Uuid::new_v4()));
    let ff = ffmpeg.to_path_buf();
    let staging = tempfile::Builder::new()
        .prefix("hls-mux-")
        .tempdir_in(&req.output_dir)?;
    let out_clone = staging.path().join("media.mp4");
    let v_m3u8_clone = v_m3u8.clone();
    let a_m3u8_clone = a_m3u8.clone();

    let mux_cancel = cancel.clone();
    let mut abandoned = CancelOnDrop(Some(cancel.clone()));
    let result = tokio::task::spawn_blocking(move || {
        let _work_guard = work_guard;
        let mut cmd =
            build_hls_mux_command(&ff, &v_m3u8_clone, a_m3u8_clone.as_deref(), &out_clone);
        let mux_result = process::output(
            &mut cmd,
            Duration::from_secs(3600),
            Some(&mux_cancel),
            1024 * 1024,
        );
        let (ok, failure) = match mux_result {
            Ok(output) if output.status.success() => (true, None),
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let detail = stderr
                    .lines()
                    .rev()
                    .take(12)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join(" | ");
                let code = output
                    .status
                    .code()
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "terminated".into());
                let reason = if detail.is_empty() {
                    format!("ffmpeg exited with status {code} without stderr")
                } else {
                    format!("ffmpeg exited with status {code}: {detail}")
                };
                (false, Some(reason))
            }
            Err(error) => (false, Some(format!("ffmpeg process error: {error}"))),
        };
        (ok, failure, staging)
    })
    .await;
    abandoned.0 = None;
    let (mux_ok, mux_failure, staging) =
        result.map_err(|e| DomainError::Tool(format!("mux join error: {e}")))?;

    if mux_ok && staging.path().join("media.mp4").is_file() && !cancel.load(Ordering::Relaxed) {
        std::fs::rename(staging.path().join("media.mp4"), &out_mp4)?;
        on_progress(1.0, "تم التحميل السريع بنجاح!".into());
        Ok(Ok(AcquisitionResult {
            file_path: out_mp4,
            media_origin_us,
            requested_start_us: req_start_us,
            requested_end_us: req_end_us,
            fallback_reason: None,
        }))
    } else {
        if cancel.load(Ordering::Relaxed) {
            return Err(DomainError::Tool("Cancelled by user".into()));
        }
        let reason = if mux_ok {
            "ffmpeg reported success but did not create media.mp4".into()
        } else {
            mux_failure.unwrap_or_else(|| {
                "ffmpeg HLS concat mux failed without a process diagnostic".into()
            })
        };
        Ok(Err(reason))
    }
}

use crate::adapters::tool_locator::ffmpeg_friendly_path;

/// Build the local HLS remux command. FFmpeg already uses the source PTS in
/// MPEG-TS/fMP4 segments to align separate audio and video renditions. Applying
/// an additional offset derived from cumulative EXTINF durations double-counts
/// small per-segment duration differences, causing long-form A/V drift.
pub(crate) fn build_hls_mux_command(
    ffmpeg: &Path,
    video_playlist: &Path,
    audio_playlist: Option<&Path>,
    output: &Path,
) -> std::process::Command {
    let video_playlist = ffmpeg_friendly_path(video_playlist);
    let output = ffmpeg_friendly_path(output);
    let mut cmd = bg_command(ffmpeg);
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-allowed_extensions",
        "ALL",
        "-i",
    ])
    .arg(video_playlist);
    if let Some(audio) = audio_playlist {
        let audio = ffmpeg_friendly_path(audio);
        cmd.args(["-allowed_extensions", "ALL", "-i"])
            .arg(audio)
            .args(["-map", "0:v:0", "-map", "1:a:0", "-shortest"]);
    }
    cmd.args([
        "-c",
        "copy",
        "-avoid_negative_ts",
        "make_zero",
        "-movflags",
        "+faststart",
    ])
    .arg(output);
    cmd
}

pub fn build_download_args(
    url: &str,
    start_sec: f64,
    end_sec: f64,
    quality: crate::domain::clip::QualityPreset,
    output_tpl: &Path,
    ffmpeg_dir: Option<&Path>,
    cookies_file: Option<&str>,
) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "--newline".into(),
        "--progress".into(),
        "-N".into(),
        "16".into(),
        "--socket-timeout".into(),
        "20".into(),
        "--extractor-retries".into(),
        "5".into(),
        "--retries".into(),
        "10".into(),
        "--fragment-retries".into(),
        "10".into(),
        "--retry-sleep".into(),
        "exp=1:10".into(),
        "--no-playlist".into(),
        "--match-filter".into(),
        "!is_live".into(),
    ];
    if end_sec > start_sec {
        let start_s = format!("{:.6}", start_sec.max(0.0));
        let end_s = format!("{:.6}", end_sec.max(0.0));
        args.push("--download-sections".into());
        args.push(format!("*{start_s}-{end_s}"));
        args.push("--downloader-args".into());
        args.push("ffmpeg:-reconnect 1 -reconnect_streamed 1 -reconnect_on_network_error 1 -reconnect_on_http_error 4xx,5xx -reconnect_delay_max 5 -stats -loglevel warning".into());
    }
    args.extend([
        "-f".into(),
        quality.format_arg().into(),
        "--merge-output-format".into(),
        "mp4".into(),
        "--print".into(),
        "after_move:filepath".into(),
        "-o".into(),
        output_tpl.to_string_lossy().into_owned(),
    ]);
    if let Some(ff_dir) = ffmpeg_dir {
        args.push("--ffmpeg-location".into());
        args.push(ff_dir.to_string_lossy().into_owned());
    }
    if let Some(c) = cookies_file.filter(|s| !s.trim().is_empty()) {
        args.push("--cookies".into());
        args.push(c.trim().into());
    }
    args.push(url.to_string());
    args
}

/// Per-invocation temporary copy of `cookies.txt`.
///
/// `yt-dlp` writes back to `--cookies` on exit; without an isolated copy per process, parallel
/// downloads race on the file and YouTube cookie rotation truncates the user's saved `cookies.txt`.
struct ScopedCookies {
    path_str: String,
    _temp: Option<tempfile::TempPath>,
}

impl std::ops::Deref for ScopedCookies {
    type Target = str;
    fn deref(&self) -> &str {
        &self.path_str
    }
}

fn clone_cookies_isolated(source: &Path) -> ScopedCookies {
    if let Ok(temp) = crate::adapters::workspace::managed_temp_path(".tmp-cookies-", ".txt")
        && std::fs::copy(source, &temp).is_ok()
    {
        let path_str = crate::adapters::tool_locator::ffmpeg_friendly_path(&temp)
            .to_string_lossy()
            .into_owned();
        return ScopedCookies {
            path_str,
            _temp: Some(temp),
        };
    }
    ScopedCookies {
        path_str: source.to_string_lossy().into_owned(),
        _temp: None,
    }
}

fn effective_cookies(configured: Option<&str>) -> Option<ScopedCookies> {
    if let Some(c) = configured
        .map(str::trim)
        .filter(|s| !s.is_empty() && Path::new(s).is_file())
    {
        return Some(clone_cookies_isolated(Path::new(c)));
    }
    // Portable fallback: check `cookies.txt` next to `clipflow.exe`.
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let beside = dir.join("cookies.txt");
        if beside.is_file() {
            return Some(clone_cookies_isolated(&beside));
        }
    }
    None
}

pub fn parse_ffmpeg_dl_progress(line: &str, total_sec: f64) -> Option<(f32, String)> {
    let idx = line.find("time=")?;
    let rest = &line[idx + 5..];
    let ts_str = rest.split_whitespace().next()?;
    let cur = parse_vtt_time(ts_str)?;
    let speed = line
        .find("speed=")
        .and_then(|s| line[s + 6..].split_whitespace().next())
        .filter(|s| *s != "N/A")
        .map(|s| format!(" • سرعة {s}"))
        .unwrap_or_default();
    if total_sec > 0.5 {
        let pct = ((cur / total_sec) as f32).clamp(0.02, 0.99);
        Some((
            pct,
            format!(
                "جاري التحميل: {} / {}{}",
                fmt_time(cur),
                fmt_time(total_sec),
                speed
            ),
        ))
    } else {
        Some((0.25, format!("جاري التحميل: {}{}", fmt_time(cur), speed)))
    }
}

fn parse_yt_progress(line: &str) -> Option<f32> {
    let idx = line.find('%')?;
    let num_str = line[..idx].split_whitespace().last()?;
    let pct = num_str.parse::<f32>().ok()?;
    Some((pct / 100.0).clamp(0.0, 1.0))
}

struct ParsedYtExtract {
    meta: VideoMetadata,
    captions: Vec<(String, String)>,
    wave_url: Option<String>,
}

fn parse_yt_extract(url: &str, bytes: &[u8]) -> AppResult<ParsedYtExtract> {
    let v: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| DomainError::Tool(format!("invalid yt-dlp JSON: {e}")))?;
    let meta = parse_yt_metadata_value(url, &v);
    let captions = pick_best_caption_urls(&v);
    let wave_url = pick_lowest_audio_stream_url(&v);
    Ok(ParsedYtExtract {
        meta,
        captions,
        wave_url,
    })
}

#[cfg(test)]
fn parse_yt_metadata(url: &str, bytes: &[u8]) -> AppResult<VideoMetadata> {
    let v: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| DomainError::Tool(format!("invalid yt-dlp JSON: {e}")))?;
    Ok(parse_yt_metadata_value(url, &v))
}

fn parse_yt_metadata_value(url: &str, v: &serde_json::Value) -> VideoMetadata {
    let video_id = v["id"].as_str().unwrap_or("").to_string();
    let title = v["title"].as_str().unwrap_or("YouTube Video").to_string();
    let channel = v["channel"]
        .as_str()
        .or_else(|| v["uploader"].as_str())
        .unwrap_or("")
        .to_string();
    let duration_sec = v["duration"].as_f64().unwrap_or_default().max(0.0);
    let thumbnail_url = v["thumbnail"].as_str().map(str::to_string);
    let stream_url = pick_preview_stream_url(v);
    VideoMetadata {
        url: url.to_string(),
        video_id,
        title,
        channel,
        duration_sec,
        is_live: v["is_live"] == true || v["live_status"] == "is_live",
        thumbnail_url,
        stream_url,
    }
}

/// Ordered candidate subtitle `(ext, url)` pairs from yt-dlp `-J` JSON:
/// manual Arabic > manual English > auto Arabic > auto English, `json3` > `vtt`.
pub(crate) fn pick_best_caption_urls(v: &serde_json::Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut push_from_map = |map_opt: Option<&serde_json::Map<String, serde_json::Value>>| {
        let Some(map) = map_opt else { return };
        let mut keys: Vec<&String> = map
            .keys()
            .filter(|k| {
                let low = k.to_ascii_lowercase();
                low == "ar" || low.starts_with("ar-") || low == "en" || low.starts_with("en-")
            })
            .collect();
        keys.sort_by_key(|k| {
            let low = k.to_ascii_lowercase();
            let lang_rank = if low == "ar-orig" {
                0
            } else if low == "ar" {
                1
            } else if low.starts_with("ar-") {
                2
            } else if low == "en-orig" {
                3
            } else if low == "en" {
                4
            } else {
                5
            };
            (lang_rank, low)
        });
        for k in keys {
            let Some(arr) = map.get(k).and_then(|val| val.as_array()) else {
                continue;
            };
            for wanted_ext in ["json3", "vtt"] {
                if let Some(u) = arr.iter().find_map(|item| {
                    let ext = item["ext"].as_str()?;
                    if ext.eq_ignore_ascii_case(wanted_ext) {
                        item["url"].as_str()
                    } else {
                        None
                    }
                }) && !out
                    .iter()
                    .any(|(_, existing): &(String, String)| existing == u)
                {
                    out.push((wanted_ext.to_string(), u.to_string()));
                }
            }
        }
    };
    push_from_map(v["subtitles"].as_object());
    push_from_map(v["automatic_captions"].as_object());
    out
}

async fn download_caption_candidates(
    candidates: &[(String, String)],
) -> Option<Vec<TranscriptSegment>> {
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;
    for (ext, url) in candidates.iter().take(4) {
        for attempt in 0..2u32 {
            match client.get(url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(body) = resp.text().await {
                        let segs = if ext == "json3" {
                            parse_json3_transcript(&body)
                        } else {
                            parse_vtt_transcript(&body)
                        };
                        if !segs.is_empty() {
                            return Some(segs);
                        }
                    }
                    break;
                }
                Ok(resp) if resp.status().as_u16() == 429 && attempt == 0 => {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                }
                _ => break,
            }
        }
    }
    None
}

/// Pick lowest-bandwidth playable audio-only or muxed stream URL for fast waveform analysis.
pub(crate) fn pick_lowest_audio_stream_url(v: &serde_json::Value) -> Option<String> {
    let formats = v["formats"].as_array()?;
    let mut best: Option<(i32, i64, String)> = None;
    for f in formats {
        let Some(u) = f["url"].as_str() else { continue };
        let proto = f["protocol"].as_str().unwrap_or("");
        if !matches!(proto, "https" | "http" | "m3u8" | "m3u8_native") {
            continue;
        }
        let acodec = f["acodec"].as_str().unwrap_or("none");
        if acodec == "none" {
            continue;
        }
        let vcodec = f["vcodec"].as_str().unwrap_or("none");
        let is_audio_only = vcodec == "none";
        let is_hls = proto.contains("m3u8") || u.contains("m3u8");
        let tier = match (is_audio_only, is_hls) {
            (true, false) => 0,
            (true, true) => 1,
            (false, true) => 2,
            (false, false) => 3,
        };
        let tbr = f["tbr"]
            .as_f64()
            .or_else(|| f["abr"].as_f64())
            .map(|x| (x * 100.0) as i64)
            .unwrap_or(i64::MAX / 2);
        if best
            .as_ref()
            .is_none_or(|(bt, br, _)| (tier, tbr) < (*bt, *br))
        {
            best = Some((tier, tbr, u.to_string()));
        }
    }
    best.map(|(_, _, u)| u)
}

/// Sample up to `max_samples` evenly spaced HLS segments across a long VOD playlist so
/// 240-bar waveform extraction downloads ~3-5 MB in ~2 seconds instead of 250 MB.
pub(crate) fn sample_hls_segments(
    segments: &[crate::adapters::hls::HlsSegment],
    max_samples: usize,
) -> Vec<crate::adapters::hls::HlsSegment> {
    let n = segments.len();
    if n <= max_samples || max_samples < 2 {
        return segments.to_vec();
    }
    let mut out = Vec::with_capacity(max_samples);
    let mut prev_idx: Option<usize> = None;
    for i in 0..max_samples {
        let idx = (i * (n - 1)) / (max_samples - 1);
        if prev_idx == Some(idx) {
            continue;
        }
        let mut seg = segments[idx].clone();
        if let Some(p) = prev_idx
            && idx > p + 1
        {
            seg.discontinuity_before = true;
        }
        prev_idx = Some(idx);
        out.push(seg);
    }
    out
}

pub async fn extract_youtube_waveform(
    url: String,
    cookies: String,
    compositor: Arc<dyn crate::ports::compositor::VideoCompositorPort>,
    media: Arc<dyn MediaSourcePort>,
) -> AppResult<(f64, Vec<f32>)> {
    let url_trimmed = url.trim().to_string();
    let cookies_opt = (!cookies.trim().is_empty()).then_some(cookies.as_str());

    let mut stream_url = get_cached_extract(&url_trimmed).and_then(|c| c.waveform_stream_url);
    if stream_url.is_none() {
        let _ = media.fetch_metadata(&url_trimmed, cookies_opt).await;
        stream_url = get_cached_extract(&url_trimmed).and_then(|c| c.waveform_stream_url);
    }
    if stream_url.is_none() {
        stream_url = resolve_waveform_stream_url(&url_trimmed, &cookies).await;
    }

    if let Some(ref s_url) = stream_url
        && (s_url.contains("m3u8") || s_url.contains("hls"))
    {
        match extract_hls_sampled_waveform(s_url, compositor.clone()).await {
            Ok(res) => return Ok(res),
            Err(err) => {
                tracing::warn!("HLS sampled waveform fallback failed: {err}");
            }
        }
    }

    let work = crate::adapters::workspace::managed_tempdir(".tmp-wave-dl-")?;
    let downloaded = download_waveform_audio_file(&url_trimmed, &cookies, work.path()).await?;
    let duration = media.probe_duration(&downloaded).await?;
    let peaks = compositor.extract_waveform_peaks(&downloaded, 240).await?;
    Ok((duration, peaks))
}

async fn resolve_waveform_stream_url(url: &str, cookies: &str) -> Option<String> {
    let url = url.to_string();
    let cookies = cookies.to_string();
    tokio::task::spawn_blocking(move || {
        let bin = find_tool("yt-dlp")?;
        let eff_cookies = effective_cookies(Some(&cookies));
        for (c_opt, client_opt) in build_yt_attempts(eff_cookies.as_deref()) {
            let mut cmd = bg_command(&bin);
            cmd.args([
                "--ignore-config",
                "--no-playlist",
                "--no-warnings",
                "--socket-timeout",
                "20",
                "--extractor-retries",
                "3",
                "--match-filter",
                "!is_live",
                "-g",
                "-f",
                "worstaudio/worst",
            ]);
            apply_js_runtime(&mut cmd);
            if let Some(client) = client_opt {
                cmd.args([
                    "--extractor-args",
                    &format!("youtube:player_client={client}"),
                ]);
            }
            if let Some(c) = c_opt {
                cmd.args(["--cookies", c]);
            }
            cmd.arg("--").arg(&url);
            if let Ok(out) = cmd.bounded_output(45)
                && out.status.success()
                && let Some(line) = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::trim)
                    .find(|l| l.starts_with("http"))
            {
                return Some(line.to_string());
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
}

async fn extract_hls_sampled_waveform(
    playlist_url: &str,
    compositor: Arc<dyn crate::ports::compositor::VideoCompositorPort>,
) -> AppResult<(f64, Vec<f32>)> {
    use crate::adapters::hls::{
        download_init_map, download_segments_with_workers, fetch_playlist, parse_vod_playlist,
        write_local_m3u8,
    };
    use std::sync::atomic::AtomicUsize;

    let cancel = Arc::new(AtomicBool::new(false));
    let _guard = CancelOnDrop(Some(cancel.clone()));
    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|e| DomainError::Tool(format!("http client error: {e}")))?;

    let (final_url, text) = fetch_playlist(&http, playlist_url, &cancel).await?;
    let parsed = parse_vod_playlist(&final_url, &text)
        .map_err(|reason| DomainError::Tool(format!("waveform HLS: {reason}")))?;
    let total_us: i64 = parsed.segments.iter().map(|s| s.duration_us).sum();
    let duration_sec = total_us as f64 / 1_000_000.0;
    if !duration_sec.is_finite() || duration_sec <= 0.0 {
        return Err(DomainError::Tool("empty HLS waveform playlist".into()));
    }

    let sampled = sample_hls_segments(&parsed.segments, 60);
    let work = crate::adapters::workspace::managed_tempdir(".tmp-wave-hls-")?;
    let seg_dir = work.path().join("seg");
    std::fs::create_dir_all(&seg_dir)?;

    let init_path = match &parsed.init_map_url {
        Some(u) => Some(download_init_map(u, &seg_dir.join("init.seg"), &cancel).await?),
        None => None,
    };
    let shared_bytes = Arc::new(AtomicUsize::new(0));
    let paths = download_segments_with_workers(
        &sampled,
        &seg_dir,
        12,
        shared_bytes,
        cancel.clone(),
        Arc::new(|_, _| {}),
    )
    .await?;
    let m3u8_path = write_local_m3u8(
        &seg_dir,
        "sample.m3u8",
        init_path.as_deref(),
        &sampled,
        &paths,
    )?;
    let peaks = compositor.extract_waveform_peaks(&m3u8_path, 240).await?;
    Ok((duration_sec, peaks))
}

async fn download_waveform_audio_file(
    url: &str,
    cookies: &str,
    work_dir: &Path,
) -> AppResult<PathBuf> {
    let url = url.to_string();
    let cookies = cookies.to_string();
    let work_dir = work_dir.to_path_buf();
    let cancel = Arc::new(AtomicBool::new(false));
    let _guard = CancelOnDrop(Some(cancel.clone()));
    tokio::task::spawn_blocking(move || {
        let bin =
            find_tool("yt-dlp").ok_or_else(|| DomainError::Tool("yt-dlp unavailable".into()))?;
        let ffmpeg_dir = find_tool("ffmpeg").and_then(|p| p.parent().map(PathBuf::from));
        let eff_cookies = effective_cookies(Some(&cookies));
        let mut last_err = String::from("Timeline audio unavailable");

        for (idx, (c_opt, client_opt)) in build_yt_attempts(eff_cookies.as_deref())
            .into_iter()
            .enumerate()
        {
            let attempt_dir = work_dir.join(format!("a-{idx}"));
            std::fs::create_dir_all(&attempt_dir)?;
            let tpl = attempt_dir.join("wave.%(ext)s");
            let mut cmd = bg_command(&bin);
            cmd.args([
                "--ignore-config",
                "--no-playlist",
                "--no-progress",
                "--no-cache-dir",
                "--socket-timeout",
                "20",
                "--extractor-retries",
                "3",
                "--retries",
                "3",
                "--max-filesize",
                "192M",
                "--match-filter",
                "!is_live",
                "-f",
                "worstaudio/worst",
                "--print",
                "after_move:filepath",
                "-o",
                &tpl.to_string_lossy(),
            ]);
            if let Some(ref ff_dir) = ffmpeg_dir {
                cmd.args(["--ffmpeg-location", &ff_dir.to_string_lossy()]);
            }
            apply_js_runtime(&mut cmd);
            if let Some(client) = client_opt {
                cmd.args([
                    "--extractor-args",
                    &format!("youtube:player_client={client}"),
                ]);
            }
            if let Some(c) = c_opt {
                cmd.args(["--cookies", c]);
            }
            cmd.arg("--").arg(&url);

            let out = process::output(
                &mut cmd,
                Duration::from_secs(180),
                Some(&cancel),
                16 * 1024 * 1024,
            )?;
            if out.status.success() {
                if let Some(p) = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(str::trim)
                    .find(|l| Path::new(l).is_file())
                {
                    return Ok(PathBuf::from(p));
                }
                if let Ok(entries) = std::fs::read_dir(&attempt_dir)
                    && let Some(file) = entries
                        .filter_map(Result::ok)
                        .map(|e| e.path())
                        .find(|p| p.is_file() && p.metadata().is_ok_and(|m| m.len() > 0))
                {
                    return Ok(file);
                }
            }
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if !stderr.is_empty() {
                last_err = stderr;
            }
            if !is_bot_or_format_error(&last_err) && !is_transient_network_error(&last_err) {
                break;
            }
        }
        tracing::warn!("Timeline waveform audio failed: {last_err}");
        Err(DomainError::Tool(last_err))
    })
    .await
    .map_err(|_| DomainError::Tool("Audio task failed".into()))?
}

fn pick_preview_stream_url(v: &serde_json::Value) -> Option<String> {
    let formats = v["formats"].as_array()?;
    let mut best: Option<(i64, String)> = None;
    for f in formats {
        if f["vcodec"].as_str().unwrap_or("none") == "none" {
            continue;
        }
        let ext = f["ext"].as_str().unwrap_or("");
        let h = f["height"].as_i64().unwrap_or(9999);
        let proto = f["protocol"].as_str().unwrap_or("");
        if !matches!(proto, "https" | "http") {
            continue;
        }
        let Some(u) = f["url"].as_str() else { continue };
        // Prefer a clear still without fetching a 4K stream when 720p is available.
        let score = if (1..=720).contains(&h) {
            h * 2 + i64::from(ext == "mp4")
        } else {
            -h.max(0)
        };
        if best.as_ref().is_none_or(|(bs, _)| score > *bs) {
            best = Some((score, u.to_string()));
        }
    }
    best.map(|(_, u)| u)
}

fn read_sub_from_dir(dir: &Path) -> AppResult<Vec<TranscriptSegment>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    // Prefer Arabic json3 > Arabic vtt > English json3 > English vtt.
    files.sort_by_key(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let lang_rank = if name.contains(".ar") { 0 } else { 1 };
        let fmt_rank = if name.ends_with(".json3") { 0 } else { 1 };
        (lang_rank, fmt_rank)
    });
    for f in files {
        let content = std::fs::read_to_string(&f)?;
        let segs = if f.extension().and_then(|e| e.to_str()) == Some("json3") {
            parse_json3_transcript(&content)
        } else {
            parse_vtt_transcript(&content)
        };
        if !segs.is_empty() {
            return Ok(segs);
        }
    }
    Ok(Vec::new())
}

pub fn parse_json3_transcript(raw: &str) -> Vec<TranscriptSegment> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(events) = v["events"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ev in events {
        let start_ms = ev["tStartMs"].as_f64().unwrap_or(0.0);
        let dur_ms = ev["dDurationMs"].as_f64().unwrap_or(0.0);
        let Some(segs) = ev["segs"].as_array() else {
            continue;
        };
        let text: String = segs
            .iter()
            .filter_map(|s| s["utf8"].as_str())
            .collect::<String>()
            .replace('\n', " ");
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        out.push(TranscriptSegment {
            start_sec: start_ms / 1000.0,
            end_sec: (start_ms + dur_ms.max(1000.0)) / 1000.0,
            text: trimmed.to_string(),
        });
    }
    out
}

pub fn parse_vtt_transcript(raw: &str) -> Vec<TranscriptSegment> {
    let mut out = Vec::new();
    let mut cur_start: Option<f64> = None;
    let mut cur_end: Option<f64> = None;
    let mut cur_text = Vec::<String>::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((a, b)) = trimmed.split_once("-->") {
            if let (Some(s), Some(e)) = (cur_start.take(), cur_end.take()) {
                let joined = strip_vtt_tags(&cur_text.join(" "));
                if !joined.is_empty() {
                    out.push(TranscriptSegment {
                        start_sec: s,
                        end_sec: e,
                        text: joined,
                    });
                }
                cur_text.clear();
            }
            cur_start = parse_vtt_time(a.trim());
            cur_end = parse_vtt_time(b.split_whitespace().next().unwrap_or("").trim());
        } else if trimmed.is_empty() {
            if let (Some(s), Some(e)) = (cur_start.take(), cur_end.take()) {
                let joined = strip_vtt_tags(&cur_text.join(" "));
                if !joined.is_empty() {
                    out.push(TranscriptSegment {
                        start_sec: s,
                        end_sec: e,
                        text: joined,
                    });
                }
                cur_text.clear();
            }
        } else if cur_start.is_some() {
            cur_text.push(trimmed.to_string());
        }
    }
    if let (Some(s), Some(e)) = (cur_start, cur_end) {
        let joined = strip_vtt_tags(&cur_text.join(" "));
        if !joined.is_empty() {
            out.push(TranscriptSegment {
                start_sec: s,
                end_sec: e,
                text: joined,
            });
        }
    }
    out
}

fn parse_vtt_time(s: &str) -> Option<f64> {
    let clean = s.replace(',', ".");
    let parts: Vec<&str> = clean.split(':').collect();
    match parts.as_slice() {
        [m, s] => Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?),
        [h, m, s] => Some(
            h.parse::<f64>().ok()? * 3600.0
                + m.parse::<f64>().ok()? * 60.0
                + s.parse::<f64>().ok()?,
        ),
        _ => None,
    }
}

fn strip_vtt_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside = false;
    for ch in s.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Tell `yt-dlp` where the auto-bootstrapped `deno.exe` (or `node`) lives so YouTube JS n-challenges work on fresh PCs.
fn apply_js_runtime(cmd: &mut std::process::Command) {
    if let Some(deno) = find_tool("deno") {
        cmd.args(["--js-runtimes", &format!("deno:{}", deno.to_string_lossy())]);
    } else if let Some(node) = find_tool("node") {
        cmd.args(["--js-runtimes", &format!("node:{}", node.to_string_lossy())]);
    }
}

#[cfg(test)]
mod hls_mux_tests {
    use super::*;

    #[test]
    fn regression_hls_mux_command_strips_windows_verbatim_paths_and_has_no_itsoffset() {
        let cmd = build_hls_mux_command(
            Path::new("ffmpeg.exe"),
            Path::new(r"\\?\D:\clipflow\work\v\video.m3u8"),
            Some(Path::new(r"\\?\D:\clipflow\work\a\audio.m3u8")),
            Path::new(r"\\?\D:\clipflow\work\media.mp4"),
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.iter().any(|a| a == r"D:\clipflow\work\v\video.m3u8"));
        assert!(args.iter().any(|a| a == r"D:\clipflow\work\a\audio.m3u8"));
        assert!(args.iter().any(|a| a == r"D:\clipflow\work\media.mp4"));
        assert!(
            !args.iter().any(|a| a.starts_with(r"\\?\")),
            "verbatim path leaked into ffmpeg args: {args:?}"
        );
        assert!(
            !args.iter().any(|a| a == "-itsoffset"),
            "unexpected -itsoffset in HLS mux args: {args:?}"
        );
        assert_eq!(
            ffmpeg_friendly_path(Path::new(r"\\?\UNC\server\share\v.m3u8")),
            PathBuf::from(r"\\server\share\v.m3u8")
        );
    }
}

#[test]
fn preview_stream_prefers_clear_bounded_mp4() {
    let formats = [144, 360, 720, 1080].map(|h| {
        serde_json::json!({
            "height":h,"ext":"mp4","protocol":"https","vcodec":"avc1","url":h.to_string()
        })
    });
    assert_eq!(
        pick_preview_stream_url(&serde_json::json!({"formats":formats})).as_deref(),
        Some("720")
    );
}

#[test]
fn timeline_metadata_never_fabricates_one_second() {
    let parse = |s: &str| {
        parse_yt_metadata("https://www.youtube.com/watch?v=WWhZHBF8hJw", s.as_bytes()).unwrap()
    };
    assert_eq!(parse(r#"{"duration":0.75}"#).duration_sec, 0.75);
    assert_eq!(parse(r#"{"duration":null}"#).duration_sec, 0.0);
    assert_eq!(
        parse(r#"{"live_status":"was_live","duration":11759}"#).duration_sec,
        11759.0
    );
}

#[test]
fn transient_network_detector_catches_dns_and_transport_blips() {
    assert!(is_transient_network_error(
        "ERROR: [youtube] bJl5L8LqPlc: Unable to download API page: Failed to resolve 'www.youtube.com' ([Errno 11001] getaddrinfo failed)"
    ));
    assert!(is_transient_network_error(
        "HTTP Error 503: Service Unavailable"
    ));
    assert!(!is_transient_network_error(
        "ERROR: [youtube] abc: Private video"
    ));
}

#[test]
fn yt_fallback_clients_include_cookieless_web_embedded_and_exclude_dead_tv_embedded() {
    let attempts = build_yt_attempts(Some("cookies.txt"));
    assert!(attempts.iter().all(|(_, c)| *c != Some("tv_embedded")));
    assert!(attempts.contains(&(Some("cookies.txt"), Some("web_embedded"))));
    assert!(attempts.contains(&(None, Some("web_embedded"))));
}

#[test]
fn caption_and_waveform_selectors_handle_sabr_hls_and_ar_orig_priority() {
    let v = serde_json::json!({
        "subtitles": {
            "live_chat": [{ "ext": "json", "url": "https://yt/chat" }]
        },
        "automatic_captions": {
            "en": [{ "ext": "json3", "url": "https://yt/en.json3" }],
            "ar-orig": [
                { "ext": "vtt", "url": "https://yt/ar.vtt" },
                { "ext": "json3", "url": "https://yt/ar.json3" }
            ],
            "ar": [{ "ext": "json3", "url": "https://yt/ar-dup.json3" }]
        },
        "formats": [
            { "format_id": "95", "ext": "mp4", "protocol": "m3u8_native", "vcodec": "avc1", "acodec": "mp4a", "tbr": 2500.0, "url": "https://yt/95.m3u8" },
            { "format_id": "91", "ext": "mp4", "protocol": "m3u8_native", "vcodec": "avc1", "acodec": "mp4a", "tbr": 152.8, "url": "https://yt/91.m3u8" }
        ]
    });
    let caps = pick_best_caption_urls(&v);
    assert_eq!(caps[0], ("json3".into(), "https://yt/ar.json3".into()));
    assert!(!caps.iter().any(|(_, u)| u.contains("chat")));
    assert_eq!(
        pick_lowest_audio_stream_url(&v).as_deref(),
        Some("https://yt/91.m3u8")
    );
}

#[test]
fn hls_waveform_sampler_bounds_long_live_playlists_and_marks_discontinuities() {
    let segs: Vec<crate::adapters::hls::HlsSegment> = (0..2000)
        .map(|i| crate::adapters::hls::HlsSegment {
            sequence: i,
            url: format!("https://yt/seg-{i}.ts"),
            start_us: (i as i64) * 5_000_000,
            duration_us: 5_000_000,
            discontinuity_before: false,
            discontinuity_sequence: 0,
        })
        .collect();
    let sampled = sample_hls_segments(&segs, 60);
    assert_eq!(sampled.len(), 60);
    assert_eq!(sampled.first().unwrap().sequence, 0);
    assert_eq!(sampled.last().unwrap().sequence, 1999);
    assert!(!sampled[0].discontinuity_before);
    assert!(sampled[1].discontinuity_before);
}
