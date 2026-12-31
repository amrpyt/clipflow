//! Fast path: fetch only the HLS segments of the requested section.

use super::CancelOnDrop;
use super::args::apply_js_runtime;
use super::args::build_hls_mux_command;
use super::clients::attempts_best_first;
use super::clients::remember_client;
use super::cookies::effective_cookies;
use crate::adapters::process;
use crate::adapters::tool_locator::bg_command;
use crate::domain::error::AppResult;
use crate::domain::error::DomainError;
use crate::ports::media_source::AcquisitionResult;
use crate::ports::media_source::SectionDownloadRequest;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::PoisonError;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

const STREAM_TTL: Duration = Duration::from_secs(3600);

type StreamSlot = Arc<tokio::sync::Mutex<Option<(Instant, Vec<String>)>>>;

/// The links last found for one video, quality and cookie file. Its lock also makes
/// clips of the same video that start together look the links up only once.
fn stream_slot(key: &str) -> StreamSlot {
    static SLOTS: OnceLock<Mutex<HashMap<String, StreamSlot>>> = OnceLock::new();
    SLOTS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(key.to_owned())
        .or_default()
        .clone()
}

fn slot_key(req: &SectionDownloadRequest) -> String {
    format!(
        "{}|{}|{:?}",
        req.url,
        req.quality.hls_format_arg(),
        req.cookies_file,
    )
}

/// Looks the links up before anyone asks to download, so the first clip starts at once.
pub(super) async fn remember_stream_links(yt_dlp: &Path, req: &SectionDownloadRequest) {
    // A download already holding the slot is doing this very lookup.
    let slot = stream_slot(&slot_key(req));
    let Ok(mut remembered) = slot.try_lock() else {
        return;
    };
    if remembered
        .as_ref()
        .is_some_and(|(at, _)| at.elapsed() < STREAM_TTL)
    {
        return;
    }
    let urls = resolve_stream_urls(yt_dlp, req, &Arc::default()).await;
    if !urls.is_empty() {
        *remembered = Some((Instant::now(), urls));
    }
}

/// Asks yt-dlp for the HLS links, trying each player client until one answers.
/// Empty when none of them offers HLS.
async fn resolve_stream_urls(
    yt_dlp: &Path,
    req: &SectionDownloadRequest,
    cancel: &Arc<AtomicBool>,
) -> Vec<String> {
    let yt = yt_dlp.to_path_buf();
    let url = req.url.clone();
    let fmt = req.quality.hls_format_arg().to_string();
    let cookies = effective_cookies(req.cookies_file.as_deref());

    let resolve_cancel = cancel.clone();
    let mut abandoned = CancelOnDrop(Some(cancel.clone()));
    let stream_urls: Vec<String> = tokio::task::spawn_blocking(move || {
        let attempts = attempts_best_first(cookies.as_deref());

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
                    remember_client(client_opt);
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
    stream_urls
}

/// Adaptive parallel HLS section downloader (supports BOTH single muxed HLS and YouTube Dual-Stream
/// video + audio HLS v6 with `#EXT-X-MAP`).
pub(super) async fn try_parallel_hls_download(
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

    // Finding the stream links costs about 10 seconds (the slowest step before the first
    // byte), and they stay valid for hours, so clips from one video share them.
    let slot = stream_slot(&slot_key(req));
    let mut remembered = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(DomainError::Tool("Cancelled by user".into()));
        }
        match slot.try_lock() {
            Ok(guard) => break guard,
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    };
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
    let (stream_urls, v_url, v_text) = loop {
        let reused = remembered
            .as_ref()
            .filter(|(at, _)| at.elapsed() < STREAM_TTL)
            .map(|(_, urls)| urls.clone());
        let from_memory = reused.is_some();
        let urls = match reused {
            Some(urls) => urls,
            None => resolve_stream_urls(yt_dlp, req, &cancel).await,
        };
        if cancel.load(Ordering::Relaxed) {
            return Err(DomainError::Tool("Cancelled by user".into()));
        }
        if urls.is_empty() {
            return Ok(Err("no HLS m3u8 stream available".into()));
        }
        match fetch_playlist(&http, &urls[0], &cancel).await {
            Ok((v_url, v_text)) => {
                if !from_memory {
                    *remembered = Some((Instant::now(), urls.clone()));
                }
                break (urls, v_url, v_text);
            }
            // A remembered link can expire early: forget it and ask YouTube again.
            Err(_) if from_memory => *remembered = None,
            Err(e) => return Ok(Err(format!("video playlist error: {e}"))),
        }
    };
    drop(remembered);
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
