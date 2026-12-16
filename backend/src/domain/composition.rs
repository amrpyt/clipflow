//! Versioned `CompositionDocument` v2, validation, lossless v1 migration, and channel bindings.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::domain::captions::CaptionStyle;
use crate::domain::edit_plan::RationalFps;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::template::{BackgroundSpec, SilenceConfig, VideoTemplate};

pub const CURRENT_SCHEMA_VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CanvasBackground {
    Solid { color: String },
    Image { asset_id: String },
    Video { asset_id: String },
    BlurredSource { sigma: f32 },
}

impl Default for CanvasBackground {
    fn default() -> Self {
        Self::Solid {
            color: "#101018".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasSpec {
    pub width: u32,
    pub height: u32,
    /// `"source"` | `"fixed"`
    #[serde(default = "default_fps_mode")]
    pub fps_mode: String,
    #[serde(default)]
    pub fixed_fps: Option<RationalFps>,
    #[serde(default)]
    pub background: CanvasBackground,
}

fn default_fps_mode() -> String {
    "source".into()
}

impl Default for CanvasSpec {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps_mode: "source".into(),
            fixed_fps: None,
            background: CanvasBackground::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CropRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerTransform {
    /// Normalized canvas X (0.0..1.0) of the anchor point.
    pub x: f32,
    /// Normalized canvas Y (0.0..1.0) of the anchor point.
    pub y: f32,
    /// Normalized width relative to canvas width (0.01..2.0).
    pub width: f32,
    /// Optional normalized height relative to canvas height (derived from aspect when None).
    #[serde(default)]
    pub height: Option<f32>,
    /// Anchor point inside layer (0.0 = left/top, 0.5 = center, 1.0 = right/bottom).
    #[serde(default = "default_half")]
    pub anchor_x: f32,
    #[serde(default = "default_half")]
    pub anchor_y: f32,
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default)]
    pub flip_h: bool,
    #[serde(default)]
    pub flip_v: bool,
    /// `"contain"` | `"cover"` | `"fill"`
    #[serde(default = "default_fit")]
    pub fit: String,
}

fn default_half() -> f32 {
    0.5
}
fn default_fit() -> String {
    "contain".into()
}
fn default_true() -> bool {
    true
}
fn default_one() -> f32 {
    1.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BorderStyle {
    pub width_px: u32,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceVideoLayer {
    pub id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub crop: CropRect,
    pub transform: LayerTransform,
    #[serde(default = "default_one")]
    pub opacity: f32,
    /// Corner radius normalized to `min(canvas.width, canvas.height)` (0.0..0.5).
    #[serde(default)]
    pub corner_radius: f32,
    #[serde(default)]
    pub border: Option<BorderStyle>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageLayer {
    pub id: String,
    /// Immutable asset ID (UUID or 64-hex SHA-256).
    pub asset_id: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default)]
    pub locked: bool,
    pub transform: LayerTransform,
    /// Canonical opacity in `0.0..=1.0` (`0.0` = invisible, `0.5` = exact 50%, `1.0` = fully opaque).
    #[serde(default = "default_one")]
    pub opacity: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LayerSpec {
    SourceVideo(SourceVideoLayer),
    Image(ImageLayer),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioPolicy {
    #[serde(default = "default_true")]
    pub normalize: bool,
    #[serde(default)]
    pub gain_db: f32,
    #[serde(default)]
    pub mute: bool,
}

impl Default for AudioPolicy {
    fn default() -> Self {
        Self {
            normalize: true,
            gain_db: 0.0,
            mute: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportPolicy {
    #[serde(default = "default_codec")]
    pub codec: String,
    #[serde(default = "default_res_mode")]
    pub resolution_mode: String,
    #[serde(default)]
    pub allow_upscale: bool,
    #[serde(default = "default_quality_mode")]
    pub quality_mode: String,
}

fn default_codec() -> String {
    "h264".into()
}
fn default_res_mode() -> String {
    "canvas".into()
}
fn default_quality_mode() -> String {
    "balanced".into()
}

impl Default for ExportPolicy {
    fn default() -> Self {
        Self {
            codec: "h264".into(),
            resolution_mode: "canvas".into(),
            allow_upscale: false,
            quality_mode: "balanced".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompositionDocument {
    pub schema_version: u32,
    pub template_id: String,
    pub revision_id: String,
    pub name: String,
    pub canvas: CanvasSpec,
    pub layers: Vec<LayerSpec>,
    #[serde(default)]
    pub audio_policy: AudioPolicy,
    #[serde(default)]
    pub silence: SilenceConfig,
    #[serde(default)]
    pub export_policy: ExportPolicy,
    #[serde(default)]
    pub captions: CaptionStyle,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelBinding {
    pub channel_key: String,
    pub template_id: String,
    pub updated_at: String,
}

impl CompositionDocument {
    /// Strict validation of schema version, even canvas dimensions, crop bounds, opacity `0.0..=1.0`,
    /// and required `sourceVideo` layer.
    pub fn validate(&self) -> AppResult<()> {
        if self.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(DomainError::InvalidInput(format!(
                "unsupported composition schemaVersion {} (expected {})",
                self.schema_version, CURRENT_SCHEMA_VERSION
            )));
        }
        if self.canvas.width < 128
            || self.canvas.height < 128
            || self.canvas.width > 7680
            || self.canvas.height > 7680
            || !self.canvas.width.is_multiple_of(2)
            || !self.canvas.height.is_multiple_of(2)
        {
            return Err(DomainError::InvalidInput(format!(
                "canvas dimensions must be even and between 128..=7680, got {}x{}",
                self.canvas.width, self.canvas.height
            )));
        }
        match self.canvas.fps_mode.as_str() {
            "source" => {}
            "fixed" => {
                let fps = self.canvas.fixed_fps.ok_or_else(|| {
                    DomainError::InvalidInput("fixed fpsMode requires fixedFps".into())
                })?;
                if fps.num == 0
                    || fps.den == 0
                    || (fps.num as u64) < 10 * (fps.den as u64)
                    || (fps.num as u64) > 120 * (fps.den as u64)
                {
                    return Err(DomainError::InvalidInput(
                        "fixedFps must be a positive rational frame rate between 10 and 120".into(),
                    ));
                }
            }
            _ => return Err(DomainError::InvalidInput("unsupported fpsMode".into())),
        }
        let mut source_count = 0usize;
        for layer in &self.layers {
            match layer {
                LayerSpec::SourceVideo(v) => {
                    source_count += 1;
                    validate_opacity(v.opacity, &v.id)?;
                    validate_transform(&v.transform, &v.id)?;
                    let c = v.crop;
                    if !c.left.is_finite()
                        || !c.top.is_finite()
                        || !c.right.is_finite()
                        || !c.bottom.is_finite()
                        || c.left < 0.0
                        || c.top < 0.0
                        || c.right < 0.0
                        || c.bottom < 0.0
                        || (c.left + c.right) >= 0.95
                        || (c.top + c.bottom) >= 0.95
                    {
                        return Err(DomainError::InvalidInput(format!(
                            "invalid crop bounds on layer {}",
                            v.id
                        )));
                    }
                    if !v.corner_radius.is_finite()
                        || v.corner_radius < 0.0
                        || v.corner_radius > 0.5
                    {
                        return Err(DomainError::InvalidInput(format!(
                            "invalid cornerRadius on layer {}",
                            v.id
                        )));
                    }
                }
                LayerSpec::Image(img) => {
                    validate_opacity(img.opacity, &img.id)?;
                    validate_transform(&img.transform, &img.id)?;
                    validate_asset_id(&img.asset_id)?;
                }
            }
        }
        if source_count != 1 {
            return Err(DomainError::InvalidInput(format!(
                "composition must have exactly 1 sourceVideo layer, found {source_count}"
            )));
        }
        if let CanvasBackground::Image { asset_id } | CanvasBackground::Video { asset_id } =
            &self.canvas.background
        {
            validate_asset_id(asset_id)?;
        }
        crate::domain::captions::validate_caption_cues(&self.captions.cues)
            .map_err(DomainError::InvalidInput)?;
        Ok(())
    }

    /// Return all asset IDs referenced by this composition (background + image layers).
    pub fn referenced_asset_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        if let CanvasBackground::Image { asset_id } | CanvasBackground::Video { asset_id } =
            &self.canvas.background
            && !asset_id.is_empty()
        {
            ids.push(asset_id.clone());
        }
        for l in &self.layers {
            if let LayerSpec::Image(img) = l
                && !img.asset_id.is_empty()
            {
                ids.push(img.asset_id.clone());
            }
        }
        ids
    }

    /// Lossless migration from v1 [`VideoTemplate`] preserving exact scale, corner radius,
    /// top-left logo anchor (`0.0, 0.0`), opacity, and silence config.
    pub fn from_v1(v1: &VideoTemplate) -> Self {
        let cw = (v1.frame.canvas_width.max(320) / 2) * 2;
        let ch = (v1.frame.canvas_height.max(180) / 2) * 2;
        let min_dim = cw.min(ch) as f32;
        let scale = (v1.frame.scale_pct / 100.0).clamp(0.5, 1.0);
        let corner_radius = (v1.frame.corner_radius_px as f32 / min_dim).clamp(0.0, 0.5);

        let background = match &v1.background {
            BackgroundSpec::SolidColor { hex } => CanvasBackground::Solid { color: hex.clone() },
            BackgroundSpec::ImageAsset { asset_id } => CanvasBackground::Image {
                asset_id: asset_id.clone(),
            },
            BackgroundSpec::BlurredVideo { sigma } => {
                CanvasBackground::BlurredSource { sigma: *sigma }
            }
        };

        let mut layers = vec![LayerSpec::SourceVideo(SourceVideoLayer {
            id: "main".into(),
            visible: true,
            locked: false,
            crop: CropRect::default(),
            transform: LayerTransform {
                x: 0.5,
                y: 0.5,
                width: scale,
                height: Some(scale),
                anchor_x: 0.5,
                anchor_y: 0.5,
                rotation_deg: 0.0,
                flip_h: false,
                flip_v: false,
                fit: "contain".into(),
            },
            opacity: 1.0,
            corner_radius,
            border: None,
        })];

        for (i, logo) in v1.logos.iter().enumerate() {
            layers.push(LayerSpec::Image(ImageLayer {
                id: format!("logo_{i}"),
                asset_id: logo.asset_id.clone(),
                visible: true,
                locked: false,
                transform: LayerTransform {
                    x: (logo.x_pct / 100.0).clamp(0.0, 1.0),
                    y: (logo.y_pct / 100.0).clamp(0.0, 1.0),
                    width: (logo.width_pct / 100.0).clamp(0.02, 0.8),
                    height: None,
                    // v1 LogoOverlay coordinates were top-left percentages
                    anchor_x: 0.0,
                    anchor_y: 0.0,
                    rotation_deg: 0.0,
                    flip_h: false,
                    flip_v: false,
                    fit: "contain".into(),
                },
                opacity: logo.opacity.clamp(0.0, 1.0),
            }));
        }

        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            template_id: v1.id.clone(),
            revision_id: uuid::Uuid::new_v4().to_string(),
            name: v1.name.clone(),
            canvas: CanvasSpec {
                width: cw,
                height: ch,
                fps_mode: "source".into(),
                fixed_fps: None,
                background,
            },
            layers,
            audio_policy: AudioPolicy {
                normalize: v1.normalize_audio,
                gain_db: 0.0,
                mute: false,
            },
            silence: v1.silence.clone(),
            export_policy: ExportPolicy::default(),
            captions: CaptionStyle::default(),
            created_at: v1.created_at.clone(),
        }
    }

    /// Create a neutral full-frame composition (used when no visual template is bound).
    pub fn neutral() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            template_id: "neutral".into(),
            revision_id: "neutral".into(),
            name: "Neutral".into(),
            canvas: CanvasSpec::default(),
            layers: vec![LayerSpec::SourceVideo(SourceVideoLayer {
                id: "main".into(),
                visible: true,
                locked: false,
                crop: CropRect::default(),
                transform: LayerTransform {
                    x: 0.5,
                    y: 0.5,
                    width: 1.0,
                    height: Some(1.0),
                    anchor_x: 0.5,
                    anchor_y: 0.5,
                    rotation_deg: 0.0,
                    flip_h: false,
                    flip_v: false,
                    fit: "contain".into(),
                },
                opacity: 1.0,
                corner_radius: 0.0,
                border: None,
            })],
            audio_policy: AudioPolicy::default(),
            silence: SilenceConfig::default(),
            export_policy: ExportPolicy::default(),
            captions: CaptionStyle::default(),
            created_at: String::new(),
        }
    }

    /// Validate that every referenced asset ID exists in `asset_paths`.
    pub fn verify_assets_present(
        &self,
        asset_paths: &HashMap<String, std::path::PathBuf>,
    ) -> AppResult<()> {
        for id in self.referenced_asset_ids() {
            match asset_paths.get(&id) {
                Some(p) if p.exists() => {}
                _ => {
                    return Err(DomainError::InvalidInput(format!(
                        "referenced media asset '{id}' is missing on disk"
                    )));
                }
            }
        }
        Ok(())
    }
}

fn validate_opacity(op: f32, layer_id: &str) -> AppResult<()> {
    if !op.is_finite() || !(0.0..=1.0).contains(&op) {
        return Err(DomainError::InvalidInput(format!(
            "opacity on layer '{layer_id}' must be in 0.0..=1.0, got {op}"
        )));
    }
    Ok(())
}

fn validate_transform(t: &LayerTransform, layer_id: &str) -> AppResult<()> {
    if !t.x.is_finite()
        || !t.y.is_finite()
        || !t.width.is_finite()
        || t.width < 0.01
        || t.width > 2.5
        || !t.anchor_x.is_finite()
        || !t.anchor_y.is_finite()
        || !t.rotation_deg.is_finite()
    {
        return Err(DomainError::InvalidInput(format!(
            "invalid transform on layer '{layer_id}'"
        )));
    }
    Ok(())
}

/// Reject raw filesystem paths or path traversal strings as asset IDs.
pub fn validate_asset_id(id: &str) -> AppResult<()> {
    let s = id.trim();
    if s.is_empty()
        || s.contains('/')
        || s.contains('\\')
        || s.contains("..")
        || s.contains(':')
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(DomainError::InvalidInput(format!(
            "invalid asset identifier '{id}'"
        )));
    }
    Ok(())
}
