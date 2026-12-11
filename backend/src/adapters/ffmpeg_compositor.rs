//! Single-pass FFmpeg compositor with hardware-encoder probing and anti-aliased rounded-corner masks.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use image::{GrayImage, Luma};

use crate::adapters::tool_locator::{ToolPaths, bg_command, find_tool};
use crate::domain::error::{AppResult, DomainError};
#[cfg(test)]
use crate::domain::template::BackgroundSpec;
use crate::domain::template::VideoTemplate;
use crate::ports::compositor::{HwEncoder, RenderRequest, VideoCompositorPort};
use crate::ports::silence::KeptSegment;

#[derive(Clone)]
pub struct FfmpegCompositor {
    tools: ToolPaths,
    encoder: Arc<std::sync::RwLock<Option<HwEncoder>>>,
}

impl FfmpegCompositor {
    pub fn new(tools: ToolPaths) -> Self {
        let encoder = Arc::new(std::sync::RwLock::new(None));
        // Probe GPU encoder asynchronously in the background so app startup is instant (<100ms).
        if let Some(ff) = tools.ffmpeg.clone() {
            let enc_slot = Arc::clone(&encoder);
            std::thread::spawn(move || {
                let detected = probe_best_encoder(&ff);
                if let Ok(mut guard) = enc_slot.write()
                    && guard.is_none()
                {
                    *guard = Some(detected);
                }
            });
        }
        Self { tools, encoder }
    }

    fn ffmpeg(&self) -> AppResult<PathBuf> {
        self.tools
            .ffmpeg
            .clone()
            .or_else(|| find_tool("ffmpeg"))
            .ok_or_else(|| DomainError::Tool("ffmpeg.exe not found yet — wait for first-run setup".into()))
    }

    /// Lazily probe GPU encoder once `ffmpeg.exe` becomes available (e.g., right after first-run auto-bootstrap).
    fn resolve_encoder(&self) -> HwEncoder {
        if let Ok(guard) = self.encoder.read()
            && let Some(enc) = *guard
        {
            return enc;
        }
        if let Ok(ff) = self.ffmpeg() {
            let detected = probe_best_encoder(&ff);
            if let Ok(mut guard) = self.encoder.write() {
                *guard = Some(detected);
            }
            return detected;
        }
        HwEncoder::CpuX264
    }
}

/// Probe which H.264 hardware encoder actually works on this machine's GPU/drivers.
fn probe_best_encoder(ffmpeg: &Path) -> HwEncoder {
    for enc in [HwEncoder::Nvenc, HwEncoder::Qsv, HwEncoder::Amf] {
        let ok = bg_command(ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=256x256:d=0.1:r=30",
                "-c:v",
                enc.ffmpeg_codec(),
                "-f",
                "null",
                "-",
            ])
            .output()
            .is_ok_and(|o| o.status.success());
        if ok {
            return enc;
        }
    }
    HwEncoder::CpuX264
}

/// Generate a crisp anti-aliased rounded-rectangle grayscale mask PNG (`255` inside, `0` outside).
pub fn generate_rounded_mask_png(width: u32, height: u32, radius_px: u32, out_path: &Path) -> AppResult<()> {
    let w = width.max(2);
    let h = height.max(2);
    let r = (radius_px as f32).min((w.min(h) as f32) / 2.0);
    let mut img = GrayImage::from_pixel(w, h, Luma([255u8]));

    if r > 0.5 {
        for y in 0..h {
            let fy = y as f32 + 0.5;
            let dy = if fy < r {
                r - fy
            } else if fy > h as f32 - r {
                fy - (h as f32 - r)
            } else {
                0.0
            };
            if dy == 0.0 {
                continue;
            }
            for x in 0..w {
                let fx = x as f32 + 0.5;
                let dx = if fx < r {
                    r - fx
                } else if fx > w as f32 - r {
                    fx - (w as f32 - r)
                } else {
                    0.0
                };
                if dx == 0.0 {
                    continue;
                }
                let dist = (dx * dx + dy * dy).sqrt();
                let alpha = (r + 0.5 - dist).clamp(0.0, 1.0);
                img.put_pixel(x, y, Luma([(alpha * 255.0).round() as u8]));
            }
        }
    }

    img.save(out_path)
        .map_err(|e| DomainError::Tool(format!("failed to save rounded mask PNG: {e}")))
}

