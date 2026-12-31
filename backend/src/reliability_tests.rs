//! Regression tests: uploads survive client disconnects, incomplete videos are never
//! auto-published, and foreign pages cannot drive the API.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use axum::http::Request;

use crate::adapters::auto_editor::AutoEditorAdapter;
use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
use crate::adapters::sqlite_store::SqliteStore;
use crate::adapters::tool_locator::ToolPaths;
use crate::adapters::tools_bootstrap::ToolsBootstrapper;
use crate::adapters::yt_dlp::YtDlpAdapter;
use crate::api::{AppState, authorized_local_request, router};
use crate::domain::auth::{PublishRequest, YoutubeAccount};
use crate::domain::clip::QualityPreset;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::{BulkJob, JobStage};
use crate::domain::template::SilenceConfig;
use crate::ports::repository::StorePort;
use crate::ports::silence::{KeptSegment, SilenceAnalyzerPort};
use crate::ports::youtube_publisher::{UploadedVideo, YoutubePublisherPort};
use crate::services::pipeline::PipelineService;

struct SlowPublisher;

#[async_trait]
impl YoutubePublisherPort for SlowPublisher {
    fn build_oauth_url(&self, _: &str, _: &str, _: &str) -> String {
        String::new()
    }
    async fn exchange_code(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
    ) -> AppResult<YoutubeAccount> {
        Err(DomainError::Youtube("unused".into()))
    }
    async fn refresh_if_needed(
        &self,
        _: &str,
        _: &str,
        account: &YoutubeAccount,
    ) -> AppResult<YoutubeAccount> {
        Ok(account.clone())
    }
    async fn upload_video(
        &self,
        _: &YoutubeAccount,
        _: &Path,
        _: &PublishRequest,
        _: Box<dyn Fn(f32, String) + Send + Sync>,
    ) -> AppResult<UploadedVideo> {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        Ok(UploadedVideo {
            video_id: "VID_SLOW".into(),
            url: "https://youtu.be/VID_SLOW".into(),
        })
    }
    async fn set_thumbnail(
        &self,
        _: &YoutubeAccount,
        _: &str,
        _: Vec<u8>,
        _: &str,
    ) -> AppResult<()> {
        Ok(())
    }
}

fn ready_job(output_file_path: Option<String>) -> BulkJob {
    BulkJob {
        id: "job".into(),
        url: String::new(),
        title: "clip".into(),
        start_sec: 0.0,
        end_sec: 0.0,
        quality: QualityPreset::Mp4480,
        template_id: None,
        composition_snapshot: None,
        local_source_path: None,
        silence_override: None,
        target_account_id: None,
        hook_intro: None,
        auto_publish: None,
        stage: JobStage::Ready,
        progress: 1.0,
        status_message: String::new(),
        raw_file_path: None,
        output_file_path,
        youtube_video_id: None,
        youtube_url: None,
        error: None,
        warnings: Vec::new(),
        download_only: false,
        created_at: crate::domain::time::utc_now_rfc3339(),
    }
}

#[tokio::test]
async fn upload_finishes_after_the_client_disconnects() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out.mp4");
    std::fs::write(&output, b"video").unwrap();

    let store = Arc::new(SqliteStore::open(&dir.path().join("db.sqlite")).unwrap());
    let tools = ToolPaths::discover();
    let pipeline = PipelineService::new(
        store.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools)),
        Arc::new(SlowPublisher),
    );
    store
        .upsert_account(&YoutubeAccount {
            id: "acc".into(),
            channel_id: "UC".into(),
            channel_title: "Channel".into(),
            access_token: "token".into(),
            refresh_token: None,
            expires_at_epoch: i64::MAX,
        })
        .unwrap();
    store
        .upsert_job(&ready_job(Some(output.to_string_lossy().into_owned())))
        .unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = AppState::new(
        pipeline,
        ToolsBootstrapper::new(),
        dir.path().to_path_buf(),
        port,
    );
    tokio::spawn(async move { axum::serve(listener, router(state)).await });

    // The client gives up long before the upload ends, like a reloaded tab.
    let request = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(400))
        .build()
        .unwrap()
        .post(format!("http://127.0.0.1:{port}/api/jobs/job/publish"))
        .json(&serde_json::json!({
            "accountId": "acc", "title": "clip", "description": "", "tags": [],
            "privacyStatus": "private", "publishAt": null, "deleteLocalAfterUpload": false
        }))
        .send()
        .await;
    assert!(request.is_err_and(|e| e.is_timeout()));

    tokio::time::sleep(Duration::from_millis(2500)).await;
    let job = store.get_job("job").unwrap().unwrap();
    assert_eq!(job.stage, JobStage::Done, "{}", job.status_message);
}

