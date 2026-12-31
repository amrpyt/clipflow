use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use async_trait::async_trait;

use crate::domain::clip::{QualityPreset, TranscriptSegment, VideoMetadata};
use crate::domain::error::AppResult;

pub struct SectionDownloadRequest {
    pub url: String,
    pub start_sec: f64,
    pub end_sec: f64,
    pub quality: QualityPreset,
    pub output_dir: PathBuf,
    pub cookies_file: Option<String>,
}

#[derive(Clone, Debug)]
pub struct AcquisitionResult {
    pub file_path: PathBuf,
    /// Absolute source timestamp (microseconds) corresponding to `t = 0` in `file_path`.
    pub media_origin_us: i64,
    pub requested_start_us: i64,
    pub requested_end_us: i64,
    pub fallback_reason: Option<String>,
}

#[async_trait]
pub trait MediaSourcePort: Send + Sync {
    async fn fetch_metadata(
        &self,
        url: &str,
        cookies_file: Option<&str>,
    ) -> AppResult<VideoMetadata>;

    async fn fetch_transcript(
        &self,
        url: &str,
        cookies_file: Option<&str>,
    ) -> AppResult<Vec<TranscriptSegment>>;

    async fn extract_frame_png(&self, source_url_or_path: &str, at_sec: f64) -> AppResult<Vec<u8>>;

    /// Does the slow part of a later `download_section` ahead of time. Best effort.
    async fn prepare_download(&self, _req: SectionDownloadRequest) {}

    async fn download_section(
        &self,
        req: SectionDownloadRequest,
        cancel: std::sync::Arc<AtomicBool>,
        on_progress: Box<dyn Fn(f32, String) + Send + Sync>,
    ) -> AppResult<AcquisitionResult>;

    async fn probe_duration(&self, media_path: &Path) -> AppResult<f64>;
}
