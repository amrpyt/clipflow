//! Axum HTTP REST + SSE API and embedded static UI serving.

use std::collections::HashMap;
use std::convert::Infallible;
use std::io::Cursor;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State, multipart::Field};
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router, extract::DefaultBodyLimit};
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use crate::adapters::self_update::{APP_VERSION, UpdateInfo, apply_latest_update, check_update};
use crate::adapters::tool_locator::ToolPaths;
use crate::adapters::tools_bootstrap::{BootstrapState, ToolsBootstrapper};
use crate::domain::auth::{
    AppSettings, PublicAppSettings, PublicYoutubeAccount, PublishRequest, YoutubeAccount,
};
use crate::domain::captions::{CaptionCue, format_srt};
use crate::domain::clip::{
    QualityPreset, TranscriptSegment, build_clip_finder_prompt, build_seo_ab_prompt,
    parse_bulk_timestamps,
};
use crate::domain::composition::{ChannelBinding, CompositionDocument, validate_asset_id};
use crate::domain::error::DomainError;
use crate::domain::hook_intro::{
    HookIntroConfig, build_hook_finder_prompt, parse_hook_response_in_range, suggest_hook_moments,
};
use crate::domain::job::{BulkJob, JobStage};
use crate::domain::template::{MediaAsset, SilenceConfig, VideoTemplate};
use crate::services::worker_pool::PipelineService;

#[derive(Embed)]
#[folder = "../frontend/dist"]
struct EmbeddedUi;

#[derive(Clone)]
pub struct AppState {
    pub pipeline: PipelineService,
    pub bootstrapper: ToolsBootstrapper,
    pub assets_dir: PathBuf,
    pub port: u16,
    pub oauth_states: Arc<Mutex<HashMap<String, Instant>>>,
}

impl AppState {
    pub fn new(
        pipeline: PipelineService,
        bootstrapper: ToolsBootstrapper,
        assets_dir: PathBuf,
        port: u16,
    ) -> Self {
        Self {
            pipeline,
            bootstrapper,
            assets_dir,
            port,
            oauth_states: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl IntoResponse for DomainError {
    fn into_response(self) -> Response {
        let code = match self {
            DomainError::NotFound(_) => StatusCode::NOT_FOUND,
            DomainError::InvalidInput(_) => StatusCode::BAD_REQUEST,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (code, Json(json!({ "error": self.to_string() }))).into_response()
    }
}

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .route("/app/update", get(api_check_update).post(api_apply_update))
        .route("/app/shutdown", post(api_shutdown))
        .route("/tools/bootstrap", get(get_bootstrap).post(start_bootstrap))
        .route("/settings", get(get_settings).put(save_settings))
        .route("/settings/cookies", post(upload_cookies))
        .route("/settings/cookies/auto-import", post(auto_import_cookies))
        .route("/videos/waveform", post(video_waveform))
        .route("/local/preview/{id}", get(local_preview))
        .route("/videos/analyze", post(analyze_video))
        .route("/videos/transcript", post(fetch_transcript))
        .route("/videos/prompt/clips", post(build_clip_prompt))
        .route("/videos/prompt/seo", post(build_seo_prompt))
        .route("/videos/prompt/hooks", post(build_hook_prompt))
        .route("/videos/parse-bulk", post(parse_bulk))
        .route("/videos/parse-hooks", post(parse_hooks))
        .route("/videos/suggest-hooks", post(suggest_hooks))
        .route("/videos/hook-preview", get(preview_hook_clip))
        .route("/videos/srt", post(export_srt))
        .route("/local/pick-video", post(pick_local_video))
        .route("/local/pick-folder", post(pick_local_folder))
        .route("/local/open-folder", post(open_local_folder))
        .route("/local/inspect", post(inspect_local_video))
        .route("/templates", get(list_templates).post(upsert_template))
        .route(
            "/templates/{id}",
            put(upsert_template).delete(delete_template),
        )
        .route("/templates/preview", post(preview_template))
        .route(
            "/compositions",
            get(list_compositions).post(save_composition),
        )
        .route("/compositions/{id}", delete(delete_composition))
        .route(
            "/compositions/{id}/revisions",
            get(list_composition_revisions),
        )
        .route("/editor/preview", post(preview_composition))
        .route("/template-bindings", get(list_bindings).put(save_binding))
        .route("/template-bindings/{channel}", delete(delete_binding))
        .route(
            "/assets",
            get(list_assets)
                .post(upload_asset)
                .layer(DefaultBodyLimit::max(155 * 1024 * 1024)),
        )
        .route("/assets/{id}", delete(delete_asset))
        .route("/assets/{id}/file", get(serve_asset_file))
        .route("/jobs", get(list_jobs))
        .route("/jobs/bulk", post(enqueue_bulk))
        .route("/jobs/clear-finished", post(clear_finished_jobs))
        .route("/jobs/{id}", delete(delete_job))
        .route("/jobs/{id}/video", get(stream_job_video))
        .route("/jobs/{id}/waveform", get(job_waveform))
        .route("/jobs/{id}/reveal", post(reveal_job_file))
        .route("/jobs/{id}/cancel", post(cancel_job))
        .route("/jobs/{id}/retry", post(retry_job))
        .route("/jobs/{id}/publish", post(publish_job))
        .route("/jobs/{id}/resolve-upload", post(resolve_upload))
        .route("/jobs/events", get(job_events_sse))
        .route("/accounts", get(list_accounts))
        .route("/accounts/{id}", delete(delete_account))
        .route("/auth/youtube/url", get(youtube_auth_url))
        .route("/auth/youtube/callback", get(youtube_auth_callback));

    let port = state.port;
    Router::new()
        .nest("/api", api)
        .fallback(serve_embedded_ui)
        .with_state(state)
        .layer(middleware::from_fn(
            move |req: Request<Body>, next: Next| async move {
                if !authorized_local_request(&req, port) {
                    return (StatusCode::FORBIDDEN, "Untrusted Host or Origin").into_response();
                }
                next.run(req).await
            },
        ))
}

/// DNS-rebinding and browser cross-origin protection. Requests without Origin are
/// retained for local command-line clients and portable single-instance takeover.
pub(crate) fn authorized_local_request<B>(req: &Request<B>, port: u16) -> bool {
    let Some(host) = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let local_host = host.eq_ignore_ascii_case(&format!("127.0.0.1:{port}"))
        || host.eq_ignore_ascii_case(&format!("localhost:{port}"));
    if !local_host {
        return false;
    }
    if let Some(origin) = req.headers().get(header::ORIGIN) {
        let Ok(value) = origin.to_str() else {
            return false;
        };
        if ![
            format!("http://127.0.0.1:{port}"),
            format!("http://localhost:{port}"),
            "http://127.0.0.1:5173".to_owned(),
            "http://localhost:5173".to_owned(),
        ]
        .iter()
        .any(|allowed| value.eq_ignore_ascii_case(allowed))
        {
            return false;
        }
    }
    // Some browsers omit Origin for no-cors submissions; these are never trusted mutations.
    !(req.method() != Method::GET
        && req.method() != Method::HEAD
        && req
            .headers()
            .get("sec-fetch-site")
            .is_some_and(|v| v == "cross-site"))
}

async fn health(State(st): State<AppState>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "app": "clipflow",
        "pid": std::process::id(),
        "version": APP_VERSION,
        "encoder": st.pipeline.compositor.detected_encoder(),
        "encoderLabel": st.pipeline.compositor.detected_encoder().label(),
        "tools": ToolPaths::discover().status(),
        "bootstrap": st.bootstrapper.snapshot(),
    }))
}

async fn api_check_update() -> Result<Json<UpdateInfo>, DomainError> {
    Ok(Json(check_update().await?))
}

async fn api_apply_update(State(st): State<AppState>) -> Result<Json<Value>, DomainError> {
    let lease = st.pipeline.begin_update()?;
    let info = apply_latest_update(st.port).await?;
    if info.update_available {
        lease.commit();
    }
    Ok(Json(
        json!({ "restarting": info.update_available, "latestVersion": info.latest_version }),
    ))
}

async fn api_shutdown(State(st): State<AppState>) -> Result<Json<Value>, DomainError> {
    st.pipeline.begin_shutdown()?;
    tokio::spawn(async move {
        st.pipeline.await_shutdown().await;
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        std::process::exit(0);
    });
    Ok(Json(json!({ "ok": true, "shuttingDown": true })))
}

async fn get_bootstrap(State(st): State<AppState>) -> Json<BootstrapState> {
    Json(st.bootstrapper.snapshot())
}

