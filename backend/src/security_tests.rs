//! Security/storage regressions. Kept separate from the existing behavioral tests.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart};
use axum::http::{Method, Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::IntoResponse;
use axum::routing::post;

use crate::adapters::release_integrity::{
    parse_sha256_digest, sha256_matches, validate_github_asset_metadata,
};
use crate::adapters::sqlite_store::SqliteStore;
use crate::adapters::tools_bootstrap::install_verified_files;
use crate::adapters::{
    auto_editor::AutoEditorAdapter, ffmpeg_compositor::FfmpegCompositor, tool_locator::ToolPaths,
    yt_dlp::YtDlpAdapter,
};
use crate::api::{
    EnqueueBulkBody, authorized_local_request, checked_asset_path, consume_oauth_state,
    issue_oauth_state, preserve_blank_secret, read_bounded_field, select_channel_binding,
    validate_bulk_request, validate_preview_url, validate_uploaded_image,
};
use crate::domain::auth::{AppSettings, PublicAppSettings, PublishRequest, YoutubeAccount};
use crate::domain::clip::QualityPreset;
use crate::domain::composition::{CanvasBackground, ChannelBinding, CompositionDocument};
use crate::domain::edit_plan::RationalFps;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::{BulkJob, JobStage};
use crate::domain::template::{
    BackgroundSpec, FrameStyle, MediaAsset, SilenceConfig, VideoTemplate,
};
use crate::ports::repository::StorePort;
use crate::ports::youtube_publisher::{UploadedVideo, YoutubePublisherPort};
use crate::services::pipeline::PipelineService;
use crate::should_replace_running_version;
use async_trait::async_trait;
use sha2::Digest;

#[test]
fn local_request_guard_rejects_rebinding_and_cross_origin() {
    let request = |host: &str, origin: Option<&str>| {
        let mut builder = Request::builder()
            .method(Method::POST)
            .uri("/api/settings")
            .header(header::HOST, host);
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        builder.body(()).unwrap()
    };
    assert!(authorized_local_request(
        &request("localhost:3845", None),
        3845
    ));
    assert!(authorized_local_request(
        &request("127.0.0.1:3845", Some("http://localhost:5173")),
        3845
    ));
    assert!(authorized_local_request(
        &request("localhost:3845", Some("http://localhost:3845")),
        3845
    ));
    assert!(!authorized_local_request(
        &request("evil.test:3845", None),
        3845
    ));
    assert!(!authorized_local_request(
        &request("localhost:3846", None),
        3845
    ));
    assert!(!authorized_local_request(
        &request("localhost:3845", Some("https://evil.test")),
        3845
    ));
    assert!(!authorized_local_request(
        &request("localhost:3845", Some("null")),
        3845
    ));
    assert!(!authorized_local_request(
        &request("localhost:3845", Some("http://localhost:3845.evil.test")),
        3845
    ));
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/app/shutdown")
        .header(header::HOST, "localhost:3845")
        .header("sec-fetch-site", "cross-site")
        .body(())
        .unwrap();
    assert!(!authorized_local_request(&req, 3845));
}

#[test]
fn single_instance_never_overwrites_newer_or_unknown_versions() {
    let current = env!("CARGO_PKG_VERSION");
    let patch = env!("CARGO_PKG_VERSION_PATCH").parse::<u64>().unwrap();
    let newer = format!(
        "v{}.{}.{}",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        patch + 1
    );
    assert!(should_replace_running_version("2.3.2"));
    assert!(!should_replace_running_version(current));
    assert!(!should_replace_running_version(&newer));
    assert!(!should_replace_running_version("unknown"));
    assert!(!should_replace_running_version(""));
}

#[test]
fn github_download_integrity_rejects_tamper_missing_digest_and_redirects() {
    const HEX: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let expected = parse_sha256_digest(&format!("sha256:{HEX}")).unwrap();
    assert!(sha256_matches(b"abc", &expected));
    assert!(!sha256_matches(b"tampered", &expected));
    assert!(parse_sha256_digest(HEX).is_err());
    assert!(parse_sha256_digest("sha256:abc").is_err());
    let trusted = "https://github.com/amrpyt/clipflow/releases/download/v2.3.2/ClipFlow.exe";
    assert!(
        validate_github_asset_metadata(
            "amrpyt",
            "clipflow",
            "ClipFlow.exe",
            trusted,
            Some(&format!("sha256:{HEX}")),
            1_000_000
        )
        .is_ok()
    );
    assert!(
        validate_github_asset_metadata(
            "amrpyt",
            "clipflow",
            "ClipFlow.exe",
            trusted,
            None,
            1_000_000
        )
        .is_err()
    );
    assert!(
        validate_github_asset_metadata(
            "amrpyt",
            "clipflow",
            "ClipFlow.exe",
            "https://evil.example/ClipFlow.exe",
            Some(&format!("sha256:{HEX}")),
            1_000_000
        )
        .is_err()
    );
    assert!(
        validate_github_asset_metadata(
            "amrpyt",
            "clipflow",
            "ClipFlow.exe",
            trusted,
            Some(&format!("sha256:{HEX}")),
            512 * 1024 * 1024 + 1
        )
        .is_err()
    );
}

#[test]
fn verified_install_stages_full_batch_before_replacing_tools() {
    let dir = tempfile::tempdir().unwrap();
    let src_a = dir.path().join("incoming-a.exe");
    let src_b = dir.path().join("incoming-b.exe");
    let dest_a = dir.path().join("a.exe");
    let dest_b = dir.path().join("b.exe");
    std::fs::write(&dest_a, b"original-a").unwrap();
    std::fs::write(&dest_b, b"original-b").unwrap();
    // A missing second artifact must never replace either existing executable.
    assert!(
        install_verified_files(&[
            (dir.path().join("missing.exe"), dest_a.clone()),
            (src_b.clone(), dest_b.clone()),
        ])
        .is_err()
    );
    assert_eq!(std::fs::read(&dest_a).unwrap(), b"original-a");
    assert_eq!(std::fs::read(&dest_b).unwrap(), b"original-b");
    std::fs::write(&src_a, b"verified-a").unwrap();
    std::fs::write(&src_b, b"verified-b").unwrap();
    install_verified_files(&[(src_a, dest_a.clone()), (src_b, dest_b.clone())]).unwrap();
    assert_eq!(std::fs::read(&dest_a).unwrap(), b"verified-a");
    assert_eq!(std::fs::read(&dest_b).unwrap(), b"verified-b");
    let directory = dir.path().join("spoofed.exe");
    std::fs::create_dir(&directory).unwrap();
    let extra = dir.path().join("extra.exe");
    std::fs::write(&extra, b"verified-extra").unwrap();
    assert!(install_verified_files(&[(extra, directory)]).is_err());
}

#[tokio::test]
async fn local_request_guard_rejects_real_http_mutations() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = Router::new()
        .route("/mutate", post(|| async { StatusCode::NO_CONTENT }))
        .layer(middleware::from_fn(
            move |req: Request<Body>, next: Next| async move {
                if !authorized_local_request(&req, port) {
                    return (StatusCode::FORBIDDEN, "Untrusted Host or Origin").into_response();
                }
                next.run(req).await
            },
        ));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{port}/mutate");
    assert_eq!(
        client
            .post(&url)
            .header(header::ORIGIN, "https://evil.example")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        client
            .post(&url)
            .header(header::HOST, "evil.example")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        client
            .post(&url)
            .header("sec-fetch-site", "cross-site")
            .send()
            .await
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        client
            .post(&url)
            .header(header::ORIGIN, "http://localhost:5173")
            .send()
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(client.post(&url).send().await.unwrap().status(), 204);
    server.abort();
}

#[tokio::test]
async fn multipart_field_rejects_oversize_before_buffering() {
    async fn receive(mut multipart: Multipart) -> StatusCode {
        let Ok(Some(field)) = multipart.next_field().await else {
            return StatusCode::BAD_REQUEST;
        };
        match read_bounded_field(field, 5).await {
            Ok(_) => StatusCode::NO_CONTENT,
            Err(_) => StatusCode::PAYLOAD_TOO_LARGE,
        }
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = Router::new().route(
        "/multipart",
        post(receive).layer(DefaultBodyLimit::max(1024)),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{port}/multipart");
    for (payload, expected) in [("12345", 204), ("123456", 413)] {
        let body = format!(
            "--boundary\r\nContent-Disposition: form-data; name=\"file\"; filename=\"x.txt\"\r\nContent-Type: text/plain\r\n\r\n{payload}\r\n--boundary--\r\n"
        );
        let res = client
            .post(&url)
            .header(
                header::CONTENT_TYPE,
                "multipart/form-data; boundary=boundary",
            )
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), expected, "{payload}");
    }
    server.abort();
}

#[test]
fn uploaded_images_are_sniffed_and_dimensions_bounded() {
    use std::io::Cursor;
    let image = image::DynamicImage::new_rgb8(2, 2);
    let mut png = Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    assert_eq!(validate_uploaded_image(&png.into_inner()).unwrap(), "png");
    let mut jpeg = Cursor::new(Vec::new());
    image.write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
    assert_eq!(validate_uploaded_image(&jpeg.into_inner()).unwrap(), "jpg");
    assert!(validate_uploaded_image(b"GIF89a").is_err());
    assert!(validate_uploaded_image(b"not an image").is_err());
    assert!(validate_uploaded_image(&vec![0; 15 * 1024 * 1024 + 1]).is_err());
    let giant = image::DynamicImage::new_rgb8(8193, 1);
    let mut large_png = Cursor::new(Vec::new());
    giant
        .write_to(&mut large_png, image::ImageFormat::Png)
        .unwrap();
    assert!(validate_uploaded_image(&large_png.into_inner()).is_err());
}

#[test]
fn oauth_state_is_single_use_and_expires() {
    let states = Mutex::new(HashMap::new());
    issue_oauth_state(&states, "one-time");
    assert!(!consume_oauth_state(&states, Some("forged")));
    assert!(consume_oauth_state(&states, Some("one-time")));
    assert!(!consume_oauth_state(&states, Some("one-time")));
    states
        .lock()
        .unwrap()
        .insert("old".into(), Instant::now() - Duration::from_secs(601));
    assert!(!consume_oauth_state(&states, Some("old")));
    assert!(!consume_oauth_state(&states, None));
}

#[test]
fn settings_never_return_secret_and_blank_put_preserves_it() {
    let old = AppSettings {
        google_client_secret: "PRIVATE-MUST-NOT-LEAK".into(),
        google_client_id: "client-id".into(),
        output_dir: "output".into(),
        cookies_file: "cookies".into(),
        max_concurrent_downloads: 3,
        max_concurrent_renders: 1,
    };
    let mut incoming = old.clone();
    incoming.google_client_secret.clear();
    preserve_blank_secret(&mut incoming, &old);
    assert_eq!(incoming.google_client_secret, old.google_client_secret);
    let payload = serde_json::to_string(&PublicAppSettings::from(&incoming)).unwrap();
    assert!(!payload.contains("PRIVATE-MUST-NOT-LEAK"));
    assert!(!format!("{incoming:?}").contains("PRIVATE-MUST-NOT-LEAK"));
    assert!(payload.contains("\"googleClientSecret\":\"\""));
    assert!(payload.contains("\"hasGoogleClientSecret\":true"));
    incoming.google_client_secret = "REPLACEMENT".into();
    preserve_blank_secret(&mut incoming, &old);
    assert_eq!(incoming.google_client_secret, "REPLACEMENT");
    let account = YoutubeAccount {
        id: "test".into(),
        channel_id: "channel".into(),
        channel_title: "test".into(),
        access_token: "ACCESS-MUST-NOT-LEAK".into(),
        refresh_token: Some("REFRESH-MUST-NOT-LEAK".into()),
        expires_at_epoch: 0,
    };
    let debug = format!("{account:?}");
    assert!(!debug.contains("ACCESS-MUST-NOT-LEAK"));
    assert!(!debug.contains("REFRESH-MUST-NOT-LEAK"));
}

#[test]
fn data_root_has_one_owner_even_on_different_ports() {
    let tmp = tempfile::tempdir().unwrap();
    let lock = crate::lock_data_root(tmp.path()).unwrap();
    assert!(crate::lock_data_root(tmp.path()).is_err());
    drop(lock);
    assert!(crate::lock_data_root(tmp.path()).is_ok());
}

#[tokio::test(flavor = "current_thread")]
async fn shutdown_cancels_queued_work_and_update_reservation_excludes_jobs() {
    use crate::adapters::{
        auto_editor::AutoEditorAdapter, ffmpeg_compositor::FfmpegCompositor,
        tool_locator::ToolPaths, youtube_api::YoutubeApiAdapter, yt_dlp::YtDlpAdapter,
    };
    use crate::domain::job::JobStage;
    use crate::services::pipeline::PipelineService;
    use std::sync::Arc;
    let tmp = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open(&tmp.path().join("test.sqlite")).unwrap());
    let tools = ToolPaths::discover();
    let pipeline = PipelineService::new(
        store.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools)),
        Arc::new(YoutubeApiAdapter::new()),
    );
    let job: BulkJob = serde_json::from_value(serde_json::json!({
        "id": "shutdown-test", "url": "", "title": "Clip", "startSec": 0.0, "endSec": 1.0,
        "quality": "mp41080", "stage": "queued", "progress": 0.0,
        "statusMessage": "queued", "localSourcePath": tmp.path().join("nonexistent.mp4").to_string_lossy(),
        "createdAt": "2026-12-12T00:00:00Z"
    })).unwrap();
    let update = pipeline.begin_update().unwrap();
    assert!(pipeline.enqueue(job.clone()).is_err());
    assert!(pipeline.begin_shutdown().is_err());
    drop(update);
    pipeline.enqueue(job.clone()).unwrap();
    assert!(pipeline.begin_update().is_err());
    pipeline.begin_shutdown().unwrap();
    tokio::time::timeout(Duration::from_secs(2), pipeline.await_shutdown())
        .await
        .unwrap();
    assert_eq!(
        store.get_job(&job.id).unwrap().unwrap().stage,
        JobStage::Cancelled
    );
    assert!(pipeline.retry_job(&job.id).is_err());
    assert!(pipeline.enqueue(job).is_err());
}