pub struct ExtraInput {
    pub path: PathBuf,
    pub loop_video: bool,
    pub is_concat_demuxer: bool,
    pub framerate: Option<f64>,
}

pub struct BuiltFiltergraph {
    pub extra_inputs: Vec<ExtraInput>,
    pub script: String,
    pub video_out_label: String,
    pub audio_out_label: Option<String>,
    pub temp_files: Vec<PathBuf>,
}

/// Parse an ffprobe FPS fraction such as `"60/1"` or `"30000/1001"`.
pub fn parse_fps_fraction(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if let Some((n, d)) = s.split_once('/') {
        let num = n.trim().parse::<f64>().ok()?;
        let den = d.trim().parse::<f64>().ok()?;
        if num > 0.0 && den > 0.0 {
            return Some((num / den).clamp(10.0, 120.0));
        }
    } else if let Ok(v) = s.parse::<f64>()
        && v > 0.0
    {
        return Some(v.clamp(10.0, 120.0));
    }
    None
}

/// Build an FFmpeg `concat` demuxer manifest using `inpoint`/`outpoint` for O(1) constant-RAM audio cutting.
pub fn build_concat_audio_manifest(input_video: &Path, segs: &[KeptSegment]) -> String {
    let escaped = input_video
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "'\\''");
    let mut out = String::with_capacity(segs.len() * 64);
    for s in segs {
        let start = s.start_sec.max(0.0);
        let end = s.end_sec.max(start + 0.01);
        out.push_str(&format!("file '{escaped}'\ninpoint {start:.6}\noutpoint {end:.6}\n"));
    }
    out
}

