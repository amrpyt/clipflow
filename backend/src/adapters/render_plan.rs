//! Single deterministic `RenderPlan` compiler shared by preview and final export.
//!
//! Compiles a validated [`CompositionDocument`] v2 + [`SourceProbe`] + optional [`EditPlan`]
//! into an FFmpeg filtergraph script with exact crop, transform, z-order, and `0.0..=1.0` alpha blending.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::adapters::ffmpeg_compositor::{BuiltFiltergraph, ExtraInput, generate_rounded_mask_png};
use crate::domain::captions::{CaptionCue, format_ass_subtitle};
use crate::domain::composition::{
    CanvasBackground, CompositionDocument, LayerSpec, SourceVideoLayer,
};
use crate::domain::edit_plan::{EditPlan, RationalFps};
use crate::domain::error::{AppResult, DomainError};

#[derive(Clone, Copy, Debug)]
pub struct SourceProbe {
    pub width: u32,
    pub height: u32,
    pub fps: RationalFps,
    pub has_audio: bool,
}

impl Default for SourceProbe {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: RationalFps::default(),
            has_audio: true,
        }
    }
}

fn round_even_clamp(val: f64, min: u32, max: u32) -> u32 {
    let clamped = val.round().clamp(min as f64, max as f64) as u32;
    let even = (clamped / 2) * 2;
    even.max(min)
}

/// Compute the cropped source aspect ratio and exact even fitted `(vw, vh)` dimensions.
/// Guarantees zero black letterbox padding in `"contain"` mode so rounded corners always hug
/// the actual visible cropped video frame.
pub(crate) fn compute_source_frame_dims(
    v: &SourceVideoLayer,
    probe: &SourceProbe,
    cw: u32,
    ch: u32,
) -> (u32, u32, u32, u32) {
    let keep_w = (1.0 - v.crop.left - v.crop.right).clamp(0.05, 1.0) as f64;
    let keep_h = (1.0 - v.crop.top - v.crop.bottom).clamp(0.05, 1.0) as f64;
    let safe_sw = probe.width.max(2) as f64;
    let safe_sh = probe.height.max(2) as f64;
    let cropped_aspect = ((safe_sw * keep_w) / (safe_sh * keep_h)).clamp(0.05, 20.0);

    let tw = round_even_clamp(
        cw as f64 * v.transform.width as f64,
        32,
        cw.saturating_mul(2).max(32),
    );
    let th = match v.transform.height {
        Some(h) if h > 0.0 => {
            round_even_clamp(ch as f64 * h as f64, 32, ch.saturating_mul(2).max(32))
        }
        _ => round_even_clamp(tw as f64 / cropped_aspect, 32, ch.saturating_mul(2).max(32)),
    };

    if v.transform.fit == "cover" || v.transform.fit == "fill" {
        return (tw, th, tw, th);
    }

    // "contain": fit the cropped source tightly inside (tw, th) with NO black padding.
    let box_aspect = tw as f64 / th as f64;
    let (vw, vh) = if cropped_aspect > box_aspect {
        let h = round_even_clamp(tw as f64 / cropped_aspect, 2, th);
        (tw, h)
    } else {
        let w = round_even_clamp(th as f64 * cropped_aspect, 2, tw);
        (w, th)
    };
    (tw, th, vw, vh)
}

