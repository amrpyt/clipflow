//! Stage 3: one FFmpeg pass (silence cut, layout, overlays).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::domain::error::AppResult;
use crate::domain::job::JobStage;
use crate::ports::compositor::RenderRequest;

use super::PipelineService;
use super::limits::check_cancel;

impl PipelineService {
    pub(super) async fn render_main(
        &self,
        job_id: &str,
        request: RenderRequest,
        cancel: &Arc<AtomicBool>,
    ) -> AppResult<PathBuf> {
        check_cancel(cancel)?;
        self.update_progress(
            job_id,
            JobStage::Rendering,
            0.50,
            "جاري تجهيز ورندر الفيديو...".into(),
        );
        let svc = self.clone();
        let jid = job_id.to_string();
        self.compositor
            .render_single_pass(
                request,
                cancel.clone(),
                Box::new(move |pct, msg| {
                    svc.update_progress(&jid, JobStage::Rendering, 0.50 + pct * 0.45, msg);
                }),
            )
            .await
    }
}
