//! Concurrent bulk download & single-pass render worker pool with SSE progress broadcasting.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;

use crate::adapters::workspace::{JobWorkspace, JobWorkspaceManager};
use crate::domain::auth::PublishRequest;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::{BulkJob, JobProgressEvent, JobStage, JobWorkspaceRecord};
use crate::ports::compositor::{RenderRequest, VideoCompositorPort};
use crate::ports::media_source::{MediaSourcePort, SectionDownloadRequest};
use crate::ports::repository::StorePort;
use crate::ports::silence::SilenceAnalyzerPort;
use crate::ports::youtube_publisher::{UploadedVideo, YoutubePublisherPort};

#[derive(Clone)]
pub struct PipelineService {
    pub store: Arc<dyn StorePort>,
    pub media: Arc<dyn MediaSourcePort>,
    pub silence: Arc<dyn SilenceAnalyzerPort>,
    pub compositor: Arc<dyn VideoCompositorPort>,
    pub publisher: Arc<dyn YoutubePublisherPort>,
    dl_sem: Arc<ConcurrencyLimit>,
    render_sem: Arc<ConcurrencyLimit>,
    activity: Arc<Mutex<JobActivity>>,
    events_tx: broadcast::Sender<JobProgressEvent>,
    workspaces: JobWorkspaceManager,
}

