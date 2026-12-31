//! Stage 1: get the source on disk (the user's own file, or a bounded YouTube download).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::domain::auth::AppSettings;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::{BulkJob, JobStage};
use crate::ports::media_source::{AcquisitionResult, SectionDownloadRequest};

use super::PipelineService;
use super::limits::check_cancel;
use super::shared_source::{source_key, twins};

impl PipelineService {
    pub(super) async fn acquire_source(
        &self,
        job: &BulkJob,
        settings: &AppSettings,
        download_dir: &Path,
        cancel: &Arc<AtomicBool>,
    ) -> AppResult<AcquisitionResult> {
        let job_id = job.id.as_str();
        if let Some(local_str) = job
            .local_source_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            let local_path = PathBuf::from(local_str);
            if !local_path.is_file() {
                return Err(DomainError::NotFound(format!(
                    "الملف المحلي غير موجود: {}",
                    local_path.display()
                )));
            }
            self.update_progress(
                job_id,
                JobStage::Downloading,
                0.38,
                "جاري تجهيز الملف المحلي...".into(),
            );
            Ok(AcquisitionResult {
                file_path: local_path,
                media_origin_us: 0,
                requested_start_us: (job.start_sec.max(0.0) * 1_000_000.0).round() as i64,
                requested_end_us: (job.end_sec.max(0.0) * 1_000_000.0).round() as i64,
                fallback_reason: None,
            })
        } else {
            // Another job with the same source may be downloading it right now.
            let key = source_key(job).unwrap_or_default();
            let gate = self.sources.gate(&key);
            let _turn = gate.acquire(cancel).await?;
            self.sources.prune(&self.store.list_jobs()?);
            if let Some(shared) = self.sources.take(&key, job_id, download_dir) {
                self.update_progress(
                    job_id,
                    JobStage::Downloading,
                    0.40,
                    "المقطع متحمل بالفعل — من غير تنزيل تاني".into(),
                );
                return Ok(shared);
            }
            let _permit = self.dl_sem.acquire(cancel).await?;
            check_cancel(cancel)?;
            self.update_progress(
                job_id,
                JobStage::Downloading,
                0.05,
                "جاري الاتصال بيوتيوب وبدء التحميل...".into(),
            );
            let mut attempt = 0u32;
            loop {
                check_cancel(cancel)?;
                let svc = self.clone();
                let jid = job_id.to_string();
                let res = self
                    .media
                    .download_section(
                        SectionDownloadRequest {
                            url: job.url.clone(),
                            start_sec: job.start_sec,
                            end_sec: job.end_sec,
                            quality: job.quality,
                            output_dir: download_dir.to_path_buf(),
                            cookies_file: (!settings.cookies_file.trim().is_empty())
                                .then(|| settings.cookies_file.clone()),
                        },
                        cancel.clone(),
                        Box::new(move |pct, msg| {
                            svc.update_progress(&jid, JobStage::Downloading, pct * 0.40, msg);
                        }),
                    )
                    .await;
                match res {
                    Ok(done) => {
                        self.sources
                            .offer(&key, &done, twins(job, &self.store.list_jobs()?));
                        break Ok(done);
                    }
                    Err(err)
                        if attempt < 2
                            && !cancel.load(Ordering::Relaxed)
                            && crate::adapters::yt_dlp::is_transient_network_error(
                                &err.to_string(),
                            ) =>
                    {
                        attempt += 1;
                        let wait_secs = if attempt == 1 { 4 } else { 10 };
                        tracing::warn!(
                            "Transient download network error for job {job_id} (attempt {attempt}/2): {err}; retrying in {wait_secs}s"
                        );
                        self.update_progress(
                            job_id,
                            JobStage::Downloading,
                            0.05,
                            format!(
                                "انقطع الاتصال مؤقتاً — إعادة المحاولة التلقائية ({attempt}/2) خلال {wait_secs} ثوانٍ…"
                            ),
                        );
                        let until =
                            std::time::Instant::now() + std::time::Duration::from_secs(wait_secs);
                        while std::time::Instant::now() < until {
                            check_cancel(cancel)?;
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        }
                    }
                    Err(err) => return Err(err),
                }
            }
        }
    }

    /// Remember where the download landed. Reloads the job first so a deleted or
    /// cancelled job is never resurrected.
    pub(super) fn record_download(&self, job_id: &str, raw_path: &Path) -> AppResult<BulkJob> {
        let _active = self.active_jobs();
        let Some(mut fresh) = self.store.get_job(job_id)? else {
            return Err(DomainError::Tool("Cancelled by user".into()));
        };
        if fresh.stage == JobStage::Cancelled {
            return Err(DomainError::Tool("Cancelled by user".into()));
        }
        fresh.raw_file_path = Some(raw_path.to_string_lossy().into_owned());
        if !self.store.transition_job(&fresh, fresh.stage)? {
            return Err(DomainError::Tool("Cancelled by user".into()));
        }
        Ok(fresh)
    }
}
