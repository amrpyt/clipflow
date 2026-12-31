//! One attempt from workspace creation to cleanup, including failure reconciliation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::domain::error::DomainError;
use crate::domain::job::JobStage;

use super::PipelineService;
use super::recovery::recover_interrupted_upload;

impl PipelineService {
    pub(super) async fn run_job(&self, job_id: String, cancel: Arc<AtomicBool>) {
        let workspace = match self.workspaces.create(&job_id) {
            Ok(workspace) => workspace,
            Err(error) => {
                self.fail_workspace_start(&job_id, &cancel, error);
                self.active_jobs().renders.remove(&job_id);
                return;
            }
        };
        let mut record = workspace.record.clone();
        if let Err(error) = self.store.upsert_job_workspace(&record) {
            let _ = self.workspaces.cleanup(&record);
            self.fail_workspace_start(&job_id, &cancel, error);
            self.active_jobs().renders.remove(&job_id);
            return;
        }

        let res = self
            .execute_pipeline(&job_id, cancel.clone(), &workspace, &mut record)
            .await;
        let mut active = self.active_jobs();
        let mut keep_record_for_recovery = false;

        if let Err(e) = res
            && let Ok(Some(mut job)) = self.store.get_job(&job_id)
        {
            if let Some(final_path) = self.workspaces.committed_output(&record) {
                job.output_file_path = Some(final_path.to_string_lossy().into_owned());
                job.raw_file_path = None;
                if job.stage == JobStage::Uploading {
                    recover_interrupted_upload(
                        &mut job,
                        "Upload interrupted after local output commit",
                    );
                } else if !matches!(
                    job.stage,
                    JobStage::Ready | JobStage::UploadUncertain | JobStage::Done
                ) {
                    job.stage = JobStage::Ready;
                    job.progress = 1.0;
                    job.error = None;
                    job.status_message = "تم استرداد ملف مكتمل بعد توقف المهمة".into();
                }
                match self.store.upsert_job(&job) {
                    Ok(()) => self.emit(&job),
                    Err(error) => {
                        keep_record_for_recovery = true;
                        tracing::warn!(
                            "kept committed output ownership record for {job_id}; state reconciliation failed: {error}"
                        );
                    }
                }
            } else {
                let expected = job.stage;
                if cancel.load(Ordering::Relaxed) {
                    job.stage = JobStage::Cancelled;
                    job.status_message = "تم الإلغاء".into();
                } else {
                    job.stage = JobStage::Failed;
                    job.error = Some(e.to_string());
                    job.status_message = format!("حدث خطأ: {e}");
                }
                job.raw_file_path = None;
                if self.store.transition_job(&job, expected).unwrap_or(false) {
                    self.emit(&job);
                }
            }
        }

        if keep_record_for_recovery {
            active.renders.remove(&job_id);
            return;
        }
        match self.workspaces.cleanup(&record) {
            Ok(true) => {
                if let Err(error) = self
                    .store
                    .delete_job_workspace(&record.job_id, &record.attempt_id)
                {
                    tracing::warn!("could not clear workspace record for {job_id}: {error}");
                }
            }
            Ok(false) => tracing::warn!(
                "kept workspace record for {job_id} because ownership could not be verified"
            ),
            Err(error) => tracing::warn!("could not clean workspace for {job_id}: {error}"),
        }
        active.renders.remove(&job_id);
    }

    fn fail_workspace_start(&self, job_id: &str, cancel: &AtomicBool, error: DomainError) {
        if let Ok(Some(mut job)) = self.store.get_job(job_id) {
            let expected = job.stage;
            job.stage = if cancel.load(Ordering::Relaxed) {
                JobStage::Cancelled
            } else {
                JobStage::Failed
            };
            if job.stage == JobStage::Failed {
                job.error = Some(error.to_string());
                job.status_message = format!("تعذر تجهيز مساحة العمل: {error}");
            } else {
                job.status_message = "تم الإلغاء".into();
            }
            let _ = self.store.transition_job(&job, expected);
            self.emit(&job);
        }
    }
}
