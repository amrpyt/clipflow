//! Concurrent bulk download & single-pass render worker pool with SSE progress broadcasting.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use tokio::sync::{Semaphore, broadcast};

use crate::domain::auth::PublishRequest;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::{BulkJob, JobProgressEvent, JobStage};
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
    dl_sem: Arc<RwLock<Arc<Semaphore>>>,
    render_sem: Arc<Semaphore>,
    cancels: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    events_tx: broadcast::Sender<JobProgressEvent>,
}

impl PipelineService {
    pub fn new(
        store: Arc<dyn StorePort>,
        media: Arc<dyn MediaSourcePort>,
        silence: Arc<dyn SilenceAnalyzerPort>,
        compositor: Arc<dyn VideoCompositorPort>,
        publisher: Arc<dyn YoutubePublisherPort>,
    ) -> Self {
        let settings = store.get_settings().unwrap_or_default();
        let dl_permits = settings.max_concurrent_downloads.clamp(1, 8);
        let render_permits = settings.max_concurrent_renders.clamp(1, 4);
        let (events_tx, _) = broadcast::channel(256);

        // Recover any orphaned active jobs left from a previous app close so they never stay stuck at 5%.
        if let Ok(existing) = store.list_jobs() {
            for mut j in existing {
                if matches!(
                    j.stage,
                    JobStage::Queued
                        | JobStage::Downloading
                        | JobStage::AnalyzingSilence
                        | JobStage::Rendering
                        | JobStage::Uploading
                ) {
                    j.stage = JobStage::Cancelled;
                    j.status_message = "توقفت المهمة عند إغلاق البرنامج — اضغط إعادة المحاولة".into();
                    let _ = store.upsert_job(&j);
                }
            }
        }
        Self {
            store,
            media,
            silence,
            compositor,
            publisher,
            dl_sem: Arc::new(RwLock::new(Arc::new(Semaphore::new(dl_permits)))),
            render_sem: Arc::new(Semaphore::new(render_permits)),
            cancels: Arc::new(Mutex::new(HashMap::new())),
            events_tx,
        }
    }