async fn start_bootstrap(State(st): State<AppState>) -> Json<BootstrapState> {
    st.bootstrapper.ensure_started();
    Json(st.bootstrapper.snapshot())
}

async fn get_settings(State(st): State<AppState>) -> Result<Json<PublicAppSettings>, DomainError> {
    Ok(Json(PublicAppSettings::from(
        &st.pipeline.store.get_settings()?,
    )))
}

async fn save_settings(
    State(st): State<AppState>,
    Json(mut s): Json<AppSettings>,
) -> Result<Json<PublicAppSettings>, DomainError> {
    preserve_blank_secret(&mut s, &st.pipeline.store.get_settings()?);
    st.pipeline.store.save_settings(&s)?;
    st.pipeline
        .set_max_concurrent_downloads(s.max_concurrent_downloads);
    st.pipeline
        .set_max_concurrent_renders(s.max_concurrent_renders);
    Ok(Json(PublicAppSettings::from(&s)))
}

pub(crate) fn preserve_blank_secret(new_settings: &mut AppSettings, stored: &AppSettings) {
    if new_settings.google_client_secret.trim().is_empty() {
        new_settings
            .google_client_secret
            .clone_from(&stored.google_client_secret);
    }
}

async fn upload_cookies(
    State(st): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<PublicAppSettings>, DomainError> {
    let mut data: Option<Vec<u8>> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| DomainError::InvalidInput(format!("multipart error: {e}")))?
    {
        if field.name() == Some("file") {
            if data.is_some() {
                return Err(DomainError::InvalidInput("duplicate file field".into()));
            }
            data = Some(read_bounded_field(field, 2 * 1024 * 1024).await?);
        }
    }
    let bytes = data.ok_or_else(|| DomainError::InvalidInput("missing `file` field".into()))?;
    std::fs::create_dir_all(&st.assets_dir)?;
    let dest = st.assets_dir.join("cookies.txt");
    std::fs::write(&dest, bytes)?;

    let mut settings = st.pipeline.store.get_settings()?;
    settings.cookies_file = dest.to_string_lossy().into_owned();
    st.pipeline.store.save_settings(&settings)?;
    Ok(Json(PublicAppSettings::from(&settings)))
}

/// Read multipart data incrementally, aborting before allocation exceeds the cap.
pub(crate) async fn read_bounded_field(
    mut field: Field<'_>,
    max_bytes: usize,
) -> Result<Vec<u8>, DomainError> {
    let mut out = Vec::new();
    while let Some(chunk) = field
        .chunk()
        .await
        .map_err(|e| DomainError::InvalidInput(format!("multipart read error: {e}")))?
    {
        if chunk.len() > max_bytes.saturating_sub(out.len()) {
            return Err(DomainError::InvalidInput(format!(
                "upload exceeds {max_bytes} byte limit"
            )));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// The preview fetcher invokes external tools; only accept supported HTTPS video hosts.
pub(crate) fn validate_preview_url(raw: &str) -> Result<(), DomainError> {
    let url = reqwest::Url::parse(raw).map_err(|_| {
        DomainError::InvalidInput("preview requires a valid HTTPS YouTube URL".into())
    })?;
    let host = url.host_str().unwrap_or_default();
    let allowed = matches!(
        host,
        "youtube.com"
            | "www.youtube.com"
            | "m.youtube.com"
            | "music.youtube.com"
            | "youtu.be"
            | "www.youtube-nocookie.com"
    );
    // Reject YouTube redirect endpoints, not just direct localhost URLs.
    let video_path = if host == "youtu.be" {
        url.path().trim_start_matches('/').split('/').count() == 1 && url.path().len() > 1
    } else if host == "www.youtube-nocookie.com" {
        url.path().starts_with("/embed/") && url.path().len() > "/embed/".len()
    } else {
        (url.path() == "/watch"
            && url
                .query_pairs()
                .any(|(key, value)| key == "v" && !value.is_empty()))
            || ["/live/", "/shorts/", "/embed/"]
                .iter()
                .any(|prefix| url.path().starts_with(prefix) && url.path().len() > prefix.len())
    };
    if url.scheme() != "https"
        || !allowed
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !video_path
    {
        return Err(DomainError::InvalidInput(
            "preview URL must use HTTPS on a supported YouTube host".into(),
        ));
    }
    Ok(())
}

/// Never follow symlinks or persisted DB paths outside the app's asset directory.
pub(crate) fn checked_asset_path(
    assets_dir: &FsPath,
    path: &FsPath,
) -> Result<PathBuf, DomainError> {
    let root = std::fs::canonicalize(assets_dir)?;
    let target = std::fs::canonicalize(path)?;
    if !target.starts_with(&root) || target == root {
        return Err(DomainError::InvalidInput(
            "asset file is outside the managed asset directory".into(),
        ));
    }
    Ok(target)
}

async fn auto_import_cookies(State(st): State<AppState>) -> Result<Json<Value>, DomainError> {
    let downloads = std::env::var_os("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Downloads"))
        .unwrap_or_else(|| PathBuf::from("."));

    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    if let Ok(entries) = std::fs::read_dir(&downloads) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !name.ends_with(".txt") || !name.contains("cookie") {
                continue;
            }
            if let Ok(meta) = entry.metadata()
                && meta.len() <= 2 * 1024 * 1024
                && let Ok(text) = std::fs::read_to_string(&p)
                && (text.contains("youtube.com") || text.contains(".google.com"))
                && let Ok(modified) = meta.modified()
                && newest.as_ref().is_none_or(|(t, _)| modified > *t)
            {
                newest = Some((modified, p));
            }
        }
    }

    let Some((_, src)) = newest else {
        return Ok(Json(json!({ "found": false })));
    };

    std::fs::create_dir_all(&st.assets_dir)?;
    let dest = st.assets_dir.join("cookies.txt");
    std::fs::copy(&src, &dest)?;

    let mut settings = st.pipeline.store.get_settings()?;
    settings.cookies_file = dest.to_string_lossy().into_owned();
    st.pipeline.store.save_settings(&settings)?;
    Ok(Json(json!({
        "found": true,
        "sourceFile": src.file_name().and_then(|n| n.to_str()).unwrap_or("cookies.txt"),
        "settings": PublicAppSettings::from(&settings),
    })))
}

#[derive(Deserialize)]
struct UrlBody {
    url: String,
}

async fn video_waveform(
    State(st): State<AppState>,
    Json(body): Json<UrlBody>,
) -> Result<Json<Value>, DomainError> {
    validate_preview_url(&body.url)?;
    static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _permit = LIMIT.acquire().await.unwrap();
    let cookies = st.pipeline.store.get_settings()?.cookies_file;
    let audio = crate::adapters::yt_dlp::timeline_audio(body.url, cookies).await?;
    let duration = st.pipeline.media.probe_duration(audio.path()).await?;
    let peaks = st
        .pipeline
        .compositor
        .extract_waveform_peaks(audio.path(), 240)
        .await?;
    Ok(Json(json!({"durationSec":duration,"peaks":peaks})))
}

async fn analyze_video(
    State(st): State<AppState>,
    Json(body): Json<UrlBody>,
) -> Result<Json<Value>, DomainError> {
    let settings = st.pipeline.store.get_settings()?;
    let cookies =
        (!settings.cookies_file.trim().is_empty()).then_some(settings.cookies_file.as_str());
    validate_preview_url(&body.url)?;
    let meta = st.pipeline.media.fetch_metadata(&body.url, cookies).await?;
    // Avoid repeated subtitle requests when only partial metadata is available.
    let (transcript, transcript_error) = if meta.is_live {
        (
            Vec::new(),
            Some(
                "الفيديو لايف شغّال حالياً — يوتيوب يتيح الترانسكريبت بعد انتهاء البث ومعالجته."
                    .into(),
            ),
        )
    } else if meta.duration_sec > 0.0 {
        match st.pipeline.media.fetch_transcript(&body.url, cookies).await {
            Ok(segs) if !segs.is_empty() => (segs, None),
            Ok(_) => (
                Vec::new(),
                Some("لا يوجد ترانسكريبت متاح لهذا الفيديو على يوتيوب بعد.".into()),
            ),
            Err(err) => {
                tracing::warn!("Transcript fetch failed during analyze_video: {err}");
                (Vec::new(), Some(err.to_string()))
            }
        }
    } else {
        (
            Vec::new(),
            Some("تعذر قراءة مدة الفيديو الكاملة — جرب إعادة محاولة جلب الترانسكريبت.".into()),
        )
    };
    Ok(Json(json!({
        "metadata": meta,
        "transcript": transcript,
        "transcriptError": transcript_error
    })))
}