/// Build the legacy v1 FFmpeg filtergraph script (kept for unit-test parity; production uses `compile_render_plan`).
#[cfg(test)]
pub fn build_filtergraph(
    template: &VideoTemplate,
    asset_paths: &HashMap<String, PathBuf>,
    kept_segments: Option<&[KeptSegment]>,
    is_still_preview: bool,
    source_fps: f64,
    audio_concat_manifest: Option<PathBuf>,
) -> AppResult<BuiltFiltergraph> {
    let fps = source_fps.clamp(10.0, 120.0);
    let cw = (template.frame.canvas_width.max(320) / 2) * 2;
    let ch = (template.frame.canvas_height.max(180) / 2) * 2;
    let scale_pct = template.frame.scale_pct.clamp(50.0, 100.0) / 100.0;
    let vw = (((cw as f32 * scale_pct).round() as u32).max(64) / 2) * 2;
    let vh = (((ch as f32 * scale_pct).round() as u32).max(64) / 2) * 2;

    let mut extra_inputs: Vec<ExtraInput> = Vec::new();
    let mut temp_files: Vec<PathBuf> = Vec::new();
    let mut filters: Vec<String> = Vec::new();

    // 1. Optional silence-cut on input 0 (video via O(1) `select`, audio via O(1) `concat` demuxer manifest).
    let (v_src, raw_audio_spec) = if !is_still_preview
        && let Some(segs) = kept_segments
        && !segs.is_empty()
    {
        let expr = segs
            .iter()
            .map(|s| format!("between(t,{:.4},{:.4})", s.start_sec.max(0.0), s.end_sec.max(s.start_sec + 0.01)))
            .collect::<Vec<_>>()
            .join("+");
        filters.push(format!("[0:v]select='{expr}',setpts=N/FRAME_RATE/TB[v_cut]"));

        let audio_src = if let Some(manifest_path) = audio_concat_manifest {
            let a_idx = extra_inputs.len() + 1;
            extra_inputs.push(ExtraInput {
                path: manifest_path.clone(),
                loop_video: false,
                is_concat_demuxer: true,
                framerate: None,
            });
            temp_files.push(manifest_path);
            format!("[{a_idx}:a]")
        } else {
            "[0:a]".to_string()
        };
        ("[v_cut]".to_string(), Some(audio_src))
    } else if is_still_preview {
        ("[0:v]".to_string(), None)
    } else {
        ("[0:v]".to_string(), Some("[0:a]".to_string()))
    };

    // Optional pro voice leveling (`dynaudnorm`) for call-in / debate clips.
    let audio_out_label = if let Some(a_in) = raw_audio_spec {
        if template.normalize_audio {
            filters.push(format!("{a_in}dynaudnorm=f=150:g=15:p=0.95[a_out]"));
            Some("[a_out]".to_string())
        } else if a_in == "[0:a]" {
            Some("0:a?".to_string())
        } else {
            filters.push(format!("{a_in}asetpts=PTS-STARTPTS[a_out]"));
            Some("[a_out]".to_string())
        }
    } else {
        None
    };

    // Split v_src if blurred video background is selected.
    let v_for_fg = if matches!(template.background, BackgroundSpec::BlurredVideo { .. }) {
        filters.push(format!("{v_src}split=2[v_fg_in][v_bg_in]"));
        "[v_fg_in]"
    } else {
        v_src.as_str()
    };

    // 2. Scale foreground video to fit inside vw x vh and pad/crop cleanly to vw x vh.
    filters.push(format!(
        "{v_for_fg}scale={vw}:{vh}:force_original_aspect_ratio=decrease,pad={vw}:{vh}:(ow-iw)/2:(oh-ih)/2:black,format=rgba[v_scaled]"
    ));

    // 3. Apply rounded corners alpha mask if radius > 0.
    let fg_label = if template.frame.corner_radius_px > 0 {
        let mask_path = std::env::temp_dir().join(format!("clipflow-mask-{}.png", uuid::Uuid::new_v4()));
        generate_rounded_mask_png(vw, vh, template.frame.corner_radius_px, &mask_path)?;
        let mask_idx = extra_inputs.len() + 1;
        extra_inputs.push(ExtraInput {
            path: mask_path.clone(),
            loop_video: false,
            is_concat_demuxer: false,
            framerate: None,
        });
        temp_files.push(mask_path);
        filters.push(format!("[{mask_idx}:v]format=gray[v_mask]"));
        filters.push("[v_scaled][v_mask]alphamerge[v_round]".to_string());
        "[v_round]"
    } else {
        "[v_scaled]"
    };

    // 4. Build background canvas (cw x ch) matching real source FPS.
    match &template.background {
        BackgroundSpec::SolidColor { hex } => {
            let safe_hex = sanitize_hex_color(hex);
            filters.push(format!("color=c=0x{safe_hex}:s={cw}x{ch}:r={fps:.2},format=rgba[bg]"));
        }
        BackgroundSpec::BlurredVideo { sigma } => {
            let s = sigma.clamp(2.0, 60.0);
            filters.push(format!(
                "[v_bg_in]scale={cw}:{ch}:force_original_aspect_ratio=increase,crop={cw}:{ch},gblur=sigma={s:.1},format=rgba[bg]"
            ));
        }
        BackgroundSpec::ImageAsset { asset_id } => {
            if let Some(bg_path) = asset_paths.get(asset_id) {
                let idx = extra_inputs.len() + 1;
                extra_inputs.push(ExtraInput {
                    path: bg_path.clone(),
                    loop_video: !is_still_preview,
                    is_concat_demuxer: false,
                    framerate: (!is_still_preview).then_some(fps),
                });
                filters.push(format!(
                    "[{idx}:v]scale={cw}:{ch}:force_original_aspect_ratio=increase,crop={cw}:{ch},format=rgba[bg]"
                ));
            } else {
                filters.push(format!("color=c=0x0f0f14:s={cw}x{ch}:r={fps:.2},format=rgba[bg]"));
            }
        }
    }

    // 5. Center foreground video over background.
    let ox = (cw - vw) / 2;
    let oy = (ch - vh) / 2;
    let shortest = if is_still_preview { "" } else { ":shortest=1" };
    filters.push(format!("[bg]{fg_label}overlay={ox}:{oy}{shortest}[comp0]"));

    // 6. Overlay all configured PNG logos.
    let mut cur = "[comp0]".to_string();
    for (i, logo) in template.logos.iter().enumerate() {
        let Some(logo_path) = asset_paths.get(&logo.asset_id) else { continue };
        let idx = extra_inputs.len() + 1;
        extra_inputs.push(ExtraInput {
            path: logo_path.clone(),
            loop_video: false,
            is_concat_demuxer: false,
            framerate: None,
        });
        let lw = ((cw as f32 * logo.width_pct.clamp(2.0, 60.0) / 100.0).round() as u32).max(16);
        let lx = ((cw as f32 * logo.x_pct.clamp(0.0, 100.0) / 100.0).round() as i32).max(0);
        let ly = ((ch as f32 * logo.y_pct.clamp(0.0, 100.0) / 100.0).round() as i32).max(0);
        let alpha = logo.opacity.clamp(0.05, 1.0);
        let scaled_lbl = format!("[logo_{i}]");
        let next_lbl = format!("[comp_{}]", i + 1);
        filters.push(format!(
            "[{idx}:v]scale={lw}:-1,format=rgba,colorchannelmixer=aa={alpha:.2}{scaled_lbl}"
        ));
        filters.push(format!("{cur}{scaled_lbl}overlay={lx}:{ly}{next_lbl}"));
        cur = next_lbl;
    }

    // Final yuv420p conversion for universal YouTube/player compatibility.
    let final_lbl = "[v_out]".to_string();
    filters.push(format!("{cur}format=yuv420p{final_lbl}"));

    Ok(BuiltFiltergraph {
        extra_inputs,
        script: filters.join(";\n"),
        video_out_label: final_lbl,
        audio_out_label,
        temp_files,
    })
}