#[test]
fn restart_recovers_active_jobs_but_never_retries_uncertain_uploads() {
    use crate::adapters::{
        auto_editor::AutoEditorAdapter, ffmpeg_compositor::FfmpegCompositor,
        tool_locator::ToolPaths, youtube_api::YoutubeApiAdapter, yt_dlp::YtDlpAdapter,
    };
    use crate::domain::job::JobStage;
    use crate::services::pipeline::PipelineService;
    use std::sync::Arc;

    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("restart.sqlite");
    let stored = SqliteStore::open(&db).unwrap();
    let sample = |id: &str, stage: JobStage| -> BulkJob {
        let mut job: BulkJob = serde_json::from_value(serde_json::json!({
            "id": id, "url": "https://www.youtube.com/watch?v=fixture",
            "title": "Fixture", "startSec": 0.0, "endSec": 2.0,
            "quality": "mp41080", "stage": "queued", "progress": 0.3,
            "statusMessage": "in progress", "createdAt": "2026-12-12T00:00:00Z"
        }))
        .unwrap();
        job.stage = stage;
        job
    };
    let statuses = [
        ("queued", JobStage::Queued, JobStage::Cancelled),
        ("download", JobStage::Downloading, JobStage::Cancelled),
        ("silence", JobStage::AnalyzingSilence, JobStage::Cancelled),
        ("render", JobStage::Rendering, JobStage::Cancelled),
        (
            "upload-unknown",
            JobStage::Uploading,
            JobStage::UploadUncertain,
        ),
        (
            "already-uncertain",
            JobStage::UploadUncertain,
            JobStage::UploadUncertain,
        ),
        ("ready", JobStage::Ready, JobStage::Ready),
        ("complete", JobStage::Done, JobStage::Done),
        ("failed", JobStage::Failed, JobStage::Failed),
        ("cancelled", JobStage::Cancelled, JobStage::Cancelled),
    ];
    for (id, before, _) in statuses {
        stored.upsert_job(&sample(id, before)).unwrap();
    }
    let mut confirmed = sample("upload-confirmed", JobStage::Uploading);
    confirmed.youtube_video_id = Some("abcdefghijk".into());
    confirmed.youtube_url = Some("https://youtu.be/abcdefghijk".into());
    stored.upsert_job(&confirmed).unwrap();
    drop(stored);

    let reopened = Arc::new(SqliteStore::open(&db).unwrap());
    let tools = ToolPaths {
        yt_dlp: None,
        ffmpeg: None,
        ffprobe: None,
        auto_editor: None,
        deno: None,
    };
    // Constructing the actual pipeline is startup recovery; all adapters stay inert.
    let _pipeline = PipelineService::new(
        reopened.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools)),
        Arc::new(YoutubeApiAdapter::new()),
    );
    for (id, _, expected) in statuses {
        let recovered = reopened.get_job(id).unwrap().unwrap();
        assert_eq!(recovered.stage, expected, "{id}");
        if expected == JobStage::UploadUncertain {
            assert!(recovered.youtube_video_id.is_none());
            assert!(recovered.output_file_path.is_none());
        }
    }
    let confirmed = reopened.get_job("upload-confirmed").unwrap().unwrap();
    assert_eq!(confirmed.stage, JobStage::Done);
    assert_eq!(confirmed.youtube_video_id.as_deref(), Some("abcdefghijk"));
    assert_eq!(
        confirmed.youtube_url.as_deref(),
        Some("https://youtu.be/abcdefghijk")
    );
    drop(_pipeline);
    drop(reopened);
    let reopened = SqliteStore::open(&db).unwrap();
    assert_eq!(
        reopened.get_job("upload-unknown").unwrap().unwrap().stage,
        JobStage::UploadUncertain
    );
    assert_eq!(
        reopened.get_job("render").unwrap().unwrap().stage,
        JobStage::Cancelled
    );
}