struct ConcurrencyLimit(Mutex<(usize, usize)>);
struct ConcurrencyPermit(Arc<ConcurrencyLimit>);
impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        self.0
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .1 -= 1;
    }
}
impl ConcurrencyLimit {
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self(Mutex::new((limit, 0))))
    }
    fn set(&self, limit: usize) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .0 = limit;
    }
    async fn acquire(self: &Arc<Self>, cancel: &AtomicBool) -> AppResult<ConcurrencyPermit> {
        loop {
            check_cancel(cancel)?;
            {
                let mut state = self
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if state.1 < state.0 {
                    state.1 += 1;
                    return Ok(ConcurrencyPermit(self.clone()));
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}

#[derive(Default)]
struct JobActivity {
    renders: HashMap<String, Arc<AtomicBool>>,
    uploads: HashMap<String, Arc<AtomicBool>>,
    shutting_down: bool,
    updating: bool,
}

pub struct UpdateLease {
    service: PipelineService,
    committed: bool,
}

impl UpdateLease {
    pub fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for UpdateLease {
    fn drop(&mut self) {
        if !self.committed {
            self.service.active_jobs().updating = false;
        }
    }
}

impl JobActivity {
    fn contains(&self, id: &str) -> bool {
        self.renders.contains_key(id) || self.uploads.contains_key(id)
    }
}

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
    #[cfg(test)]
    pub fn new(
        store: Arc<dyn StorePort>,
        media: Arc<dyn MediaSourcePort>,
        silence: Arc<dyn SilenceAnalyzerPort>,
        compositor: Arc<dyn VideoCompositorPort>,
        publisher: Arc<dyn YoutubePublisherPort>,
    ) -> Self {
        Self::try_new_with_workspace_root(
            store,
            media,
            silence,
            compositor,
            publisher,
            std::env::temp_dir().join(format!("clipflow-test-workspaces-{}", uuid::Uuid::new_v4())),
        )
        .expect("initialize isolated ClipFlow job workspaces")
    }

    pub fn try_new_with_workspace_root(
        store: Arc<dyn StorePort>,
        media: Arc<dyn MediaSourcePort>,
        silence: Arc<dyn SilenceAnalyzerPort>,
        compositor: Arc<dyn VideoCompositorPort>,
        publisher: Arc<dyn YoutubePublisherPort>,
        workspace_root: impl AsRef<std::path::Path>,
    ) -> AppResult<Self> {
        let settings = store.get_settings().unwrap_or_default();
        let dl_permits = settings.max_concurrent_downloads.clamp(1, 8);
        let render_permits = settings.max_concurrent_renders.clamp(1, 4);
        let (events_tx, _) = broadcast::channel(256);
        let workspaces = JobWorkspaceManager::new(workspace_root)?;

        Self::recover_startup(&store, &workspaces)?;
        Ok(Self {
            store,
            media,
            silence,
            compositor,
            publisher,
            dl_sem: ConcurrencyLimit::new(dl_permits),
            render_sem: ConcurrencyLimit::new(render_permits),
            activity: Arc::new(Mutex::new(JobActivity::default())),
            events_tx,
            workspaces,
        })
    }

    fn recover_startup(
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

    pub fn set_max_concurrent_downloads(&self, n: usize) {
        self.dl_sem.set(n.clamp(1, 8));
    }

    pub fn set_max_concurrent_renders(&self, n: usize) {
        self.render_sem.set(n.clamp(1, 4));
    }

    pub fn subscribe(&self) -> broadcast::Receiver<JobProgressEvent> {
        self.events_tx.subscribe()
    }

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

    fn active_jobs(&self) -> std::sync::MutexGuard<'_, JobActivity> {
        self.activity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn check_accepting(active: &JobActivity) -> AppResult<()> {
        if active.shutting_down || active.updating {
            return Err(DomainError::InvalidInput("البرنامج قيد الإغلاق".into()));
        }
        Ok(())
    }

    pub fn has_active_work(&self) -> bool {
        let active = self.active_jobs();
        if !active.renders.is_empty() || !active.uploads.is_empty() || active.updating {
            return true;
        }
        self.store
            .list_jobs()
            .map(|jobs| {
                jobs.iter().any(|job| {
                    matches!(
                        job.stage,
                        JobStage::Queued
                            | JobStage::Downloading
                            | JobStage::AnalyzingSilence
                            | JobStage::Rendering
                            | JobStage::Uploading
                    )
                })
            })
            .unwrap_or(false)
    }

    pub fn begin_update(&self) -> AppResult<UpdateLease> {
        let mut active = self.active_jobs();
        Self::check_accepting(&active)?;
        if !active.renders.is_empty() || !active.uploads.is_empty() {
            return Err(DomainError::InvalidInput(
                "انتظر انتهاء المهام قبل التحديث".into(),
            ));
        }
        active.updating = true;
        Ok(UpdateLease {
            service: self.clone(),
            committed: false,
        })
    }

    /// Block new attempts and cancel all active work.
    pub fn begin_shutdown(&self) -> AppResult<()> {
        let mut active = self.active_jobs();
        if active.updating {
            return Err(DomainError::InvalidInput("التحديث قيد التنفيذ".into()));
        }
        active.shutting_down = true;
        for flag in active.renders.values().chain(active.uploads.values()) {
            flag.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    /// Wait for cleanup and upload outcome persistence.
    pub async fn await_shutdown(&self) {
        loop {
            {
                let active = self.active_jobs();
                if active.renders.is_empty() && active.uploads.is_empty() {
                    return;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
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

    async fn run_job(&self, job_id: String, cancel: Arc<AtomicBool>) {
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

    async fn execute_pipeline(
        &self,
        job_id: &str,
        cancel: Arc<AtomicBool>,
        workspace: &JobWorkspace,
        workspace_record: &mut JobWorkspaceRecord,
    ) -> AppResult<()> {
        check_cancel(&cancel)?;
        let mut job = self
            .store
            .get_job(job_id)?
            .ok_or_else(|| DomainError::NotFound(format!("job {job_id}")))?;
        let settings = self.store.get_settings()?;
        let out_dir = PathBuf::from(&settings.output_dir);
        let temp_dir = workspace.download_dir.clone();
        std::fs::create_dir_all(&temp_dir)?;

        // 1. Source acquisition: either local file on disk (zero download) or bounded parallel YouTube download.
        let is_local_source = job
            .local_source_path
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

        let acq = if let Some(local_str) = job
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
            crate::ports::media_source::AcquisitionResult {
                file_path: local_path,
                media_origin_us: 0,
                requested_start_us: (job.start_sec.max(0.0) * 1_000_000.0).round() as i64,
                requested_end_us: (job.end_sec.max(0.0) * 1_000_000.0).round() as i64,
                fallback_reason: None,
            }
        } else {
            let _permit = self.dl_sem.acquire(&cancel).await?;
            check_cancel(&cancel)?;
            self.update_progress(
                job_id,
                JobStage::Downloading,
                0.05,
                "جاري الاتصال بيوتيوب وبدء التحميل...".into(),
            );
            let mut attempt = 0u32;
            loop {
                check_cancel(&cancel)?;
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
                            output_dir: temp_dir.clone(),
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
                    Ok(done) => break done,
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
                            check_cancel(&cancel)?;
                            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        }
                    }
                    Err(err) => return Err(err),
                }
            }
        };
        let raw_path = acq.file_path.clone();

        // Guard to guarantee intermediate YouTube raw downloads are NEVER leaked on cancel/error.
        struct RawTempCleanup(Option<PathBuf>);
        impl Drop for RawTempCleanup {
            fn drop(&mut self) {
                if let Some(p) = self.0.take() {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        let _raw_cleanup = RawTempCleanup((!is_local_source).then(|| raw_path.clone()));

        if cancel.load(Ordering::Relaxed) {
            return Err(DomainError::Tool("Cancelled by user".into()));
        }

        // Reload fresh job from DB before updating raw_file_path so we never resurrect deleted/cancelled jobs!
        if !is_local_source {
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
            job = fresh;
        }

        let composition = if let Some(snap) = job.composition_snapshot.clone() {
            Some(snap)
        } else if let Some(tid) = &job.template_id {
            self.store.get_latest_composition(tid)?
        } else {
            None
        };

        // 2. Independent silence policy: per-job override > template silence > default.
        let silence_cfg = job
            .silence_override
            .clone()
            .or_else(|| composition.as_ref().map(|c| c.silence.clone()))
            .unwrap_or_default();

        let media_dur_sec =
            self.media.probe_duration(&raw_path).await.map_err(|e| {
                DomainError::Tool(format!("could not determine source duration: {e}"))
            })?;
        if !media_dur_sec.is_finite() || media_dur_sec <= 0.0 {
            return Err(DomainError::Tool(
                "could not determine source duration: invalid duration".into(),
            ));
        }
        let media_dur_us = (media_dur_sec * 1_000_000.0).round() as i64;
        check_cancel(&cancel)?;

        let speech_intervals: Option<Vec<crate::domain::edit_plan::TimeIntervalUs>> =
            if silence_cfg.enabled {
                self.update_progress(
                    job_id,
                    JobStage::AnalyzingSilence,
                    0.45,
                    "جاري تحليل وقص السكتات...".into(),
                );
                match self
                    .silence
                    .analyze_kept_segments(&raw_path, &silence_cfg, cancel.clone())
                    .await
                {
                    Ok(segs) => Some(
                        segs.into_iter()
                            .map(|s| crate::domain::edit_plan::TimeIntervalUs {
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
                        None
                    }
                }
            } else {
                None
            };

        if let Some(reason) = &acq.fallback_reason {
            tracing::info!("job {job_id} acquisition fallback: {reason}");
        }

        let edit_plan = crate::domain::edit_plan::EditPlan::build(
            acq.media_origin_us,
            acq.requested_start_us,
            acq.requested_end_us,
            media_dur_us,
            speech_intervals.as_deref(),
        )?;
        let kept_segments = Some(edit_plan.to_kept_segments());

        // 3. Bounded single-pass FFmpeg render (silence cut + scale + rounded corners + bg + logos)
        let safe_name = sanitize_filename(&job.title);
        let short_id = job.id.chars().take(8).collect::<String>();
        let render_out = workspace.render_dir.join("final.mp4");
        let _output_cleanup = RawTempCleanup(Some(render_out.clone()));
        let asset_paths: HashMap<String, PathBuf> = self
            .store
            .list_assets()?
            .into_iter()
            .map(|a| (a.id, PathBuf::from(a.file_path)))
            .collect();

        let hook_composition = composition.clone();
        let hook_asset_paths = asset_paths.clone();
        let render_permit = self.render_sem.acquire(&cancel).await?;
        let rendered_path = {
            check_cancel(&cancel)?;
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
                    RenderRequest {
                        input_video: raw_path.clone(),
                        output_video: render_out,
                        template: None,
                        composition,
                        asset_paths,
                        kept_segments,
                        edit_plan: Some(edit_plan),
                    },
                    cancel.clone(),
                    Box::new(move |pct, msg| {
                        svc.update_progress(&jid, JobStage::Rendering, 0.50 + pct * 0.45, msg);
                    }),
                )
                .await?
        };
        check_cancel(&cancel)?;

        // 4. Optional Dynamic Hook Intro ("تشاهدون في هذا الفيديو...")
        // Applies the user's Composition Template (background, crop, rounded corners, logos)
        // when present, then layers the hook cinematic grade, badge, tension audio, and transition.
        if let Some(mut hook_cfg) = job.hook_intro.clone()
            && hook_cfg.enabled
            && !hook_cfg.moments.is_empty()
        {
            self.update_progress(
                job_id,
                JobStage::Rendering,
                0.96,
                "جاري تجهيز انترو الهوك والمؤثرات...".into(),
            );
            let tools = crate::adapters::tool_locator::ToolPaths::discover();
            if let (Some(ff), Some(fp)) = (tools.ffmpeg, tools.ffprobe) {
                let origin_sec = (acq.media_origin_us as f64) / 1_000_000.0;
                let custom_audio_path = hook_cfg
                    .background_audio
                    .asset_id
                    .as_deref()
                    .and_then(|id| hook_asset_paths.get(id).cloned());

                // If a Composition Template is active, render the hook moments through the exact same
                // compositor first (excluding main-clip timed captions) so the hook matches the template 1:1.
                let mut hook_source = raw_path.clone();
                let mut hook_origin = origin_sec;
                let mut templated_hook_cleanup = RawTempCleanup(None);

                if let Some(mut hook_comp) = hook_composition {
                    hook_comp.captions.enabled = false;
                    let raw_dur_sec = (media_dur_us as f64) / 1_000_000.0;
                    let mut source_spans: Vec<(f64, f64)> = hook_cfg
                        .moments
                        .iter()
                        .filter_map(|m| {
                            if m.start_sec < origin_sec || m.end_sec <= m.start_sec {
                                return None;
                            }
                            let s = m.start_sec - origin_sec;
                            let e = (m.end_sec - origin_sec).min(raw_dur_sec);
                            (e > s + 0.4).then_some((s, e))
                        })
                        .collect();
                    source_spans.sort_by(|a, b| a.0.total_cmp(&b.0));

                    if !source_spans.is_empty() {
                        let kept_hook: Vec<crate::ports::silence::KeptSegment> = source_spans
                            .iter()
                            .map(|&(start_sec, end_sec)| crate::ports::silence::KeptSegment {
                                start_sec,
                                end_sec,
                            })
                            .collect();
                        let templated_hook_out = workspace.render_dir.join("hook_templated.mp4");
                        templated_hook_cleanup = RawTempCleanup(Some(templated_hook_out.clone()));
                        match self
                            .compositor
                            .render_single_pass(
                                RenderRequest {
                                    input_video: raw_path.clone(),
                                    output_video: templated_hook_out.clone(),
                                    template: None,
                                    composition: Some(hook_comp),
                                    asset_paths: hook_asset_paths.clone(),
                                    kept_segments: Some(kept_hook),
                                    edit_plan: None,
                                },
                                cancel.clone(),
                                Box::new(|_, _| {}),
                            )
                            .await
                        {
                            Ok(rendered_hook) => {
                                // Remap moments contiguously onto the templated hook video timeline.
                                let mut cursor = 0.0f64;
                                hook_cfg.moments = source_spans
                                    .iter()
                                    .map(|&(s, e)| {
                                        let len = (e - s).max(0.4);
                                        let m = crate::domain::hook_intro::HookMoment {
                                            start_sec: cursor,
                                            end_sec: cursor + len,
                                            label: String::new(),
                                        };
                                        cursor += len;
                                        m
                                    })
                                    .collect();
                                hook_source = rendered_hook;
                                hook_origin = 0.0;
                            }
                            Err(e) => {
                                tracing::warn!(
                                    "hook template pre-render failed ({e}); falling back to raw hook source"
                                );
                            }
                        }
                    }
                }

                let rendered_clone = rendered_path.clone();
                let hook_cancel = cancel.clone();
                let hook_res = tokio::task::spawn_blocking(move || {
                    crate::adapters::hook_compiler::render_hook_intro_and_prepend_with_audio(
                        &ff,
                        &fp,
                        &hook_source,
                        hook_origin,
                        &rendered_clone,
                        &hook_cfg,
                        custom_audio_path.as_deref(),
                        &hook_cancel,
                    )
                })
                .await
                .map_err(|e| DomainError::Tool(format!("hook join error: {e}")))?;
                drop(templated_hook_cleanup);
                if let Err(e) = hook_res {
                    tracing::warn!("hook intro skipped ({e}); keeping main rendered video");
                }
            }
        }

        drop(render_permit);
        // Remove intermediate YouTube temp file immediately — NEVER delete user's original local source!
        if !is_local_source {
            let _ = std::fs::remove_file(&raw_path);
        }

        let final_dur = self.media.probe_duration(&rendered_path).await?;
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
            .configure_output(workspace_record, &out_dir, &final_name)?;
        // Persist ownership and the exact configured output volume before
        // creating any destination-side partial file.
        self.store.upsert_job_workspace(workspace_record)?;
        self.workspaces.create_output_staging(workspace_record)?;
        let final_path = self
            .workspaces
            .publish_output(workspace_record, &rendered_path)?;

        let auto_pub_req = {
            let _active = self.active_jobs();
            check_cancel(&cancel)?;
            let Some(mut finished) = self.store.get_job(job_id)? else {
                return Err(DomainError::Tool("Cancelled by user".into()));
            };
            finished.raw_file_path = None;
            finished.output_file_path = Some(final_path.to_string_lossy().into_owned());
            finished.stage = JobStage::Ready;
            finished.progress = 1.0;
            finished.status_message = format!(
                "جاهز للمعاينة والنشر ({})",
                crate::domain::clip::fmt_time(final_dur)
            );
            if !self.store.transition_job(&finished, JobStage::Rendering)? {
                return Err(DomainError::Tool("job is no longer rendering".into()));
            }
            self.emit(&finished);
            finished.auto_publish.clone().map(|mut req| {
                if req.title.trim().is_empty() {
                    req.title = finished.title.clone();
                }
                req
            })
        };

        // 5. Optional Auto-Publish: immediately upload to YouTube using pre-configured settings.
        // Resilience guarantee: if upload fails, `publish_job` keeps stage=Ready and NEVER deletes the rendered file!
        if let Some(pub_req) = auto_pub_req
            && !cancel.load(Ordering::Relaxed)
            && let Err(e) = self.publish_job(job_id, pub_req).await
        {
            tracing::warn!(
                "auto-publish failed for job {job_id} ({e}); rendered file preserved in Ready stage"
            );
        }
        Ok(())
    }

    fn update_progress(&self, job_id: &str, stage: JobStage, progress: f32, msg: String) {
        let active = self.active_jobs();
        if active
            .uploads
            .get(job_id)
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
        {
            return;
        }
        if let Ok(Some(mut job)) = self.store.get_job(job_id) {
            if !matches!(
                (job.stage, stage),
                (
                    JobStage::Queued | JobStage::Downloading,
                    JobStage::Downloading
                ) | (
                    JobStage::Downloading | JobStage::AnalyzingSilence,
                    JobStage::AnalyzingSilence
                ) | (
                    JobStage::Downloading | JobStage::AnalyzingSilence | JobStage::Rendering,
                    JobStage::Rendering
                ) | (JobStage::Uploading, JobStage::Uploading)
            ) {
                return;
            }
            let expected = job.stage;
            job.progress = monotonic_stage_progress(expected, job.progress, stage, progress);
            job.stage = stage;
            job.status_message = msg;
            if self.store.transition_job(&job, expected).unwrap_or(false) {
                self.emit(&job);
            }
        }
    }

    fn emit(&self, job: &BulkJob) {
        let _ = self.events_tx.send(JobProgressEvent {
            job_id: job.id.clone(),
            stage: job.stage,
            progress: job.progress,
            status_message: job.status_message.clone(),
            output_file_path: job.output_file_path.clone(),
            youtube_video_id: job.youtube_video_id.clone(),
            youtube_url: job.youtube_url.clone(),
            error: job.error.clone(),
        });
    }
}

fn check_cancel(cancel: &AtomicBool) -> AppResult<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(DomainError::Tool("Cancelled by user".into()));
    }
    Ok(())
}

async fn wait_for_cancel(cancel: &AtomicBool) {
    while !cancel.load(Ordering::Relaxed) {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

fn mark_upload_uncertain(job: &mut BulkJob, reason: &str) {
    job.stage = JobStage::UploadUncertain;
    job.error = Some(reason.into());
    job.status_message = "نتيجة الرفع غير مؤكدة — راجع استوديو يوتيوب قبل إعادة النشر".into();
}

fn recover_interrupted_upload(job: &mut BulkJob, reason: &str) {
    if job.youtube_video_id.is_some() {
        job.stage = JobStage::Done;
        job.progress = 1.0;
        job.error = None;
        job.status_message = "تم النشر — توقف البرنامج قبل اكتمال التنظيف المحلي".into();
    } else {
        mark_upload_uncertain(job, reason);
    }
}

fn remove_if_present(path: &str) -> AppResult<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "clip".into()
    } else {
        trimmed.chars().take(60).collect()
    }
}

/// Prevent backwards progress jumps within the same active stage (e.g. during download retries
/// or HLS -> fallback handoff), while still allowing normal resets when entering a new stage.
pub(crate) fn monotonic_stage_progress(
    prev_stage: JobStage,
    prev_progress: f32,
    next_stage: JobStage,
    next_progress: f32,
) -> f32 {
    let clamped_next = if next_progress.is_finite() {
        next_progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if prev_stage == next_stage
        && !matches!(
            next_stage,
            JobStage::Queued | JobStage::Failed | JobStage::Cancelled
        )
    {
        let clamped_prev = if prev_progress.is_finite() {
            prev_progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        clamped_prev.max(clamped_next)
    } else {
        clamped_next
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;

    #[test]
    fn monotonic_stage_progress_prevents_backwards_jump_within_same_stage() {
        assert_eq!(
            monotonic_stage_progress(JobStage::Downloading, 0.32, JobStage::Downloading, 0.04),
            0.32
        );
        assert_eq!(
            monotonic_stage_progress(JobStage::Downloading, 0.32, JobStage::Rendering, 0.50),
            0.50
        );
        assert_eq!(
            monotonic_stage_progress(JobStage::Ready, 1.0, JobStage::Uploading, 0.05),
            0.05
        );
    }
}
