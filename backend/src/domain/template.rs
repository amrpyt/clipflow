//! Reusable visual + silence-cutting template models.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoOverlay {
    pub asset_id: String,
    /// Horizontal position in percentage of output canvas width (0..100).
    pub x_pct: f32,
    /// Vertical position in percentage of output canvas height (0..100).
    pub y_pct: f32,
    /// Logo width in percentage of output canvas width (2..60).
    pub width_pct: f32,
    /// Opacity (0.05..1.0).
    pub opacity: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum BackgroundSpec {
    SolidColor { hex: String },
    ImageAsset { asset_id: String },
    BlurredVideo { sigma: f32 },
}

impl Default for BackgroundSpec {
    fn default() -> Self {
        Self::SolidColor {
            hex: "#0f0f14".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameStyle {
    /// Video scale percentage inside canvas (50..100).
    pub scale_pct: f32,
    /// Corner radius in pixels at 1080p reference (0..120).
    pub corner_radius_px: u32,
    /// Target output width (default 1920).
    pub canvas_width: u32,
    /// Target output height (default 1080).
    pub canvas_height: u32,
}

impl Default for FrameStyle {
    fn default() -> Self {
        Self {
            scale_pct: 90.0,
            corner_radius_px: 28,
            canvas_width: 1920,
            canvas_height: 1080,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SilenceConfig {
    pub enabled: bool,
    /// Audio loudness threshold in dB (e.g. -28.0).
    pub threshold_db: f64,
    /// Padding before speech (seconds).
    pub margin_before: f64,
    /// Padding after speech (seconds).
    pub margin_after: f64,
    /// Minimum pause duration to cut (seconds).
    pub min_cut: f64,
    /// Minimum kept clip duration (seconds).
    pub min_clip: f64,
}

impl Default for SilenceConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_db: -28.0,
            margin_before: 0.12,
            margin_after: 0.18,
            min_cut: 0.22,
            min_clip: 0.10,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoTemplate {
    pub id: String,
    pub name: String,
    pub frame: FrameStyle,
    pub background: BackgroundSpec,
    pub logos: Vec<LogoOverlay>,
    pub silence: SilenceConfig,
    /// Auto-balance quiet callers & loud hosts via FFmpeg `dynaudnorm`.
    #[serde(default = "default_true")]
    pub normalize_audio: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaAsset {
    pub id: String,
    pub name: String,
    pub kind: String, // "logo" | "background"
    pub file_path: String,
    pub created_at: String,
}
