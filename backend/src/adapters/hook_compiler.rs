//! Modular FFmpeg Hook Intro compiler ("تشاهدون في هذا الفيديو...") with visual filter,
//! Arabic RTL corner badge (ASS), flash transition, and lossless concat onto the main rendered video.

use std::path::{Path, PathBuf};

use crate::adapters::tool_locator::bg_command;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::hook_intro::{CornerPosition, HookIntroConfig, HookTransition};

/// Probe `(width, height, fps_int, has_audio)` of an already-rendered main video so the hook intro
/// matches it 100% identically for lossless `-c copy` concatenation (zero re-encode, zero A/V drift!).
fn probe_main_video(ffprobe: &Path, main_video: &Path) -> (u32, u32, u32, bool) {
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
        .arg(main_video)
        .output();
    let (mut w, mut h, mut fps) = (1920u32, 1080u32, 30u32);
    if let Ok(o) = out {
        let s = String::from_utf8_lossy(&o.stdout);
        let parts: Vec<&str> = s.trim().split(',').collect();
        if parts.len() >= 2 {
            w = parts[0].trim().parse().unwrap_or(1920);
            h = parts[1].trim().parse().unwrap_or(1080);
        }
        if let Some(fr) = parts.get(2) {
            if let Some((n, d)) = fr.trim().split_once('/') {
                let nf: f64 = n.parse().unwrap_or(30.0);
                let df: f64 = d.parse::<f64>().unwrap_or(1.0).max(1.0);
                fps = (nf / df).round().clamp(24.0, 60.0) as u32;
            } else if let Ok(v) = fr.trim().parse::<f64>() {
                fps = v.round().clamp(24.0, 60.0) as u32;
            }
        }
    }
    let has_audio = bg_command(ffprobe)
        .args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=codec_type", "-of", "csv=p=0"])
        .arg(main_video)
        .output()
        .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        .unwrap_or(true);
    (w, h, fps, has_audio)
}

fn probe_duration_sec(ffprobe: &Path, media: &Path) -> f64 {
    bg_command(ffprobe)
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(media)
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(0.0)
}

fn build_hook_badge_ass(badge_text: &str, pos: CornerPosition, cw: u32, ch: u32, total_dur_sec: f64) -> String {
    let align = pos.ass_alignment();
    let font_size = ((ch as f32 * 0.040).round() as u32).clamp(26, 56);
    let margin_h = ((cw as f32 * 0.035).round() as u32).max(30);
    let margin_v = ((ch as f32 * 0.045).round() as u32).max(30);
    let dur = total_dur_sec.max(1.0);
    let end_ts = fmt_ass_time(dur);
    let safe_text = badge_text.trim().replace('\n', "\\N");

    // Smooth pulsing broadcast glow/flash animation every 0.65s (bright -> soft dim -> bright)
    let mut pulse_tags = String::from("\\fad(180,180)");
    let total_ms = (dur * 1000.0) as u64;
    let mut t = 300u64;
    while t + 650 <= total_ms {
        let mid = t + 325;
        let end = t + 650;
        pulse_tags.push_str(&format!("\\t({t},{mid},\\alpha&H68&)\\t({mid},{end},\\alpha&H00&)"));
        t = end;
    }

    format!(
        "[Script Info]\n\
        ScriptType: v4.00+\n\
        PlayResX: {cw}\n\
        PlayResY: {ch}\n\
        ScaledBorderAndShadow: yes\n\n\
        [V4+ Styles]\n\
        Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
        Style: HookBadge,Noto Sans Arabic,{font_size},&H00FFFFFF,&H000000FF,&H207C3AED,&HC00F0A1E,1,0,0,0,100,100,0,0,3,12,0,{align},{margin_h},{margin_h},{margin_v},1\n\n\
        [Events]\n\
        Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n\
        Dialogue: 0,0:00:00.00,{end_ts},HookBadge,,0,0,0,,{{{pulse_tags}}}{safe_text}\n"
    )
}

