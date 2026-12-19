//! Modular FFmpeg Hook Intro compiler ("تشاهدون في هذا الفيديو...") with visual filter,
//! Arabic RTL corner badge (ASS), flash transition, and lossless concat onto the main rendered video.

use crate::adapters::process::{self, BoundedCommand};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::adapters::ffmpeg_compositor::parse_fps_fraction;
use crate::adapters::tool_locator::bg_command;
use crate::domain::edit_plan::RationalFps;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::hook_intro::{
    CornerPosition, HookBackgroundAudioPreset, HookIntroConfig, HookTransition,
};
use crate::domain::template::SilenceConfig;

fn probe_has_audio(ffprobe: &Path, media: &Path) -> bool {
    crate::adapters::tool_locator::probe_has_audio(ffprobe, media).unwrap_or(false)
}

/// Probe `(width, height, fps_int, has_audio)` of an already-rendered main video so the hook intro
/// matches it 100% identically for lossless `-c copy` concatenation (zero re-encode, zero A/V drift!).
fn probe_main_video(ffprobe: &Path, main_video: &Path) -> (u32, u32, RationalFps, bool) {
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

fn probe_duration_sec(ffprobe: &Path, media: &Path) -> f64 {
    crate::adapters::tool_locator::probe_duration_sec(ffprobe, media).unwrap_or(0.0)
}

fn parse_silence_timestamp(line: &str, marker: &str) -> Option<f64> {
    let (_, tail) = line.split_once(marker)?;
    let token = tail
        .trim_start()
        .split(|ch: char| ch.is_whitespace() || ch == '|')
        .next()?;
    let value = token.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn parse_silence_spans(stderr: &str, duration_sec: f64) -> Vec<(f64, f64)> {
    if !duration_sec.is_finite() || duration_sec <= 0.0 {
        return Vec::new();
    }
    let mut open_start = None;
    let mut spans = Vec::new();
    for line in stderr.lines() {
        if let Some(start) = parse_silence_timestamp(line, "silence_start:") {
            open_start = Some(start.clamp(0.0, duration_sec));
        }
        if let Some(end) = parse_silence_timestamp(line, "silence_end:")
            && let Some(start) = open_start.take()
        {
            let end = end.clamp(start, duration_sec);
            if end > start {
                spans.push((start, end));
            }
        }
    }
    if let Some(start) = open_start {
        let start = start.clamp(0.0, duration_sec);
        if duration_sec > start {
            spans.push((start, duration_sec));
        }
    }
    spans
}

fn kept_segments_from_silence_spans(
    duration_sec: f64,
    spans: &[(f64, f64)],
    cfg: &SilenceConfig,
) -> Vec<(f64, f64)> {
    if !duration_sec.is_finite() || duration_sec <= 0.0 {
        return Vec::new();
    }
    let margin_before = cfg.margin_before.clamp(0.0, 2.0);
    let margin_after = cfg.margin_after.clamp(0.0, 2.0);
    let min_clip = cfg.min_clip.clamp(0.05, 10.0);
    let mut cursor = 0.0;
    let mut kept = Vec::new();

    for (raw_start, raw_end) in spans {
        let start = raw_start.clamp(cursor, duration_sec);
        let end = raw_end.clamp(start, duration_sec);
        let cut_start = (start + margin_before).min(end);
        let cut_end = (end - margin_after).max(cut_start);
        if cut_start - cursor >= min_clip {
            kept.push((cursor, cut_start));
        }
        cursor = cursor.max(cut_end);
    }

    if duration_sec - cursor >= min_clip {
        kept.push((cursor, duration_sec));
    }
    if kept.is_empty() {
        vec![(0.0, duration_sec)]
    } else {
        kept
    }
}

fn detect_silence_spans(
    ffmpeg: &Path,
    raw_source: &Path,
    start_sec: f64,
    end_sec: f64,
    cfg: &SilenceConfig,
    cancel: &AtomicBool,
) -> AppResult<Vec<(f64, f64)>> {
    let duration_sec = end_sec - start_sec;
    if !cfg.enabled || duration_sec <= 0.05 {
        return Ok(Vec::new());
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(DomainError::Tool("Cancelled by user".into()));
    }

    let threshold_db = cfg.threshold_db.clamp(-80.0, 0.0);
    let min_cut = cfg.min_cut.clamp(0.05, 10.0);
    let mut cmd = bg_command(ffmpeg);
    cmd.args([
        "-nostdin",
        "-hide_banner",
        "-nostats",
        "-loglevel",
        "info",
        "-ss",
    ])
    .arg(format!("{start_sec:.6}"))
    .arg("-i")
    .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(
        raw_source,
    ))
    .arg("-t")
    .arg(format!("{duration_sec:.6}"))
    .args(["-map", "0:a:0", "-af"])
    .arg(format!(
        "silencedetect=noise={threshold_db:.2}dB:d={min_cut:.3}"
    ))
    .args(["-f", "null", "-"]);

    let output = process::output(
        &mut cmd,
        Duration::from_secs(120),
        Some(cancel),
        1024 * 1024,
    )
    .map_err(|error| DomainError::Tool(format!("hook silence detection failed: {error}")))?;
    if !output.status.success() {
        return Err(DomainError::Tool(format!(
            "hook silence detection failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(parse_silence_spans(
        &String::from_utf8_lossy(&output.stderr),
        duration_sec,
    ))
}

fn build_hook_badge_ass(
    badge_text: &str,
    pos: CornerPosition,
    cw: u32,
    ch: u32,
    total_dur_sec: f64,
    monochrome: bool,
) -> String {
    let align = pos.ass_alignment();
    let font_size = ((ch as f32 * 0.040).round() as u32).clamp(26, 56);
    let margin_h = ((cw as f32 * 0.035).round() as u32).max(30);
    let margin_v = ((ch as f32 * 0.045).round() as u32).max(30);
    let dur = total_dur_sec.max(1.0);
    let end_ts = fmt_ass_time(dur);
    // Strip non-BMP symbols/emojis (which libass renders as tofu boxes on Windows) and escape ASS braces.
    let cleaned_text: String = badge_text
        .trim()
        .chars()
        .filter(|&c| (c as u32) <= 0xFFFF)
        .collect();
    let escaped_text = cleaned_text
        .trim()
        .replace('\\', " ")
        .replace('{', "(")
        .replace('}', ")")
        .replace('\n', "\\N");
    let has_arabic = escaped_text
        .chars()
        .any(|c| matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF));
    let safe_text = if has_arabic {
        format!("\u{202B}{escaped_text}\u{202C}")
    } else {
        escaped_text
    };

    // Sleek broadcast pill fade-in / fade-out (no distracting 0.65s blinking)
    let fade_tags = "\\fad(220,220)";

    let (primary_color, outline_color, back_color) = if monochrome {
        ("&H0038E8FF", "&H5509090B", "&H7809090B")
    } else {
        ("&H00FFFFFF", "&H5509090B", "&H7809090B")
    };
    format!(
        "[Script Info]\n\
        ScriptType: v4.00+\n\
        PlayResX: {cw}\n\
        PlayResY: {ch}\n\
        ScaledBorderAndShadow: yes\n\n\
        [V4+ Styles]\n\
        Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
        Style: HookBadge,Tahoma,{font_size},{primary_color},&H000000FF,{outline_color},{back_color},1,0,0,0,100,100,0,0,3,8,0,{align},{margin_h},{margin_h},{margin_v},1\n\n\
        [Events]\n\
        Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n\
        Dialogue: 0,0:00:00.00,{end_ts},HookBadge,,0,0,0,,{{{fade_tags}}}{safe_text}\n"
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

/// Render the configured Hook Intro from `raw_source` (offset by `media_origin_sec`) and prepend it
/// onto `main_video` via lossless concat, replacing `main_video` atomically on success.
#[allow(clippy::too_many_arguments)]
pub fn render_hook_intro_and_prepend_with_audio(
    ffmpeg: &Path,
    ffprobe: &Path,
    raw_source: &Path,
    media_origin_sec: f64,
    main_video: &Path,
    cfg: &HookIntroConfig,
    custom_audio_path: Option<&Path>,
    cancel: &AtomicBool,
) -> AppResult<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(DomainError::Tool("Cancelled by user".into()));
    }
    if !cfg.enabled || cfg.moments.is_empty() {
        return Ok(());
    }

    // Strict timestamp alignment against the actual downloaded `raw_source` window [media_origin_sec, media_origin_sec + raw_dur]:
    let raw_dur = probe_duration_sec(ffprobe, raw_source);
    let source_moments: Vec<(f64, f64)> = cfg
        .moments
        .iter()
        .filter_map(|m| {
            if m.start_sec < media_origin_sec || m.end_sec <= m.start_sec {
                return None;
            }
            let (s, e) = (m.start_sec - media_origin_sec, m.end_sec - media_origin_sec);
            let clamped_e = if raw_dur > 0.5 { e.min(raw_dur) } else { e };
            (clamped_e > s + 0.4).then_some((s, clamped_e))
        })
        .collect();
    if source_moments.is_empty() {
        return Ok(());
    }

    let mut moments: Vec<_> = source_moments
        .into_iter()
        .map(|(s, e)| (raw_source, s, e))
        .collect();
    moments.sort_by(|a, b| a.1.total_cmp(&b.1));
    render_hook_sections_with_audio(
        ffmpeg,
        ffprobe,
        &moments,
        main_video,
        cfg,
        custom_audio_path,
        cancel,
        false,
    )
}

/// Preview sections have independent source clocks. Seek each one without decoding gaps.
#[allow(clippy::too_many_arguments)]
pub fn render_hook_sections_with_audio(
    ffmpeg: &Path,
    ffprobe: &Path,
    sections: &[(&Path, f64, f64)],
    main_video: &Path,
    cfg: &HookIntroConfig,
    custom_audio_path: Option<&Path>,
    cancel: &AtomicBool,
    independent: bool,
) -> AppResult<()> {
    if sections.is_empty() {
        return Err(DomainError::InvalidInput("empty hook preview".into()));
    }
    let mut pulse_times = Vec::new();
    let mut valid_moments = Vec::new();
    let source_has_audio = cfg.silence.enabled && probe_has_audio(ffprobe, sections[0].0);
    for (index, &(raw_source, start, end)) in sections.iter().enumerate() {
        let input = if independent { index } else { 0 };
        if matches!(
            cfg.transition,
            HookTransition::LightPulse | HookTransition::Glitch
        ) && !valid_moments.is_empty()
        {
            pulse_times.push(
                valid_moments
                    .iter()
                    .map(|(s, e, _): &(f64, f64, usize)| e - s)
                    .sum::<f64>(),
            );
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(DomainError::Tool("Cancelled by user".into()));
        }
        if source_has_audio {
            let duration = end - start;
            let spans = detect_silence_spans(ffmpeg, raw_source, start, end, &cfg.silence, cancel)?;
            let kept = kept_segments_from_silence_spans(duration, &spans, &cfg.silence);
            let kept_duration: f64 = kept
                .iter()
                .map(|(kept_start, kept_end)| kept_end - kept_start)
                .sum();
            let minimum_kept = (duration * 0.5).clamp(0.2, 0.8);
            if kept_duration < minimum_kept {
                // Never erase a whole hook because its audio is quiet or the detector over-matched.
                valid_moments.push((start, end, input));
            } else {
                valid_moments.extend(
                    kept.into_iter().map(|(kept_start, kept_end)| {
                        (start + kept_start, start + kept_end, input)
                    }),
                );
            }
        } else {
            valid_moments.push((start, end, input));
        }
    }
    if !independent {
        valid_moments.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    if valid_moments.is_empty() {
        return Ok(());
    }

    let (cw, ch, fps, has_audio) = probe_main_video(ffprobe, main_video);
    let fps = format!("{}/{}", fps.num, fps.den);
    let parent = main_video
        .parent()
        .ok_or_else(|| DomainError::InvalidInput("missing output parent".into()))?;
    let work = tempfile::Builder::new()
        .prefix("clipflow-hook-")
        .tempdir_in(parent)?;
    let tmp_dir = work.path();

    let hook_mp4 = tmp_dir.join("hook_intro.mp4");
    let ass_path = tmp_dir.join("hook_badge.ass");
    let total_hook_dur: f64 = valid_moments.iter().map(|(s, e, _)| e - s).sum();

    let mut filters = Vec::new();
    let mut concat_inputs = String::new();
    // Seek once so previewing a late moment does not decode the entire recording.
    let seek = valid_moments[0].0;
    let main_input = if independent { sections.len() } else { 1 };
    for (i, &(s, e, input)) in valid_moments.iter().enumerate() {
        let seek = if independent { sections[input].1 } else { seek };
        let (s, e) = (s - seek, e - seek);
        filters.push(format!(
            "[{input}:v]trim=start={s:.3}:end={e:.3},setpts=PTS-STARTPTS,fps={fps},scale={cw}:{ch}:force_original_aspect_ratio=decrease,pad={cw}:{ch}:(ow-iw)/2:(oh-ih)/2:black[hv{i}]"
        ));
        if has_audio {
            filters.push(format!(
                "[{input}:a]atrim=start={s:.3}:end={e:.3},asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo[ha{i}]"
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

    if cfg.transition == HookTransition::Glitch {
        // Fast broadcast RGB chromatic split at each editorial cut (replaces slow per-pixel geq)
        pulse_times.push((total_hook_dur - 0.08).max(0.0));
        let windows = pulse_times
            .drain(..)
            .map(|t| format!("between(t,{:.3},{:.3})", (t - 0.09).max(0.0), t + 0.07))
            .collect::<Vec<_>>()
            .join("+");
        filters.push(format!(
            "{v_cur}format=gbrp,rgbashift=rh=9:bh=-9:rv=-3:bv=3:edge=smear:enable='{windows}',format=yuv420p[glitch]"
        ));
        v_cur = "[glitch]".into();
    }
    for (i, time) in pulse_times.iter().enumerate() {
        filters.push(format!(
            "{v_cur}eq=brightness='0.46*max(0,1-abs(t-{time:.3})/0.13)':eval=frame[pulse{i}]"
        ));
        v_cur = format!("[pulse{i}]");
    }
    if !cfg.badge_text.trim().is_empty() {
        let monochrome =
            cfg.visual_filter == crate::domain::hook_intro::HookVisualFilter::Monochrome;
        let ass_content = build_hook_badge_ass(
            &cfg.badge_text,
            cfg.badge_position,
            cw,
            ch,
            total_hook_dur,
            monochrome,
        );
        std::fs::write(&ass_path, ass_content)?;
        filters.push(format!("{v_cur}ass='hook_badge.ass'[h_v2]"));
        v_cur = "[h_v2]".to_string();
    }

    // Hold the opening frame during the blend to preserve all speech and stream-copy the main clip.
    let (transition, duration) = match cfg.transition {
        HookTransition::WhiteFlash => ("fadewhite", 0.25),
        HookTransition::FastDipToBlack => ("fadeblack", 0.25),
        HookTransition::Crossfade => ("fade", 0.32),
        HookTransition::SmoothLeft => ("smoothleft", 0.32),
        HookTransition::Glitch => ("fade", 0.085),
        HookTransition::LightPulse => ("fadewhite", 0.18),
    };
    let offset = (total_hook_dur - duration).max(0.0);
    filters.push(format!("{v_cur}fps={fps},setsar=1,format=yuv444p[left]"));
    filters.push(format!("[{main_input}:v]trim=end_frame=1,setpts=PTS-STARTPTS,tpad=stop_mode=clone:stop_duration=1,fps={fps},scale={cw}:{ch},setsar=1,format=yuv444p[right]"));
    filters.push(format!("[left][right]xfade=transition={transition}:duration={duration}:offset={offset:.3},trim=duration={total_hook_dur:.3},format=yuv420p[h_final]"));

    let custom_audio_file = custom_audio_path.filter(|p| {
        cfg.background_audio.preset == HookBackgroundAudioPreset::Custom && p.is_file()
    });
    let custom_audio_input = main_input + 1;

    let mut audio_out = "[h_a0]".to_string();
    if has_audio {
        let mut mix_inputs: Vec<String> = Vec::new();
        let dur_s = total_hook_dur.max(0.5);
        let bg_preset = cfg.background_audio.preset;
        let bg_vol = cfg.background_audio.volume.clamp(0.05, 0.50);
        let has_bg_bed = match bg_preset {
            HookBackgroundAudioPreset::None => false,
            HookBackgroundAudioPreset::Custom => custom_audio_file.is_some(),
            _ => true,
        };

        if has_bg_bed {
            // Split speaker audio so one branch drives sidechain auto-ducking and the other goes to final mix.
            filters.push("[h_a0]asplit=2[h_voice][h_sc]".into());
            mix_inputs.push("[h_voice]".into());

            let fade_out_st = (dur_s - 0.45).max(0.0);
            match bg_preset {
                HookBackgroundAudioPreset::ClockTick => {
                    // Crisp mechanical clock tick-tock every 0.5s (alternating pitch) + subtle room echo
                    filters.push(format!(
                        "aevalsrc='(sin(2*PI*(2400-550*mod(floor(t*2),2))*t)*exp(-55*mod(t,0.5))+0.35*sin(2*PI*180*t)*exp(-28*mod(t,0.5)))*(0.85+0.25*min(1,t/{dur_s:.3}))':s=48000:c=stereo:d={dur_s:.3},highpass=f=120,lowpass=f=6500,aecho=0.8:0.7:65:0.22,volume={bg_vol:.3},afade=t=in:d=0.2,afade=t=out:st={fade_out_st:.3}:d=0.45[bg_raw]"
                    ));
                }
                HookBackgroundAudioPreset::Heartbeat => {
                    // Realistic low-frequency lub-dub heartbeat every 0.85s (sits cleanly below human voice!)
                    filters.push(format!(
                        "aevalsrc='(sin(2*PI*56*t)*exp(-22*mod(t,0.85))+0.72*sin(2*PI*44*t)*exp(-26*mod(t+0.63,0.85)))*(0.9+0.2*min(1,t/{dur_s:.3}))':s=48000:c=stereo:d={dur_s:.3},lowpass=f=160,volume={vol:.3},afade=t=in:d=0.25,afade=t=out:st={fade_out_st:.3}:d=0.45[bg_raw]",
                        vol = (bg_vol * 1.45).min(0.65)
                    ));
                }
                HookBackgroundAudioPreset::SuspenseDrone => {
                    // Dark cinematic sub-bass drone with slow beating + gentle tension swell
                    filters.push(format!(
                        "aevalsrc='(0.45*sin(2*PI*55*t)+0.30*sin(2*PI*82.41*t)+0.20*sin(2*PI*110.35*t))*(0.72+0.28*sin(2*PI*0.35*t))*(0.80+0.35*min(1,t/{dur_s:.3}))':s=48000:c=stereo:d={dur_s:.3},lowpass=f=420,volume={bg_vol:.3},afade=t=in:d=0.35,afade=t=out:st={fade_out_st:.3}:d=0.50[bg_raw]"
                    ));
                }
                HookBackgroundAudioPreset::TensionPulse => {
                    // Hybrid clock tick + low cinematic pulse every 0.5s
                    filters.push(format!(
                        "aevalsrc='(0.65*sin(2*PI*(2200-450*mod(floor(t*2),2))*t)*exp(-52*mod(t,0.5))+0.55*sin(2*PI*58*t)*exp(-14*mod(t,0.5)))*(0.85+0.25*min(1,t/{dur_s:.3}))':s=48000:c=stereo:d={dur_s:.3},lowpass=f=5500,aecho=0.8:0.65:55:0.18,volume={bg_vol:.3},afade=t=in:d=0.25,afade=t=out:st={fade_out_st:.3}:d=0.45[bg_raw]"
                    ));
                }
                HookBackgroundAudioPreset::Custom => {
                    filters.push(format!(
                        "[{custom_audio_input}:a]atrim=0:{dur_s:.3},asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo,volume={bg_vol:.3},afade=t=in:d=0.25,afade=t=out:st={fade_out_st:.3}:d=0.45[bg_raw]"
                    ));
                }
                HookBackgroundAudioPreset::None => {}
            }
            // Sidechain auto-ducking: tension bed dips smoothly whenever the speaker talks!
            filters.push(
                "[bg_raw][h_sc]sidechaincompress=threshold=0.04:ratio=3.5:attack=25:release=260:makeup=1[bg_duck]"
                    .into(),
            );
            mix_inputs.push("[bg_duck]".into());
        } else {
            mix_inputs.push("[h_a0]".into());
        }

        if cfg.opening_impact {
            filters.push("aevalsrc='(0.27*sin(2*PI*(68*t+6*(1-exp(-30*t))))+0.11*sin(2*PI*146*t))*exp(-13*t)+0.085*sin(2*PI*(410*t+43*(1-exp(-34*t))))*exp(-24*t)':s=48000:c=stereo:d=0.55[hit]".into());
            filters.push("anoisesrc=color=white:amplitude=0.31:duration=0.24:sample_rate=48000:seed=73,highpass=f=900,lowpass=f=6800,afade=t=in:d=0.004,afade=t=out:st=0.012:d=0.22:curve=qua,volume=volume=0.15:enable=between(t\\,0.043\\,0.071),aformat=channel_layouts=stereo[air]".into());
            mix_inputs.push("[hit]".into());
            mix_inputs.push("[air]".into());
        }

        // Synchronized transition Whoosh SFX right as the hook transitions into the main video
        if cfg.transition != HookTransition::Crossfade && dur_s >= 0.45 {
            let whoosh_delay_ms = ((offset - 0.12).max(0.0) * 1000.0).round() as u64;
            filters.push(format!(
                "anoisesrc=color=pink:amplitude=0.24:duration=0.32:sample_rate=48000:seed=19,bandpass=f=1200:w=900,afade=t=in:d=0.14:curve=qsin,afade=t=out:st=0.14:d=0.18:curve=exp,aformat=channel_layouts=stereo,adelay={whoosh_delay_ms}|{whoosh_delay_ms}[whoosh]"
            ));
            mix_inputs.push("[whoosh]".into());
        }

        if mix_inputs.len() > 1 {
            let joined = mix_inputs.join("");
            let cnt = mix_inputs.len();
            filters.push(format!(
                "{joined}amix=inputs={cnt}:duration=first:normalize=0,alimiter=limit=0.95:level=0:latency=1[mix]"
            ));
            audio_out = "[mix]".into();
        }
    }

    let script_path = tmp_dir.join("hook.ffscript");
    std::fs::write(&script_path, filters.join(";\n"))?;

    let mut cmd = bg_command(ffmpeg);
    cmd.current_dir(crate::adapters::tool_locator::ffmpeg_friendly_path(tmp_dir));
    cmd.args(["-y", "-hide_banner", "-loglevel", "error"]);
    if independent {
        for &(path, start, end) in sections {
            cmd.args([
                "-threads",
                "1",
                "-ss",
                &format!("{start:.6}"),
                "-t",
                &format!("{:.6}", end - start),
                "-i",
            ])
            .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(path));
        }
    } else {
        cmd.arg("-ss").arg(format!("{seek:.6}")).arg("-i").arg(
            crate::adapters::tool_locator::ffmpeg_friendly_path(sections[0].0),
        );
    }
    cmd.arg("-i")
        .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(
            main_video,
        ));
    if let Some(ca) = custom_audio_file {
        cmd.args(["-stream_loop", "-1", "-i"])
            .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(ca));
    }
    crate::adapters::tool_locator::apply_filter_complex_script(&mut cmd, &script_path);
    cmd.args(["-map", "[h_final]"]);
    if has_audio {
        cmd.args([
            "-map", &audio_out, "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-ac", "2",
        ]);
    }
    cmd.args([
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "20",
        "-movflags",
        "+faststart",
    ])
    .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(
        &hook_mp4,
    ));

    let out = process::output(
        &mut cmd,
        Duration::from_secs(1800),
        Some(cancel),
        1024 * 1024,
    )
    .map_err(|e| DomainError::Tool(format!("hook intro ffmpeg failed: {e}")))?;
    if !out.status.success() || !hook_mp4.is_file() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(DomainError::Tool(format!(
            "hook intro render failed: {}",
            err.trim()
        )));
    }

    // Universal lossless stitch via MPEG-TS bitstream bridge so libx264 hook + GPU QSV/NVENC main video
    // ALWAYS share clean Annex-B SPS/PPS headers with zero playback glitches!
    let hook_ts = tmp_dir.join("hook.ts");
    let main_ts = tmp_dir.join("main.ts");
    let to_ts = |src: &Path, dst: &Path| -> AppResult<()> {
        let mut cmd = bg_command(ffmpeg);
        cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
            .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(src))
            .args(["-c", "copy", "-bsf:v", "h264_mp4toannexb", "-f", "mpegts"])
            .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(dst));
        let o = process::output(
            &mut cmd,
            Duration::from_secs(3600),
            Some(cancel),
            1024 * 1024,
        )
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
    let esc_hook = crate::adapters::tool_locator::ffmpeg_friendly_path(&hook_ts)
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "'\\''");
    let esc_main = crate::adapters::tool_locator::ffmpeg_friendly_path(&main_ts)
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "'\\''");
    std::fs::write(
        &list_path,
        format!("file '{esc_hook}'\nfile '{esc_main}'\n"),
    )?;

    let stitched = tmp_dir.join("stitched.mp4");
    let mut cat_cmd = bg_command(ffmpeg);
    cat_cmd
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "concat",
            "-safe",
            "0",
            "-i",
        ])
        .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(
            &list_path,
        ))
        .args(["-c", "copy"]);
    if has_audio {
        cat_cmd.args(["-bsf:a", "aac_adtstoasc"]);
    }
    cat_cmd.args(["-movflags", "+faststart"]).arg(
        crate::adapters::tool_locator::ffmpeg_friendly_path(&stitched),
    );
    let cat_out = process::output(
        &mut cat_cmd,
        Duration::from_secs(3600),
        Some(cancel),
        1024 * 1024,
    )
    .map_err(|e| DomainError::Tool(format!("hook concat failed: {e}")))?;

    if !cat_out.status.success() || !stitched.is_file() {
        let err = String::from_utf8_lossy(&cat_out.stderr);
        return Err(DomainError::Tool(format!(
            "hook concat error: {}",
            err.trim()
        )));
    }

    if cancel.load(Ordering::Relaxed) {
        return Err(DomainError::Tool("Cancelled by user".into()));
    }
    let parent = main_video
        .parent()
        .ok_or_else(|| DomainError::InvalidInput("missing output parent".into()))?;
    let replacement = tempfile::NamedTempFile::new_in(parent)?;
    std::fs::copy(&stitched, replacement.path())?;
    replacement.as_file().sync_all()?;
    if cancel.load(Ordering::Relaxed) {
        return Err(DomainError::Tool("Cancelled by user".into()));
    }
    replacement.persist(main_video).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires FFmpeg and FFprobe"]
    fn renders_hook_effects() {
        use crate::domain::hook_intro::{HookMoment, HookVisualFilter};
        let ffmpeg = std::path::Path::new("ffmpeg");
        let probe = std::path::Path::new("ffprobe");
        let temp = tempfile::tempdir().unwrap();
        let raw = temp.path().join("source.mp4");
        let main = temp.path().join("main.mp4");
        assert!(
            bg_command(ffmpeg)
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=320x180:r=30:d=2",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=d=2:r=48000",
                    "-ac",
                    "2",
                    "-c:v",
                    "libx264"
                ])
                .arg(&raw)
                .status()
                .unwrap()
                .success()
        );
        for (transition, bg_preset) in [
            (HookTransition::Glitch, HookBackgroundAudioPreset::ClockTick),
            (
                HookTransition::LightPulse,
                HookBackgroundAudioPreset::Heartbeat,
            ),
            (
                HookTransition::SmoothLeft,
                HookBackgroundAudioPreset::SuspenseDrone,
            ),
            (
                HookTransition::Crossfade,
                HookBackgroundAudioPreset::TensionPulse,
            ),
            (HookTransition::WhiteFlash, HookBackgroundAudioPreset::None),
            (
                HookTransition::FastDipToBlack,
                HookBackgroundAudioPreset::ClockTick,
            ),
        ] {
            std::fs::copy(&raw, &main).unwrap();
            let cfg = HookIntroConfig {
                enabled: true,
                opening_impact: true,
                transition,
                visual_filter: HookVisualFilter::CinematicContrast,
                background_audio: crate::domain::hook_intro::HookBackgroundAudioConfig {
                    preset: bg_preset,
                    volume: 0.24,
                    asset_id: None,
                },
                moments: [0.1, 1.1]
                    .map(|start_sec| HookMoment {
                        start_sec,
                        end_sec: start_sec + 0.8,
                        label: String::new(),
                    })
                    .to_vec(),
                ..Default::default()
            };
            render_hook_intro_and_prepend_with_audio(
                ffmpeg,
                probe,
                &raw,
                0.0,
                &main,
                &cfg,
                None,
                &AtomicBool::new(false),
            )
            .unwrap();
            assert!((probe_duration_sec(probe, &main) - 3.6).abs() < 0.2);
            assert!(probe_has_audio(probe, &main));
        }
    }

    fn test_silence_config() -> SilenceConfig {
        SilenceConfig {
            enabled: true,
            threshold_db: -32.0,
            margin_before: 0.1,
            margin_after: 0.2,
            min_cut: 0.25,
            min_clip: 0.2,
        }
    }

    #[test]
    fn parses_closed_and_trailing_silence_spans() {
        let stderr = "silence_start: 1.000000\nsilence_end: 2.000000 | silence_duration: 1.000000\nsilence_start: 4.500000";
        assert_eq!(
            parse_silence_spans(stderr, 6.0),
            vec![(1.0, 2.0), (4.5, 6.0)]
        );
    }

    #[test]
    fn removes_silence_but_keeps_configured_speech_margins() {
        let kept = kept_segments_from_silence_spans(
            6.0,
            &[(1.0, 2.0), (4.0, 5.0)],
            &test_silence_config(),
        );
        assert_eq!(kept, vec![(0.0, 1.1), (1.8, 4.1), (4.8, 6.0)]);
    }

    #[test]
    fn no_detected_silence_keeps_the_complete_hook() {
        assert_eq!(
            kept_segments_from_silence_spans(4.0, &[], &test_silence_config()),
            vec![(0.0, 4.0)]
        );
    }

    #[test]
    #[ignore = "requires FFmpeg; set CLIPFLOW_TEST_FFMPEG to run the real silencedetect integration"]
    fn detects_silence_in_a_generated_audio_fixture() {
        let ffmpeg = std::env::var_os("CLIPFLOW_TEST_FFMPEG")
            .map(std::path::PathBuf::from)
            .or_else(|| crate::adapters::tool_locator::find_tool("ffmpeg"))
            .expect("FFmpeg is required for this integration test");
        let temp = tempfile::tempdir().unwrap();
        let wav = temp.path().join("speech-silence-speech.wav");
        let mut generate = bg_command(&ffmpeg);
        generate
            .args([
                "-nostdin",
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=1000:sample_rate=48000:duration=1",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=channel_layout=mono:sample_rate=48000:duration=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=1000:sample_rate=48000:duration=2",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=channel_layout=mono:sample_rate=48000:duration=1",
                "-filter_complex",
                "[0:a][1:a][2:a][3:a]concat=n=4:v=0:a=1[a]",
                "-map",
                "[a]",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&wav);
        let generated =
            process::output(&mut generate, Duration::from_secs(60), None, 1024 * 1024).unwrap();
        assert!(
            generated.status.success(),
            "fixture generation failed: {}",
            String::from_utf8_lossy(&generated.stderr)
        );

        let cancel = AtomicBool::new(false);
        let spans =
            detect_silence_spans(&ffmpeg, &wav, 0.0, 5.0, &test_silence_config(), &cancel).unwrap();
        assert_eq!(spans.len(), 2, "detected spans: {spans:?}");
        assert!((spans[0].0 - 1.0).abs() < 0.05, "first start: {spans:?}");
        assert!((spans[0].1 - 2.0).abs() < 0.05, "first end: {spans:?}");
        assert!((spans[1].0 - 4.0).abs() < 0.05, "second start: {spans:?}");
        assert!((spans[1].1 - 5.0).abs() < 0.05, "second end: {spans:?}");
    }
}
