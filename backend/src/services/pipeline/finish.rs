//! Stage 5: move the render into the output folder and mark the job Ready.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::domain::auth::PublishRequest;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::{BulkJob, JobStage, JobWorkspaceRecord};

use super::PipelineService;
use super::files::sanitize_filename;
use super::limits::check_cancel;

impl PipelineService {
    /// Returns the publish request to run next: only when auto-publish is on and
    /// no warning needs the user to review the video first.
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn finish_output(
        &self,
        job: &BulkJob,
        workspace_record: &mut JobWorkspaceRecord,
        rendered_path: &Path,
        out_dir: &Path,
        warnings: Vec<String>,
        cancel: &AtomicBool,
    ) -> AppResult<Option<PublishRequest>> {
        let job_id = job.id.as_str();
        let safe_name = sanitize_filename(&job.title);
        let short_id = job.id.chars().take(8).collect::<String>();

        let final_dur = self.media.probe_duration(rendered_path).await?;
        if !final_dur.is_finite() || final_dur <= 0.0 {
            return Err(DomainError::Tool(
                "Rendered video has invalid duration".into(),
            ));
        }

        let final_name = format!(
            "{safe_name}-{short_id}-{}.mp4",
            &workspace_record.attempt_id[..8]
        );
        self.workspaces
            .configure_output(workspace_record, out_dir, &final_name)?;
        // Persist ownership and the exact configured output volume before
        // creating any destination-side partial file.
        self.store.upsert_job_workspace(workspace_record)?;
        self.workspaces.create_output_staging(workspace_record)?;
        let final_path = self
            .workspaces
            .publish_output(workspace_record, rendered_path)?;

        {
            let _active = self.active_jobs();
            check_cancel(cancel)?;
            let Some(mut finished) = self.store.get_job(job_id)? else {
                return Err(DomainError::Tool("Cancelled by user".into()));
            };
            finished.raw_file_path = None;
            finished.output_file_path = Some(final_path.to_string_lossy().into_owned());
            finished.stage = JobStage::Ready;
            finished.progress = 1.0;
            let duration = crate::domain::clip::fmt_time(final_dur);
            let held_back = !warnings.is_empty() && finished.auto_publish.is_some();
            finished.status_message = if held_back {
                format!("راجع الفيديو قبل النشر ({duration}) — النشر التلقائي اتوقف")
            } else {
                format!("جاهز للمعاينة والنشر ({duration})")
            };
            finished.warnings = warnings;
            if !self.store.transition_job(&finished, JobStage::Rendering)? {
                return Err(DomainError::Tool("job is no longer rendering".into()));
            }
            self.emit(&finished);
            Ok(finished
                .auto_publish
                .clone()
                .filter(|_| !held_back)
                .map(|mut req| {
                    if req.title.trim().is_empty() {
                        req.title = finished.title.clone();
                    }
                    req
                }))
        }
    }
}