#[tokio::test(flavor = "current_thread")]
async fn shutdown_waits_for_fake_worker_to_finish_and_persist_cancellation() {
    use crate::adapters::{
        auto_editor::AutoEditorAdapter, ffmpeg_compositor::FfmpegCompositor,
        tool_locator::ToolPaths, youtube_api::YoutubeApiAdapter,
    };
    use crate::domain::{
        clip::{TranscriptSegment, VideoMetadata},
        error::{AppResult, DomainError},
        job::JobStage,
    };
    use crate::ports::media_source::{AcquisitionResult, MediaSourcePort, SectionDownloadRequest};
    use crate::services::pipeline::PipelineService;
    use std::{
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    struct PausedDownloader {
        entered: tokio::sync::Notify,
        release: tokio::sync::Notify,
        saw_cancel: AtomicBool,
    }
    #[async_trait::async_trait]
    impl MediaSourcePort for PausedDownloader {
        async fn fetch_metadata(&self, _: &str, _: Option<&str>) -> AppResult<VideoMetadata> {
            unreachable!()
        }
        async fn fetch_transcript(
            &self,
            _: &str,
            _: Option<&str>,
        ) -> AppResult<Vec<TranscriptSegment>> {
            unreachable!()
        }
        async fn extract_frame_png(&self, _: &str, _: f64) -> AppResult<Vec<u8>> {
            unreachable!()
        }
        async fn download_section(
            &self,
            _: SectionDownloadRequest,
            cancel: Arc<AtomicBool>,
            _: Box<dyn Fn(f32, String) + Send + Sync>,
        ) -> AppResult<AcquisitionResult> {
            self.entered.notify_one();
            self.release.notified().await;
            self.saw_cancel
                .store(cancel.load(Ordering::SeqCst), Ordering::SeqCst);
            Err(DomainError::Tool("fake worker stopped".into()))
        }
        async fn probe_duration(&self, _: &Path) -> AppResult<f64> {
            unreachable!()
        }
    }

    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("safe-shutdown.sqlite");
    let store = Arc::new(SqliteStore::open(&db).unwrap());
    let mut settings = store.get_settings().unwrap();
    settings.output_dir = tmp.path().join("output").to_string_lossy().to_string();
    store.save_settings(&settings).unwrap();
    let media = Arc::new(PausedDownloader {
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
        saw_cancel: AtomicBool::new(false),
    });
    let tools = ToolPaths {
        yt_dlp: None,
        ffmpeg: None,
        ffprobe: None,
        auto_editor: None,
        deno: None,
    };
    let pipeline = PipelineService::new(
        store.clone(),
        media.clone(),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools)),
        Arc::new(YoutubeApiAdapter::new()),
    );
    let job: BulkJob = serde_json::from_value(serde_json::json!({
        "id": "safe-shutdown", "url": "https://www.youtube.com/watch?v=fixture",
        "title": "Fake only", "startSec": 0.0, "endSec": 5.0,
        "quality": "mp41080", "stage": "queued", "progress": 0.0,
        "statusMessage": "queued", "createdAt": "2026-12-12T00:00:00Z"
    }))
    .unwrap();
    pipeline.enqueue(job.clone()).unwrap();
    tokio::time::timeout(Duration::from_secs(2), media.entered.notified())
        .await
        .unwrap();
    pipeline.begin_shutdown().unwrap();
    assert!(pipeline.enqueue(job.clone()).is_err());
    let mut stopping = Box::pin(pipeline.await_shutdown());
    assert!(
        tokio::time::timeout(Duration::from_millis(150), &mut stopping)
            .await
            .is_err(),
        "shutdown returned while fake downloader still owned work"
    );
    assert!(!media.saw_cancel.load(Ordering::SeqCst));
    media.release.notify_one();
    tokio::time::timeout(Duration::from_secs(2), stopping)
        .await
        .unwrap();
    assert!(media.saw_cancel.load(Ordering::SeqCst));
    assert_eq!(
        store.get_job(&job.id).unwrap().unwrap().stage,
        JobStage::Cancelled
    );
    drop(pipeline);
    drop(store);
    assert_eq!(
        SqliteStore::open(&db)
            .unwrap()
            .get_job(&job.id)
            .unwrap()
            .unwrap()
            .stage,
        JobStage::Cancelled
    );
}

