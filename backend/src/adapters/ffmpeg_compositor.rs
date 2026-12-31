//! Single-pass FFmpeg compositor with hardware-encoder probing and anti-aliased rounded-corner masks.

use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::adapters::process::{self, BoundedCommand};
use async_trait::async_trait;
use image::{GrayImage, Luma};
use std::time::Duration;

use crate::adapters::tool_locator::{ToolPaths, bg_command, find_tool};
use crate::domain::edit_plan::RationalFps;
use crate::domain::error::{AppResult, DomainError};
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
                tracing::info!("Detected GPU/CPU encoder: {}", detected.label());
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
            .ok_or_else(|| {
                DomainError::Tool("ffmpeg.exe not found yet — wait for first-run setup".into())
            })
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

/// Probe which H.264 hardware encoder actually works on this machine's GPU/drivers
/// using the exact runtime flags, so outdated drivers fall back cleanly at probe time.
fn probe_best_encoder(ffmpeg: &Path) -> HwEncoder {
    for enc in [HwEncoder::Nvenc, HwEncoder::Qsv, HwEncoder::Amf] {
        let mut cmd = bg_command(ffmpeg);
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=640x360:d=0.1:r=30",
            "-vf",
            "format=yuv420p",
        ]);
        apply_encoder_args(&mut cmd, enc);
        cmd.args(["-f", "null", "-"]);
        if cmd.bounded_output(10).is_ok_and(|o| o.status.success()) {
            return enc;
        }
    }
    HwEncoder::CpuX264
}

fn apply_encoder_args(cmd: &mut std::process::Command, encoder: HwEncoder) {
    cmd.args(["-c:v", encoder.ffmpeg_codec()]);
    match encoder {
        HwEncoder::Nvenc => {
            cmd.args(["-preset", "p4", "-cq", "22", "-b:v", "0"]);
        }
        HwEncoder::Qsv => {
            cmd.args(["-global_quality", "23", "-preset", "veryfast"]);
        }
        HwEncoder::Amf => {
            cmd.args(["-quality", "speed", "-qp_i", "22", "-qp_p", "22"]);
        }
        HwEncoder::CpuX264 => {
            cmd.args(["-preset", "veryfast", "-crf", "21"]);
        }
    }
}

/// Generate a crisp anti-aliased rounded-rectangle grayscale mask PNG (`255` inside, `0` outside).
pub fn generate_rounded_mask_png(
    width: u32,
    height: u32,
    radius_px: u32,
    out_path: &Path,
) -> AppResult<()> {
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
    pub loop_stream: bool,
    pub is_concat_demuxer: bool,
    pub framerate: Option<RationalFps>,
}

pub struct BuiltFiltergraph {
    pub extra_inputs: Vec<ExtraInput>,
    pub script: String,
    pub video_out_label: String,
    pub audio_out_label: Option<String>,
    pub temp_files: Vec<PathBuf>,
}

/// Parse an ffprobe FPS fraction such as `"60/1"` or `"30000/1001"`.
pub fn parse_fps_fraction(raw: &str) -> Option<RationalFps> {
    let s = raw.trim();
    let (num, den) = if let Some((n, d)) = s.split_once('/') {
        (n.trim().parse::<u32>().ok()?, d.trim().parse::<u32>().ok()?)
    } else {
        let fps = s.parse::<f64>().ok()?;
        if !fps.is_finite() || fps <= 0.0 {
            return None;
        }
        ((fps.clamp(10.0, 120.0) * 1000.0).round() as u32, 1000)
    };
    if num == 0 || den == 0 {
        return None;
    }
    let fps = num as f64 / den as f64;
    Some(if fps < 10.0 {
        RationalFps { num: 10, den: 1 }
    } else if fps > 120.0 {
        RationalFps { num: 120, den: 1 }
    } else {
        RationalFps { num, den }
    })
}

