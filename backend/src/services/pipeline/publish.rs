//! Upload a rendered job and resolve uncertain upload outcomes.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::domain::auth::PublishRequest;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::{BulkJob, JobStage};
use crate::ports::youtube_publisher::UploadedVideo;

use super::PipelineService;
use super::files::remove_if_present;
use super::limits::{check_cancel, wait_for_cancel};
use super::recovery::{mark_upload_uncertain, recover_interrupted_upload};

struct UploadLease {
    service: PipelineService,
    id: String,
    attempt: String,
}

impl Drop for UploadLease {
    fn drop(&mut self) {
        let mut active = self.service.active_jobs();
        if let Ok(Some(mut job)) = self.service.store.get_job(&self.id)
            && job.created_at == self.attempt
            && job.stage == JobStage::Uploading
        {
            recover_interrupted_upload(&mut job, "Upload interrupted before outcome was recorded");
            if self
                .service
                .store
                .transition_job(&job, JobStage::Uploading)
                .unwrap_or(false)
            {
                self.service.emit(&job);
            }
        }
        active.uploads.remove(&self.id);
    }
}

impl PipelineService {
    /// Resolve an uncertain remote outcome only after the user checks the actual channel.
    pub fn resolve_upload(
        &self,
        job_id: &str,
        video_id: Option<&str>,
        confirmed_not_uploaded: bool,
    ) -> AppResult<BulkJob> {
        let active = self.active_jobs();
        if active.contains(job_id) {
            return Err(DomainError::InvalidInput("انتظر انتهاء المهمة أولاً".into()));
        }
        let mut job = self
            .store
            .get_job(job_id)?
            .ok_or_else(|| DomainError::NotFound(format!("job {job_id}")))?;
        if job.stage != JobStage::UploadUncertain {
            return Err(DomainError::InvalidInput(
                "المهمة ليست في حالة رفع غير مؤكدة".into(),
            ));
        }
        match (video_id, confirmed_not_uploaded) {
            (Some(id), false)
                if id.len() == 11
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') =>
            {
                job.youtube_video_id = Some(id.into());
                job.youtube_url = Some(format!("https://youtu.be/{id}"));
                job.stage = JobStage::Done;
                job.status_message = "تم تأكيد النشر يدوياً — الملف المحلي محفوظ".into();
            }
            (None, true)
                if job
                    .output_file_path
                    .as_deref()
                    .is_some_and(|p| std::path::Path::new(p).is_file()) =>
            {
                job.stage = JobStage::Ready;
                job.status_message = "تم تأكيد عدم النشر — جاهز لإعادة الرفع".into();
            }
            _ => {
                return Err(DomainError::InvalidInput(
                    "أكد عدم النشر مع وجود الملف أو أدخل معرف الفيديو الصحيح".into(),
                ));
            }
        }
        job.progress = 1.0;
        job.error = None;
        if !self.store.transition_job(&job, JobStage::UploadUncertain)? {
            return Err(DomainError::InvalidInput("تغيرت حالة المهمة".into()));
        }
        self.emit(&job);
        Ok(job)
    }

    /// Upload a rendered job to YouTube, optionally deleting local temp & rendered files on confirmation.
    pub async fn publish_job(&self, job_id: &str, req: PublishRequest) -> AppResult<UploadedVideo> {
        let (mut job, out_path, settings, raw_acc, upload_cancel, _lease) = {
            let mut active = self.active_jobs();
            Self::check_accepting(&active)?;
            if active.uploads.contains_key(job_id)
                || active
                    .renders
                    .get(job_id)
                    .is_some_and(|flag| flag.load(Ordering::Relaxed))
            {
                return Err(DomainError::InvalidInput("تم إلغاء المهمة".into()));
            }
            let mut job = self
                .store
                .get_job(job_id)?
                .ok_or_else(|| DomainError::NotFound(format!("job {job_id}")))?;
            if job.stage != JobStage::Ready {
                return Err(DomainError::InvalidInput(
                    "الفيديو غير جاهز للنشر أو تم حجزه بالفعل".into(),
                ));
            }
            let out_path = job
                .output_file_path
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.is_file())
                .ok_or_else(|| {
                    DomainError::InvalidInput("Job output video is not ready on disk".into())
                })?;

            let settings = self.store.get_settings()?;
            let raw_acc = self
                .store
                .get_account(&req.account_id)?
                .ok_or_else(|| DomainError::NotFound("YouTube account not found".into()))?;
            job.stage = JobStage::Uploading;
            job.target_account_id = Some(req.account_id.clone());
            job.progress = 0.05;
            job.error = None;
            job.status_message = "جاري الرفع على يوتيوب...".into();
            if !self.store.transition_job(&job, JobStage::Ready)? {
                return Err(DomainError::InvalidInput(
                    "الفيديو غير جاهز للنشر أو تم حجزه بالفعل".into(),
                ));
            }
            self.emit(&job);
            let upload_cancel = Arc::new(AtomicBool::new(false));
            active
                .uploads
                .insert(job_id.to_string(), upload_cancel.clone());
            let lease = UploadLease {
                service: self.clone(),
                id: job.id.clone(),
                attempt: job.created_at.clone(),
            };
            (job, out_path, settings, raw_acc, upload_cancel, lease)
        };