#[test]
fn restart_cleans_only_owned_incomplete_workspaces_and_preserves_committed_outputs() {
    use crate::adapters::{
        auto_editor::AutoEditorAdapter, ffmpeg_compositor::FfmpegCompositor,
        tool_locator::ToolPaths, workspace::JobWorkspaceManager, youtube_api::YoutubeApiAdapter,
        yt_dlp::YtDlpAdapter,
    };
    use crate::domain::job::{JobStage, JobWorkspaceRecord};
    use crate::services::pipeline::PipelineService;
    use std::sync::Arc;

    let temp = tempfile::tempdir().unwrap();
    let data_root = temp.path().join("app-data");
    let workspace_root = data_root.join("job-workspaces");
    let output_root = temp.path().join("separate-volume-output");
    std::fs::create_dir_all(&output_root).unwrap();
    let db = data_root.join("clipflow.db");
    let store = SqliteStore::open(&db).unwrap();
    let manager = JobWorkspaceManager::new(&workspace_root).unwrap();
    let make_job = |id: &str, stage: JobStage| -> BulkJob {
        let mut job: BulkJob = serde_json::from_value(serde_json::json!({
            "id": id, "url": "https://www.youtube.com/watch?v=fixture",
            "title": "Crash fixture", "startSec": 0.0, "endSec": 3.0,
            "quality": "mp41080", "stage": "queued", "progress": 0.5,
            "statusMessage": "fixture", "createdAt": "2026-12-12T00:00:00Z"
        }))
        .unwrap();
        job.stage = stage;
        job
    };

    let original = temp.path().join("user-original.mp4");
    std::fs::write(&original, b"user original").unwrap();

    // Simulated abrupt kill during acquisition: all partial media is in the
    // attempt workspace and can be removed after the process lock is reacquired.
    let download_ws = manager.create("crash-download").unwrap();
    std::fs::write(
        download_ws.download_dir.join("raw.partial"),
        b"partial download",
    )
    .unwrap();
    let mut download_job = make_job("crash-download", JobStage::Downloading);
    download_job.local_source_path = Some(original.to_string_lossy().into_owned());
    store.upsert_job(&download_job).unwrap();
    store.upsert_job_workspace(&download_ws.record).unwrap();

    // Simulated abrupt kill during render: incomplete render bytes are private
    // to the attempt workspace; an unrelated file in output_dir is untouched.
    let render_ws = manager.create("crash-render").unwrap();
    std::fs::write(render_ws.render_dir.join("partial.mp4"), b"partial render").unwrap();
    store
        .upsert_job(&make_job("crash-render", JobStage::Rendering))
        .unwrap();
    store.upsert_job_workspace(&render_ws.record).unwrap();
    let unrelated = output_root.join("keep-me.mp4");
    std::fs::write(&unrelated, b"user output").unwrap();

    // Simulate a crash while copying the completed render to a different
    // configured output volume. Only the marked generated partial is removed.
    let copy_ws = manager.create("crash-copy").unwrap();
    let mut copy_record = copy_ws.record.clone();
    manager
        .configure_output(&mut copy_record, &output_root, "copy-crash-copy.mp4")
        .unwrap();
    store
        .upsert_job(&make_job("crash-copy", JobStage::Rendering))
        .unwrap();
    store.upsert_job_workspace(&copy_record).unwrap();
    manager.create_output_staging(&copy_record).unwrap();
    let copy_stage = output_root
        .join(".clipflow-staging")
        .join(&copy_record.attempt_id);
    std::fs::write(
        copy_stage.join("clipflow-partial-fixture.mp4"),
        b"incomplete copy",
    )
    .unwrap();

    // Simulated kill after atomic output promotion but before Ready persistence:
    // the output marker proves ownership, so restart promotes the job to Ready.
    let committed_ws = manager.create("crash-commit").unwrap();
    let mut committed_record = committed_ws.record.clone();
    manager
        .configure_output(
            &mut committed_record,
            &output_root,
            "committed-crash-commit.mp4",
        )
        .unwrap();
    store
        .upsert_job(&make_job("crash-commit", JobStage::Rendering))
        .unwrap();
    store.upsert_job_workspace(&committed_record).unwrap();
    manager.create_output_staging(&committed_record).unwrap();
    let rendered = committed_ws.render_dir.join("final.mp4");
    std::fs::write(&rendered, b"complete rendered output").unwrap();
    let committed_path = manager
        .publish_output(&committed_record, &rendered)
        .unwrap();

    // Simulated kill during upload after the output was committed. The remote
    // outcome is uncertain; the local final output must remain available.
    let upload_ws = manager.create("crash-upload").unwrap();
    let mut upload_record = upload_ws.record.clone();
    manager
        .configure_output(&mut upload_record, &output_root, "upload-crash-upload.mp4")
        .unwrap();
    store
        .upsert_job(&make_job("crash-upload", JobStage::Uploading))
        .unwrap();
    store.upsert_job_workspace(&upload_record).unwrap();
    manager.create_output_staging(&upload_record).unwrap();
    let upload_render = upload_ws.render_dir.join("final.mp4");
    std::fs::write(&upload_render, b"upload output").unwrap();
    let upload_path = manager
        .publish_output(&upload_record, &upload_render)
        .unwrap();

    // A confirmed remote identity wins over the interrupted upload state, but
    // the local committed output is still retained unless deletion was requested.
    let confirmed_ws = manager.create("crash-upload-confirmed").unwrap();
    let mut confirmed_record = confirmed_ws.record.clone();
    manager
        .configure_output(
            &mut confirmed_record,
            &output_root,
            "confirmed-crash-upload.mp4",
        )
        .unwrap();
    let mut confirmed_job = make_job("crash-upload-confirmed", JobStage::Uploading);
    confirmed_job.youtube_video_id = Some("abcdefghijk".into());
    confirmed_job.youtube_url = Some("https://youtu.be/abcdefghijk".into());
    store.upsert_job(&confirmed_job).unwrap();
    store.upsert_job_workspace(&confirmed_record).unwrap();
    manager.create_output_staging(&confirmed_record).unwrap();
    let confirmed_render = confirmed_ws.render_dir.join("final.mp4");
    std::fs::write(&confirmed_render, b"confirmed upload output").unwrap();
    let confirmed_path = manager
        .publish_output(&confirmed_record, &confirmed_render)
        .unwrap();

    // Existing Ready and UploadUncertain outputs have no active workspace record.
    let ready_path = output_root.join("ready.mp4");
    let uncertain_path = output_root.join("uncertain.mp4");
    std::fs::write(&ready_path, b"ready output").unwrap();
    std::fs::write(&uncertain_path, b"uncertain output").unwrap();
    let mut ready_job = make_job("existing-ready", JobStage::Ready);
    ready_job.output_file_path = Some(ready_path.to_string_lossy().into_owned());
    store.upsert_job(&ready_job).unwrap();
    let mut uncertain_job = make_job("existing-uncertain", JobStage::UploadUncertain);
    uncertain_job.output_file_path = Some(uncertain_path.to_string_lossy().into_owned());
    store.upsert_job(&uncertain_job).unwrap();

    // A user file placed beside a marked partial is not part of the app's
    // generated filename namespace and must survive cleanup.
    let stage = output_root
        .join(".clipflow-staging")
        .join(&committed_record.attempt_id);
    std::fs::write(stage.join("user-note.txt"), b"keep unknown file").unwrap();
    drop(store);

    let reopened = Arc::new(SqliteStore::open(&db).unwrap());
    let tools = ToolPaths {
        yt_dlp: None,
        ffmpeg: None,
        ffprobe: None,
        auto_editor: None,
        deno: None,
    };
    let _pipeline = PipelineService::try_new_with_workspace_root(
        reopened.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools)),
        Arc::new(YoutubeApiAdapter::new()),
        &workspace_root,
    )
    .unwrap();

    assert_eq!(
        reopened.get_job("crash-download").unwrap().unwrap().stage,
        JobStage::Cancelled
    );
    assert_eq!(
        reopened.get_job("crash-render").unwrap().unwrap().stage,
        JobStage::Cancelled
    );
    assert_eq!(
        reopened.get_job("crash-copy").unwrap().unwrap().stage,
        JobStage::Cancelled
    );
    assert!(!workspace_root.join(&download_ws.record.attempt_id).exists());
    assert!(!workspace_root.join(&render_ws.record.attempt_id).exists());
    assert!(!workspace_root.join(&copy_ws.record.attempt_id).exists());
    assert!(!copy_stage.join("clipflow-partial-fixture.mp4").exists());
    assert!(!copy_stage.exists());
    assert_eq!(std::fs::read(&original).unwrap(), b"user original");
    assert_eq!(std::fs::read(&unrelated).unwrap(), b"user output");

    let recovered = reopened.get_job("crash-commit").unwrap().unwrap();
    assert_eq!(recovered.stage, JobStage::Ready);
    assert_eq!(
        recovered.output_file_path.as_deref(),
        Some(committed_path.to_str().unwrap())
    );
    assert_eq!(
        std::fs::read(&committed_path).unwrap(),
        b"complete rendered output"
    );
    assert_eq!(
        std::fs::read(stage.join("user-note.txt")).unwrap(),
        b"keep unknown file"
    );
    assert!(stage.join(".clipflow-owner.json").is_file());

    let uncertain = reopened.get_job("crash-upload").unwrap().unwrap();
    assert_eq!(uncertain.stage, JobStage::UploadUncertain);
    assert_eq!(
        uncertain.output_file_path.as_deref(),
        Some(upload_path.to_str().unwrap())
    );
    assert_eq!(std::fs::read(&upload_path).unwrap(), b"upload output");
    let confirmed = reopened.get_job("crash-upload-confirmed").unwrap().unwrap();
    assert_eq!(confirmed.stage, JobStage::Done);
    assert_eq!(confirmed.youtube_video_id.as_deref(), Some("abcdefghijk"));
    assert_eq!(
        confirmed.output_file_path.as_deref(),
        Some(confirmed_path.to_str().unwrap())
    );
    assert_eq!(
        std::fs::read(&confirmed_path).unwrap(),
        b"confirmed upload output"
    );
    assert_eq!(
        reopened.get_job("existing-ready").unwrap().unwrap().stage,
        JobStage::Ready
    );
    assert_eq!(
        reopened
            .get_job("existing-uncertain")
            .unwrap()
            .unwrap()
            .stage,
        JobStage::UploadUncertain
    );
    assert_eq!(std::fs::read(&ready_path).unwrap(), b"ready output");
    assert_eq!(std::fs::read(&uncertain_path).unwrap(), b"uncertain output");

    // Only the two records with unknown user files remain for a later safe
    // cleanup attempt; successful workspaces have been removed from SQLite.
    let remaining: Vec<JobWorkspaceRecord> = reopened.list_job_workspaces().unwrap();
    assert!(remaining.iter().any(|r| r.job_id == "crash-commit"));
    assert!(!remaining.iter().any(|r| r.job_id == "crash-download"));
    assert!(!remaining.iter().any(|r| r.job_id == "crash-render"));
    assert!(!remaining.iter().any(|r| r.job_id == "crash-copy"));
}

