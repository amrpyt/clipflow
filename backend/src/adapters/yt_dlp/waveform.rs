//! Audio peaks for the timeline without downloading the whole video.

use super::CancelOnDrop;
use super::args::apply_js_runtime;
use super::clients::build_yt_attempts;
use super::clients::get_cached_extract;
use super::cookies::effective_cookies;
use super::errors::is_bot_or_format_error;
use super::errors::is_transient_network_error;
use crate::adapters::process;
use crate::adapters::process::BoundedCommand;
use crate::adapters::tool_locator::bg_command;
use crate::adapters::tool_locator::find_tool;
use crate::domain::error::AppResult;
use crate::domain::error::DomainError;
use crate::ports::media_source::MediaSourcePort;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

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