/// Build an FFmpeg `concat` demuxer manifest using `inpoint`/`outpoint` for O(1) constant-RAM audio cutting.
pub fn build_concat_audio_manifest(input_video: &Path, segs: &[KeptSegment]) -> String {
    let normalized = crate::adapters::tool_locator::ffmpeg_friendly_path(input_video);
    let escaped = normalized
        .to_string_lossy()
        .replace('\\', "/")
        .replace('\'', "'\\''");
    let mut out = String::with_capacity(segs.len() * 64);
    for s in segs {
        let start = s.start_sec.max(0.0);
        let end = s.end_sec.max(start + 0.01);
        out.push_str(&format!(
            "file '{escaped}'\ninpoint {start:.6}\noutpoint {end:.6}\n"
        ));
    }
    out
}

/// Neutral layout at the source's own size, for keeping a clip as it is.
pub fn source_sized_layout(
    input: &Path,
) -> AppResult<crate::domain::composition::CompositionDocument> {
    let (width, height) = crate::adapters::tool_locator::ToolPaths::discover()
        .ffprobe
        .and_then(|ffprobe| probe_video_dimensions(&ffprobe, input))
        .ok_or_else(|| DomainError::Tool("could not read the video size".into()))?;
    let even = |side: u32| side.clamp(128, 7680) & !1;
    let mut layout = crate::domain::composition::CompositionDocument::neutral();
    layout.canvas.width = even(width);
    layout.canvas.height = even(height);
    Ok(layout)
}

fn probe_video_dimensions(ffprobe: &Path, input: &Path) -> Option<(u32, u32)> {
    let clean_input = crate::adapters::tool_locator::ffmpeg_friendly_path(input);
    let out = bg_command(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0:s=x",
        ])
        .arg(&clean_input)
        .bounded_output(30)
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.contains('x'))?;
    let (w, h) = line.trim().split_once('x')?;
    let (w, h) = (w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?);
    (w >= 2 && h >= 2).then_some((w, h))
}

fn probe_video_fps(ffprobe: &Path, input: &Path) -> Option<RationalFps> {
    let clean_input = crate::adapters::tool_locator::ffmpeg_friendly_path(input);
    // Prefer `avg_frame_rate` so VFR phone/OBS clips with timebase r_frame_rate=1000/1 aren't inflated to 120fps.
    for entry in ["stream=avg_frame_rate", "stream=r_frame_rate"] {
        let Ok(out) = bg_command(ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                entry,
                "-of",
                "default=noprint_wrappers=1:nokey=1",
            ])
            .arg(&clean_input)
            .bounded_output(30)
        else {
            continue;
        };
        if let Some(fps) = parse_fps_fraction(&String::from_utf8_lossy(&out.stdout)) {
            return Some(fps);
        }
    }
    None
}

