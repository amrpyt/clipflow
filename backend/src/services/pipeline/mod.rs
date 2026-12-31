//! Concurrent bulk download & single-pass render pipeline with SSE progress broadcasting.
//!
//! One file per concern: `queue` (user actions), `run` (attempt lifecycle), `execute`
//! (stage order), `acquire`/`silence`/`render`/`hook_step`/`finish` (the stages),
//! `publish` (upload) and `recovery` (state after a crash).

use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;

use crate::adapters::workspace::JobWorkspaceManager;
use crate::domain::error::AppResult;
use crate::domain::job::{BulkJob, JobProgressEvent};
use crate::ports::compositor::VideoCompositorPort;
use crate::ports::media_source::MediaSourcePort;
use crate::ports::repository::StorePort;
use crate::ports::silence::SilenceAnalyzerPort;
use crate::ports::youtube_publisher::YoutubePublisherPort;

mod acquire;
mod activity;
mod execute;
mod files;
mod finish;
mod hook_step;
mod limits;
mod progress;
mod publish;
mod queue;
mod recovery;
mod render;
mod run;
mod shared_source;
mod silence;

use activity::JobActivity;
use limits::ConcurrencyLimit;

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
    sources: Arc<shared_source::SharedSources>,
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
            sources: Arc::default(),
        })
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
            warnings: job.warnings.clone(),
        });
    }
}