#[cfg(test)]
fn sanitize_hex_color(raw: &str) -> String {
    let hex: String = raw.trim().trim_start_matches('#').chars().filter(|c| c.is_ascii_hexdigit()).take(6).collect();
    if hex.len() == 6 { hex } else { "0f0f14".into() }
}

fn probe_video_fps(ffprobe: &Path, input: &Path) -> Option<f64> {
    let out = bg_command(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=r_frame_rate",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(input)
        .output()
        .ok()?;
    parse_fps_fraction(&String::from_utf8_lossy(&out.stdout))
}

fn probe_has_audio(ffprobe: &Path, input: &Path) -> bool {
    let Ok(out) = bg_command(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "csv=p=0",
        ])
        .arg(input)
        .output()
    else {
        return true;
    };
    !String::from_utf8_lossy(&out.stdout).trim().is_empty()
}

struct TempFilesGuard(Vec<PathBuf>);
impl Drop for TempFilesGuard {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_ffmpeg_encode(
    ffmpeg: &Path,
    input_video: &Path,
    output_video: &Path,
    script_path: &Path,
    built: &BuiltFiltergraph,
    source_fps: f64,
    encoder: HwEncoder,
    expected_secs: f64,
    cancel: &Arc<AtomicBool>,
    on_progress: &(dyn Fn(f32, String) + Send + Sync),
) -> Result<(), (bool, String)> {
    let mut cmd = bg_command(ffmpeg);
    cmd.args(["-y", "-hide_banner", "-loglevel", "warning", "-progress", "pipe:1", "-i"])
        .arg(input_video);
    for inp in &built.extra_inputs {
        if inp.is_concat_demuxer {
            cmd.args(["-f", "concat", "-safe", "0"]);
        } else if inp.loop_video {
            let fr = format!("{:.2}", inp.framerate.unwrap_or(source_fps));
            cmd.args(["-loop", "1", "-framerate", &fr]);
        }
        cmd.arg("-i").arg(&inp.path);
    }
    cmd.arg("-filter_complex_script")
        .arg(script_path)
        .args(["-map", &built.video_out_label]);
    if let Some(a_lbl) = &built.audio_out_label {
        cmd.args(["-map", a_lbl]);
    }

    match encoder {
        HwEncoder::Nvenc => {
            cmd.args(["-c:v", "h264_nvenc", "-preset", "p4", "-cq", "22", "-b:v", "0"]);
        }
        HwEncoder::Qsv => {
            cmd.args(["-c:v", "h264_qsv", "-global_quality", "23", "-preset", "veryfast"]);
        }
        HwEncoder::Amf => {
            cmd.args(["-c:v", "h264_amf", "-quality", "speed", "-qp_i", "22", "-qp_p", "22"]);
        }
        HwEncoder::CpuX264 => {
            cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "21"]);
        }
    }
    if built.audio_out_label.is_some() {
        cmd.args(["-c:a", "aac", "-b:a", "192k"]);
    }
    cmd.args(["-movflags", "+faststart"])
        .arg(output_video)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| (false, format!("ffmpeg render spawn failed: {e}")))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let err_handle = stderr.map(|se| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            for line in BufReader::new(se).lines().map_while(Result::ok) {
                if !line.trim().is_empty() {
                    buf.push(line);
                }
            }
            buf
        })
    });

    if let Some(so) = stdout {
        for line in BufReader::new(so).lines().map_while(Result::ok) {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                break;
            }
            if let Some(us_str) = line.strip_prefix("out_time_us=")
                && let Ok(us) = us_str.trim().parse::<f64>()
            {
                let cur_s = us / 1_000_000.0;
                let pct = if expected_secs > 0.5 {
                    (cur_s / expected_secs).clamp(0.0, 0.99) as f32
                } else {
                    0.5
                };
                on_progress(pct, format!("جاري الرندر ({}) {:.1}s…", encoder.label(), cur_s));
            }
        }
    }

    let status = child.wait().map_err(|e| (false, e.to_string()))?;
    let err_lines = err_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    if cancel.load(Ordering::Relaxed) {
        let _ = std::fs::remove_file(output_video);
        return Err((true, "Cancelled by user".into()));
    }
    if !status.success() {
        let msg = err_lines.last().cloned().unwrap_or_else(|| "ffmpeg render failed".into());
        return Err((false, msg));
    }
    Ok(())
}

