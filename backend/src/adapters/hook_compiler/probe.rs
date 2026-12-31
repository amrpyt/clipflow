//! ffprobe facts about the inputs.

use crate::adapters::ffmpeg_compositor::parse_fps_fraction;
use crate::adapters::process::BoundedCommand;
use crate::adapters::tool_locator::bg_command;
use crate::domain::edit_plan::RationalFps;
use std::path::Path;

pub(super) fn probe_has_audio(ffprobe: &Path, media: &Path) -> bool {
    crate::adapters::tool_locator::probe_has_audio(ffprobe, media).unwrap_or(false)
}

/// Probe `(width, height, fps_int, has_audio)` of an already-rendered main video so the hook intro
/// matches it 100% identically for lossless `-c copy` concatenation (zero re-encode, zero A/V drift!).
pub(super) fn probe_main_video(ffprobe: &Path, main_video: &Path) -> (u32, u32, RationalFps, bool) {
    let out = bg_command(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,r_frame_rate",
            "-of",
            "csv=p=0",
        ])
        .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(
            main_video,
        ))
        .bounded_output(30);
    let (mut w, mut h, mut fps) = (1920u32, 1080u32, RationalFps { num: 30, den: 1 });
    if let Ok(o) = out {
        let s = String::from_utf8_lossy(&o.stdout);
        let parts: Vec<&str> = s.trim().split(',').collect();
        if parts.len() >= 2 {
            w = parts[0].trim().parse().unwrap_or(1920);
            h = parts[1].trim().parse().unwrap_or(1080);
        }
        if let Some(fr) = parts.get(2)
            && let Some(rate) = parse_fps_fraction(fr)
        {
            fps = rate;
        }
    }
    let has_audio =
        crate::adapters::tool_locator::probe_has_audio(ffprobe, main_video).unwrap_or(true);
    (w, h, fps, has_audio)
}

pub(super) fn probe_duration_sec(ffprobe: &Path, media: &Path) -> f64 {
    crate::adapters::tool_locator::probe_duration_sec(ffprobe, media).unwrap_or(0.0)
}
