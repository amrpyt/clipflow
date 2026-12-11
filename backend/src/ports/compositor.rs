use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use async_trait::async_trait;

use crate::domain::composition::CompositionDocument;
use crate::domain::edit_plan::EditPlan;
use crate::domain::error::AppResult;
use crate::domain::template::VideoTemplate;
use crate::ports::silence::KeptSegment;

/// Hardware encoder detected on this laptop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HwEncoder {
    Nvenc,
    Qsv,
    Amf,
    CpuX264,
}

impl HwEncoder {
    pub fn ffmpeg_codec(self) -> &'static str {
        match self {
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
            Self::Amf => "h264_amf",
            Self::CpuX264 => "libx264",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nvenc => "NVIDIA NVENC (GPU)",
            Self::Qsv => "Intel QuickSync (GPU)",
            Self::Amf => "AMD AMF (GPU)",
            Self::CpuX264 => "CPU libx264 (veryfast)",
        }
    }
}

pub struct RenderRequest {
    pub input_video: PathBuf,
    pub output_video: PathBuf,
    pub template: Option<VideoTemplate>,
    /// Optional v2 composition document (takes precedence over v1 `template`).
    pub composition: Option<CompositionDocument>,
    /// Map of `asset_id -> absolute local file path`.
    pub asset_paths: HashMap<String, PathBuf>,
    /// Kept non-silent segments (empty/None = keep full video).
    pub kept_segments: Option<Vec<KeptSegment>>,
    /// Optional microsecond edit plan (when present, drives exact trim + silence cuts).
    pub edit_plan: Option<EditPlan>,
}

#[async_trait]
pub trait VideoCompositorPort: Send + Sync {
    fn detected_encoder(&self) -> HwEncoder;

    /// Render a single preview PNG frame using the exact same visual template filtergraph.
    async fn render_preview_frame(
        &self,
        frame_png_path: &Path,
        template: &VideoTemplate,
        asset_paths: &HashMap<String, PathBuf>,
    ) -> AppResult<Vec<u8>>;

    /// Render an authoritative preview PNG frame for a v2 [`CompositionDocument`].
    async fn render_composition_preview(
        &self,
        frame_png_path: &Path,
        doc: &CompositionDocument,
        asset_paths: &HashMap<String, PathBuf>,
    ) -> AppResult<Vec<u8>>;

    /// Single-pass render: silence cut + scale + rounded corners + background + PNG logos.
    async fn render_single_pass(
        &self,
        req: RenderRequest,
        cancel: std::sync::Arc<AtomicBool>,
        on_progress: Box<dyn Fn(f32, String) + Send + Sync>,
    ) -> AppResult<PathBuf>;

    /// Extract normalized audio waveform peak buckets (`0.0..=1.0`) for timeline display.
    async fn extract_waveform_peaks(&self, media_path: &Path, bins: usize) -> AppResult<Vec<f32>>;
}
