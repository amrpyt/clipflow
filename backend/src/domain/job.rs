//! Bulk job state machine & progress events.

use serde::{Deserialize, Serialize};

use super::clip::QualityPreset;
use super::composition::CompositionDocument;
use super::template::SilenceConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobStage {
    Queued,
    Downloading,
    AnalyzingSilence,
    Rendering,
    Ready,
    Uploading,
    UploadUncertain,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkJob {
    pub id: String,
    pub url: String,
    pub title: String,
    pub start_sec: f64,
    pub end_sec: f64,
    pub quality: QualityPreset,
    pub template_id: Option<String>,
    /// Immutable composition revision captured at enqueue time (never altered by later template edits).
    #[serde(default)]
    pub composition_snapshot: Option<CompositionDocument>,
    /// Optional local video file path on disk (skips yt-dlp download; original file is NEVER deleted).
    #[serde(default)]
    pub local_source_path: Option<String>,
    /// Optional per-job silence removal override (works for both local and YouTube videos, with or without a template).
    #[serde(default)]
    pub silence_override: Option<SilenceConfig>,
    /// Optional target YouTube account ID pre-selected for publishing this clip.
    #[serde(default)]
    pub target_account_id: Option<String>,
    /// Optional dynamic Hook Intro ("تشاهدون في هذا الفيديو...") prepended with visual filter & flash transition.
    #[serde(default)]
    pub hook_intro: Option<super::hook_intro::HookIntroConfig>,
    /// Optional Auto-Publish configuration: automatically uploads to YouTube the moment rendering completes.
    #[serde(default)]
    pub auto_publish: Option<super::auth::PublishRequest>,
    pub stage: JobStage,
    pub progress: f32,
    pub status_message: String,
    pub raw_file_path: Option<String>,
    pub output_file_path: Option<String>,
    pub youtube_video_id: Option<String>,
    pub youtube_url: Option<String>,
    pub error: Option<String>,
    /// Requested steps that failed while the video was still produced. Blocks auto-publish.
    #[serde(default)]
    pub warnings: Vec<String>,
    /// Keep the clip as it is: source size, no template, no hook.
    #[serde(default)]
    pub download_only: bool,
    pub created_at: String,
}

/// Durable ownership record for one processing attempt. Paths outside the
/// private workspace are stored only as a configured output root and a
/// generated file name; cleanup reconstructs and validates them before use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobWorkspaceRecord {
    pub job_id: String,
    pub attempt_id: String,
    #[serde(default)]
    pub output_dir: Option<String>,
    #[serde(default)]
    pub final_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobProgressEvent {
    pub job_id: String,
    pub stage: JobStage,
    pub progress: f32,
    pub status_message: String,
    pub output_file_path: Option<String>,
    pub youtube_video_id: Option<String>,
    pub youtube_url: Option<String>,
    pub error: Option<String>,
    pub warnings: Vec<String>,
}