#[test]
fn preview_urls_exclude_local_and_untrusted_targets() {
    assert!(validate_preview_url("https://www.youtube.com/watch?v=abc").is_ok());
    assert!(validate_preview_url("https://youtu.be/abc").is_ok());
    for url in [
        "http://youtube.com/watch?v=x",
        "https://youtube.com.evil.example/watch",
        "https://www.youtube.com/redirect?q=http://127.0.0.1/",
        "https://www.youtube.com/channel/any",
        "https://127.0.0.1/secrets",
        "file:///etc/passwd",
        "https://user:pass@youtube.com/watch",
        "https://youtube.com:8443/watch",
    ] {
        assert!(validate_preview_url(url).is_err(), "{url} must be rejected");
    }
}

#[test]
fn managed_asset_paths_reject_directory_escape() {
    let temp = tempfile::tempdir().unwrap();
    let assets = temp.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let good = assets.join("asset.png");
    std::fs::write(&good, b"png").unwrap();
    let outside = temp.path().join("private.txt");
    std::fs::write(&outside, b"secret").unwrap();
    assert!(checked_asset_path(&assets, &good).is_ok());
    assert!(checked_asset_path(&assets, &outside).is_err());
    assert!(checked_asset_path(&assets, &assets.join("../private.txt")).is_err());
}

