//! YouTube access through yt-dlp: metadata, transcript, section download, waveform.
//! This file holds the adapter and its port implementation; helpers sit beside it.

mod args;
mod clients;
mod cookies;
mod errors;
mod hls_download;
mod metadata;
#[cfg(test)]
mod tests;
mod transcript;
mod waveform;

use crate::adapters::process;
use crate::adapters::process::BoundedCommand;
use crate::adapters::tool_locator::ToolPaths;
use crate::adapters::tool_locator::bg_command;
use crate::adapters::tool_locator::find_tool;
use crate::domain::clip::TranscriptSegment;
use crate::domain::clip::VideoMetadata;
use crate::domain::error::AppResult;
use crate::domain::error::DomainError;
use crate::ports::media_source::AcquisitionResult;
use crate::ports::media_source::MediaSourcePort;
use crate::ports::media_source::SectionDownloadRequest;
use args::apply_js_runtime;
use args::parse_yt_progress;
use async_trait::async_trait;
use clients::attempts_best_first;
use clients::build_yt_attempts;
use clients::cache_extract;
use clients::get_cached_extract;
use clients::is_last_good;
use clients::remember_client;
use cookies::effective_cookies;
use hls_download::remember_stream_links;
use hls_download::try_parallel_hls_download;
use metadata::parse_yt_extract;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;
use transcript::download_caption_candidates;
use transcript::read_sub_from_dir;

pub use args::build_download_args;
#[cfg(test)]
pub(crate) use args::build_hls_mux_command;
pub use args::parse_ffmpeg_dl_progress;
pub use errors::is_bot_or_format_error;
pub use errors::is_transient_network_error;
#[cfg(test)]
pub use transcript::parse_json3_transcript;
#[cfg(test)]
pub use transcript::parse_vtt_transcript;
pub use waveform::extract_youtube_waveform;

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
            let attempts = attempts_best_first(eff_cookies.as_deref());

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
                let started = std::time::Instant::now();
                let out = process::output(
                    &mut cmd,
                    Duration::from_secs(90),
                    Some(&cancel),
                    64 * 1024 * 1024,
                )
                .map_err(|e| DomainError::Tool(format!("yt-dlp launch failed: {e}")))?;
                tracing::info!(
                    "metadata lookup with {client_opt:?} took {:?} (ok: {})",
                    started.elapsed(),
                    out.status.success()
                );
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if (out.status.success() || out.stdout.contains(&b'{'))
                    && let Ok(parsed) = parse_yt_extract(&url, &out.stdout)
                    && (parsed.meta.duration_sec > 0.0 || parsed.meta.is_live)
                {
                    cache_extract(&url, parsed.captions, parsed.wave_url);
                    remember_client(client_opt);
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
                if !is_bot_or_format_error(&last_err) && !is_last_good(client_opt) {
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

    async fn prepare_download(&self, req: SectionDownloadRequest) {
        if let Ok(bin) = self.yt_dlp() {
            remember_stream_links(&bin, &req).await;
        }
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
