//! User actions on the queue: add, cancel, retry, clear, delete.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::{BulkJob, JobStage};

use super::PipelineService;
use super::activity::JobActivity;
use super::files::remove_if_present;

impl PipelineService {
    #[cfg(test)]
    pub fn enqueue(&self, job: BulkJob) -> AppResult<BulkJob> {
        Ok(self.enqueue_many(vec![job], None)?.remove(0))
    }

    pub fn enqueue_many(
        &self,
        jobs: Vec<BulkJob>,
        request: Option<(&str, &[u8; 32])>,
    ) -> AppResult<Vec<BulkJob>> {
        let mut active = self.active_jobs();
        Self::check_accepting(&active)?;
        for job in &jobs {
            if active.contains(&job.id) {
                return Err(DomainError::InvalidInput("job already exists".into()));
            }
        }
        if let Some((key, fingerprint)) = request {
            if let Some(previous) = self.store.insert_bulk_request(key, fingerprint, &jobs)? {
                return Ok(previous);
            }
        } else {
            self.store.insert_jobs_atomic(&jobs)?;
        }
        for job in &jobs {
            self.spawn_attempt(job, &mut active);
        }
        Ok(jobs)
    }

    fn start_attempt(&self, job: BulkJob, active: &mut JobActivity) -> AppResult<BulkJob> {
        self.store.upsert_job(&job)?;
        self.spawn_attempt(&job, active);
        Ok(job)
    }

    fn spawn_attempt(&self, job: &BulkJob, active: &mut JobActivity) {
        let cancel = Arc::new(AtomicBool::new(false));
        active.renders.insert(job.id.clone(), cancel.clone());
        self.emit(job);

        let svc = self.clone();
        let job_id = job.id.clone();
        tokio::spawn(async move {
            svc.run_job(job_id, cancel).await;
        });
    }

    pub fn cancel_job(&self, job_id: &str) -> AppResult<()> {
        let active = self.active_jobs();
        self.request_cancel(job_id, &active)
    }

    fn request_cancel(&self, job_id: &str, active: &JobActivity) -> AppResult<()> {
        let Some(mut job) = self.store.get_job(job_id)? else {
            return Ok(());
        };
        if let Some(flag) = active.uploads.get(job_id) {
            flag.store(true, Ordering::Relaxed);
            if job.stage == JobStage::Uploading {
                job.status_message = "جاري إيقاف الرفع والتحقق من النتيجة...".into();
                if self.store.transition_job(&job, JobStage::Uploading)? {
                    self.emit(&job);
                }
            }
            return Ok(());
        }
        if let Some(flag) = active.renders.get(job_id) {
            flag.store(true, Ordering::Relaxed);
        }
        if !matches!(
            job.stage,
            JobStage::Ready
                | JobStage::Done
                | JobStage::Failed
                | JobStage::Cancelled
                | JobStage::UploadUncertain
        ) {
            let expected = job.stage;
            job.stage = JobStage::Cancelled;
            job.status_message = "تم الإلغاء".into();
            if self.store.transition_job(&job, expected)? {
                self.emit(&job);
            }
        }
        Ok(())
    }

    pub fn retry_job(&self, job_id: &str) -> AppResult<BulkJob> {
        let mut active = self.active_jobs();
        Self::check_accepting(&active)?;
        if active.contains(job_id) {
            return Err(DomainError::InvalidInput(
                "المهمة السابقة لم تتوقف بعد — حاول مجدداً بعد توقفها".into(),
            ));
        }
        let mut job = self
            .store
            .get_job(job_id)?
            .ok_or_else(|| DomainError::NotFound(format!("job {job_id}")))?;
        if !matches!(job.stage, JobStage::Cancelled | JobStage::Failed) {
            return Err(DomainError::InvalidInput(
                "لا يمكن إعادة محاولة مهمة غير ملغاة أو فاشلة".into(),
            ));
        }
        job.stage = JobStage::Queued;
        job.progress = 0.0;
        job.error = None;
        job.warnings.clear();
        job.raw_file_path = None;
        job.output_file_path = None;
        job.created_at = crate::domain::time::utc_now_rfc3339();
        job.status_message = "في الطابور — جاري إعادة المحاولة...".into();
        self.start_attempt(job, &mut active)
    }

    pub fn clear_finished_jobs(&self) -> AppResult<usize> {
        let active = self.active_jobs();
        let mut removed = 0;
        for job in self.store.list_jobs()? {
            if !active.contains(&job.id)
                && matches!(
                    job.stage,
                    JobStage::Done | JobStage::Failed | JobStage::Cancelled
                )
                // A finished file still on disk stays listed in the library.
                && !job
                    .output_file_path
                    .as_deref()
                    .is_some_and(|path| std::path::Path::new(path).is_file())
            {
                self.store.delete_job(&job.id)?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    pub async fn delete_job(&self, job_id: &str) -> AppResult<()> {
        let attempt = {
            let active = self.active_jobs();
            let Some(job) = self.store.get_job(job_id)? else {
                return Ok(());
            };
            if matches!(job.stage, JobStage::Uploading | JobStage::UploadUncertain) {
                return Err(DomainError::InvalidInput(
                    "أوقف الرفع وراجع نتيجته قبل حذف المهمة".into(),
                ));
            }
            self.request_cancel(job_id, &active)?;
            job.created_at
        };
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            {
                let active = self.active_jobs();
                let Some(job) = self.store.get_job(job_id)? else {
                    return Ok(());
                };
                if job.created_at != attempt
                    || matches!(job.stage, JobStage::Uploading | JobStage::UploadUncertain)
                {
                    return Err(DomainError::InvalidInput(
                        "المهمة تغيرت أثناء طلب الحذف".into(),
                    ));
                }
                if !active.contains(job_id) {
                    if job.local_source_path.is_none()
                        && let Some(p) = job.raw_file_path
                    {
                        remove_if_present(&p)?;
                    }
                    if let Some(p) = job.output_file_path {
                        remove_if_present(&p)?;
                    }
                    return self.store.delete_job(job_id);
                }
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(DomainError::InvalidInput(
                    "جاري إيقاف المهمة — أعد الحذف بعد توقفها".into(),
                ));
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}