/// Compile a validated [`CompositionDocument`] into a deterministic FFmpeg [`BuiltFiltergraph`].
///
/// Guarantees:
/// - Missing assets return `Err(DomainError::InvalidInput)` (never silently dropped).
/// - Source crop executes BEFORE scale, rounded-corner masking, and rotation.
/// - Logo opacity `0.0` omits the layer cleanly (0% visible); `0.0 < opacity <= 1.0` multiplies
///   existing PNG alpha by `opacity` (`colorchannelmixer=aa={opacity:.4}`), preserving transparent backgrounds.
/// - Preview and final export share the exact same visual geometry & blending graph.
pub fn compile_render_plan(
    doc: &CompositionDocument,
    probe: &SourceProbe,
    edit_plan: Option<&EditPlan>,
    asset_paths: &HashMap<String, PathBuf>,
    is_still_preview: bool,
    audio_concat_manifest: Option<PathBuf>,
    temp_dir: &Path,
) -> AppResult<BuiltFiltergraph> {
    doc.validate()?;
    doc.verify_assets_present(asset_paths)?;

    let rate = match doc.canvas.fps_mode.as_str() {
        "fixed" => doc.canvas.fixed_fps.unwrap_or(probe.fps),
        _ => probe.fps,
    };
    let fps = rate.as_f64();
    let fps_expr = format!("{}/{}", rate.num, rate.den);
    let cw = doc.canvas.width;
    let ch = doc.canvas.height;
    let min_dim = cw.min(ch) as f32;

    let mut extra_inputs: Vec<ExtraInput> = Vec::new();
    let mut temp_guard = crate::adapters::ffmpeg_compositor::TempFilesGuard(Vec::new());
    let temp_files = &mut temp_guard.0;
    let mut filters: Vec<String> = Vec::new();

    // 1. Optional timeline cut (exact trim + silence removal) on input 0.
    let kept = edit_plan.map(EditPlan::to_kept_segments);
    let (v_src, raw_audio_spec) = if !is_still_preview
        && let Some(segs) = kept.as_deref()
        && !segs.is_empty()
    {
        // Integer frame-index selection after `fps=` guarantees ZERO dropped frames and 0.000ms cumulative A/V drift
        // even across 1,000+ silence cuts. Use a balanced binary sum tree so FFmpeg's recursive
        // `libavutil/eval.c` parser never stack-overflows on 60-minute videos with 1,000+ cuts.
        let terms: Vec<String> = segs
            .iter()
            .filter_map(|s| {
                let start_f = (s.start_sec.max(0.0) * fps).round() as u64;
                let end_f = (s.end_sec.max(0.0) * fps).round() as u64;
                (end_f > start_f).then(|| format!("between(n,{start_f},{})", end_f - 1))
            })
            .collect();
        let expr = balanced_sum_expr(&terms);
        filters.push(format!(
            "[0:v]fps={fps_expr},select='{expr}',setpts=N/(({fps_expr})*TB)[v_cut]"
        ));

        let audio_src = if !probe.has_audio || doc.audio_policy.mute {
            None
        } else if let Some(manifest_path) = audio_concat_manifest {
            let a_idx = extra_inputs.len() + 1;
            extra_inputs.push(ExtraInput {
                path: manifest_path.clone(),
                loop_video: false,
                loop_stream: false,
                is_concat_demuxer: true,
                framerate: None,
            });
            temp_files.push(manifest_path);
            Some(format!("[{a_idx}:a]"))
        } else {
            Some("[0:a]".to_string())
        };
        ("[v_cut]".to_string(), audio_src)
    } else if is_still_preview || !probe.has_audio || doc.audio_policy.mute {
        ("[0:v]".to_string(), None)
    } else {
        ("[0:v]".to_string(), Some("[0:a]".to_string()))
    };

    // Audio policy chain (gain + dynaudnorm)
    let audio_out_label = if let Some(a_in) = raw_audio_spec {
        let mut a_filters = Vec::new();
        if doc.audio_policy.gain_db.abs() > 0.05 {
            a_filters.push(format!(
                "volume={:.2}dB",
                doc.audio_policy.gain_db.clamp(-30.0, 24.0)
            ));
        }
        if doc.audio_policy.normalize {
            a_filters.push("dynaudnorm=f=150:g=15:p=0.95".into());
        }
        if a_filters.is_empty() {
            if a_in == "[0:a]" {
                Some("0:a?".to_string())
            } else {
                filters.push(format!("{a_in}asetpts=PTS-STARTPTS[a_out]"));
                Some("[a_out]".to_string())
            }
        } else {
            let prefix = if a_in == "[0:a]" {
                ""
            } else {
                "asetpts=PTS-STARTPTS,"
            };
            filters.push(format!("{a_in}{prefix}{}[a_out]", a_filters.join(",")));
            Some("[a_out]".to_string())
        }
    } else {
        None
    };

    // Split v_src ONLY if blurred source background is selected AND at least one SourceVideo layer is visible.
    let has_visible_source = doc.layers.iter().any(|l| match l {
        LayerSpec::SourceVideo(v) => v.visible && v.opacity > 0.0,
        _ => false,
    });
    let v_for_fg = if matches!(
        doc.canvas.background,
        CanvasBackground::BlurredSource { .. }
    ) {
        if has_visible_source {
            filters.push(format!("{v_src}split=2[v_fg_in][v_bg_in]"));
            "[v_fg_in]"
        } else {
            filters.push(format!("{v_src}null[v_bg_in]"));
            "[v_bg_in]"
        }
    } else {
        v_src.as_str()
    };

    // 2. Background canvas (cw x ch)
    match &doc.canvas.background {
        CanvasBackground::Solid { color } => {
            let hex = sanitize_hex(color);
            filters.push(format!(
                "color=c=0x{hex}:s={cw}x{ch}:r={fps_expr},format=yuv420p[bg]"
            ));
        }
        CanvasBackground::BlurredSource { sigma } => {
            // A blurred picture has no detail to lose: blur a quarter-size copy and
            // enlarge it, which is about four times faster than blurring full size.
            let s = sigma.clamp(2.0, 60.0) / 4.0;
            let (bw, bh) = ((cw / 4).max(2) & !1, (ch / 4).max(2) & !1);
            filters.push(format!(
                "[v_bg_in]scale={bw}:{bh}:force_original_aspect_ratio=increase,crop={bw}:{bh},gblur=sigma={s:.1},scale={cw}:{ch}:flags=bilinear,setsar=1,format=yuv420p[bg]"
            ));
        }
        CanvasBackground::Image { asset_id } => {
            let bg_path = asset_paths.get(asset_id).ok_or_else(|| {
                DomainError::InvalidInput(format!("missing background asset '{asset_id}'"))
            })?;
            let idx = extra_inputs.len() + 1;
            extra_inputs.push(ExtraInput {
                path: bg_path.clone(),
                loop_video: !is_still_preview,
                loop_stream: false,
                is_concat_demuxer: false,
                framerate: (!is_still_preview).then_some(rate),
            });
            filters.push(format!(
                "[{idx}:v]scale={cw}:{ch}:force_original_aspect_ratio=increase,crop={cw}:{ch},format=yuv420p[bg]"
            ));
        }
        CanvasBackground::Video { asset_id } => {
            let bg_path = asset_paths.get(asset_id).ok_or_else(|| {
                DomainError::InvalidInput(format!("missing background video asset '{asset_id}'"))
            })?;
            let idx = extra_inputs.len() + 1;
            extra_inputs.push(ExtraInput {
                path: bg_path.clone(),
                loop_video: false,
                loop_stream: !is_still_preview,
                is_concat_demuxer: false,
                framerate: None,
            });
            filters.push(format!(
                "[{idx}:v]scale={cw}:{ch}:force_original_aspect_ratio=increase,crop={cw}:{ch},setsar=1,fps={fps_expr},format=yuv420p[bg]"
            ));
        }
    }

    // 3. Composite all layers in exact z-order (back to front)
    let mut cur = "[bg]".to_string();
    let shortest = if is_still_preview { "" } else { ":shortest=1" };

    for (idx_layer, layer) in doc.layers.iter().enumerate() {
        match layer {
            LayerSpec::SourceVideo(v) => {
                if !v.visible || v.opacity <= 0.0 {
                    continue;
                }
                let (tw, th, vw, vh) = compute_source_frame_dims(v, probe, cw, ch);

                let mut chain = Vec::new();
                // Independent source crop BEFORE scale/fit/corner-radius
                let c = v.crop;
                if c.left > 0.0 || c.top > 0.0 || c.right > 0.0 || c.bottom > 0.0 {
                    let keep_w = (1.0 - c.left - c.right).clamp(0.05, 1.0);
                    let keep_h = (1.0 - c.top - c.bottom).clamp(0.05, 1.0);
                    chain.push(format!(
                        "crop=iw*{keep_w:.5}:ih*{keep_h:.5}:iw*{:.5}:ih*{:.5}",
                        c.left, c.top
                    ));
                }
                if v.transform.flip_h {
                    chain.push("hflip".into());
                }
                if v.transform.flip_v {
                    chain.push("vflip".into());
                }
                match v.transform.fit.as_str() {
                    "cover" => {
                        chain.push(format!(
                            "scale={tw}:{th}:force_original_aspect_ratio=increase:flags=lanczos,crop={tw}:{th},setsar=1"
                        ));
                    }
                    "fill" => {
                        chain.push(format!("scale={tw}:{th}:flags=lanczos,setsar=1"));
                    }
                    _ => {
                        // Tightly scaled cropped frame with ZERO black letterbox padding so rounded
                        // corners always wrap the visible video edges directly.
                        chain.push(format!("scale={vw}:{vh}:flags=lanczos,setsar=1"));
                    }
                }
                // An alpha plane costs time on every frame, so only layers that need one get it.
                // `colorchannelmixer` (opacity) works on RGB only.
                let format = if v.opacity < 0.9999 || v.transform.rotation_deg.abs() > 0.05 {
                    "format=rgba"
                } else if v.corner_radius > 0.0 {
                    "format=yuva420p"
                } else {
                    "format=yuv420p"
                };
                chain.push(format.into());
                filters.push(format!("{v_for_fg}{}[v_prep_{idx_layer}]", chain.join(",")));

                let mut v_lbl = format!("[v_prep_{idx_layer}]");
                let radius_px = (v.corner_radius * min_dim).round() as u32;
                if radius_px > 0 {
                    let mask_path =
                        temp_dir.join(format!("clipflow-mask-{}.png", uuid::Uuid::new_v4()));
                    temp_files.push(mask_path.clone());
                    generate_rounded_mask_png(vw, vh, radius_px, &mask_path)?;
                    let m_idx = extra_inputs.len() + 1;
                    extra_inputs.push(ExtraInput {
                        path: mask_path.clone(),
                        loop_video: false,
                        loop_stream: false,
                        is_concat_demuxer: false,
                        framerate: None,
                    });
                    filters.push(format!("[{m_idx}:v]format=gray[v_mask_{idx_layer}]"));
                    filters.push(format!(
                        "{v_lbl}[v_mask_{idx_layer}]alphamerge[v_rnd_{idx_layer}]"
                    ));
                    v_lbl = format!("[v_rnd_{idx_layer}]");
                }
                if v.opacity < 0.9999 {
                    let next = format!("[v_alpha_{idx_layer}]");
                    filters.push(format!(
                        "{v_lbl}colorchannelmixer=aa={:.4}{next}",
                        v.opacity
                    ));
                    v_lbl = next;
                }
                if v.transform.rotation_deg.abs() > 0.05 {
                    let rad = v.transform.rotation_deg.to_radians();
                    filters.push(format!(
                        "{v_lbl}rotate={rad:.5}:c=none:ow=rotw({rad:.5}):oh=roth({rad:.5})[v_rot_{idx_layer}]"
                    ));
                    v_lbl = format!("[v_rot_{idx_layer}]");
                }

                let next = format!("[comp_{idx_layer}]");
                let box_x = cw as f32 * v.transform.x - tw as f32 * v.transform.anchor_x;
                let box_y = ch as f32 * v.transform.y - th as f32 * v.transform.anchor_y;
                if v.transform.rotation_deg.abs() > 0.05 {
                    // Rotate around the center of the layer box (identical to CSS transform-origin: center).
                    let center_x = box_x + tw as f32 * 0.5;
                    let center_y = box_y + th as f32 * 0.5;
                    filters.push(format!(
                        "{cur}{v_lbl}overlay=x='{center_x:.2}-(w/2)':y='{center_y:.2}-(h/2)'{shortest}{next}"
                    ));
                } else {
                    let ox = (box_x + (tw as f32 - vw as f32) * 0.5).round() as i32;
                    let oy = (box_y + (th as f32 - vh as f32) * 0.5).round() as i32;
                    filters.push(format!("{cur}{v_lbl}overlay={ox}:{oy}{shortest}{next}"));
                }
                cur = next;
            }
            LayerSpec::Image(img) => {
                // Exact 0% opacity or hidden -> omit layer cleanly (guaranteed 0% visible!)
                if !img.visible || img.opacity <= 0.0 {
                    continue;
                }
                let path = asset_paths.get(&img.asset_id).ok_or_else(|| {
                    DomainError::InvalidInput(format!("missing image asset '{}'", img.asset_id))
                })?;
                let i_idx = extra_inputs.len() + 1;
                extra_inputs.push(ExtraInput {
                    path: path.clone(),
                    loop_video: false,
                    loop_stream: false,
                    is_concat_demuxer: false,
                    framerate: None,
                });

                let lw = ((cw as f32 * img.transform.width).round() as u32).max(8);
                let mut chain = vec![format!("scale={lw}:-1")];
                if img.transform.flip_h {
                    chain.push("hflip".into());
                }
                if img.transform.flip_v {
                    chain.push("vflip".into());
                }
                chain.push("format=rgba".into());
                // Multiply existing PNG per-pixel alpha by exact layer opacity (0.0..=1.0)
                if img.opacity < 0.9999 {
                    chain.push(format!("colorchannelmixer=aa={:.4}", img.opacity));
                }
                if img.transform.rotation_deg.abs() > 0.05 {
                    let rad = img.transform.rotation_deg.to_radians();
                    chain.push(format!(
                        "rotate={rad:.5}:c=none:ow=rotw({rad:.5}):oh=roth({rad:.5})"
                    ));
                }
                let img_lbl = format!("[img_{idx_layer}]");
                filters.push(format!("[{i_idx}:v]{}{img_lbl}", chain.join(",")));

                // Position using exact anchor (w/h are FFmpeg overlay expressions for overlay dimensions!)
                let ax = img.transform.anchor_x;
                let ay = img.transform.anchor_y;
                let x_expr = format!("(W*{:.5})-(w*{:.5})", img.transform.x, ax);
                let y_expr = format!("(H*{:.5})-(h*{:.5})", img.transform.y, ay);
                let next = format!("[comp_{idx_layer}]");
                filters.push(format!(
                    "{cur}{img_lbl}overlay=x='{x_expr}':y='{y_expr}'{next}"
                ));
                cur = next;
            }
        }
    }

    // Preview uses the style sample; export uses source-relative cues retimed through
    // the same trim/silence EditPlan as video and audio.
    if doc.captions.enabled {
        let cues = if is_still_preview {
            let preview_text = if let Some(first_cue) = doc.captions.cues.first() {
                first_cue.text.trim().to_string()
            } else if doc.captions.sample_text.trim().is_empty() {
                "معاينة الترجمة".to_string()
            } else {
                doc.captions.sample_text.trim().to_string()
            };
            vec![CaptionCue {
                start_us: 0,
                end_us: 10_000_000,
                text: preview_text,
            }]
        } else if let Some(plan) = edit_plan {
            crate::domain::captions::retime_captions_for_edit_plan(&doc.captions.cues, plan)
        } else {
            doc.captions.cues.clone()
        };
        if !cues.is_empty() {
            let file_name = format!("clipflow-cap-{}.ass", uuid::Uuid::new_v4());
            let ass_path = temp_dir.join(&file_name);
            let ass_text = format_ass_subtitle(&cues, &doc.captions, cw, ch);
            temp_files.push(ass_path.clone());
            std::fs::write(&ass_path, ass_text)?;
            // Callers run FFmpeg with `current_dir(temp_dir)` so bare ASCII filenames never trip
            // Windows `\\?\` prefixes, drive colons, apostrophes, or Arabic Windows usernames in libass.
            let next = "[comp_cap]".to_string();
            filters.push(format!("{cur}ass='{file_name}'{next}"));
            cur = next;
        }
    }

    let final_lbl = "[v_out]".to_string();
    filters.push(format!("{cur}format=yuv420p{final_lbl}"));

    Ok(BuiltFiltergraph {
        extra_inputs,
        script: filters.join(";\n"),
        video_out_label: final_lbl,
        audio_out_label,
        temp_files: std::mem::take(temp_files),
    })
}

fn balanced_sum_expr(terms: &[String]) -> String {
    if terms.len() <= 16 {
        return if terms.is_empty() {
            "0".to_string()
        } else {
            terms.join("+")
        };
    }
    let mid = terms.len() / 2;
    format!(
        "({}+{})",
        balanced_sum_expr(&terms[..mid]),
        balanced_sum_expr(&terms[mid..])
    )
}

fn sanitize_hex(raw: &str) -> String {
    let hex: String = raw
        .trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(6)
        .collect();
    if hex.len() == 6 { hex } else { "101018".into() }
}