async fn fetch_transcript(
    State(st): State<AppState>,
    Json(body): Json<UrlBody>,
) -> Result<Json<Value>, DomainError> {
    let settings = st.pipeline.store.get_settings()?;
    let cookies =
        (!settings.cookies_file.trim().is_empty()).then_some(settings.cookies_file.as_str());
    let segments = st
        .pipeline
        .media
        .fetch_transcript(&body.url, cookies)
        .await?;
    let text = crate::domain::clip::format_transcript_text(&segments);
    Ok(Json(json!({ "segments": segments, "text": text })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClipPromptBody {
    video_title: String,
    goal: String,
    segments: Vec<TranscriptSegment>,
}

async fn build_clip_prompt(Json(body): Json<ClipPromptBody>) -> Json<Value> {
    let prompt = build_clip_finder_prompt(&body.video_title, &body.goal, &body.segments);
    Json(json!({ "prompt": prompt }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeoPromptBody {
    clip_title: String,
    clip_transcript: String,
}

async fn build_seo_prompt(Json(body): Json<SeoPromptBody>) -> Json<Value> {
    let prompt = build_seo_ab_prompt(&body.clip_title, &body.clip_transcript);
    Json(json!({ "prompt": prompt }))
}

#[derive(Deserialize)]
struct ParseBulkBody {
    text: String,
}

async fn parse_bulk(Json(body): Json<ParseBulkBody>) -> Json<Value> {
    let clips = parse_bulk_timestamps(&body.text);
    Json(json!({ "clips": clips }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HookPromptBody {
    video_title: String,
    #[serde(default)]
    clip_start_sec: f64,
    #[serde(default)]
    clip_end_sec: f64,
    #[serde(default = "default_hook_count")]
    hook_count: usize,
    segments: Vec<TranscriptSegment>,
}

fn default_hook_count() -> usize {
    3
}

async fn build_hook_prompt(Json(body): Json<HookPromptBody>) -> Json<Value> {
    let prompt = build_hook_finder_prompt(
        &body.video_title,
        body.clip_start_sec,
        body.clip_end_sec,
        body.hook_count,
        &body.segments,
    );
    Json(json!({ "prompt": prompt }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParseHooksBody {
    text: String,
    #[serde(default)]
    clip_start_sec: Option<f64>,
    #[serde(default)]
    clip_end_sec: Option<f64>,
}

async fn parse_hooks(Json(body): Json<ParseHooksBody>) -> Json<Value> {
    let moments = parse_hook_response_in_range(&body.text, body.clip_start_sec, body.clip_end_sec);
    Json(json!({ "moments": moments }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SuggestHooksBody {
    segments: Vec<TranscriptSegment>,
    #[serde(default)]
    clip_start_sec: f64,
    #[serde(default)]
    clip_end_sec: f64,
    #[serde(default = "default_hook_count")]
    count: usize,
}

async fn suggest_hooks(Json(body): Json<SuggestHooksBody>) -> Json<Value> {
    let moments = suggest_hook_moments(
        &body.segments,
        body.clip_start_sec,
        body.clip_end_sec,
        body.count,
    );
    Json(json!({ "moments": moments }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HookPreviewQuery {
    effects: Option<String>,
    main_start: Option<f64>,
    url: String,
    start_sec: f64,
    end_sec: f64,
}

/// Preview an isolated moment or a complete hook with a short main-video lead-in.
async fn preview_hook_clip(
    State(st): State<AppState>,
    Query(q): Query<HookPreviewQuery>,
) -> Result<Response, DomainError> {
    let local = q.url.strip_prefix("local:").map(PathBuf::from);
    if let Some(path) = &local {
        if !preview_files().lock().unwrap().contains(path) {
            return Err(DomainError::InvalidInput(
                "select the local video first".into(),
            ));
        }
    } else {
        validate_preview_url(&q.url)?;
    }
    if !q.start_sec.is_finite()
        || !q.end_sec.is_finite()
        || q.start_sec < 0.0
        || q.end_sec <= q.start_sec
    {
        return Err(DomainError::InvalidInput(
            "invalid hook preview range".into(),
        ));
    }
    let effects = q
        .effects
        .as_deref()
        .map(serde_json::from_str::<crate::domain::hook_intro::HookIntroConfig>)
        .transpose()
        .map_err(|_| DomainError::InvalidInput("invalid hook effects".into()))?;
    let main_start = q.main_start.unwrap_or(q.start_sec);
    if !main_start.is_finite() || main_start < 0.0 {
        return Err(DomainError::InvalidInput("invalid clip start".into()));
    }
    let mut ranges: Vec<_> = effects
        .iter()
        .flat_map(|cfg| &cfg.moments)
        .map(|m| (m.start_sec, m.end_sec))
        .collect();
    if ranges.len() > 32
        || ranges
            .iter()
            .any(|&(s, e)| !s.is_finite() || !e.is_finite() || s < 0.0 || e - s <= 0.4)
        || ranges.iter().map(|(s, e)| e - s).sum::<f64>() > 300.0
    {
        return Err(DomainError::InvalidInput(
            "invalid hook preview moments".into(),
        ));
    }
    if ranges.is_empty() {
        ranges.push((q.start_sec, q.end_sec.min(q.start_sec + 30.0)));
    }
    ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let cookies_file = st
        .pipeline
        .store
        .get_settings()
        .ok()
        .and_then(|s| (!s.cookies_file.trim().is_empty()).then_some(s.cookies_file));

    let work = crate::adapters::workspace::managed_tempdir(".tmp-hook-prev-")?;
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let out_mp4 = work.path().join("preview.mp4");
    let section =
        async |start: f64, end: f64, dir: PathBuf| -> Result<(PathBuf, f64), DomainError> {
            if let Some(path) = &local {
                return Ok((path.clone(), start));
            }
            std::fs::create_dir_all(&dir)?;
            let media = st
                .pipeline
                .media
                .download_section(
                    crate::ports::media_source::SectionDownloadRequest {
                        url: q.url.trim().to_string(),
                        start_sec: start,
                        end_sec: end,
                        quality: QualityPreset::Mp4480,
                        output_dir: dir,
                        cookies_file: cookies_file.clone(),
                    },
                    cancel.clone(),
                    Box::new(|_, _| {}),
                )
                .await?;
            Ok((
                media.file_path,
                (media.requested_start_us - media.media_origin_us).max(0) as f64 / 1e6,
            ))
        };
    let mut sections = Vec::new();
    for (i, &(s, e)) in ranges.iter().enumerate() {
        let (path, start) = section(s, e, work.path().join(format!("moment-{i}"))).await?;
        sections.push((path, start, start + (e - s)));
    }
    let (main_path, seek, length) = if effects.is_none() {
        (
            sections[0].0.clone(),
            sections[0].1,
            ranges[0].1 - ranges[0].0,
        )
    } else if let Some(i) = ranges
        .iter()
        .position(|&(s, e)| s <= main_start && e >= main_start + 2.0)
    {
        (
            sections[i].0.clone(),
            sections[i].1 + (main_start - ranges[i].0),
            2.0,
        )
    } else {
        let (path, start) = section(main_start, main_start + 2.0, work.path().join("main")).await?;
        (path, start, 2.0)
    };
    let out_clone = out_mp4.clone();
    let ffmpeg = crate::adapters::tool_locator::find_tool("ffmpeg")
        .ok_or_else(|| DomainError::Tool("ffmpeg not found".into()))?;

    tokio::task::spawn_blocking(move || {
        use crate::adapters::process::BoundedCommand;
        let out = crate::adapters::tool_locator::bg_command(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-ss",
                &format!("{seek:.3}"),
                "-i",
            ])
            .arg(&main_path)
            .args([
                "-t",
                &format!("{length:.3}"),
                "-vf",
                "scale=-2:min(480\\,ih)",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-crf",
                "28",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-movflags",
                "+faststart",
            ])
            .arg(&out_clone)
            .bounded_output(45)
            .map_err(|e| DomainError::Tool(format!("hook preview trim failed: {e}")))?;
        if !out.status.success() || !out_clone.is_file() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(DomainError::Tool(format!(
                "hook preview encode failed: {err}"
            )));
        }
        if let Some(mut cfg) = effects {
            let ffprobe = crate::adapters::tool_locator::find_tool("ffprobe")
                .ok_or_else(|| DomainError::Tool("ffprobe not found".into()))?;
            cfg.enabled = true;
            let inputs: Vec<_> = sections
                .iter()
                .map(|(path, s, e)| (path.as_path(), *s, *e))
                .collect();
            crate::adapters::hook_compiler::render_hook_sections(
                &ffmpeg, &ffprobe, &inputs, &out_clone, &cfg, &cancel, true,
            )?;
        }
        Ok::<(), DomainError>(())
    })
    .await
    .map_err(|e| DomainError::Tool(format!("task join error: {e}")))??;

    let bytes = std::fs::read(&out_mp4)?;
    Ok((
        [
            (header::CONTENT_TYPE, "video/mp4"),
            (header::CACHE_CONTROL, "private, max-age=300"),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportSrtBody {
    segments: Vec<TranscriptSegment>,
    start_sec: Option<f64>,
    end_sec: Option<f64>,
}

async fn export_srt(Json(body): Json<ExportSrtBody>) -> Json<Value> {
    let start_s = body.start_sec.unwrap_or(0.0).max(0.0);
    let end_s = body.end_sec.unwrap_or(f64::INFINITY);
    let cues: Vec<CaptionCue> = body
        .segments
        .into_iter()
        .filter(|s| s.end_sec > start_s && s.start_sec < end_s)
        .map(|s| CaptionCue {
            start_us: (((s.start_sec - start_s).max(0.0)) * 1_000_000.0).round() as i64,
            end_us: (((s.end_sec.min(end_s) - start_s).max(0.05)) * 1_000_000.0).round() as i64,
            text: s.text,
        })
        .collect();
    Json(json!({ "srt": format_srt(&cues), "cueCount": cues.len() }))
}

async fn job_waveform(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, DomainError> {
    let job = st
        .pipeline
        .store
        .get_job(&id)?
        .ok_or_else(|| DomainError::NotFound("job not found".into()))?;
    let path_str = job
        .output_file_path
        .as_deref()
        .or(job.raw_file_path.as_deref())
        .ok_or_else(|| DomainError::NotFound("no local media file for this job".into()))?;
    let media_path = PathBuf::from(path_str);
    if !media_path.exists() {
        return Err(DomainError::NotFound(
            "media file no longer exists on disk".into(),
        ));
    }
    let peaks = st
        .pipeline
        .compositor
        .extract_waveform_peaks(&media_path, 180)
        .await?;
    let duration_sec = st
        .pipeline
        .media
        .probe_duration(&media_path)
        .await
        .unwrap_or(0.0);
    Ok(Json(json!({ "durationSec": duration_sec, "peaks": peaks })))
}

async fn list_templates(
    State(st): State<AppState>,
) -> Result<Json<Vec<VideoTemplate>>, DomainError> {
    Ok(Json(st.pipeline.store.list_templates()?))
}

async fn upsert_template(
    State(st): State<AppState>,
    Json(mut tpl): Json<VideoTemplate>,
) -> Result<Json<VideoTemplate>, DomainError> {
    if tpl.id.trim().is_empty() {
        tpl.id = uuid::Uuid::new_v4().to_string();
    }
    if tpl.created_at.trim().is_empty() {
        tpl.created_at = crate::domain::time::utc_now_rfc3339();
    }
    st.pipeline.store.upsert_template(&tpl)?;
    Ok(Json(tpl))
}

async fn delete_template(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_template(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreviewBody {
    template: VideoTemplate,
    sample_url: Option<String>,
    at_sec: Option<f64>,
}

async fn preview_template(
    State(st): State<AppState>,
    Json(body): Json<PreviewBody>,
) -> Result<Response, DomainError> {
    let temp_guard = crate::adapters::workspace::managed_temp_path(".tmp-sample-", ".png")?;
    let tmp_frame = temp_guard.to_path_buf();
    let got_real = if let Some(url) = body.sample_url.as_deref().filter(|s| !s.trim().is_empty()) {
        validate_preview_url(url)?;
        let settings = st.pipeline.store.get_settings()?;
        let cookies =
            (!settings.cookies_file.trim().is_empty()).then_some(settings.cookies_file.as_str());
        if let Ok(meta) = st.pipeline.media.fetch_metadata(url, cookies).await
            && let Some(stream) = meta.stream_url
            && let Ok(bytes) = st
                .pipeline
                .media
                .extract_frame_png(&stream, body.at_sec.unwrap_or(5.0))
                .await
        {
            std::fs::write(&tmp_frame, bytes).is_ok()
        } else {
            false
        }
    } else {
        false
    };

    if !got_real {
        // Generate a crisp 16:9 studio sample frame when no YouTube URL is provided.
        generate_placeholder_frame(&tmp_frame)?;
    }

    let asset_paths: HashMap<String, PathBuf> = st
        .pipeline
        .store
        .list_assets()?
        .into_iter()
        .map(|a| (a.id, PathBuf::from(a.file_path)))
        .collect();

    let png = st
        .pipeline
        .compositor
        .render_preview_frame(&tmp_frame, &body.template, &asset_paths)
        .await;
    let bytes = png?;
    Ok((
        [(header::CONTENT_TYPE, HeaderValue::from_static("image/png"))],
        bytes,
    )
        .into_response())
}

fn generate_placeholder_frame(path: &PathBuf) -> Result<(), DomainError> {
    let mut img = image::RgbImage::new(1280, 720);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let r = (30 + (x * 40 / 1280)) as u8;
        let g = (40 + (y * 55 / 720)) as u8;
        let b = (80 + ((x + y) * 60 / 2000)) as u8;
        *px = image::Rgb([r, g, b]);
    }
    img.save(path)
        .map_err(|e| DomainError::Tool(format!("placeholder frame failed: {e}")))
}

async fn list_assets(State(st): State<AppState>) -> Result<Json<Vec<MediaAsset>>, DomainError> {
    Ok(Json(st.pipeline.store.list_assets()?))
}

async fn upload_asset(
    State(st): State<AppState>,
    mut multipart: Multipart,
) -> Result<Json<MediaAsset>, DomainError> {
    let mut kind = "logo".to_string();
    let mut file_name = "asset.png".to_string();
    let mut bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| DomainError::InvalidInput(format!("multipart error: {e}")))?
    {
        match field.name() {
            Some("kind") => {
                let t = read_bounded_field(field, 32).await?;
                kind = String::from_utf8(t)
                    .map_err(|_| DomainError::InvalidInput("invalid asset kind".into()))?;
            }
            Some("file") => {
                if bytes.is_some() {
                    return Err(DomainError::InvalidInput("duplicate file field".into()));
                }
                if let Some(name) = field.file_name() {
                    file_name = name.to_string();
                }
                let max_bytes = if kind == "video" {
                    150 * 1024 * 1024
                } else {
                    15 * 1024 * 1024
                };
                bytes = Some(read_bounded_field(field, max_bytes).await?);
            }
            _ => {}
        }
    }

    if !matches!(kind.as_str(), "logo" | "background" | "thumbnail" | "video") {
        return Err(DomainError::InvalidInput("unsupported asset kind".into()));
    }
    let data = bytes.ok_or_else(|| DomainError::InvalidInput("missing `file` field".into()))?;
    let ext = if kind == "video" {
        validate_uploaded_video_bytes(&data)?
    } else {
        validate_uploaded_image(&data)?
    };
    std::fs::create_dir_all(&st.assets_dir)?;
    let id = uuid::Uuid::new_v4().to_string();
    let dest = st.assets_dir.join(format!("{id}.{ext}"));
    std::fs::write(&dest, data)?;
    if kind == "video" {
        let probe_ok = crate::adapters::tool_locator::find_tool("ffprobe")
            .and_then(|fp| {
                use crate::adapters::process::BoundedCommand;
                crate::adapters::tool_locator::bg_command(&fp)
                    .args([
                        "-v",
                        "error",
                        "-select_streams",
                        "v:0",
                        "-show_entries",
                        "stream=codec_type",
                        "-of",
                        "csv=p=0",
                    ])
                    .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(&dest))
                    .bounded_output(30)
                    .ok()
            })
            .is_some_and(|out| {
                out.status.success() && !String::from_utf8_lossy(&out.stdout).trim().is_empty()
            });
        if !probe_ok {
            let _ = std::fs::remove_file(&dest);
            return Err(DomainError::InvalidInput(
                "uploaded file does not contain a valid video stream".into(),
            ));
        }
    }

    let asset = MediaAsset {
        id,
        name: file_name,
        kind,
        file_path: dest.to_string_lossy().into_owned(),
        created_at: crate::domain::time::utc_now_rfc3339(),
    };
    st.pipeline.store.insert_asset(&asset)?;
    Ok(Json(asset))
}

pub(crate) fn validate_uploaded_video_bytes(data: &[u8]) -> Result<&'static str, DomainError> {
    if data.len() < 12 {
        return Err(DomainError::InvalidInput(
            "uploaded file is too small to be a video".into(),
        ));
    }
    if data.len() > 150 * 1024 * 1024 {
        return Err(DomainError::InvalidInput(
            "background video exceeds 150 MB limit".into(),
        ));
    }
    // ISO BMFF (MP4 / MOV) starts with 4-byte box size + `ftyp`
    if &data[4..8] == b"ftyp" {
        return Ok("mp4");
    }
    // EBML header (WebM / MKV) starts with 0x1A 0x45 0xDF 0xA3
    if data.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Ok("webm");
    }
    Err(DomainError::InvalidInput(
        "only MP4, MOV, and WebM background videos are supported".into(),
    ))
}

pub(crate) fn validate_uploaded_image(data: &[u8]) -> Result<&'static str, DomainError> {
    if data.len() > 15 * 1024 * 1024 {
        return Err(DomainError::InvalidInput(
            "image exceeds 15 MB limit".into(),
        ));
    }
    let format = image::guess_format(data)
        .map_err(|_| DomainError::InvalidInput("uploaded file is not a PNG/JPEG image".into()))?;
    let ext = match format {
        image::ImageFormat::Png => "png",
        image::ImageFormat::Jpeg => "jpg",
        _ => {
            return Err(DomainError::InvalidInput(
                "only PNG and JPEG images are supported".into(),
            ));
        }
    };
    let (width, height) = image::ImageReader::with_format(Cursor::new(&data), format)
        .into_dimensions()
        .map_err(|_| DomainError::InvalidInput("invalid image header".into()))?;
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || (width as u64 * height as u64) > 32_000_000
    {
        return Err(DomainError::InvalidInput(
            "image dimensions exceed 8192x8192 limit".into(),
        ));
    }
    image::load_from_memory_with_format(data, format)
        .map_err(|_| DomainError::InvalidInput("invalid PNG/JPEG image".into()))?;
    Ok(ext)
}

async fn delete_asset(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    validate_asset_id(&id)?;
    if st.pipeline.store.asset_is_referenced(&id)? {
        return Err(DomainError::InvalidInput(
            "cannot delete asset while it is referenced by a saved template revision".into(),
        ));
    }
    let saved_path = st
        .pipeline
        .store
        .get_asset(&id)?
        .map(|asset| checked_asset_path(&st.assets_dir, FsPath::new(&asset.file_path)))
        .transpose()?;
    // Store deletion rechecks every reference under a SQLite IMMEDIATE transaction.
    st.pipeline.store.delete_asset(&id)?;
    if let Some(path) = saved_path {
        std::fs::remove_file(&path)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn list_compositions(
    State(st): State<AppState>,
) -> Result<Json<Vec<CompositionDocument>>, DomainError> {
    Ok(Json(st.pipeline.store.list_compositions()?))
}

async fn save_composition(
    State(st): State<AppState>,
    Json(mut doc): Json<CompositionDocument>,
) -> Result<Json<CompositionDocument>, DomainError> {
    if doc.template_id.trim().is_empty() {
        doc.template_id = uuid::Uuid::new_v4().to_string();
    }
    // Every save creates a fresh immutable revision_id.
    doc.revision_id = uuid::Uuid::new_v4().to_string();
    doc.created_at = crate::domain::time::utc_now_rfc3339();
    doc.validate()?;
    st.pipeline.store.save_composition_revision(&doc)?;
    Ok(Json(doc))
}

async fn list_composition_revisions(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<CompositionDocument>>, DomainError> {
    Ok(Json(st.pipeline.store.list_composition_revisions(&id)?))
}

async fn delete_composition(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_composition(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditorPreviewBody {
    composition: CompositionDocument,
    sample_url: Option<String>,
    at_sec: Option<f64>,
    #[serde(default)]
    raw: bool,
}

fn preview_time(value: Option<f64>, duration: f64) -> Result<f64, DomainError> {
    let second = value.unwrap_or(0.0);
    if !second.is_finite() || second < 0.0 || second >= duration || !duration.is_finite() {
        return Err(DomainError::InvalidInput(
            "وقت اللقطة خارج مدة الفيديو".into(),
        ));
    }
    Ok(second)
}

async fn preview_composition(
    State(st): State<AppState>,
    Json(body): Json<EditorPreviewBody>,
) -> Result<Response, DomainError> {
    body.composition.validate()?;
    let temp_guard = crate::adapters::workspace::managed_temp_path(".tmp-edprev-", ".png")?;
    let tmp_frame = temp_guard.to_path_buf();
    if let Some(url) = body
        .sample_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        validate_preview_url(url)?;
        let settings = st.pipeline.store.get_settings()?;
        let cookies =
            (!settings.cookies_file.trim().is_empty()).then_some(settings.cookies_file.as_str());
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(45), async {
            let meta = st.pipeline.media.fetch_metadata(url, cookies).await?;
            let at = preview_time(body.at_sec, meta.duration_sec)?;
            let stream = meta
                .stream_url
                .ok_or_else(|| DomainError::InvalidInput("تعذر العثور على مسار الفيديو".into()))?;
            st.pipeline.media.extract_frame_png(&stream, at).await
        })
        .await
        .map_err(|_| DomainError::InvalidInput("انتهت مهلة تحميل اللقطة".into()))??;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(DomainError::InvalidInput(
                "تعذر استخراج صورة من الفيديو".into(),
            ));
        }
        if body.raw {
            return Ok(([(header::CONTENT_TYPE, "image/png")], bytes).into_response());
        }
        std::fs::write(&tmp_frame, bytes).map_err(|e| DomainError::Storage(e.to_string()))?;
    } else if body.raw {
        return Err(DomainError::InvalidInput("اختر فيديو للمعاينة".into()));
    } else {
        generate_placeholder_frame(&tmp_frame)?;
    }

    let asset_paths: HashMap<String, PathBuf> = st
        .pipeline
        .store
        .list_assets()?
        .into_iter()
        .map(|a| (a.id, PathBuf::from(a.file_path)))
        .collect();

    let png = st
        .pipeline
        .compositor
        .render_composition_preview(&tmp_frame, &body.composition, &asset_paths)
        .await;
    let bytes = png?;
    Ok((
        [(header::CONTENT_TYPE, HeaderValue::from_static("image/png"))],
        bytes,
    )
        .into_response())
}

async fn list_bindings(
    State(st): State<AppState>,
) -> Result<Json<Vec<ChannelBinding>>, DomainError> {
    Ok(Json(st.pipeline.store.list_channel_bindings()?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveBindingBody {
    channel_key: String,
    template_id: String,
}

async fn save_binding(
    State(st): State<AppState>,
    Json(body): Json<SaveBindingBody>,
) -> Result<Json<ChannelBinding>, DomainError> {
    let b = ChannelBinding {
        channel_key: body.channel_key.trim().to_string(),
        template_id: body.template_id.trim().to_string(),
        updated_at: crate::domain::time::utc_now_rfc3339(),
    };
    if b.channel_key.is_empty() || b.template_id.is_empty() {
        return Err(DomainError::InvalidInput(
            "channelKey and templateId are required".into(),
        ));
    }
    st.pipeline.store.upsert_channel_binding(&b)?;
    Ok(Json(b))
}

async fn delete_binding(
    State(st): State<AppState>,
    Path(channel): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_channel_binding(&channel)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn serve_asset_file(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, DomainError> {
    validate_asset_id(&id)?;
    let asset = st
        .pipeline
        .store
        .get_asset(&id)?
        .ok_or_else(|| DomainError::NotFound(format!("asset {id}")))?;
    let file = checked_asset_path(&st.assets_dir, FsPath::new(&asset.file_path))?;
    let bytes = tokio::fs::read(&file).await?;
    let mime = mime_guess::from_path(&file).first_or_octet_stream();
    let hv = HeaderValue::from_str(mime.as_ref())
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    Ok(([(header::CONTENT_TYPE, hv)], bytes).into_response())
}

async fn list_jobs(State(st): State<AppState>) -> Result<Json<Vec<BulkJob>>, DomainError> {
    Ok(Json(st.pipeline.store.list_jobs()?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InspectLocalBody {
    file_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenFolderBody {
    path: String,
}

/// Validate a local file or directory path before passing it to Windows Explorer.
pub(crate) fn validate_reveal_path(raw: &str) -> Result<PathBuf, DomainError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with(r"\\") && !trimmed.starts_with(r"\\?\") {
        return Err(DomainError::InvalidInput(
            "invalid local folder path".into(),
        ));
    }
    let normalized =
        crate::adapters::tool_locator::ffmpeg_friendly_path(std::path::Path::new(trimmed));
    if !normalized.is_absolute() || !normalized.exists() {
        return Err(DomainError::NotFound(
            "local folder or file does not exist".into(),
        ));
    }
    Ok(normalized)
}

async fn pick_local_folder() -> Result<Json<Value>, DomainError> {
    let picked = tokio::task::spawn_blocking(open_native_folder_dialog)
        .await
        .map_err(|e| DomainError::Tool(format!("folder dialog task failed: {e}")))??;
    match picked {
        Some(path) => Ok(Json(
            json!({ "cancelled": false, "path": path.to_string_lossy() }),
        )),
        None => Ok(Json(json!({ "cancelled": true }))),
    }
}

async fn open_local_folder(Json(body): Json<OpenFolderBody>) -> Result<Json<Value>, DomainError> {
    let path = validate_reveal_path(&body.path)?;
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("explorer.exe");
        if path.is_file() {
            cmd.arg(format!("/select,{}", path.to_string_lossy()));
        } else {
            cmd.arg(&path);
        }
        let _ = cmd.spawn();
    }
    #[cfg(not(windows))]
    {
        let target = if path.is_file() {
            path.parent().unwrap_or(&path)
        } else {
            &path
        };
        let _ = open::that(target);
    }
    Ok(Json(json!({ "ok": true })))
}

fn open_native_folder_dialog() -> Result<Option<PathBuf>, DomainError> {
    #[cfg(windows)]
    {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$owner = New-Object System.Windows.Forms.Form
$owner.TopMost = $true
$owner.StartPosition = 'CenterScreen'
$owner.ShowInTaskbar = $false
$owner.Opacity = 0
$dlg = New-Object System.Windows.Forms.FolderBrowserDialog
$dlg.Description = 'اختر مجلد حفظ الفيديوهات — ClipFlow'
$dlg.ShowNewFolderButton = $true
if ($dlg.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    Write-Output $dlg.SelectedPath
}
$owner.Dispose()
"#;
        let out = crate::adapters::tool_locator::bg_command(std::path::Path::new("powershell.exe"))
            .args(["-NoProfile", "-STA", "-Command", script])
            .output()
            .map_err(|e| DomainError::Tool(format!("فشل فتح نافذة اختيار المجلد: {e}")))?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if text.is_empty() {
            Ok(None)
        } else {
            Ok(Some(PathBuf::from(text)))
        }
    }
    #[cfg(not(windows))]
    {
        Err(DomainError::Tool(
            "folder picker supported on Windows".into(),
        ))
    }
}

async fn pick_local_video(State(st): State<AppState>) -> Result<Json<Value>, DomainError> {
    let picked = tokio::task::spawn_blocking(open_native_video_dialog)
        .await
        .map_err(|e| DomainError::Tool(format!("dialog task failed: {e}")))??;
    let Some(path) = picked else {
        return Ok(Json(json!({ "cancelled": true })));
    };
    let mut result = inspect_local_path(&st, path.clone()).await?;
    if result.0["durationSec"].as_f64().unwrap_or_default() > 0.0
        && mime_guess::from_path(&path).first_or_octet_stream().type_() == "video"
    {
        let id = uuid::Uuid::new_v4().to_string();
        let mut files = playback_files().lock().unwrap();
        files.push_front((id.clone(), path));
        files.truncate(128);
        result.0["previewId"] = json!(id);
    }
    Ok(result)
}

type PlaybackFiles = std::sync::Mutex<std::collections::VecDeque<(String, PathBuf)>>;
fn playback_files() -> &'static PlaybackFiles {
    static FILES: std::sync::OnceLock<PlaybackFiles> = std::sync::OnceLock::new();
    FILES.get_or_init(Default::default)
}

async fn local_preview(
    Path(id): Path<String>,
    req: axum::extract::Request,
) -> Result<Response, DomainError> {
    let path = playback_files()
        .lock()
        .unwrap()
        .iter()
        .find(|(key, _)| key == &id)
        .map(|(_, path)| path.clone())
        .ok_or_else(|| DomainError::NotFound("preview".into()))?;
    Ok(tower_http::services::ServeFile::new(path)
        .try_call(req)
        .await?
        .map(Body::new))
}

async fn inspect_local_video(
    State(st): State<AppState>,
    Json(body): Json<InspectLocalBody>,
) -> Result<Json<Value>, DomainError> {
    let path = PathBuf::from(body.file_path.trim());
    inspect_local_path(&st, path).await
}

// Only videos already inspected through the local file workflow may be previewed.
fn preview_files() -> &'static std::sync::Mutex<std::collections::VecDeque<PathBuf>> {
    static FILES: std::sync::OnceLock<std::sync::Mutex<std::collections::VecDeque<PathBuf>>> =
        std::sync::OnceLock::new();
    FILES.get_or_init(Default::default)
}

async fn inspect_local_path(st: &AppState, path: PathBuf) -> Result<Json<Value>, DomainError> {
    if !path.is_file() {
        return Err(DomainError::NotFound(format!(
            "الملف غير موجود: {}",
            path.display()
        )));
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("video.mp4")
        .to_string();
    let duration_sec = st.pipeline.media.probe_duration(&path).await.unwrap_or(0.0);
    if duration_sec > 0.0 {
        let mut files = preview_files().lock().unwrap();
        files.retain(|file| file != &path);
        files.push_front(path.clone());
        files.truncate(128);
    }
    let peaks = st
        .pipeline
        .compositor
        .extract_waveform_peaks(&path, 140)
        .await
        .unwrap_or_default();
    Ok(Json(json!({
        "cancelled": false,
        "filePath": path.to_string_lossy(),
        "fileName": file_name,
        "durationSec": duration_sec,
        "peaks": peaks,
    })))
}

fn open_native_video_dialog() -> Result<Option<PathBuf>, DomainError> {
    #[cfg(windows)]
    {
        let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$owner = New-Object System.Windows.Forms.Form
$owner.TopMost = $true
$owner.StartPosition = 'CenterScreen'
$owner.ShowInTaskbar = $false
$owner.Opacity = 0
$dlg = New-Object System.Windows.Forms.OpenFileDialog
$dlg.Title = 'اختر فيديو من جهازك — ClipFlow'
$dlg.Filter = 'Video Files (*.mp4;*.mkv;*.mov;*.webm;*.avi;*.m4v)|*.mp4;*.mkv;*.mov;*.webm;*.avi;*.m4v|All Files (*.*)|*.*'
$dlg.Multiselect = $false
if ($dlg.ShowDialog($owner) -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    Write-Output $dlg.FileName
}
$owner.Dispose()
"#;
        let out = crate::adapters::tool_locator::bg_command(std::path::Path::new("powershell.exe"))
            .args(["-NoProfile", "-STA", "-Command", script])
            .output()
            .map_err(|e| DomainError::Tool(format!("فشل فتح نافذة اختيار الملف: {e}")))?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if text.is_empty() {
            Ok(None)
        } else {
            Ok(Some(PathBuf::from(text)))
        }
    }
    #[cfg(not(windows))]
    {
        Err(DomainError::InvalidInput(
            "Native file dialog is supported on Windows".into(),
        ))
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BulkClipItem {
    #[serde(default)]
    url: String,
    #[serde(default)]
    local_source_path: Option<String>,
    #[serde(default)]
    template_id: Option<String>,
    /// Explicit neutral selection must not be overridden by saved channel bindings.
    #[serde(default)]
    force_neutral: bool,
    #[serde(default)]
    target_account_id: Option<String>,
    #[serde(default)]
    hook_intro: Option<HookIntroConfig>,
    #[serde(default)]
    auto_publish: Option<PublishRequest>,
    title: String,
    start_sec: f64,
    end_sec: f64,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EnqueueBulkBody {
    clips: Vec<BulkClipItem>,
    quality: QualityPreset,
    template_id: Option<String>,
    #[serde(default)]
    silence_override: Option<SilenceConfig>,
    /// One client-generated identifier per user submission. Replays return the original jobs.
    #[serde(default)]
    request_id: Option<String>,
}

pub(crate) fn validate_bulk_request(body: &EnqueueBulkBody) -> Result<(), DomainError> {
    if body.clips.is_empty() || body.clips.len() > 100 {
        return Err(DomainError::InvalidInput(
            "batch must contain 1 to 100 clips".into(),
        ));
    }
    if let Some(key) = &body.request_id
        && (key.is_empty()
            || key.len() > 128
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    {
        return Err(DomainError::InvalidInput("invalid bulk requestId".into()));
    }
    if let Some(s) = &body.silence_override {
        for v in [
            s.threshold_db,
            s.margin_before,
            s.margin_after,
            s.min_cut,
            s.min_clip,
        ] {
            if !v.is_finite() {
                return Err(DomainError::InvalidInput(
                    "silence settings must be finite".into(),
                ));
            }
        }
        if s.margin_before < 0.0 || s.margin_after < 0.0 || s.min_cut < 0.0 || s.min_clip < 0.0 {
            return Err(DomainError::InvalidInput(
                "silence settings cannot be negative".into(),
            ));
        }
    }
    for (index, item) in body.clips.iter().enumerate() {
        if !item.start_sec.is_finite()
            || !item.end_sec.is_finite()
            || item.start_sec < 0.0
            || item.end_sec < 0.0
            || item.end_sec < item.start_sec
            || (item.end_sec == item.start_sec && item.start_sec > 0.0)
        {
            return Err(DomainError::InvalidInput(format!(
                "clip {} has invalid time boundaries",
                index + 1
            )));
        }
        if item.title.trim().is_empty() || item.title.chars().count() > 500 {
            return Err(DomainError::InvalidInput(format!(
                "clip {} has invalid title",
                index + 1
            )));
        }
        let local_path = item
            .local_source_path
            .as_deref()
            .filter(|p| !p.trim().is_empty());
        if let Some(path) = local_path {
            if !FsPath::new(path).is_file() {
                return Err(DomainError::InvalidInput(format!(
                    "clip {} local source file is missing",
                    index + 1
                )));
            }
        } else {
            let Ok(url) = reqwest::Url::parse(item.url.trim()) else {
                return Err(DomainError::InvalidInput(format!(
                    "clip {} has invalid URL",
                    index + 1
                )));
            };
            if !matches!(url.scheme(), "http" | "https")
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || item.url.len() > 4096
            {
                return Err(DomainError::InvalidInput(format!(
                    "clip {} must use an HTTP(S) video URL",
                    index + 1
                )));
            }
        }
        if item.force_neutral
            && item
                .template_id
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
        {
            return Err(DomainError::InvalidInput(format!(
                "clip {} has conflicting template selections",
                index + 1
            )));
        }
        if let Some(ap) = &item.auto_publish
            && (ap.title.trim().is_empty()
                || !matches!(
                    ap.privacy_status.as_str(),
                    "private" | "unlisted" | "public"
                )
                || (ap.publish_at.is_some() && ap.privacy_status != "private"))
        {
            return Err(DomainError::InvalidInput(format!(
                "clip {} has invalid publishing settings",
                index + 1
            )));
        }
    }
    Ok(())
}

/// Look up stable channel ID first. A stale binding may be skipped to a legacy
/// title binding; rejected templates must never accidentally resolve.
pub(crate) fn select_channel_binding(
    account: &YoutubeAccount,
    bindings: &[ChannelBinding],
    mut exists: impl FnMut(&str) -> Result<bool, DomainError>,
) -> Result<Option<String>, DomainError> {
    for key in [&account.channel_id, &account.channel_title] {
        if !key.is_empty()
            && let Some(binding) = bindings
                .iter()
                .find(|b| b.channel_key.eq_ignore_ascii_case(key))
            && exists(&binding.template_id)?
        {
            return Ok(Some(binding.template_id.clone()));
        }
    }
    Ok(None)
}

async fn enqueue_bulk(
    State(st): State<AppState>,
    Json(body): Json<EnqueueBulkBody>,
) -> Result<Json<Vec<BulkJob>>, DomainError> {
    // Repeated request IDs must carry *exactly* the same payload.
    let payload = serde_json::to_vec(&body)
        .map_err(|e| DomainError::InvalidInput(format!("invalid bulk payload: {e}")))?;
    let fingerprint: [u8; 32] = Sha256::digest(&payload).into();
    if let Some(key) = body.request_id.as_ref()
        && let Some(previous) = st.pipeline.store.bulk_replay(key, &fingerprint)?
    {
        return Ok(Json(previous));
    }
    validate_bulk_request(&body)?;
    let bindings = st.pipeline.store.list_channel_bindings()?;
    let mut created = Vec::new();
    for item in body.clips {
        let account_id = item
            .target_account_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| item.auto_publish.as_ref().map(|p| p.account_id.as_str()));
        let account = match account_id {
            Some(id) => Some(st.pipeline.store.get_account(id)?.ok_or_else(|| {
                DomainError::InvalidInput(format!("target channel {id} is not connected"))
            })?),
            None => None,
        };
        // Fail-fast validation for Auto-Publish so the user knows immediately if the channel is missing.
        if let Some(ap) = &item.auto_publish
            && (ap.account_id.trim().is_empty()
                || st.pipeline.store.get_account(&ap.account_id)?.is_none())
        {
            return Err(DomainError::InvalidInput(
                "النشر التلقائي مفعّل لكن القناة المختارة غير مربوطة — اربط القناة أولاً.".into(),
            ));
        }
        // Explicit item > batch > stable account.channel_id > legacy title > neutral.
        let explicit = item.template_id.as_deref().filter(|s| !s.trim().is_empty());
        let batch = body.template_id.as_deref().filter(|s| !s.trim().is_empty());
        let mut resolved_tid = if item.force_neutral {
            None
        } else {
            explicit.or(batch).map(str::to_owned)
        };
        if resolved_tid.is_none()
            && !item.force_neutral
            && let Some(acc) = &account
        {
            resolved_tid = select_channel_binding(acc, &bindings, |id| {
                Ok(st.pipeline.store.get_latest_composition(id)?.is_some())
            })?;
        }
        let snapshot =
            match resolved_tid.as_deref() {
                Some(tid) => Some(st.pipeline.store.get_latest_composition(tid)?.ok_or_else(
                    || DomainError::InvalidInput(format!("template {tid} not found")),
                )?),
                None => None,
            };
        let job = BulkJob {
            id: uuid::Uuid::new_v4().to_string(),
            url: item.url,
            title: item.title,
            start_sec: item.start_sec,
            end_sec: item.end_sec,
            quality: body.quality,
            template_id: resolved_tid,
            composition_snapshot: snapshot,
            local_source_path: item.local_source_path.filter(|s| !s.trim().is_empty()),
            silence_override: body.silence_override.clone(),
            target_account_id: item.target_account_id.filter(|s| !s.trim().is_empty()),
            hook_intro: item.hook_intro,
            auto_publish: item.auto_publish,
            stage: JobStage::Queued,
            progress: 0.0,
            status_message: "في الطابور...".into(),
            raw_file_path: None,
            output_file_path: None,
            youtube_video_id: None,
            youtube_url: None,
            error: None,
            created_at: crate::domain::time::utc_now_rfc3339(),
        };
        created.push(job);
    }
    created = st.pipeline.enqueue_many(
        created,
        body.request_id.as_deref().map(|key| (key, &fingerprint)),
    )?;
    Ok(Json(created))
}

async fn cancel_job(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.cancel_job(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn retry_job(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BulkJob>, DomainError> {
    Ok(Json(st.pipeline.retry_job(&id)?))
}

async fn reveal_job_file(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, DomainError> {
    let job = st
        .pipeline
        .store
        .get_job(&id)?
        .ok_or_else(|| DomainError::NotFound(format!("job {id}")))?;
    let path_str = job
        .output_file_path
        .or(job.local_source_path)
        .ok_or_else(|| DomainError::NotFound("لا يوجد ملف على الجهاز لهذه المهمة".into()))?;
    let path = PathBuf::from(&path_str);
    if !path.exists() {
        return Err(DomainError::NotFound(
            "الملف لم يعد موجوداً على الجهاز".into(),
        ));
    }
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path.to_string_lossy()))
            .spawn();
    }
    Ok(Json(json!({ "ok": true, "path": path_str })))
}

async fn clear_finished_jobs(State(st): State<AppState>) -> Result<Json<Value>, DomainError> {
    let removed = st.pipeline.clear_finished_jobs()?;
    Ok(Json(json!({ "removed": removed })))
}

async fn delete_job(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.delete_job(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn stream_job_video(
    State(st): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, DomainError> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    use tokio_util::io::ReaderStream;

    let job = st
        .pipeline
        .store
        .get_job(&id)?
        .ok_or_else(|| DomainError::NotFound(format!("job {id}")))?;
    let path = job
        .output_file_path
        .ok_or_else(|| DomainError::NotFound("rendered video not ready yet".into()))?;
    let mut file = tokio::fs::File::open(&path).await?;
    let total = file.metadata().await?.len();
    if total == 0 {
        return Err(DomainError::NotFound("rendered video file is empty".into()));
    }

    if let Some(range_val) = headers.get(header::RANGE).and_then(|v| v.to_str().ok())
        && let Some(spec) = range_val.strip_prefix("bytes=")
        && let Some((a, b)) = spec.split_once('-')
    {
        let start = a.trim().parse::<u64>().unwrap_or(0);
        if start >= total {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes */{total}")).unwrap(),
                )],
            )
                .into_response());
        }
        let max_chunk = 2 * 1024 * 1024;
        let end = b
            .trim()
            .parse::<u64>()
            .ok()
            .map(|e| e.min(total - 1))
            .unwrap_or_else(|| (start + max_chunk - 1).min(total - 1));
        if end < start {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes */{total}")).unwrap(),
                )],
            )
                .into_response());
        }
        let len = end - start + 1;
        file.seek(std::io::SeekFrom::Start(start)).await?;
        let limited = file.take(len);
        let stream = ReaderStream::new(limited);
        return Ok((
            StatusCode::PARTIAL_CONTENT,
            [
                (header::CONTENT_TYPE, HeaderValue::from_static("video/mp4")),
                (header::ACCEPT_RANGES, HeaderValue::from_static("bytes")),
                (
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("private, max-age=3600"),
                ),
                (
                    header::CONTENT_LENGTH,
                    HeaderValue::from_str(&len.to_string()).unwrap(),
                ),
                (
                    header::CONTENT_RANGE,
                    HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")).unwrap(),
                ),
            ],
            Body::from_stream(stream),
        )
            .into_response());
    }

    let stream = ReaderStream::new(file);
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("video/mp4")),
            (header::ACCEPT_RANGES, HeaderValue::from_static("bytes")),
            (
                header::CONTENT_LENGTH,
                HeaderValue::from_str(&total.to_string()).unwrap(),
            ),
        ],
        Body::from_stream(stream),
    )
        .into_response())
}

async fn publish_job(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PublishRequest>,
) -> Result<Json<Value>, DomainError> {
    let uploaded = st.pipeline.publish_job(&id, req).await?;
    Ok(Json(json!(uploaded)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResolveUploadRequest {
    video_id: Option<String>,
    #[serde(default)]
    confirmed_not_uploaded: bool,
}

async fn resolve_upload(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ResolveUploadRequest>,
) -> Result<Json<BulkJob>, DomainError> {
    Ok(Json(st.pipeline.resolve_upload(
        &id,
        req.video_id.as_deref(),
        req.confirmed_not_uploaded,
    )?))
}

async fn job_events_sse(
    State(st): State<AppState>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let rx = st.pipeline.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => serde_json::to_string(&ev)
            .ok()
            .map(|data| Ok(Event::default().data(data))),
        Err(_) => Some(Ok(Event::default().data(r#"{"resync":true}"#))),
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn list_accounts(
    State(st): State<AppState>,
) -> Result<Json<Vec<PublicYoutubeAccount>>, DomainError> {
    let list = st
        .pipeline
        .store
        .list_accounts()?
        .iter()
        .map(PublicYoutubeAccount::from)
        .collect();
    Ok(Json(list))
}

async fn delete_account(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_account(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

async fn youtube_auth_url(State(st): State<AppState>) -> Result<Json<Value>, DomainError> {
    let settings = st.pipeline.store.get_settings()?;
    if settings.google_client_id.trim().is_empty()
        || settings.google_client_secret.trim().is_empty()
    {
        return Err(DomainError::InvalidInput(
            "Enter your Google OAuth Client ID and Client Secret in Settings first.".into(),
        ));
    }
    let state_token = uuid::Uuid::new_v4().to_string();
    issue_oauth_state(&st.oauth_states, &state_token);
    let redirect = format!("http://127.0.0.1:{}/api/auth/youtube/callback", st.port);
    let url =
        st.pipeline
            .publisher
            .build_oauth_url(&settings.google_client_id, &redirect, &state_token);
    Ok(Json(json!({ "url": url, "redirectUri": redirect })))
}

pub(crate) fn issue_oauth_state(states: &Mutex<HashMap<String, Instant>>, token: &str) {
    let mut states = states.lock().unwrap_or_else(|e| e.into_inner());
    states.retain(|_, issued| issued.elapsed() < Duration::from_secs(600));
    if states.len() >= 32
        && let Some(oldest) = states
            .iter()
            .min_by_key(|(_, issued)| **issued)
            .map(|(s, _)| s.clone())
    {
        states.remove(&oldest);
    }
    states.insert(token.to_owned(), Instant::now());
}

pub(crate) fn consume_oauth_state(
    states: &Mutex<HashMap<String, Instant>>,
    token: Option<&str>,
) -> bool {
    token.is_some_and(|s| {
        states
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(s)
            .is_some_and(|issued| issued.elapsed() < Duration::from_secs(600))
    })
}

#[derive(Deserialize)]
struct OAuthCallbackQuery {
    code: Option<String>,
    error: Option<String>,
    state: Option<String>,
}

async fn youtube_auth_callback(
    State(st): State<AppState>,
    Query(q): Query<OAuthCallbackQuery>,
) -> Html<String> {
    let valid_state = consume_oauth_state(&st.oauth_states, q.state.as_deref());
    if !valid_state {
        return Html(
            "<h2>Invalid or expired OAuth state. Please start sign-in from ClipFlow again.</h2>"
                .into(),
        );
    }
    if let Some(err) = q.error {
        let safe_err = escape_html(&err);
        return Html(format!(
            "<h2>YouTube Sign-In Cancelled: {safe_err}</h2><p>You can close this tab.</p>"
        ));
    }
    let Some(code) = q.code else {
        return Html("<h2>Missing OAuth code.</h2>".into());
    };
    let Ok(settings) = st.pipeline.store.get_settings() else {
        return Html("<h2>Failed to load settings.</h2>".into());
    };
    let redirect = format!("http://127.0.0.1:{}/api/auth/youtube/callback", st.port);
    match st
        .pipeline
        .publisher
        .exchange_code(
            &settings.google_client_id,
            &settings.google_client_secret,
            &redirect,
            &code,
        )
        .await
    {
        Ok(acc) => {
            if let Err(e) = st.pipeline.store.upsert_account(&acc) {
                tracing::error!("YouTube OAuth account persistence failed: {e}");
                return Html(
                    "<h2>Failed to save connected YouTube account. Please retry.</h2>".into(),
                );
            }
            let safe_title = escape_html(&acc.channel_title);
            Html(format!(
                "<html><body style='background:#f8fafc;color:#0f172a;font-family:\"Google Sans\",\"Noto Sans Arabic\",sans-serif;text-align:center;padding:60px'>\
                <h2>Connected YouTube Channel: {safe_title}</h2>\
                <p>You can close this tab and return to ClipFlow.</p>\
                <script>setTimeout(()=>window.close(), 1500);</script></body></html>"
            ))
        }
        Err(_) => Html(
            "<h2>OAuth Error</h2><p>Sign-in failed. Check your OAuth settings and retry.</p>"
                .into(),
        ),
    }
}

async fn serve_embedded_ui(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let target = if path.is_empty() { "index.html" } else { path };
    if let Some(file) = EmbeddedUi::get(target) {
        let mime = mime_guess::from_path(target).first_or_octet_stream();
        let hv = HeaderValue::from_str(mime.as_ref())
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
        return ([(header::CONTENT_TYPE, hv)], file.data.into_owned()).into_response();
    }
    if let Some(index) = EmbeddedUi::get("index.html") {
        return (
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            )],
            index.data.into_owned(),
        )
            .into_response();
    }
    (
        StatusCode::NOT_FOUND,
        "Frontend not built yet. Run `bun run build` in frontend/.",
    )
        .into_response()
}

#[cfg(test)]
#[test]
fn preview_time_respects_duration() {
    assert_eq!(preview_time(Some(0.25), 0.75).unwrap(), 0.25);
    assert!(preview_time(Some(-1.0), 10.0).is_err());
    assert!(preview_time(Some(2.0), 2.0).is_err());
}
