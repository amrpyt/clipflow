//! Command lines for yt-dlp and FFmpeg downloads, and their progress output.

use super::transcript::parse_vtt_time;
use crate::adapters::tool_locator::bg_command;
use crate::adapters::tool_locator::ffmpeg_friendly_path;
use crate::adapters::tool_locator::find_tool;
use crate::domain::clip::fmt_time;
use std::path::Path;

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

pub(super) fn parse_yt_progress(line: &str) -> Option<f32> {
    let idx = line.find('%')?;
    let num_str = line[..idx].split_whitespace().last()?;
    let pct = num_str.parse::<f32>().ok()?;
    Some((pct / 100.0).clamp(0.0, 1.0))
}

/// Tell `yt-dlp` which JavaScript runtime to use for YouTube's player challenges.
pub(super) fn apply_js_runtime(cmd: &mut std::process::Command) {
    for (tool, runtime) in [("qjs", "quickjs"), ("deno", "deno"), ("node", "node")] {
        if let Some(path) = find_tool(tool) {
            cmd.args([
                "--js-runtimes",
                &format!("{runtime}:{}", path.to_string_lossy()),
            ]);
            return;
        }
    }
}