pub(super) struct TempFilesGuard(pub Vec<PathBuf>);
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
    source_fps: RationalFps,
    encoder: HwEncoder,
    expected_secs: f64,
    cancel: &Arc<AtomicBool>,
    on_progress: &(dyn Fn(f32, String) + Send + Sync),
) -> Result<(), (bool, String)> {
    let mut cmd = bg_command(ffmpeg);
    if let Some(work_dir) = script_path.parent() {
        cmd.current_dir(crate::adapters::tool_locator::ffmpeg_friendly_path(
            work_dir,
        ));
    }
    cmd.args([
        "-y",
        "-hide_banner",
        "-loglevel",
        "warning",
        "-progress",
        "pipe:1",
        "-i",
    ])
    .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(
        input_video,
    ));
    for inp in &built.extra_inputs {
        if inp.is_concat_demuxer {
            cmd.args(["-f", "concat", "-safe", "0"]);
        } else if inp.loop_stream {
            cmd.args(["-stream_loop", "-1"]);
        } else if inp.loop_video {
            let rate = inp.framerate.unwrap_or(source_fps);
            let fr = format!("{}/{}", rate.num, rate.den);
            cmd.args(["-loop", "1", "-framerate", &fr]);
        }
        cmd.arg("-i")
            .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(
                &inp.path,
            ));
    }
    crate::adapters::tool_locator::apply_filter_complex_script(&mut cmd, script_path);
    cmd.args(["-map", &built.video_out_label]);
    if let Some(a_lbl) = &built.audio_out_label {
        cmd.args(["-map", a_lbl]);
    }

    apply_encoder_args(&mut cmd, encoder);
    if built.audio_out_label.is_some() {
        cmd.args(["-c:a", "aac", "-b:a", "192k"]);
    }
    if expected_secs > 0.0 {
        cmd.args(["-t", &format!("{expected_secs:.6}")]);
    }
    cmd.args(["-movflags", "+faststart"])
        .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(
            output_video,
        ));
    let mut last_error = String::new();
    let mut progress = |stderr: bool, line: &str| {
        if stderr {
            if !line.trim().is_empty() {
                last_error = line.to_owned();
            }
        } else if let Some(us_str) = line.strip_prefix("out_time_us=")
            && let Ok(us) = us_str.trim().parse::<f64>()
        {
            let cur_s = us / 1_000_000.0;
            let pct = if expected_secs > 0.5 {
                (cur_s / expected_secs).clamp(0.0, 0.99) as f32
            } else {
                0.5
            };
            on_progress(
                pct,
                format!("جاري الرندر ({}) {:.1}s…", encoder.label(), cur_s),
            );
        }
    };
    let result = process::capture(
        &mut cmd,
        Duration::from_secs(6 * 3600),
        Some(cancel),
        64 * 1024 * 1024,
        Some(&mut progress),
    );
    if cancel.load(Ordering::Relaxed) {
        let _ = std::fs::remove_file(output_video);
        return Err((true, "Cancelled by user".into()));
    }
    let result = result.map_err(|e| (e.kind() == std::io::ErrorKind::TimedOut, e.to_string()))?;
    if !result.status.success() {
        return Err((
            false,
            if last_error.is_empty() {
                "ffmpeg render failed".into()
            } else {
                last_error
            },
        ));
    }
    Ok(())
}

#[async_trait]
impl VideoCompositorPort for FfmpegCompositor {
    fn detected_encoder(&self) -> HwEncoder {
        // Never block `/api/health` or startup on a synchronous GPU probe.
        self.encoder
            .read()
            .ok()
            .and_then(|g| *g)
            .unwrap_or(HwEncoder::CpuX264)
    }

    async fn render_preview_frame(
        &self,
        frame_png_path: &Path,
        template: &VideoTemplate,
        asset_paths: &HashMap<String, PathBuf>,
    ) -> AppResult<Vec<u8>> {
        let doc = crate::domain::composition::CompositionDocument::from_v1(template);
        self.render_composition_preview(frame_png_path, &doc, asset_paths)
            .await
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
            let work = crate::adapters::workspace::managed_tempdir(".tmp-preview-")?;
            let (src_w, src_h) = image::image_dimensions(&frame_path).unwrap_or((1920, 1080));
            let probe = crate::adapters::render_plan::SourceProbe {
                width: src_w,
                height: src_h,
                ..Default::default()
            };
            let built = crate::adapters::render_plan::compile_render_plan(
                &doc,
                &probe,
                None,
                &assets,
                true,
                None,
                work.path(),
            )?;
            let script_path = work.path().join("preview.ffscript");
            let mut paths = built.temp_files.clone();
            paths.push(script_path.clone());
            let _cleanup = TempFilesGuard(paths);
            std::fs::write(&script_path, &built.script)?;

            let mut cmd = bg_command(&ffmpeg);
            cmd.current_dir(crate::adapters::tool_locator::ffmpeg_friendly_path(
                work.path(),
            ));
            cmd.args(["-hide_banner", "-loglevel", "error", "-i"]).arg(
                crate::adapters::tool_locator::ffmpeg_friendly_path(&frame_path),
            );
            for inp in &built.extra_inputs {
                cmd.arg("-i")
                    .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(
                        &inp.path,
                    ));
            }
            crate::adapters::tool_locator::apply_filter_complex_script(&mut cmd, &script_path);
            cmd.args([
                "-map",
                &built.video_out_label,
                "-frames:v",
                "1",
                "-f",
                "image2pipe",
                "-c:v",
                "png",
                "-",
            ]);

