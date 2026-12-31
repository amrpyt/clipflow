use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use async_trait::async_trait;

use crate::domain::error::AppResult;
use crate::domain::template::SilenceConfig;

pub use crate::domain::edit_plan::KeptSegment;

#[async_trait]
pub trait SilenceAnalyzerPort: Send + Sync {
    async fn analyze_kept_segments(
        &self,
        media_path: &Path,
        cfg: &SilenceConfig,
        cancel: Arc<AtomicBool>,
    ) -> AppResult<Vec<KeptSegment>>;
}