fn legacy_template(asset_id: &str) -> VideoTemplate {
    VideoTemplate {
        id: "template-one".into(),
        name: "template".into(),
        frame: FrameStyle::default(),
        background: BackgroundSpec::ImageAsset {
            asset_id: asset_id.into(),
        },
        logos: vec![],
        silence: SilenceConfig::default(),
        normalize_audio: true,
        created_at: "2026-12-12T00:00:00Z".into(),
    }
}

#[test]
fn deleting_asset_cannot_discard_historical_revision() {
    let temp = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&temp.path().join("test.sqlite")).unwrap();
    let asset = uuid::Uuid::new_v4().to_string();
    let old = CompositionDocument::from_v1(&legacy_template(&asset));
    store.save_composition_revision(&old).unwrap();
    let mut newer = old.clone();
    newer.revision_id = uuid::Uuid::new_v4().to_string();
    newer.created_at = "2026-12-13T00:00:00Z".into();
    newer.canvas.background = CanvasBackground::Solid {
        color: "#000000".into(),
    };
    store.save_composition_revision(&newer).unwrap();
    assert_eq!(store.list_compositions().unwrap().len(), 1);
    assert!(store.asset_is_referenced(&asset).unwrap());
    assert!(store.delete_asset(&asset).is_err());
    store.delete_composition(&old.template_id).unwrap();
    assert!(!store.asset_is_referenced(&asset).unwrap());
    store.delete_asset(&asset).unwrap();
}

#[test]
fn legacy_templates_protect_assets_and_failed_multi_delete_rolls_back() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("test.sqlite");
    let store = SqliteStore::open(Path::new(&path)).unwrap();
    let asset = uuid::Uuid::new_v4().to_string();
    let tpl = legacy_template(&asset);
    store.upsert_template(&tpl).unwrap();
    assert!(store.asset_is_referenced(&asset).unwrap());
    let doc = CompositionDocument::from_v1(&tpl);
    store.save_composition_revision(&doc).unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("CREATE TRIGGER no_template_delete BEFORE DELETE ON templates BEGIN SELECT RAISE(ABORT, 'blocked'); END;").unwrap();
    assert!(store.delete_composition(&tpl.id).is_err());
    assert_eq!(store.list_composition_revisions(&tpl.id).unwrap().len(), 1);
    assert!(store.asset_is_referenced(&asset).unwrap());
}

#[test]
fn bulk_validation_rejects_invalid_item_before_any_job_is_created() {
    let good = serde_json::json!({
        "clips": [{"url": "https://www.youtube.com/watch?v=test", "title": "Clip",
            "startSec": 0.0, "endSec": 20.0}],
        "quality": "mp41080",
        "templateId": null,
        "requestId": "unique-request-1"
    });
    let body: EnqueueBulkBody = serde_json::from_value(good.clone()).unwrap();
    assert!(validate_bulk_request(&body).is_ok());
    for invalid in [
        serde_json::json!({"title": "", "startSec": 0.0, "endSec": 20.0}),
        serde_json::json!({"title": "Clip", "startSec": 30.0, "endSec": 20.0}),
        serde_json::json!({"title": "Clip", "startSec": 3.0, "endSec": 3.0}),
        serde_json::json!({"title": "Clip", "startSec": -1.0, "endSec": 20.0}),
    ] {
        let mut payload = good.clone();
        let item = &mut payload["clips"][0];
        for (key, value) in invalid.as_object().unwrap() {
            item[key] = value.clone();
        }
        let candidate: EnqueueBulkBody = serde_json::from_value(payload).unwrap();
        assert!(validate_bulk_request(&candidate).is_err());
    }
    let mut mixed = good.clone();
    mixed["clips"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "url": "https://www.youtube.com/watch?v=test", "title": "Invalid second item",
            "startSec": 20.0, "endSec": 10.0
        }));
    assert!(
        validate_bulk_request(&serde_json::from_value::<EnqueueBulkBody>(mixed).unwrap()).is_err()
    );
    let mut conflicting = good.clone();
    conflicting["clips"][0]["forceNeutral"] = serde_json::json!(true);
    conflicting["clips"][0]["templateId"] = serde_json::json!("template-id");
    assert!(
        validate_bulk_request(&serde_json::from_value::<EnqueueBulkBody>(conflicting).unwrap())
            .is_err()
    );
    let mut too_many = good.clone();
    too_many["clips"] = serde_json::json!(vec![good["clips"][0].clone(); 101]);
    assert!(
        validate_bulk_request(&serde_json::from_value::<EnqueueBulkBody>(too_many).unwrap())
            .is_err()
    );
}

#[test]
fn stable_channel_id_binding_precedes_legacy_title_and_migrates_on_connect() {
    let account = YoutubeAccount {
        id: "account-id".into(),
        channel_id: "UC-Stable".into(),
        channel_title: "Former Title".into(),
        access_token: "token".into(),
        refresh_token: None,
        expires_at_epoch: 0,
    };
    let legacy = ChannelBinding {
        channel_key: account.channel_title.clone(),
        template_id: "old-template".into(),
        updated_at: "1".into(),
    };
    let stable = ChannelBinding {
        channel_key: account.channel_id.clone(),
        template_id: "preferred-template".into(),
        updated_at: "2".into(),
    };
    assert_eq!(
        select_channel_binding(&account, &[legacy.clone(), stable.clone()], |_| Ok(true)).unwrap(),
        Some("preferred-template".into())
    );
    assert_eq!(
        select_channel_binding(&account, &[legacy.clone(), stable], |id| Ok(
            id != "preferred-template"
        ))
        .unwrap(),
        Some("old-template".into())
    );
    let tmp = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&tmp.path().join("test.sqlite")).unwrap();
    store.upsert_channel_binding(&legacy).unwrap();
    store.upsert_account(&account).unwrap();
    let bindings = store.list_channel_bindings().unwrap();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].channel_key, "UC-Stable");
}