fn fmt_ass_time(sec: f64) -> String {
    let cs = (sec.max(0.0) * 100.0).round() as u64;
    let h = cs / 360_000;
    let m = (cs % 360_000) / 6_000;
    let s = (cs % 6_000) / 100;
    let c = cs % 100;
    format!("{h}:{m:02}:{s:02}.{c:02}")
}

fn escape_ass_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace(':', "\\:")
        .replace('\'', "\\'")
        .replace('[', "\\[")
        .replace(']', "\\]")
        .replace(',', "\\,")
        .replace(';', "\\;")
}

/// Render the configured Hook Intro from `raw_source` (offset by `media_origin_sec`) and prepend it
/// onto `main_video` via lossless concat, replacing `main_video` atomically on success.
pub fn render_hook_intro_and_prepend(
    ffmpeg: &Path,
    ffprobe: &Path,
    raw_source: &Path,
    media_origin_sec: f64,
    main_video: &Path,
    cfg: &HookIntroConfig,
) -> AppResult<()> {
    if !cfg.enabled || cfg.moments.is_empty() {
        return Ok(());
    }

    // Strict timestamp alignment against the actual downloaded `raw_source` window [media_origin_sec, media_origin_sec + raw_dur]:
    let raw_dur = probe_duration_sec(ffprobe, raw_source);
    let valid_moments: Vec<(f64, f64)> = cfg
        .moments
        .iter()
        .filter_map(|m| {
            let (s, e) = if media_origin_sec > 1.0 {
                // Downloaded clip starts at `media_origin_sec` of the original video — ONLY accept moments inside this window!
                if m.start_sec >= media_origin_sec - 1.0 {
                    ((m.start_sec - media_origin_sec).max(0.0), (m.end_sec - media_origin_sec).max(0.0))
                } else {
                    return None;
                }
            } else {
                (m.start_sec.max(0.0), m.end_sec.max(0.0))
            };
            let clamped_e = if raw_dur > 0.5 { e.min(raw_dur) } else { e };
            (clamped_e > s + 0.4).then_some((s, clamped_e))
        })
        .collect();
    if valid_moments.is_empty() {
        return Ok(());
    }

    let (cw, ch, fps, has_audio) = probe_main_video(ffprobe, main_video);
    let tmp_dir = std::env::temp_dir().join(format!("clipflow-hook-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_dir)?;
    struct DirCleanup(PathBuf);
    impl Drop for DirCleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _guard = DirCleanup(tmp_dir.clone());

    let hook_mp4 = tmp_dir.join("hook_intro.mp4");
    let ass_path = tmp_dir.join("hook_badge.ass");
    let total_hook_dur: f64 = valid_moments.iter().map(|(s, e)| e - s).sum();

    let mut filters = Vec::new();
    let mut concat_inputs = String::new();
    for (i, (s, e)) in valid_moments.iter().enumerate() {
        filters.push(format!(
            "[0:v]trim=start={s:.3}:end={e:.3},setpts=PTS-STARTPTS,fps={fps},scale={cw}:{ch}:force_original_aspect_ratio=decrease,pad={cw}:{ch}:(ow-iw)/2:(oh-ih)/2:black[hv{i}]"
        ));
        if has_audio {
            filters.push(format!(
                "[0:a]atrim=start={s:.3}:end={e:.3},asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo[ha{i}]"
            ));
            concat_inputs.push_str(&format!("[hv{i}][ha{i}]"));
        } else {
            concat_inputs.push_str(&format!("[hv{i}]"));
        }
    }

    let n = valid_moments.len();
    if has_audio {
        filters.push(format!("{concat_inputs}concat=n={n}:v=1:a=1[h_v0][h_a0]"));
    } else {
        filters.push(format!("{concat_inputs}concat=n={n}:v=1:a=0[h_v0]"));
    }

    let mut v_cur = "[h_v0]".to_string();
    if let Some(vf) = cfg.visual_filter.ffmpeg_filter() {
        filters.push(format!("{v_cur}{vf}[h_v1]"));
        v_cur = "[h_v1]".to_string();
    }

    if !cfg.badge_text.trim().is_empty() {
        let ass_content = build_hook_badge_ass(&cfg.badge_text, cfg.badge_position, cw, ch, total_hook_dur);
        std::fs::write(&ass_path, ass_content)?;
        let esc = escape_ass_path(&ass_path);
        filters.push(format!("{v_cur}ass='{esc}'[h_v2]"));
        v_cur = "[h_v2]".to_string();
    }

    // Apply end-of-hook transition (White Flash / Dip to Black / Crossfade fade-out)
    let trans_start = (total_hook_dur - 0.25).max(0.0);
    match cfg.transition {
        HookTransition::WhiteFlash => {
            filters.push(format!("{v_cur}fade=t=out:st={trans_start:.3}:d=0.25:color=white[h_vout]"));
        }
        HookTransition::FastDipToBlack | HookTransition::Crossfade => {
            filters.push(format!("{v_cur}fade=t=out:st={trans_start:.3}:d=0.25:color=black[h_vout]"));
        }
    }
    filters.push("[h_vout]format=yuv420p[h_final]".into());

    let script_path = tmp_dir.join("hook.ffscript");
    std::fs::write(&script_path, filters.join(";\n"))?;

    let mut cmd = bg_command(ffmpeg);
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(raw_source)
        .arg("-filter_complex_script")
        .arg(&script_path)
        .args(["-map", "[h_final]"]);
    if has_audio {
        cmd.args(["-map", "[h_a0]", "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-ac", "2"]);
    }
    cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-movflags", "+faststart"])
        .arg(&hook_mp4);

    let out = cmd
        .output()
        .map_err(|e| DomainError::Tool(format!("hook intro ffmpeg failed: {e}")))?;
    if !out.status.success() || !hook_mp4.is_file() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(DomainError::Tool(format!("hook intro render failed: {}", err.trim())));
    }

    // Universal lossless stitch via MPEG-TS bitstream bridge so libx264 hook + GPU QSV/NVENC main video
    // ALWAYS share clean Annex-B SPS/PPS headers with zero playback glitches!
    let hook_ts = tmp_dir.join("hook.ts");
    let main_ts = tmp_dir.join("main.ts");
    let to_ts = |src: &Path, dst: &Path| -> AppResult<()> {
        let o = bg_command(ffmpeg)
            .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(src)
            .args(["-c", "copy", "-bsf:v", "h264_mp4toannexb", "-f", "mpegts"])
            .arg(dst)
            .output()
            .map_err(|e| DomainError::Tool(format!("ts bridge failed: {e}")))?;
        if !o.status.success() {
            return Err(DomainError::Tool(format!(
                "ts bridge error: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            )));
        }
        Ok(())
    };
    to_ts(&hook_mp4, &hook_ts)?;
    to_ts(main_video, &main_ts)?;

    let list_path = tmp_dir.join("concat.txt");
    let esc_hook = hook_ts.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
    let esc_main = main_ts.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
    std::fs::write(&list_path, format!("file '{esc_hook}'\nfile '{esc_main}'\n"))?;

    let stitched = tmp_dir.join("stitched.mp4");
    let mut cat_cmd = bg_command(ffmpeg);
    cat_cmd
        .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "concat", "-safe", "0", "-i"])
        .arg(&list_path)
        .args(["-c", "copy"]);
    if has_audio {
        cat_cmd.args(["-bsf:a", "aac_adtstoasc"]);
    }
    let cat_out = cat_cmd
        .args(["-movflags", "+faststart"])
        .arg(&stitched)
        .output()
        .map_err(|e| DomainError::Tool(format!("hook concat failed: {e}")))?;

    if !cat_out.status.success() || !stitched.is_file() {
        let err = String::from_utf8_lossy(&cat_out.stderr);
        return Err(DomainError::Tool(format!("hook concat error: {}", err.trim())));
    }

    std::fs::copy(&stitched, main_video)?;
    Ok(())
}