            let out = cmd
                .bounded_output(60)
                .map_err(|e| DomainError::Tool(format!("ffmpeg preview failed: {e}")))?;
            if !out.status.success() || out.stdout.is_empty() {
                let err = String::from_utf8_lossy(&out.stderr);
                return Err(DomainError::Tool(format!(
                    "preview render failed: {}",
                    err.trim()
                )));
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
            // Cues are authored against the original source timeline. HLS downloads
            // may begin at a non-zero media origin; move them into the acquired file's
            // local timeline before the EditPlan maps them onto the rendered timeline.
            let caption_origin_us = req
                .edit_plan
                .as_ref()
                .map(|plan| plan.media_origin_us)
                .unwrap_or(0);
            let output_parent = req.output_video.parent().ok_or_else(|| {
                DomainError::InvalidInput("render output must have a parent directory".into())
            })?;
            std::fs::create_dir_all(output_parent)?;

            let mut doc = if let Some(c) = req.composition {
                c
            } else if let Some(t) = req.template {
                crate::domain::composition::CompositionDocument::from_v1(&t)
            } else {
                crate::domain::composition::CompositionDocument::neutral()
            };
            if caption_origin_us != 0 {
                doc.captions
                    .cues
                    .retain(|cue| cue.end_us > caption_origin_us);
                for cue in &mut doc.captions.cues {
                    cue.start_us = cue.start_us.saturating_sub(caption_origin_us).max(0);
                    cue.end_us = cue.end_us.saturating_sub(caption_origin_us);
                }
            }
            doc.validate()?;
            doc.verify_assets_present(&req.asset_paths)?;
            let work = tempfile::Builder::new()
                .prefix("clipflow-render-")
                .tempdir_in(output_parent)?;
            let partial_output = tempfile::Builder::new()
                .prefix(".clipflow-render-")
                .suffix(".mp4")
                .tempfile_in(output_parent)?
                .into_temp_path();

            // Detect real source FPS & audio presence via ffprobe so silent/video-only files never crash.
            let raw_fps = ffprobe
                .as_deref()
                .and_then(|fp| probe_video_fps(fp, &req.input_video))
                .unwrap_or_default();
            let has_audio = ffprobe
                .as_deref()
                .and_then(|fp| crate::adapters::tool_locator::probe_has_audio(fp, &req.input_video))
                .unwrap_or(true);
            let output_rate = if doc.canvas.fps_mode == "fixed" { doc.canvas.fixed_fps.unwrap_or(raw_fps) } else { raw_fps };
            let source_fps = output_rate.as_f64();
            let (src_w, src_h) = ffprobe
                .as_deref()
                .and_then(|fp| probe_video_dimensions(fp, &req.input_video))
                .unwrap_or((doc.canvas.width, doc.canvas.height));
            let probe = crate::adapters::render_plan::SourceProbe {
                width: src_w,
                height: src_h,
                fps: raw_fps,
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
            let audio_manifest = if has_audio
                && !doc.audio_policy.mute
                && let Some(segs) = effective_kept.as_deref()
                && !segs.is_empty()
            {
                let max_end_sec = segs.iter().map(|s| s.end_sec).fold(0.0f64, f64::max);
                let wav_path = work.path().join("audio.wav");
                extract_pcm_wav(&ffmpeg, &req.input_video, &wav_path, max_end_sec, &cancel)?;
                let p = work.path().join("audio.txt");
                std::fs::write(&p, build_concat_audio_manifest(&wav_path, segs))?;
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

            let built = crate::adapters::render_plan::compile_render_plan(
                &doc,
                &probe,
                effective_plan.as_ref(),
                &req.asset_paths,
                false,
                audio_manifest,
                work.path(),
            )?;
            let _cleanup_guard = TempFilesGuard(built.temp_files.clone());
            let script_path = work.path().join("render.ffscript");
            std::fs::write(&script_path, &built.script)?;

            match run_ffmpeg_encode(
                &ffmpeg,
                &req.input_video,
                &partial_output,
                &script_path,
                &built,
                output_rate,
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
                        &partial_output,
                        &script_path,
                        &built,
                        output_rate,
                        HwEncoder::CpuX264,
                        expected_secs,
                        &cancel,
                        &*on_progress,
                    )
                    .map_err(|(_, msg)| DomainError::Tool(msg))?;
                }
                Err((false, msg)) => return Err(DomainError::Tool(msg)),
            }

            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&partial_output)?
                .sync_all()?;
            partial_output
                .persist_noclobber(&req.output_video)
                .map_err(|e| DomainError::Storage(format!("could not atomically promote render output: {}", e.error)))?;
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
            let mut cmd = bg_command(&ffmpeg);
            cmd.args(["-v", "error"]);
            if media
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("m3u8"))
            {
                cmd.args(["-allowed_extensions", "ALL"]);
            }
            cmd.arg("-i")
                .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(&media))
                .args(["-vn", "-ac", "1", "-ar", "4000", "-f", "s16le", "-"]);
            let out = process::capture(
                &mut cmd,
                Duration::from_secs(3600),
                None,
                2 * 1024 * 1024 * 1024,
                None,
            )
            .map_err(|e| DomainError::Tool(format!("ffmpeg waveform failed: {e}")))?;
            if !out.status.success() {
                return Err(DomainError::Tool("failed to decode audio waveform".into()));
            }
            let sample_count = out.stdout.as_file().metadata()?.len() / 2;
            let mut peaks = vec![0.0f32; bin_count];
            if sample_count == 0 {
                return Ok(peaks);
            }
            let mut reader = BufReader::new(out.stdout.reopen()?);
            let mut buf = [0u8; 8192];
            let mut idx = 0u64;
            while idx < sample_count {
                let n = ((sample_count - idx).min((buf.len() / 2) as u64) * 2) as usize;
                reader.read_exact(&mut buf[..n])?;
                for chunk in buf[..n].as_chunks::<2>().0 {
                    let sample = i16::from_le_bytes(*chunk).unsigned_abs() as f32 / 32768.0;
                    let bin = ((idx * bin_count as u64) / sample_count) as usize;
                    peaks[bin] = peaks[bin].max(sample);
                    idx += 1;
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

/// Extract uncompressed 48kHz stereo PCM WAV for frame-accurate silence cuts.
///
/// Hardened against the common real-world Windows/YouTube failure modes:
/// - Strips Windows `\\?\` verbatim prefixes via `ffmpeg_friendly_path`
/// - Tolerates minor corrupted AAC packets (`-err_detect ignore_err`)
/// - Explicitly selects `-map 0:a:0` and enables `-rf64 auto` for >4GB long streams
/// - Retries without `first_pts=0` if an unusual stream rejects it
/// - Surfaces the actual FFmpeg stderr/OS error instead of hiding it
pub(crate) fn extract_pcm_wav(
    ffmpeg: &Path,
    input_video: &Path,
    wav_path: &Path,
    max_end_sec: f64,
    cancel: &AtomicBool,
) -> AppResult<()> {
    let input_arg = crate::adapters::tool_locator::ffmpeg_friendly_path(input_video);
    let output_arg = crate::adapters::tool_locator::ffmpeg_friendly_path(wav_path);
    // Normalize PTS to 0 before async resampling so HLS clips with non-zero container start_time
    // never pad minutes of digital silence before real speech.
    let filters = [
        "asetpts=PTS-STARTPTS,aresample=async=1",
        "aresample=async=1",
    ];
    let mut last_diag = String::new();

    for af in filters {
        if cancel.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(wav_path);
            return Err(DomainError::Tool("Cancelled by user".into()));
        }
        let mut wav_cmd = bg_command(ffmpeg);
        wav_cmd
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-err_detect",
                "ignore_err",
                "-i",
            ])
            .arg(&input_arg);
        if max_end_sec > 0.5 {
            wav_cmd.args(["-t", &format!("{:.3}", max_end_sec + 1.0)]);
        }
        wav_cmd
            .args([
                "-vn",
                "-map",
                "0:a:0",
                "-af",
                af,
                "-ac",
                "2",
                "-ar",
                "48000",
                "-c:a",
                "pcm_s16le",
                "-rf64",
                "auto",
            ])
            .arg(&output_arg);

        match process::output(
            &mut wav_cmd,
            Duration::from_secs(3600),
            Some(cancel),
            1024 * 1024,
        ) {
            Ok(out) if out.status.success() => {
                let len = std::fs::metadata(wav_path).map(|m| m.len()).unwrap_or(0);
                if len > 44 {
                    return Ok(());
                }
                last_diag = format!("output WAV was empty ({len} bytes)");
            }
            Ok(out) => {
                if cancel.load(Ordering::Relaxed) {
                    let _ = std::fs::remove_file(wav_path);
                    return Err(DomainError::Tool("Cancelled by user".into()));
                }
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let code = out
                    .status
                    .code()
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "terminated".into());
                last_diag = if stderr.is_empty() {
                    format!("ffmpeg exited with status {code}")
                } else {
                    format!("ffmpeg status {code}: {stderr}")
                };
            }
            Err(err) => {
                if cancel.load(Ordering::Relaxed) {
                    let _ = std::fs::remove_file(wav_path);
                    return Err(DomainError::Tool("Cancelled by user".into()));
                }
                last_diag = format!("process error: {err}");
            }
        }
        let _ = std::fs::remove_file(wav_path);
        tracing::warn!("PCM WAV extraction attempt ({af}) failed: {last_diag}");
    }

    Err(DomainError::Tool(format!(
        "PCM extraction failed ({last_diag}); refusing inaccurate compressed audio cuts"
    )))
}