#[test]
fn bulk_job_storage_is_all_or_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&tmp.path().join("test.sqlite")).unwrap();
    let make_job = |id: &str| -> BulkJob {
        serde_json::from_value(serde_json::json!({
            "id": id, "url": "https://www.youtube.com/watch?v=example",
            "title": "Clip", "startSec": 0.0, "endSec": 20.0,
            "quality": "mp41080", "stage": "queued", "progress": 0.0,
            "statusMessage": "queued", "rawFilePath": null, "outputFilePath": null,
            "youtubeVideoId": null, "youtubeUrl": null, "error": null,
            "createdAt": "2026-12-12T00:00:00Z"
        }))
        .unwrap()
    };
    let first = make_job("one");
    let second = make_job("two");
    assert!(
        store
            .insert_jobs_atomic(&[first.clone(), first.clone()])
            .is_err()
    );
    assert_eq!(store.list_jobs().unwrap().len(), 0);
    store.insert_jobs_atomic(&[first, second]).unwrap();
    assert_eq!(store.list_jobs().unwrap().len(), 2);
    let first = make_job("three");
    let second = make_job("four");
    assert!(
        store
            .insert_bulk_request("request", &[1; 32], &[first.clone(), first.clone()])
            .is_err()
    );
    assert!(store.bulk_replay("request", &[1; 32]).unwrap().is_none());
    assert_eq!(store.list_jobs().unwrap().len(), 2);
    assert!(
        store
            .insert_bulk_request("request", &[1; 32], &[first.clone(), second.clone()])
            .unwrap()
            .is_none()
    );
    drop(store);
    let store = SqliteStore::open(&tmp.path().join("test.sqlite")).unwrap();
    let replay = store
        .insert_bulk_request("request", &[1; 32], &[make_job("duplicate")])
        .unwrap()
        .unwrap();
    assert_eq!(
        replay.iter().map(|j| j.id.as_str()).collect::<Vec<_>>(),
        ["three", "four"]
    );
    assert!(
        store
            .insert_bulk_request("request", &[2; 32], &[make_job("changed")])
            .is_err()
    );
    assert_eq!(store.list_jobs().unwrap().len(), 4);
    store.delete_job("three").unwrap();
    assert_eq!(
        store.bulk_replay("request", &[1; 32]).unwrap().unwrap()[0].id,
        "three"
    );
    assert_eq!(store.list_jobs().unwrap().len(), 3);
}

#[test]
fn active_publish_thumbnail_is_protected_as_an_asset_reference() {
    let tmp = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&tmp.path().join("test.sqlite")).unwrap();
    let thumbnail = uuid::Uuid::new_v4().to_string();
    let job: BulkJob = serde_json::from_value(serde_json::json!({
        "id": "thumbnail-job", "url": "https://www.youtube.com/watch?v=example",
        "title": "Clip", "startSec": 0.0, "endSec": 20.0,
        "quality": "mp41080", "stage": "ready", "progress": 1.0,
        "statusMessage": "ready", "rawFilePath": null, "outputFilePath": null,
        "youtubeVideoId": null, "youtubeUrl": null, "error": null,
        "createdAt": "2026-12-12T00:00:00Z",
        "autoPublish": {
            "accountId": "connected", "title": "video", "description": "",
            "tags": [], "privacyStatus": "private", "publishAt": null,
            "deleteLocalAfterUpload": false, "thumbnailAssetId": thumbnail
        }
    }))
    .unwrap();
    store.upsert_job(&job).unwrap();
    assert!(store.asset_is_referenced(&thumbnail).unwrap());
    assert!(store.delete_asset(&thumbnail).is_err());
    store.delete_job(&job.id).unwrap();
    assert!(!store.asset_is_referenced(&thumbnail).unwrap());
}

#[test]
fn fixed_frame_rates_require_finite_positive_rational_in_range() {
    let mut doc = CompositionDocument::neutral();
    doc.canvas.fps_mode = "fixed".into();
    doc.canvas.fixed_fps = Some(RationalFps {
        num: 30000,
        den: 1001,
    });
    assert!(doc.validate().is_ok());
    for (num, den) in [(0, 1), (30, 0), (9, 1), (121, 1)] {
        doc.canvas.fixed_fps = Some(RationalFps { num, den });
        assert!(doc.validate().is_err(), "{num}/{den}");
    }
    doc.canvas.fixed_fps = None;
    assert!(doc.validate().is_err());
}

#[derive(Clone)]
struct CrashPublisher {
    marker: PathBuf,
    mode: String,
}

#[async_trait]
impl YoutubePublisherPort for CrashPublisher {
    fn build_oauth_url(&self, _client_id: &str, _redirect_uri: &str, _state: &str) -> String {
        "http://127.0.0.1/fake-oauth".into()
    }

    async fn exchange_code(
        &self,
        _client_id: &str,
        _client_secret: &str,
        _redirect_uri: &str,
        _code: &str,
        _state: &str,
    ) -> AppResult<YoutubeAccount> {
        Err(DomainError::Tool(
            "fake publisher does not exchange OAuth codes".into(),
        ))
    }

    async fn refresh_if_needed(
        &self,
        _client_id: &str,
        _client_secret: &str,
        account: &YoutubeAccount,
    ) -> AppResult<YoutubeAccount> {
        Ok(account.clone())
    }

    async fn upload_video(
        &self,
        _account: &YoutubeAccount,
        _video_path: &Path,
        _req: &PublishRequest,
        _on_progress: Box<dyn Fn(f32, String) + Send + Sync>,
    ) -> AppResult<UploadedVideo> {
        if self.mode == "during-upload" {
            std::fs::write(&self.marker, b"upload-started").unwrap();
            return std::future::pending::<AppResult<UploadedVideo>>().await;
        }
        Ok(UploadedVideo {
            video_id: "fake-confirmed-video-id".into(),
            url: "https://example.invalid/watch?v=fake-confirmed-video-id".into(),
        })
    }

    async fn set_thumbnail(
        &self,
        _account: &YoutubeAccount,
        _video_id: &str,
        _image_bytes: Vec<u8>,
        _mime_type: &str,
    ) -> AppResult<()> {
        if self.mode == "after-confirmed-upload" {
            std::fs::write(&self.marker, b"remote-id-persisted").unwrap();
            return std::future::pending::<AppResult<()>>().await;
        }
        Ok(())
    }
}

