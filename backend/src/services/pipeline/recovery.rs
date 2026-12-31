//! Put persisted jobs back into a truthful state after a crash or an interrupted upload.

use std::sync::Arc;

use crate::adapters::workspace::JobWorkspaceManager;
use crate::domain::error::AppResult;
use crate::domain::job::{BulkJob, JobStage};
use crate::ports::repository::StorePort;

use super::PipelineService;

impl PipelineService {
    pub(super) fn recover_startup(
        store: &Arc<dyn StorePort>,
        workspaces: &JobWorkspaceManager,
    ) -> AppResult<()> {
        let records = store.list_job_workspaces()?;
        let known_attempts: Vec<String> = records
            .iter()
            .map(|record| record.attempt_id.clone())
            .collect();
        let recorded_jobs: std::collections::HashSet<String> =
            records.iter().map(|record| record.job_id.clone()).collect();

        for record in &records {
            let committed = workspaces.committed_output(record);
            if let Some(mut job) = store.get_job(&record.job_id)? {
                if let Some(final_path) = committed {
                    job.output_file_path = Some(final_path.to_string_lossy().into_owned());
                    job.raw_file_path = None;
                    match job.stage {
                        JobStage::Uploading => {
                            recover_interrupted_upload(&mut job, "App stopped during upload");
                        }
                        JobStage::UploadUncertain | JobStage::Done => {}
                        _ => {
                            job.stage = JobStage::Ready;
                            job.progress = 1.0;
                            job.error = None;
                            job.status_message = "تم استرداد ملف مكتمل بعد توقف البرنامج".into();
                        }
                    }
                    store.upsert_job(&job)?;
                } else {
                    match job.stage {
                        JobStage::Uploading => {
                            recover_interrupted_upload(&mut job, "App stopped during upload");
                            store.upsert_job(&job)?;
                        }
                        JobStage::Queued
                        | JobStage::Downloading
                        | JobStage::AnalyzingSilence
                        | JobStage::Rendering => {
                            job.stage = JobStage::Cancelled;
                            job.raw_file_path = None;
                            job.status_message =
                                "توقفت المهمة عند إغلاق البرنامج — اضغط إعادة المحاولة".into();
                            store.upsert_job(&job)?;
                        }
                        JobStage::Ready
                        | JobStage::UploadUncertain
                        | JobStage::Done
                        | JobStage::Failed
                        | JobStage::Cancelled => {}
                    }
                }
            }

            match workspaces.cleanup(record) {
                Ok(true) => store.delete_job_workspace(&record.job_id, &record.attempt_id)?,
                Ok(false) => tracing::warn!(
                    "kept workspace record for job {} because ownership could not be verified",
                    record.job_id
                ),
                Err(error) => tracing::warn!(
                    "could not clean managed workspace for job {}: {error}",
                    record.job_id
                ),
            }
        }

        workspaces.cleanup_orphans(&known_attempts)?;

        // Legacy attempts have no ownership record. Recover their state, but
        // never infer filesystem ownership from their persisted raw/output paths.
        for mut job in store.list_jobs()? {
            if recorded_jobs.contains(&job.id) {
                continue;
            }
            if job.stage == JobStage::Uploading {
                recover_interrupted_upload(&mut job, "App stopped during upload");
                store.upsert_job(&job)?;
            } else if matches!(
                job.stage,
                JobStage::Queued
                    | JobStage::Downloading
                    | JobStage::AnalyzingSilence
                    | JobStage::Rendering
            ) {
                job.stage = JobStage::Cancelled;
                job.status_message = "توقفت المهمة عند إغلاق البرنامج — اضغط إعادة المحاولة".into();
                store.upsert_job(&job)?;
            }
        }
        Ok(())
    }
}

pub(super) fn mark_upload_uncertain(job: &mut BulkJob, reason: &str) {
    job.stage = JobStage::UploadUncertain;
    job.error = Some(reason.into());
    job.status_message = "نتيجة الرفع غير مؤكدة — راجع استوديو يوتيوب قبل إعادة النشر".into();
}

pub(super) fn recover_interrupted_upload(job: &mut BulkJob, reason: &str) {
    if job.youtube_video_id.is_some() {
        job.stage = JobStage::Done;
        job.progress = 1.0;
        job.error = None;
        job.status_message = "تم النشر — توقف البرنامج قبل اكتمال التنظيف المحلي".into();
    } else {
        mark_upload_uncertain(job, reason);
    }
}