    pub fn set_max_concurrent_downloads(&self, n: usize) {
        let permits = n.clamp(1, 8);
        if let Ok(mut guard) = self.dl_sem.write() {
            *guard = Arc::new(Semaphore::new(permits));
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<JobProgressEvent> {
        self.events_tx.subscribe()
    }

    pub fn enqueue(&self, job: BulkJob) -> AppResult<BulkJob> {
        self.store.upsert_job(&job)?;
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(job.id.clone(), cancel.clone());
        self.emit(&job);

        let svc = self.clone();
        let job_id = job.id.clone();
        tokio::spawn(async move {
            svc.run_job(job_id, cancel).await;
        });
        Ok(job)
    }

    pub fn cancel_job(&self, job_id: &str) -> AppResult<()> {
        if let Some(flag) = self
            .cancels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(job_id)
        {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(mut job) = self.store.get_job(job_id)?
            && !matches!(job.stage, JobStage::Ready | JobStage::Done | JobStage::Failed)
        {
            job.stage = JobStage::Cancelled;
            job.status_message = "تم الإلغاء".into();
            self.store.upsert_job(&job)?;
            self.emit(&job);
        }
        Ok(())
    }

    pub fn retry_job(&self, job_id: &str) -> AppResult<BulkJob> {
        let mut job = self
            .store
            .get_job(job_id)?
            .ok_or_else(|| DomainError::NotFound(format!("job {job_id}")))?;
        if matches!(
            job.stage,
            JobStage::Queued
                | JobStage::Downloading
                | JobStage::AnalyzingSilence
                | JobStage::Rendering
                | JobStage::Uploading
        ) {
            return Err(DomainError::InvalidInput("المهمة شغالة بالفعل حالياً".into()));
        }
        job.stage = JobStage::Queued;
        job.progress = 0.0;
        job.error = None;
        job.created_at = chrono::Utc::now().to_rfc3339();
        job.status_message = "في الطابور — جاري إعادة المحاولة...".into();
        self.enqueue(job)
    }

    /// Upload a rendered job to YouTube, optionally deleting local temp & rendered files on confirmation.
    pub async fn publish_job(&self, job_id: &str, req: PublishRequest) -> AppResult<UploadedVideo> {
        let mut job = self
            .store
            .get_job(job_id)?
            .ok_or_else(|| DomainError::NotFound(format!("job {job_id}")))?;
        if matches!(job.stage, JobStage::Uploading | JobStage::Done) {
            return Err(DomainError::InvalidInput("الفيديو قيد الرفع أو تم رفعه بالفعل".into()));
        }
        let out_path = job
            .output_file_path
            .as_deref()
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .ok_or_else(|| DomainError::InvalidInput("Job output video is not ready on disk".into()))?;

        let settings = self.store.get_settings()?;
        let raw_acc = self
            .store
            .get_account(&req.account_id)?
            .ok_or_else(|| DomainError::NotFound("YouTube account not found".into()))?;
        let acc = self
            .publisher
            .refresh_if_needed(&settings.google_client_id, &settings.google_client_secret, &raw_acc)
            .await?;
        self.store.upsert_account(&acc)?;

        job.stage = JobStage::Uploading;
        job.progress = 0.05;
        job.status_message = "جاري الرفع على يوتيوب...".into();
        self.store.upsert_job(&job)?;
        self.emit(&job);

        let svc = self.clone();
        let jid = job.id.clone();
        let uploaded = self
            .publisher
            .upload_video(
                &acc,
                &out_path,
                &req,
                Box::new(move |pct, msg| {
                    svc.update_progress(&jid, JobStage::Uploading, pct, msg);
                }),
            )
            .await;

        match uploaded {
            Ok(info) => {
                if let Some(thumb_id) = req.thumbnail_asset_id.as_deref().filter(|s| !s.trim().is_empty())
                    && let Ok(Some(asset)) = self.store.get_asset(thumb_id)
                    && let Ok(bytes) = tokio::fs::read(&asset.file_path).await
                {
                    let mime = mime_guess::from_path(&asset.file_path)
                        .first_or_octet_stream()
                        .to_string();
                    let _ = self.publisher.set_thumbnail(&acc, &info.video_id, bytes, &mime).await;
                }
                if req.delete_local_after_upload {
                    if job.local_source_path.is_none()
                        && let Some(raw) = &job.raw_file_path
                    {
                        let _ = std::fs::remove_file(raw);
                    }
                    let _ = std::fs::remove_file(&out_path);
                    job.raw_file_path = None;
                    job.output_file_path = None;
                }
                job.stage = JobStage::Done;
                job.progress = 1.0;
                job.youtube_video_id = Some(info.video_id.clone());
                job.youtube_url = Some(info.url.clone());
                job.status_message = if req.delete_local_after_upload {
                    "تم الرفع على يوتيوب وتنظيف الملفات المؤقتة".into()
                } else {
                    "تم الرفع على يوتيوب بنجاح".into()
                };
                self.store.upsert_job(&job)?;
                self.emit(&job);
                Ok(info)
            }
            Err(e) => {
                job.stage = JobStage::Ready;
                job.error = Some(e.to_string());
                job.status_message = format!("Upload failed: {e}");
                self.store.upsert_job(&job)?;
                self.emit(&job);
                Err(e)
            }
        }
    }

    async fn run_job(&self, job_id: String, cancel: Arc<AtomicBool>) {
        let res = self.execute_pipeline(&job_id, cancel.clone()).await;
        self.cancels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&job_id);

        if let Err(e) = res
            && let Ok(Some(mut job)) = self.store.get_job(&job_id)
        {
            if cancel.load(Ordering::Relaxed) {
                job.stage = JobStage::Cancelled;
                job.status_message = "تم الإلغاء".into();
            } else {
                job.stage = JobStage::Failed;
                job.error = Some(e.to_string());
                job.status_message = format!("حدث خطأ: {e}");
            }
            let _ = self.store.upsert_job(&job);
            self.emit(&job);
        }
    }

    async fn execute_pipeline(&self, job_id: &str, cancel: Arc<AtomicBool>) -> AppResult<()> {
        let mut job = self
            .store
            .get_job(job_id)?
            .ok_or_else(|| DomainError::NotFound(format!("job {job_id}")))?;
        let settings = self.store.get_settings()?;
        let out_dir = PathBuf::from(&settings.output_dir);
        let temp_dir = out_dir.join(".tmp");
        std::fs::create_dir_all(&out_dir)?;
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
            self.update_progress(job_id, JobStage::Downloading, 0.38, "جاري تجهيز الملف المحلي...".into());
            crate::ports::media_source::AcquisitionResult {
                file_path: local_path,
                media_origin_us: 0,
                requested_start_us: (job.start_sec.max(0.0) * 1_000_000.0).round() as i64,
                requested_end_us: (job.end_sec.max(0.0) * 1_000_000.0).round() as i64,
                fallback_reason: None,
            }
        } else {
            let sem = self
                .dl_sem
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            let _permit = sem.acquire_owned().await.map_err(|_| DomainError::Tool("download semaphore closed".into()))?;
            self.update_progress(job_id, JobStage::Downloading, 0.05, "جاري الاتصال بيوتيوب وبدء التحميل...".into());
            let svc = self.clone();
            let jid = job_id.to_string();
            self.media
                .download_section(
                    SectionDownloadRequest {
                        url: job.url.clone(),
                        start_sec: job.start_sec,
                        end_sec: job.end_sec,
                        quality: job.quality,
                        output_dir: temp_dir,
                        cookies_file: (!settings.cookies_file.trim().is_empty()).then(|| settings.cookies_file.clone()),
                    },
                    cancel.clone(),
                    Box::new(move |pct, msg| {
                        svc.update_progress(&jid, JobStage::Downloading, pct * 0.40, msg);
                    }),
                )
                .await?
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
            let Some(mut fresh) = self.store.get_job(job_id)? else {
                return Err(DomainError::Tool("Cancelled by user".into()));
            };
            if fresh.stage == JobStage::Cancelled {
                return Err(DomainError::Tool("Cancelled by user".into()));
            }
            fresh.raw_file_path = Some(raw_path.to_string_lossy().into_owned());
            self.store.upsert_job(&fresh)?;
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

        let fallback_dur = if job.end_sec > job.start_sec {
            job.end_sec - job.start_sec
        } else {
            1.0
        };
        let media_dur_sec = self.media.probe_duration(&raw_path).await.unwrap_or(fallback_dur);
        let media_dur_us = (media_dur_sec * 1_000_000.0).round() as i64;

        let speech_intervals: Option<Vec<crate::domain::edit_plan::TimeIntervalUs>> = if silence_cfg.enabled {
            self.update_progress(job_id, JobStage::AnalyzingSilence, 0.45, "جاري تحليل وقص السكتات...".into());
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
                    tracing::warn!("silence analysis skipped ({e}); keeping exact trimmed interval");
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
        let final_out = out_dir.join(format!("{safe_name}-{}.mp4", &job.id[..8]));
        let asset_paths: HashMap<String, PathBuf> = self
            .store
            .list_assets()?
            .into_iter()
            .map(|a| (a.id, PathBuf::from(a.file_path)))
            .collect();

        let rendered_path = {
            let _permit = self
                .render_sem
                .acquire()
                .await
                .map_err(|_| DomainError::Tool("render semaphore closed".into()))?;
            self.update_progress(job_id, JobStage::Rendering, 0.50, "جاري تجهيز ورندر الفيديو...".into());
            let svc = self.clone();
            let jid = job_id.to_string();
            self.compositor
                .render_single_pass(
                    RenderRequest {
                        input_video: raw_path.clone(),
                        output_video: final_out,
                        template: None,
                        composition,
                        asset_paths,
                        kept_segments,
                        edit_plan: Some(edit_plan),
                    },
                    cancel.clone(),
                    Box::new(move |pct, msg| {
                        svc.update_progress(&jid, JobStage::Rendering, 0.50 + pct * 0.49, msg);
                    }),
                )
                .await?
        };

        // 4. Optional Dynamic Hook Intro ("تشاهدون في هذا الفيديو...") prepended with visual filter & flash transition
        if let Some(hook_cfg) = job.hook_intro.clone()
            && hook_cfg.enabled
            && !hook_cfg.moments.is_empty()
        {
            self.update_progress(job_id, JobStage::Rendering, 0.96, "جاري تجهيز انترو الهوك والفلاش...".into());
            let tools = crate::adapters::tool_locator::ToolPaths::discover();
            if let (Some(ff), Some(fp)) = (tools.ffmpeg, tools.ffprobe) {
                let raw_clone = raw_path.clone();
                let rendered_clone = rendered_path.clone();
                let origin_sec = (acq.media_origin_us as f64) / 1_000_000.0;
                let hook_res = tokio::task::spawn_blocking(move || {
                    crate::adapters::hook_compiler::render_hook_intro_and_prepend(
                        &ff,
                        &fp,
                        &raw_clone,
                        origin_sec,
                        &rendered_clone,
                        &hook_cfg,
                    )
                })
                .await
                .map_err(|e| DomainError::Tool(format!("hook join error: {e}")))?;
                if let Err(e) = hook_res {
                    tracing::warn!("hook intro skipped ({e}); keeping main rendered video");
                }
            }
        }

        // Remove intermediate YouTube temp file immediately — NEVER delete user's original local source!
        if !is_local_source {
            let _ = std::fs::remove_file(&raw_path);
        }

        let final_dur = self.media.probe_duration(&rendered_path).await.ok();

        let auto_pub_req = if let Some(mut finished) = self.store.get_job(job_id)? {
            finished.raw_file_path = None;
            finished.output_file_path = Some(rendered_path.to_string_lossy().into_owned());
            finished.stage = JobStage::Ready;
            finished.progress = 1.0;
            finished.status_message = match final_dur {
                Some(d) => format!("جاهز للمعاينة والنشر ({})", crate::domain::clip::fmt_time(d)),
                None => "جاهز للمعاينة والنشر".into(),
            };
            self.store.upsert_job(&finished)?;
            self.emit(&finished);
            finished.auto_publish.clone().map(|mut req| {
                if req.title.trim().is_empty() {
                    req.title = finished.title.clone();
                }
                req
            })
        } else {
            None
        };

        // 5. Optional Auto-Publish: immediately upload to YouTube using pre-configured settings.
        // Resilience guarantee: if upload fails, `publish_job` keeps stage=Ready and NEVER deletes the rendered file!
        if let Some(pub_req) = auto_pub_req
            && !cancel.load(Ordering::Relaxed)
            && let Err(e) = self.publish_job(job_id, pub_req).await
        {
            tracing::warn!("auto-publish failed for job {job_id} ({e}); rendered file preserved in Ready stage");
        }
        Ok(())
    }

    fn update_progress(&self, job_id: &str, stage: JobStage, progress: f32, msg: String) {
        if let Ok(Some(mut job)) = self.store.get_job(job_id) {
            if matches!(job.stage, JobStage::Cancelled | JobStage::Failed | JobStage::Done) {
                return;
            }
            job.stage = stage;
            job.progress = progress.clamp(0.0, 1.0);
            job.status_message = msg;
            let _ = self.store.upsert_job(&job);
            self.emit(&job);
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