#[tokio::test]
async fn upload_crash_child() {
    let (Ok(root), Ok(marker), Ok(mode)) = (
        std::env::var("CLIPFLOW_UPLOAD_CRASH_ROOT"),
        std::env::var("CLIPFLOW_UPLOAD_CRASH_MARKER"),
        std::env::var("CLIPFLOW_UPLOAD_CRASH_MODE"),
    ) else {
        return;
    };
    let store = Arc::new(SqliteStore::open(&PathBuf::from(root).join("clipflow.db")).unwrap());
    let tools = ToolPaths::discover();
    let publisher = Arc::new(CrashPublisher {
        marker: PathBuf::from(marker),
        mode: mode.clone(),
    });
    let service = PipelineService::new(
        store,
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools)),
        publisher,
    );
    let result = service
        .publish_job(
            "upload-crash-fixture",
            PublishRequest {
                account_id: "fake-account".into(),
                title: "isolated crash fixture".into(),
                description: String::new(),
                tags: Vec::new(),
                privacy_status: "private".into(),
                publish_at: None,
                delete_local_after_upload: false,
                thumbnail_asset_id: (mode == "after-confirmed-upload")
                    .then(|| "fake-thumbnail".into()),
            },
        )
        .await;
    panic!("fake upload unexpectedly completed: {result:?}");
}

#[test]
fn forced_process_kill_during_fake_upload_recovers_without_duplicate_publish() {
    fn fixture(root: &Path, mode: &str) -> (PathBuf, String) {
        std::fs::create_dir_all(root).unwrap();
        let output_dir = root.join("output");
        std::fs::create_dir_all(&output_dir).unwrap();
        let output = output_dir.join("ready.mp4");
        let bytes = b"isolated completed render; never remove this file".to_vec();
        std::fs::write(&output, &bytes).unwrap();
        let db = root.join("clipflow.db");
        let store = SqliteStore::open(&db).unwrap();
        let settings = AppSettings {
            output_dir: output_dir.to_string_lossy().into_owned(),
            max_concurrent_downloads: 1,
            max_concurrent_renders: 1,
            ..AppSettings::default()
        };
        store.save_settings(&settings).unwrap();
        store
            .upsert_account(&YoutubeAccount {
                id: "fake-account".into(),
                channel_id: "fake-channel".into(),
                channel_title: "Local Fake Publisher".into(),
                access_token: "not-a-real-token".into(),
                refresh_token: None,
                expires_at_epoch: crate::domain::time::unix_timestamp() + 3600,
            })
            .unwrap();
        let job = BulkJob {
            id: "upload-crash-fixture".into(),
            url: String::new(),
            title: "isolated crash fixture".into(),
            start_sec: 0.0,
            end_sec: 1.0,
            quality: QualityPreset::Mp4720,
            template_id: None,
            composition_snapshot: None,
            local_source_path: None,
            silence_override: None,
            target_account_id: None,
            hook_intro: None,
            auto_publish: None,
            stage: JobStage::Ready,
            progress: 1.0,
            status_message: "ready".into(),
            raw_file_path: None,
            output_file_path: Some(output.to_string_lossy().into_owned()),
            youtube_video_id: None,
            youtube_url: None,
            error: None,
            warnings: Vec::new(),
            download_only: false,
            created_at: crate::domain::time::utc_now_rfc3339(),
        };
        store.upsert_job(&job).unwrap();
        if mode == "after-confirmed-upload" {
            let thumb = root.join("thumb.png");
            std::fs::write(&thumb, b"fake thumbnail bytes").unwrap();
            store
                .insert_asset(&MediaAsset {
                    id: "fake-thumbnail".into(),
                    name: "test thumbnail".into(),
                    kind: "thumbnail".into(),
                    file_path: thumb.to_string_lossy().into_owned(),
                    created_at: crate::domain::time::utc_now_rfc3339(),
                })
                .unwrap();
        }
        let digest = sha2::Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        (output, digest)
    }

    for mode in ["during-upload", "after-confirmed-upload"] {
        let root = tempfile::tempdir().unwrap();
        let (output, digest) = fixture(root.path(), mode);
        let marker = root.path().join("upload.started");
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "security_tests::upload_crash_child",
                "--nocapture",
            ])
            .env("CLIPFLOW_UPLOAD_CRASH_ROOT", root.path())
            .env("CLIPFLOW_UPLOAD_CRASH_MARKER", &marker)
            .env("CLIPFLOW_UPLOAD_CRASH_MODE", mode)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while !marker.exists() && Instant::now() < until {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("upload child exited before reaching fake network stage: {status}");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(
            marker.exists(),
            "fake upload never reached the expected crash point"
        );
        child.kill().unwrap();
        let _ = child.wait();

        let store = Arc::new(SqliteStore::open(&root.path().join("clipflow.db")).unwrap());
        let tools = ToolPaths::discover();
        let _recovered = PipelineService::new(
            store.clone(),
            Arc::new(YtDlpAdapter::new(tools.clone())),
            Arc::new(AutoEditorAdapter::new(tools.clone())),
            Arc::new(FfmpegCompositor::new(tools)),
            Arc::new(CrashPublisher {
                marker: marker.clone(),
                mode: mode.into(),
            }),
        );
        let job = store.get_job("upload-crash-fixture").unwrap().unwrap();
        if mode == "during-upload" {
            assert_eq!(job.stage, JobStage::UploadUncertain);
            assert!(job.youtube_video_id.is_none());
        } else {
            assert_eq!(job.stage, JobStage::Done);
            assert_eq!(
                job.youtube_video_id.as_deref(),
                Some("fake-confirmed-video-id")
            );
        }
        assert_eq!(
            job.output_file_path.as_deref(),
            Some(output.to_string_lossy().as_ref())
        );
        let actual_digest = sha2::Sha256::digest(std::fs::read(&output).unwrap())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(actual_digest, digest);
    }
}

#[test]
fn open_folder_rejects_relative_missing_and_non_local_paths() {
    assert!(crate::api::validate_reveal_path("").is_err());
    assert!(crate::api::validate_reveal_path("relative/path").is_err());
    assert!(crate::api::validate_reveal_path(r"\\evil-host\share\folder").is_err());
    assert!(crate::api::validate_reveal_path(r"C:\nonexistent-clipflow-path-99999").is_err());
    let dir = tempfile::tempdir().unwrap();
    assert!(crate::api::validate_reveal_path(&dir.path().to_string_lossy()).is_ok());
}

#[test]
fn video_asset_upload_rejects_non_video_payload() {
    assert!(crate::api::validate_uploaded_video_bytes(b"short").is_err());
    assert!(crate::api::validate_uploaded_video_bytes(b"<html>not a video</html>").is_err());
    let fake_mp4 = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00";
    assert_eq!(
        crate::api::validate_uploaded_video_bytes(fake_mp4).unwrap(),
        "mp4"
    );
    let fake_webm = [0x1A, 0x45, 0xDF, 0xA3, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(
        crate::api::validate_uploaded_video_bytes(&fake_webm).unwrap(),
        "webm"
    );
}
