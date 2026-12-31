//! Stage 2: find the speech intervals to keep. A failure keeps the full clip and warns.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::domain::edit_plan::TimeIntervalUs;
use crate::domain::error::AppResult;
use crate::domain::job::JobStage;
use crate::domain::template::SilenceConfig;

use super::PipelineService;

impl PipelineService {
    pub(super) async fn speech_intervals(
        &self,
        job_id: &str,
        raw_path: &Path,
        silence_cfg: &SilenceConfig,
        cancel: &Arc<AtomicBool>,
        warnings: &mut Vec<String>,
    ) -> AppResult<Option<Vec<TimeIntervalUs>>> {
        Ok(if silence_cfg.enabled {
            self.update_progress(
                job_id,
                JobStage::AnalyzingSilence,
                0.45,
                "جاري تحليل وقص السكتات...".into(),
            );
            match self
                .silence
                .analyze_kept_segments(raw_path, silence_cfg, cancel.clone())
                .await
            {
                Ok(segs) => Some(
                    segs.into_iter()
                        .map(|s| TimeIntervalUs {
                            start_us: (s.start_sec * 1_000_000.0).round() as i64,
                            end_us: (s.end_sec * 1_000_000.0).round() as i64,
                        })
                        .collect(),
                ),
                Err(e) => {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(e);
                    }
                    tracing::warn!(
                        "silence analysis skipped ({e}); keeping exact trimmed interval"
                    );
                    warnings.push("قص السكتات فشل — الفيديو اتعمل من غير قص".to_owned());
                    None
                }
            }
        } else {
            None
        })
    }
}
