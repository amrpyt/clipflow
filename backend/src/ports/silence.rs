use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use async_trait::async_trait;

use crate::domain::error::AppResult;
use crate::domain::template::SilenceConfig;

/// A kept (non-silent) media time interval `[start_sec, end_sec)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeptSegment {
    pub start_sec: f64,
    pub end_sec: f64,
}

#[async_trait]
pub trait SilenceAnalyzerPort: Send + Sync {
    async fn analyze_kept_segments(
        &self,
        media_path: &Path,
        cfg: &SilenceConfig,
        cancel: Arc<AtomicBool>,
    ) -> AppResult<Vec<KeptSegment>>;
}