#[cfg(test)]
mod pcm_extraction_tests {
    use super::*;

    #[test]
    fn concat_audio_manifest_strips_windows_verbatim_prefix() {
        let manifest = build_concat_audio_manifest(
            Path::new(r"\\?\C:\Users\Amr\Downloads\ClipFlow\audio.wav"),
            &[KeptSegment {
                start_sec: 1.0,
                end_sec: 3.5,
            }],
        );
        assert!(
            manifest.contains("file 'C:/Users/Amr/Downloads/ClipFlow/audio.wav'"),
            "unexpected manifest: {manifest}"
        );
        assert!(
            !manifest.contains("//?/"),
            "verbatim prefix leaked into concat manifest: {manifest}"
        );
    }

    #[test]
    fn filter_complex_script_uses_ffmpeg8_slash_syntax_and_strips_verbatim_prefix() {
        let mut cmd = std::process::Command::new("ffmpeg.exe");
        crate::adapters::tool_locator::apply_filter_complex_script(
            &mut cmd,
            Path::new(r"\\?\C:\Users\Amr\render.ffscript"),
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            vec!["-/filter_complex", r"C:\Users\Amr\render.ffscript"]
        );
    }

    #[test]
    fn extract_pcm_wav_surfaces_real_diagnostic_on_missing_input() {
        let Some(ffmpeg) = crate::adapters::tool_locator::find_tool("ffmpeg") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let err = extract_pcm_wav(
            &ffmpeg,
            &dir.path().join("does-not-exist.mp4"),
            &dir.path().join("audio.wav"),
            5.0,
            &cancel,
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("PCM extraction failed (") && err.contains("ffmpeg"),
            "expected real ffmpeg diagnostic in error, got: {err}"
        );
    }
}
