//! Build and run the FFmpeg graph for the hook.

use super::badge::build_hook_badge_ass;
use super::probe::probe_duration_sec;
use super::probe::probe_has_audio;
use super::probe::probe_main_video;
use super::silence::detect_silence_spans;
use super::silence::kept_segments_from_silence_spans;
use crate::adapters::process;
use crate::adapters::speech_detector::analyze_speech;
use crate::adapters::tool_locator::bg_command;
use crate::domain::error::AppResult;
use crate::domain::error::DomainError;
use crate::domain::hook_intro::HookBackgroundAudioPreset;
use crate::domain::hook_intro::HookIntroConfig;
use crate::domain::hook_intro::HookTransition;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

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
            let mut spans =
                detect_silence_spans(ffmpeg, raw_source, start, end, &cfg.silence, cancel)?;
            // Volume alone mistakes a quiet speaker for silence.
            if !spans.is_empty()
                && let Ok(profile) = analyze_speech(ffmpeg, raw_source, start, end, cancel)
            {
                spans = profile.protect_speech(&spans, start);
            }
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
                "[{input}:a]atrim=start={s:.3}:end={e:.3},asetpts=PTS-STARTPTS,aresample=48000,aformat=channel_layouts=stereo,afade=t=in:d=0.015,afade=t=out:st={:.3}:d=0.02[ha{i}]",
                (e - s - 0.02).max(0.0)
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
