//! Optional hook intro ("تشاهدون في هذا الفيديو...") prepended to a finished render.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::domain::composition::CompositionDocument;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::hook_intro::{HookIntroConfig, HookMoment};
use crate::ports::compositor::{RenderRequest, VideoCompositorPort};
use crate::ports::silence::KeptSegment;

use super::temp_file::TempFile;

const HOOK_SKIPPED: &str = "انترو الهوك فشل — الفيديو من غير هوك";
const HOOK_UNSTYLED: &str = "القالب ما اتطبقش على انترو الهوك";

pub(super) struct HookStep {
    pub config: HookIntroConfig,
    /// Template applied to the hook moments so they match the main video.
    pub composition: Option<CompositionDocument>,
    pub asset_paths: HashMap<String, PathBuf>,
    pub raw_path: PathBuf,
    pub rendered_path: PathBuf,
    pub render_dir: PathBuf,
    pub media_origin_us: i64,
    pub media_dur_us: i64,
}

/// Prepend the hook to `rendered_path` in place. A failure keeps the main video and is
/// returned as a user-facing warning, so the caller can hold back auto-publish.
pub(super) async fn apply(
    compositor: &Arc<dyn VideoCompositorPort>,
    step: HookStep,
    cancel: Arc<AtomicBool>,
) -> AppResult<Vec<String>> {
    let HookStep {
        mut config,
        composition,
        asset_paths,
        raw_path,
        rendered_path,
        render_dir,
        media_origin_us,
        media_dur_us,
    } = step;
    let tools = crate::adapters::tool_locator::ToolPaths::discover();
    let (Some(ffmpeg), Some(ffprobe)) = (tools.ffmpeg, tools.ffprobe) else {
        return Ok(vec![HOOK_SKIPPED.into()]);
    };
    let mut warnings = Vec::new();
    let origin_sec = media_origin_us as f64 / 1_000_000.0;
    let custom_audio = config
        .background_audio
        .asset_id
        .as_deref()
        .and_then(|id| asset_paths.get(id).cloned());

    // With a template, render the hook moments through the same compositor first
    // (without the main clip's timed captions) so the hook matches it 1:1.
    let mut hook_source = raw_path.clone();
    let mut hook_origin = origin_sec;
    let mut styled_cleanup = TempFile(None);

    if let Some(mut hook_composition) = composition {
        hook_composition.captions.enabled = false;
        let raw_dur_sec = media_dur_us as f64 / 1_000_000.0;
        let mut spans: Vec<(f64, f64)> = config
            .moments
            .iter()
            .filter_map(|m| {
                if m.start_sec < origin_sec || m.end_sec <= m.start_sec {
                    return None;
                }
                let start = m.start_sec - origin_sec;
                let end = (m.end_sec - origin_sec).min(raw_dur_sec);
                (end > start + 0.4).then_some((start, end))
            })
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));

        if !spans.is_empty() {
            let styled_path = render_dir.join("hook_templated.mp4");
            styled_cleanup = TempFile(Some(styled_path.clone()));
            let styled = compositor
                .render_single_pass(
                    RenderRequest {
                        input_video: raw_path,
                        output_video: styled_path,
                        template: None,
                        composition: Some(hook_composition),
                        asset_paths: asset_paths.clone(),
                        kept_segments: Some(
                            spans
                                .iter()
                                .map(|&(start_sec, end_sec)| KeptSegment { start_sec, end_sec })
                                .collect(),
                        ),
                        edit_plan: None,
                    },
                    cancel.clone(),
                    Box::new(|_, _| {}),
                )
                .await;
            match styled {
                Ok(path) => {
                    // Remap the moments contiguously onto the styled hook timeline.
                    let mut cursor = 0.0f64;
                    config.moments = spans
                        .iter()
                        .map(|&(start, end)| {
                            let length = (end - start).max(0.4);
                            let moment = HookMoment {
                                start_sec: cursor,
                                end_sec: cursor + length,
                                label: String::new(),
                            };
                            cursor += length;
                            moment
                        })
                        .collect();
                    hook_source = path;
                    hook_origin = 0.0;
                }
                Err(error) => {
                    tracing::warn!("hook template pre-render failed: {error}");
                    warnings.push(HOOK_UNSTYLED.into());
                }
            }
        }
    }

    let result = tokio::task::spawn_blocking(move || {
        crate::adapters::hook_compiler::render_hook_intro_and_prepend_with_audio(
            &ffmpeg,
            &ffprobe,
            &hook_source,
            hook_origin,
            &rendered_path,
            &config,
            custom_audio.as_deref(),
            &cancel,
        )
    })
    .await
    .map_err(|e| DomainError::Tool(format!("hook join error: {e}")))?;
    drop(styled_cleanup);
    if let Err(error) = result {
        tracing::warn!("hook intro skipped: {error}");
        warnings.push(HOOK_SKIPPED.into());
    }
    Ok(warnings)
}