#[async_trait]
impl VideoCompositorPort for FfmpegCompositor {
    fn detected_encoder(&self) -> HwEncoder {
        self.resolve_encoder()
    }

    async fn render_preview_frame(
        &self,
        frame_png_path: &Path,
        template: &VideoTemplate,
        asset_paths: &HashMap<String, PathBuf>,
    ) -> AppResult<Vec<u8>> {
        let doc = crate::domain::composition::CompositionDocument::from_v1(template);
        self.render_composition_preview(frame_png_path, &doc, asset_paths).await
    }

    async fn render_composition_preview(
        &self,
        frame_png_path: &Path,
        doc: &crate::domain::composition::CompositionDocument,
        asset_paths: &HashMap<String, PathBuf>,
    ) -> AppResult<Vec<u8>> {
        let ffmpeg = self.ffmpeg()?.to_path_buf();
        let frame_path = frame_png_path.to_path_buf();
        let doc = doc.clone();
        let assets = asset_paths.clone();

        tokio::task::spawn_blocking(move || {
            let probe = crate::adapters::render_plan::SourceProbe::default();
            let built =
                crate::adapters::render_plan::compile_render_plan(&doc, &probe, None, &assets, true, None)?;
            let script_path = std::env::temp_dir().join(format!("clipflow-prev-{}.ffscript", uuid::Uuid::new_v4()));
            std::fs::write(&script_path, &built.script)?;

            let mut cmd = bg_command(&ffmpeg);
            cmd.args(["-hide_banner", "-loglevel", "error", "-i"]).arg(&frame_path);
            for inp in &built.extra_inputs {
                cmd.arg("-i").arg(&inp.path);
            }
            cmd.arg("-filter_complex_script")
                .arg(&script_path)
                .args(["-map", &built.video_out_label, "-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"]);

            let out = cmd.output().map_err(|e| DomainError::Tool(format!("ffmpeg preview failed: {e}")))?;
            let _ = std::fs::remove_file(&script_path);
            for f in &built.temp_files {
                let _ = std::fs::remove_file(f);
            }
            if !out.status.success() || out.stdout.is_empty() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(DomainError::Tool(format!("preview render failed: {}", err.trim())));
            }
            Ok(out.stdout)
        })
        .await
        .map_err(|e| DomainError::Tool(format!("task join error: {e}")))?
    }

    async fn render_single_pass(
        &self,
        req: RenderRequest,
        cancel: Arc<AtomicBool>,
        on_progress: Box<dyn Fn(f32, String) + Send + Sync>,
    ) -> AppResult<PathBuf> {
        let ffmpeg = self.ffmpeg()?.to_path_buf();
        let ffprobe = self.tools.ffprobe.clone().or_else(|| find_tool("ffprobe"));
        let encoder = self.resolve_encoder();
        let encoder_cache = Arc::clone(&self.encoder);

        tokio::task::spawn_blocking(move || {
            if let Some(parent) = req.output_video.parent() {
                std::fs::create_dir_all(parent)?;
            }

            let doc = if let Some(c) = req.composition {
                c
            } else if let Some(t) = req.template {
                crate::domain::composition::CompositionDocument::from_v1(&t)
            } else {
                crate::domain::composition::CompositionDocument::neutral()
            };

            // Detect real source FPS & audio presence via ffprobe so silent/video-only files never crash.
            let raw_fps = ffprobe
                .as_deref()
                .and_then(|fp| probe_video_fps(fp, &req.input_video))
                .unwrap_or(30.0);
            let has_audio = ffprobe
                .as_deref()
                .map(|fp| probe_has_audio(fp, &req.input_video))
                .unwrap_or(true);
            let source_fps = raw_fps.round().clamp(24.0, 60.0);
            let probe = crate::adapters::render_plan::SourceProbe {
                fps: crate::domain::edit_plan::RationalFps {
                    num: source_fps as u32,
                    den: 1,
                },
                has_audio,
            };

            // Quantize kept segments to exact integer frame boundaries so video & audio durations match to <1ms.
            let raw_kept = req
                .edit_plan
                .as_ref()
                .map(crate::domain::edit_plan::EditPlan::to_kept_segments)
                .or(req.kept_segments);
            let effective_kept = match raw_kept {
                Some(segs) if !segs.is_empty() => {
                    let quantized: Vec<KeptSegment> = segs
                        .into_iter()
                        .filter_map(|s| {
                            let q_start = (s.start_sec.max(0.0) * source_fps).round() / source_fps;
                            let q_end = (s.end_sec.max(0.0) * source_fps).round() / source_fps;
                            (q_end > q_start + (0.5 / source_fps)).then_some(KeptSegment {
                                start_sec: q_start,
                                end_sec: q_end,
                            })
                        })
                        .collect();
                    if quantized.is_empty() {
                        return Err(DomainError::InvalidInput(
                            "لم يتبقَ أي مقطع صوتي بعد قص السكتات — خفّض عتبة الصمت أو عطّل قص السكتات".into(),
                        ));
                    }
                    Some(quantized)
                }
                _ => None,
            };

            let expected_secs: f64 = effective_kept
                .as_ref()
                .map(|segs| segs.iter().map(|s| (s.end_sec - s.start_sec).max(0.0)).sum())
                .unwrap_or(0.0);

            // Extract uncompressed PCM WAV before audio concat ONLY when the video has audio.
            let mut extra_temp_wav: Option<PathBuf> = None;
            let audio_manifest = if has_audio
                && let Some(segs) = effective_kept.as_deref()
                && !segs.is_empty()
            {
                let max_end_sec = segs.iter().map(|s| s.end_sec).fold(0.0f64, f64::max);
                let wav_path = std::env::temp_dir().join(format!("clipflow-pcm-{}.wav", uuid::Uuid::new_v4()));
                let mut wav_cmd = bg_command(&ffmpeg);
                wav_cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"]).arg(&req.input_video);
                if max_end_sec > 0.5 {
                    wav_cmd.args(["-t", &format!("{:.3}", max_end_sec + 1.0)]);
                }
                let wav_ok = wav_cmd
                    .args([
                        "-vn",
                        "-af",
                        "aresample=async=1:first_pts=0",
                        "-ac",
                        "2",
                        "-ar",
                        "48000",
                        "-c:a",
                        "pcm_s16le",
                    ])
                    .arg(&wav_path)
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                let audio_src_path = if wav_ok && wav_path.is_file() {
                    extra_temp_wav = Some(wav_path.clone());
                    wav_path
                } else {
                    let _ = std::fs::remove_file(&wav_path);
                    req.input_video.clone()
                };
                let p = std::env::temp_dir().join(format!("clipflow-aconcat-{}.txt", uuid::Uuid::new_v4()));
                std::fs::write(&p, build_concat_audio_manifest(&audio_src_path, segs))?;
                Some(p)
            } else {
                None
            };

            let effective_plan = effective_kept.as_ref().map(|segs| crate::domain::edit_plan::EditPlan {
                media_origin_us: 0,
                trim_start_us: 0,
                trim_end_us: (expected_secs * 1_000_000.0).round() as i64,
                kept_intervals: segs
                    .iter()
                    .map(|s| crate::domain::edit_plan::TimeIntervalUs {
                        start_us: (s.start_sec * 1_000_000.0).round() as i64,
                        end_us: (s.end_sec * 1_000_000.0).round() as i64,
                    })
                    .collect(),
            });

            let mut built = crate::adapters::render_plan::compile_render_plan(
                &doc,
                &probe,
                effective_plan.as_ref(),
                &req.asset_paths,
                false,
                audio_manifest,
            )?;
            if let Some(wav) = extra_temp_wav {
                built.temp_files.push(wav);
            }
            let script_path = std::env::temp_dir().join(format!("clipflow-render-{}.ffscript", uuid::Uuid::new_v4()));
            std::fs::write(&script_path, &built.script)?;

            let mut cleanup_paths = built.temp_files.clone();
            cleanup_paths.push(script_path.clone());
            let _cleanup_guard = TempFilesGuard(cleanup_paths);

            match run_ffmpeg_encode(
                &ffmpeg,
                &req.input_video,
                &req.output_video,
                &script_path,
                &built,
                source_fps,
                encoder,
                expected_secs,
                &cancel,
                &*on_progress,
            ) {
                Ok(()) => {}
                Err((true, msg)) => return Err(DomainError::Tool(msg)),
                Err((false, gpu_err)) if encoder != HwEncoder::CpuX264 => {
                    tracing::warn!(
                        "GPU encoder {} failed at runtime ({gpu_err}); falling back to CPU libx264",
                        encoder.label()
                    );
                    if let Ok(mut guard) = encoder_cache.write() {
                        *guard = Some(HwEncoder::CpuX264);
                    }
                    on_progress(0.05, "جاري التبديل التلقائي للمعالج (CPU) لضمان نجاح الرندر…".into());
                    run_ffmpeg_encode(
                        &ffmpeg,
                        &req.input_video,
                        &req.output_video,
                        &script_path,
                        &built,
                        source_fps,
                        HwEncoder::CpuX264,
                        expected_secs,
                        &cancel,
                        &*on_progress,
                    )
                    .map_err(|(_, msg)| DomainError::Tool(msg))?;
                }
                Err((false, msg)) => return Err(DomainError::Tool(msg)),
            }

            on_progress(1.0, "اكتمل الرندر بنجاح!".into());
            Ok(req.output_video)
        })
        .await
        .map_err(|e| DomainError::Tool(format!("task join error: {e}")))?
    }

    async fn extract_waveform_peaks(&self, media_path: &Path, bins: usize) -> AppResult<Vec<f32>> {
        let ffmpeg = self.ffmpeg()?.to_path_buf();
        let media = media_path.to_path_buf();
        let bin_count = bins.clamp(16, 600);

        tokio::task::spawn_blocking(move || {
            let out = bg_command(&ffmpeg)
                .args(["-v", "error", "-i"])
                .arg(&media)
                .args(["-vn", "-ac", "1", "-ar", "4000", "-f", "s16le", "-"])
                .output()
                .map_err(|e| DomainError::Tool(format!("ffmpeg waveform failed: {e}")))?;
            if !out.status.success() {
                return Err(DomainError::Tool("failed to decode audio waveform".into()));
            }
            let sample_count = out.stdout.len() / 2;
            if sample_count == 0 {
                return Ok(vec![0.0; bin_count]);
            }
            let mut peaks = vec![0.0f32; bin_count];
            for (idx, chunk) in out.stdout.as_chunks::<2>().0.iter().enumerate() {
                let s = i16::from_le_bytes(*chunk).unsigned_abs() as f32 / 32768.0;
                let b = (idx * bin_count / sample_count).min(bin_count - 1);
                if s > peaks[b] {
                    peaks[b] = s;
                }
            }
            // Normalize against max peak so quiet speech is still legible
            let max_p = peaks.iter().copied().fold(0.0f32, f32::max);
            if max_p > 0.01 {
                for p in &mut peaks {
                    *p = (*p / max_p).clamp(0.0, 1.0);
                }
            }
            Ok(peaks)
        })
        .await
        .map_err(|e| DomainError::Tool(format!("waveform task join error: {e}")))?
    }
}