        let svc = self.clone();
        let jid = job.id.clone();
        let uploaded: AppResult<_> = async {
            let acc = tokio::select! {
                biased;
                _ = wait_for_cancel(&upload_cancel) => return Err(DomainError::Tool("Upload cancelled before transfer".into())),
                acc = self.publisher.refresh_if_needed(&settings.google_client_id, &settings.google_client_secret, &raw_acc) => acc?,
            };
            self.store.upsert_account(&acc)?;
            check_cancel(&upload_cancel)?;
            let upload = self.publisher.upload_video(
                &acc, &out_path, &req,
                Box::new(move |pct, msg| {
                    svc.update_progress(&jid, JobStage::Uploading, pct, msg);
                }),
            );
            let info = tokio::select! {
                biased;
                result = upload => result?,
                _ = wait_for_cancel(&upload_cancel) => return Err(DomainError::UploadUncertain("Upload cancelled after transfer began".into())),
            };
            Ok((acc, info))
        }.await;

        match uploaded {
            Ok((acc, info)) => {
                // Persist confirmed remote identity before optional thumbnail/cleanup.
                {
                    let _active = self.active_jobs();
                    job.youtube_video_id = Some(info.video_id.clone());
                    job.youtube_url = Some(info.url.clone());
                    if !self.store.transition_job(&job, JobStage::Uploading)? {
                        return Err(DomainError::Storage("upload reservation lost".into()));
                    }
                }
                if let Some(thumb_id) = req
                    .thumbnail_asset_id
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    && let Ok(Some(asset)) = self.store.get_asset(thumb_id)
                    && let Ok(bytes) = tokio::fs::read(&asset.file_path).await
                {
                    let mime = mime_guess::from_path(&asset.file_path)
                        .first_or_octet_stream()
                        .to_string();
                    tokio::select! {
                        _ = wait_for_cancel(&upload_cancel) => {}
                        _ = self.publisher.set_thumbnail(&acc, &info.video_id, bytes, &mime) => {}
                    }
                }
                let _active = self.active_jobs();
                if req.delete_local_after_upload && !upload_cancel.load(Ordering::Relaxed) {
                    if job.local_source_path.is_none()
                        && let Some(raw) = &job.raw_file_path
                        && remove_if_present(raw).is_ok()
                    {
                        job.raw_file_path = None;
                    }
                    if remove_if_present(&out_path.to_string_lossy()).is_ok() {
                        job.output_file_path = None;
                    }
                }
                job.stage = JobStage::Done;
                job.progress = 1.0;
                job.youtube_video_id = Some(info.video_id.clone());
                job.youtube_url = Some(info.url.clone());
                job.status_message =
                    if req.delete_local_after_upload && job.output_file_path.is_none() {
                        "تم الرفع على يوتيوب وتنظيف الملفات المؤقتة".into()
                    } else {
                        "تم الرفع على يوتيوب بنجاح".into()
                    };
                if !self.store.transition_job(&job, JobStage::Uploading)? {
                    return Err(DomainError::Storage("upload reservation lost".into()));
                }
                self.emit(&job);
                Ok(info)
            }
            Err(e) => {
                let _active = self.active_jobs();
                if matches!(e, DomainError::UploadUncertain(_)) {
                    mark_upload_uncertain(&mut job, &e.to_string());
                } else {
                    job.stage = JobStage::Ready;
                    job.progress = 1.0;
                    job.error = Some(e.to_string());
                    job.status_message = format!("Upload failed: {e}");
                }
                if !self.store.transition_job(&job, JobStage::Uploading)? {
                    return Err(DomainError::Storage("upload reservation lost".into()));
                }
                self.emit(&job);
                Err(e)
            }
        }
    }
}