#[test]
fn foreign_pages_cannot_drive_the_api() {
    let allowed = |path: &str, site: Option<&str>| {
        let mut request = Request::get(path).header("host", "127.0.0.1:3845");
        if let Some(site) = site {
            request = request.header("sec-fetch-site", site);
        }
        authorized_local_request(&request.body(()).unwrap(), 3845)
    };
    // `<img src=...>` on another site sends a GET with no Origin header.
    assert!(!allowed("/api/videos/hook-preview", Some("cross-site")));
    assert!(!allowed("/api/videos/hook-preview", Some("same-site")));
    assert!(allowed("/api/jobs", Some("same-origin")));
    assert!(allowed("/api/jobs", Some("none")));
    assert!(allowed("/api/health", None));
    // Google's redirect back and ordinary links to the UI are cross-site navigations.
    assert!(allowed(
        "/api/auth/youtube/callback?code=x",
        Some("cross-site")
    ));
    assert!(allowed("/", Some("cross-site")));
}

struct BrokenSilence;

#[async_trait]
impl SilenceAnalyzerPort for BrokenSilence {
    async fn analyze_kept_segments(
        &self,
        _: &Path,
        _: &SilenceConfig,
        _: Arc<std::sync::atomic::AtomicBool>,
    ) -> AppResult<Vec<KeptSegment>> {
        Err(DomainError::Tool("analyzer crashed".into()))
    }
}

#[tokio::test]
async fn an_incomplete_video_is_never_auto_published() {
    let tools = ToolPaths::discover();
    let Some(ffmpeg) = tools.ffmpeg.clone() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.mp4");
    let generated = std::process::Command::new(ffmpeg)
        .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
        .args([
            "testsrc2=size=320x180:rate=30:duration=2",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&source)
        .status()
        .unwrap();
    assert!(generated.success());

    let store = Arc::new(SqliteStore::open(&dir.path().join("db.sqlite")).unwrap());
    let mut settings = store.get_settings().unwrap();
    settings.output_dir = dir.path().join("out").to_string_lossy().into_owned();
    store.save_settings(&settings).unwrap();
    store
        .upsert_account(&YoutubeAccount {
            id: "acc".into(),
            channel_id: "UC".into(),
            channel_title: "Channel".into(),
            access_token: "token".into(),
            refresh_token: None,
            expires_at_epoch: i64::MAX,
        })
        .unwrap();

    let pipeline = PipelineService::new(
        store.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(BrokenSilence),
        Arc::new(FfmpegCompositor::new(tools)),
        Arc::new(SlowPublisher),
    );
    let mut job = ready_job(None);
    job.stage = JobStage::Queued;
    job.local_source_path = Some(source.to_string_lossy().into_owned());
    job.auto_publish = Some(PublishRequest {
        account_id: "acc".into(),
        title: "clip".into(),
        description: String::new(),
        tags: Vec::new(),
        privacy_status: "private".into(),
        publish_at: None,
        delete_local_after_upload: false,
        thumbnail_asset_id: None,
    });
    pipeline.enqueue(job).unwrap();
    pipeline.await_shutdown().await;

    let job = store.get_job("job").unwrap().unwrap();
    assert_eq!(job.stage, JobStage::Ready, "{}", job.status_message);
    assert!(job.youtube_video_id.is_none());
    assert!(job.output_file_path.is_some());
}

#[test]
fn tokens_are_encrypted_in_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db.sqlite");
    let store = SqliteStore::open(&path).unwrap();
    let account = YoutubeAccount {
        id: "acc".into(),
        channel_id: "UC".into(),
        channel_title: "Channel".into(),
        access_token: "ya29.access-secret".into(),
        refresh_token: Some("1//refresh-secret".into()),
        expires_at_epoch: 0,
    };
    store.upsert_account(&account).unwrap();

    let raw: String = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT json FROM accounts", [], |row| row.get(0))
        .unwrap();
    #[cfg(windows)]
    assert!(!raw.contains("secret"), "{raw}");
    assert!(store.get_account("acc").unwrap().unwrap() == account);
}
