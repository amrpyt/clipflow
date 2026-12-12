//! Axum HTTP REST + SSE API and embedded static UI serving.

use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use rust_embed::Embed;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use crate::adapters::self_update::{APP_VERSION, UpdateInfo, apply_latest_update, check_update};
use crate::adapters::tool_locator::ToolPaths;
use crate::adapters::tools_bootstrap::{BootstrapState, ToolsBootstrapper};
use crate::domain::auth::{AppSettings, PublicYoutubeAccount, PublishRequest};
use crate::domain::captions::{CaptionCue, format_srt};
use crate::domain::clip::{
    QualityPreset, TranscriptSegment, build_clip_finder_prompt, build_seo_ab_prompt, parse_bulk_timestamps,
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
    pub oauth_states: Arc<Mutex<HashSet<String>>>,
}

impl AppState {
    pub fn new(pipeline: PipelineService, bootstrapper: ToolsBootstrapper, assets_dir: PathBuf, port: u16) -> Self {
        Self {
            pipeline,
            bootstrapper,
            assets_dir,
            port,
            oauth_states: Arc::new(Mutex::new(HashSet::new())),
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
        .route("/videos/analyze", post(analyze_video))
        .route("/videos/transcript", post(fetch_transcript))
        .route("/videos/prompt/clips", post(build_clip_prompt))
        .route("/videos/prompt/seo", post(build_seo_prompt))
        .route("/videos/prompt/hooks", post(build_hook_prompt))
        .route("/videos/parse-bulk", post(parse_bulk))
        .route("/videos/parse-hooks", post(parse_hooks))
        .route("/videos/suggest-hooks", post(suggest_hooks))
        .route("/videos/srt", post(export_srt))
        .route("/local/pick-video", post(pick_local_video))
        .route("/local/inspect", post(inspect_local_video))
        .route("/templates", get(list_templates).post(upsert_template))
        .route("/templates/{id}", put(upsert_template).delete(delete_template))
        .route("/templates/preview", post(preview_template))
        .route("/compositions", get(list_compositions).post(save_composition))
        .route("/compositions/{id}", delete(delete_composition))
        .route("/compositions/{id}/revisions", get(list_composition_revisions))
        .route("/editor/preview", post(preview_composition))
        .route("/template-bindings", get(list_bindings).put(save_binding))
        .route("/template-bindings/{channel}", delete(delete_binding))
        .route("/assets", get(list_assets).post(upload_asset))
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
        .route("/jobs/events", get(job_events_sse))
        .route("/accounts", get(list_accounts))
        .route("/accounts/{id}", delete(delete_account))
        .route("/auth/youtube/url", get(youtube_auth_url))
        .route("/auth/youtube/callback", get(youtube_auth_callback));

    Router::new()
        .nest("/api", api)
        .fallback(serve_embedded_ui)
        .with_state(state)
}

async fn health(State(st): State<AppState>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "app": "clipflow",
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

async fn api_apply_update() -> Result<Json<Value>, DomainError> {
    let info = apply_latest_update().await?;
    Ok(Json(json!({ "restarting": true, "latestVersion": info.latest_version })))
}

async fn api_shutdown() -> Json<Value> {
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        std::process::exit(0);
    });
    Json(json!({ "ok": true, "shuttingDown": true }))
}

async fn get_bootstrap(State(st): State<AppState>) -> Json<BootstrapState> {
    Json(st.bootstrapper.snapshot())
}

async fn start_bootstrap(State(st): State<AppState>) -> Json<BootstrapState> {
    st.bootstrapper.ensure_started();
    Json(st.bootstrapper.snapshot())
}

async fn get_settings(State(st): State<AppState>) -> Result<Json<AppSettings>, DomainError> {
    Ok(Json(st.pipeline.store.get_settings()?))
}

async fn save_settings(State(st): State<AppState>, Json(s): Json<AppSettings>) -> Result<Json<AppSettings>, DomainError> {
    st.pipeline.store.save_settings(&s)?;
    st.pipeline.set_max_concurrent_downloads(s.max_concurrent_downloads);
    Ok(Json(s))
}

async fn upload_cookies(State(st): State<AppState>, mut multipart: Multipart) -> Result<Json<AppSettings>, DomainError> {
    let mut data: Option<Vec<u8>> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| DomainError::InvalidInput(format!("multipart error: {e}")))?
    {
        if field.name() == Some("file") {
            let bytes = field
                .bytes()
                .await
                .map_err(|e| DomainError::InvalidInput(format!("file read error: {e}")))?;
            data = Some(bytes.to_vec());
        }
    }
    let bytes = data.ok_or_else(|| DomainError::InvalidInput("missing `file` field".into()))?;
    std::fs::create_dir_all(&st.assets_dir)?;
    let dest = st.assets_dir.join("cookies.txt");
    std::fs::write(&dest, bytes)?;

    let mut settings = st.pipeline.store.get_settings()?;
    settings.cookies_file = dest.to_string_lossy().into_owned();
    st.pipeline.store.save_settings(&settings)?;
    Ok(Json(settings))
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
        "settings": settings,
    })))
}

#[derive(Deserialize)]
struct UrlBody {
    url: String,
}

async fn analyze_video(State(st): State<AppState>, Json(body): Json<UrlBody>) -> Result<Json<Value>, DomainError> {
    let settings = st.pipeline.store.get_settings()?;
    let cookies = (!settings.cookies_file.trim().is_empty()).then_some(settings.cookies_file.as_str());
    let (meta_res, transcript_res) = tokio::join!(
        st.pipeline.media.fetch_metadata(&body.url, cookies),
        st.pipeline.media.fetch_transcript(&body.url, cookies),
    );
    let meta = meta_res?;
    let transcript = transcript_res.unwrap_or_default();
    Ok(Json(json!({ "metadata": meta, "transcript": transcript })))
}

async fn fetch_transcript(State(st): State<AppState>, Json(body): Json<UrlBody>) -> Result<Json<Value>, DomainError> {
    let settings = st.pipeline.store.get_settings()?;
    let cookies = (!settings.cookies_file.trim().is_empty()).then_some(settings.cookies_file.as_str());
    let segments = st.pipeline.media.fetch_transcript(&body.url, cookies).await?;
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
    let moments = suggest_hook_moments(&body.segments, body.clip_start_sec, body.clip_end_sec, body.count);
    Json(json!({ "moments": moments }))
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

async fn job_waveform(State(st): State<AppState>, Path(id): Path<String>) -> Result<Json<Value>, DomainError> {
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
        return Err(DomainError::NotFound("media file no longer exists on disk".into()));
    }
    let peaks = st.pipeline.compositor.extract_waveform_peaks(&media_path, 180).await?;
    let duration_sec = st.pipeline.media.probe_duration(&media_path).await.unwrap_or(0.0);
    Ok(Json(json!({ "durationSec": duration_sec, "peaks": peaks })))
}

async fn list_templates(State(st): State<AppState>) -> Result<Json<Vec<VideoTemplate>>, DomainError> {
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
        tpl.created_at = chrono::Utc::now().to_rfc3339();
    }
    st.pipeline.store.upsert_template(&tpl)?;
    Ok(Json(tpl))
}

async fn delete_template(State(st): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, DomainError> {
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

async fn preview_template(State(st): State<AppState>, Json(body): Json<PreviewBody>) -> Result<Response, DomainError> {
    let tmp_frame = std::env::temp_dir().join(format!("clipflow-sample-{}.png", uuid::Uuid::new_v4()));
    let got_real = if let Some(url) = body.sample_url.as_deref().filter(|s| !s.trim().is_empty()) {
        let settings = st.pipeline.store.get_settings()?;
        let cookies = (!settings.cookies_file.trim().is_empty()).then_some(settings.cookies_file.as_str());
        if let Ok(meta) = st.pipeline.media.fetch_metadata(url, cookies).await
            && let Some(stream) = meta.stream_url
            && let Ok(bytes) = st.pipeline.media.extract_frame_png(&stream, body.at_sec.unwrap_or(5.0)).await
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
    let _ = std::fs::remove_file(&tmp_frame);
    let bytes = png?;
    Ok(([(header::CONTENT_TYPE, HeaderValue::from_static("image/png"))], bytes).into_response())
}

fn generate_placeholder_frame(path: &PathBuf) -> Result<(), DomainError> {
    let mut img = image::RgbImage::new(1280, 720);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let r = (30 + (x * 40 / 1280)) as u8;
        let g = (40 + (y * 55 / 720)) as u8;
        let b = (80 + ((x + y) * 60 / 2000)) as u8;
        *px = image::Rgb([r, g, b]);
    }
    img.save(path).map_err(|e| DomainError::Tool(format!("placeholder frame failed: {e}")))
}

async fn list_assets(State(st): State<AppState>) -> Result<Json<Vec<MediaAsset>>, DomainError> {
    Ok(Json(st.pipeline.store.list_assets()?))
}

async fn upload_asset(State(st): State<AppState>, mut multipart: Multipart) -> Result<Json<MediaAsset>, DomainError> {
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
                if let Ok(t) = field.text().await {
                    kind = t;
                }
            }
            Some("file") => {
                if let Some(name) = field.file_name() {
                    file_name = name.to_string();
                }
                let data = field
                    .bytes()
                    .await
                    .map_err(|e| DomainError::InvalidInput(format!("file read error: {e}")))?;
                bytes = Some(data.to_vec());
            }
            _ => {}
        }
    }

    let data = bytes.ok_or_else(|| DomainError::InvalidInput("missing `file` field".into()))?;
    if data.len() > 15 * 1024 * 1024 {
        return Err(DomainError::InvalidInput("image exceeds 15 MB limit".into()));
    }
    let decoded = image::load_from_memory(&data)
        .map_err(|_| DomainError::InvalidInput("uploaded file is not a valid PNG/JPEG/WebP image".into()))?;
    if decoded.width() > 8192 || decoded.height() > 8192 {
        return Err(DomainError::InvalidInput("image dimensions exceed 8192x8192 limit".into()));
    }
    std::fs::create_dir_all(&st.assets_dir)?;
    let id = uuid::Uuid::new_v4().to_string();
    let ext = std::path::Path::new(&file_name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png");
    let dest = st.assets_dir.join(format!("{id}.{ext}"));
    std::fs::write(&dest, data)?;

    let asset = MediaAsset {
        id,
        name: file_name,
        kind,
        file_path: dest.to_string_lossy().into_owned(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    st.pipeline.store.insert_asset(&asset)?;
    Ok(Json(asset))
}

async fn delete_asset(State(st): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, DomainError> {
    validate_asset_id(&id)?;
    if st.pipeline.store.asset_is_referenced(&id)? {
        return Err(DomainError::InvalidInput(
            "cannot delete asset while it is referenced by a saved template revision".into(),
        ));
    }
    if let Some(a) = st.pipeline.store.get_asset(&id)? {
        let _ = std::fs::remove_file(&a.file_path);
    }
    st.pipeline.store.delete_asset(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_compositions(State(st): State<AppState>) -> Result<Json<Vec<CompositionDocument>>, DomainError> {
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
    doc.created_at = chrono::Utc::now().to_rfc3339();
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

async fn delete_composition(State(st): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_composition(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditorPreviewBody {
    composition: CompositionDocument,
    sample_url: Option<String>,
    at_sec: Option<f64>,
}

async fn preview_composition(
    State(st): State<AppState>,
    Json(body): Json<EditorPreviewBody>,
) -> Result<Response, DomainError> {
    body.composition.validate()?;
    let tmp_frame = std::env::temp_dir().join(format!("clipflow-edprev-{}.png", uuid::Uuid::new_v4()));
    let got_real = if let Some(url) = body.sample_url.as_deref().filter(|s| !s.trim().is_empty()) {
        let settings = st.pipeline.store.get_settings()?;
        let cookies = (!settings.cookies_file.trim().is_empty()).then_some(settings.cookies_file.as_str());
        if let Ok(meta) = st.pipeline.media.fetch_metadata(url, cookies).await
            && let Some(stream) = meta.stream_url
            && let Ok(bytes) = st.pipeline.media.extract_frame_png(&stream, body.at_sec.unwrap_or(5.0)).await
        {
            std::fs::write(&tmp_frame, bytes).is_ok()
        } else {
            false
        }
    } else {
        false
    };
    if !got_real {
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
    let _ = std::fs::remove_file(&tmp_frame);
    let bytes = png?;
    Ok(([(header::CONTENT_TYPE, HeaderValue::from_static("image/png"))], bytes).into_response())
}

async fn list_bindings(State(st): State<AppState>) -> Result<Json<Vec<ChannelBinding>>, DomainError> {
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
        updated_at: chrono::Utc::now().to_rfc3339(),
    };
    if b.channel_key.is_empty() || b.template_id.is_empty() {
        return Err(DomainError::InvalidInput("channelKey and templateId are required".into()));
    }
    st.pipeline.store.upsert_channel_binding(&b)?;
    Ok(Json(b))
}

async fn delete_binding(State(st): State<AppState>, Path(channel): Path<String>) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_channel_binding(&channel)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn serve_asset_file(State(st): State<AppState>, Path(id): Path<String>) -> Result<Response, DomainError> {
    let asset = st
        .pipeline
        .store
        .get_asset(&id)?
        .ok_or_else(|| DomainError::NotFound(format!("asset {id}")))?;
    let bytes = tokio::fs::read(&asset.file_path).await?;
    let mime = mime_guess::from_path(&asset.file_path).first_or_octet_stream();
    let hv = HeaderValue::from_str(mime.as_ref()).unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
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

async fn pick_local_video(State(st): State<AppState>) -> Result<Json<Value>, DomainError> {
    let picked = tokio::task::spawn_blocking(open_native_video_dialog)
        .await
        .map_err(|e| DomainError::Tool(format!("dialog task failed: {e}")))??;
    let Some(path) = picked else {
        return Ok(Json(json!({ "cancelled": true })));
    };
    inspect_local_path(&st, path).await
}

async fn inspect_local_video(
    State(st): State<AppState>,
    Json(body): Json<InspectLocalBody>,
) -> Result<Json<Value>, DomainError> {
    let path = PathBuf::from(body.file_path.trim());
    inspect_local_path(&st, path).await
}

async fn inspect_local_path(st: &AppState, path: PathBuf) -> Result<Json<Value>, DomainError> {
    if !path.is_file() {
        return Err(DomainError::NotFound(format!("الملف غير موجود: {}", path.display())));
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("video.mp4")
        .to_string();
    let duration_sec = st.pipeline.media.probe_duration(&path).await.unwrap_or(0.0);
    let peaks = st
        .pipeline
        .compositor
        .extract_waveform_peaks(&path, 140)
        .await
        .unwrap_or_else(|_| vec![0.2; 140]);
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
        Err(DomainError::InvalidInput("Native file dialog is supported on Windows".into()))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BulkClipItem {
    #[serde(default)]
    url: String,
    #[serde(default)]
    local_source_path: Option<String>,
    #[serde(default)]
    template_id: Option<String>,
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EnqueueBulkBody {
    clips: Vec<BulkClipItem>,
    quality: QualityPreset,
    template_id: Option<String>,
    #[serde(default)]
    silence_override: Option<SilenceConfig>,
}

async fn enqueue_bulk(
    State(st): State<AppState>,
    Json(body): Json<EnqueueBulkBody>,
) -> Result<Json<Vec<BulkJob>>, DomainError> {
    let mut created = Vec::new();
    for item in body.clips {
        // Reject NaN/Inf/negative times; allow either clipped section (`end_sec > start_sec`) OR full video (`0, 0`).
        if !item.start_sec.is_finite()
            || !item.end_sec.is_finite()
            || item.start_sec < 0.0
            || item.end_sec < 0.0
            || item.end_sec < item.start_sec
            || (item.end_sec == item.start_sec && item.start_sec > 0.0)
        {
            continue;
        }
        // Per-item template takes precedence over batch fallback; capture its immutable snapshot!
        let resolved_tid = item
            .template_id
            .filter(|s| !s.trim().is_empty())
            .or_else(|| body.template_id.clone().filter(|s| !s.trim().is_empty()));
        let snapshot = match resolved_tid.as_deref() {
            Some(tid) => st.pipeline.store.get_latest_composition(tid)?,
            None => None,
        };
        // Fail-fast validation for Auto-Publish so the user knows immediately if the channel is missing.
        if let Some(ap) = &item.auto_publish
            && (ap.account_id.trim().is_empty() || st.pipeline.store.get_account(&ap.account_id)?.is_none())
        {
            return Err(DomainError::InvalidInput(
                "النشر التلقائي مفعّل لكن القناة المختارة غير مربوطة — اربط القناة أولاً.".into(),
            ));
        }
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
            created_at: chrono::Utc::now().to_rfc3339(),
        };
        created.push(st.pipeline.enqueue(job)?);
    }
    Ok(Json(created))
}

async fn cancel_job(State(st): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, DomainError> {
    st.pipeline.cancel_job(&id)?;
    Ok(StatusCode::OK)
}

async fn retry_job(State(st): State<AppState>, Path(id): Path<String>) -> Result<Json<BulkJob>, DomainError> {
    Ok(Json(st.pipeline.retry_job(&id)?))
}

async fn reveal_job_file(State(st): State<AppState>, Path(id): Path<String>) -> Result<Json<Value>, DomainError> {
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
        return Err(DomainError::NotFound("الملف لم يعد موجوداً على الجهاز".into()));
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
    let mut removed = 0usize;
    for j in st.pipeline.store.list_jobs()? {
        if matches!(j.stage, JobStage::Done | JobStage::Failed | JobStage::Cancelled) {
            st.pipeline.store.delete_job(&j.id)?;
            removed += 1;
        }
    }
    Ok(Json(json!({ "removed": removed })))
}

async fn delete_job(State(st): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, DomainError> {
    let _ = st.pipeline.cancel_job(&id);
    if let Some(j) = st.pipeline.store.get_job(&id)? {
        if j.local_source_path.is_none()
            && let Some(p) = j.raw_file_path
        {
            let _ = std::fs::remove_file(p);
        }
        if let Some(p) = j.output_file_path {
            let _ = std::fs::remove_file(p);
        }
    }
    st.pipeline.store.delete_job(&id)?;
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
                (header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600")),
                (header::CONTENT_LENGTH, HeaderValue::from_str(&len.to_string()).unwrap()),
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
            (header::CONTENT_LENGTH, HeaderValue::from_str(&total.to_string()).unwrap()),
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

async fn job_events_sse(State(st): State<AppState>) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let rx = st.pipeline.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => serde_json::to_string(&ev).ok().map(|data| Ok(Event::default().data(data))),
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn list_accounts(State(st): State<AppState>) -> Result<Json<Vec<PublicYoutubeAccount>>, DomainError> {
    let list = st
        .pipeline
        .store
        .list_accounts()?
        .iter()
        .map(PublicYoutubeAccount::from)
        .collect();
    Ok(Json(list))
}

async fn delete_account(State(st): State<AppState>, Path(id): Path<String>) -> Result<StatusCode, DomainError> {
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
    if settings.google_client_id.trim().is_empty() || settings.google_client_secret.trim().is_empty() {
        return Err(DomainError::InvalidInput(
            "Enter your Google OAuth Client ID and Client Secret in Settings first.".into(),
        ));
    }
    let state_token = uuid::Uuid::new_v4().to_string();
    {
        let mut states = st.oauth_states.lock().unwrap_or_else(|e| e.into_inner());
        if states.len() > 32 {
            states.clear();
        }
        states.insert(state_token.clone());
    }
    let redirect = format!("http://127.0.0.1:{}/api/auth/youtube/callback", st.port);
    let url = st
        .pipeline
        .publisher
        .build_oauth_url(&settings.google_client_id, &redirect, &state_token);
    Ok(Json(json!({ "url": url, "redirectUri": redirect })))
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
    if let Some(err) = q.error {
        let safe_err = escape_html(&err);
        return Html(format!(
            "<h2>YouTube Sign-In Cancelled: {safe_err}</h2><p>You can close this tab.</p>"
        ));
    }
    let valid_state = q.state.as_deref().is_some_and(|s| {
        st.oauth_states
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(s)
    });
    if !valid_state {
        return Html("<h2>Invalid or expired OAuth state. Please start sign-in from ClipFlow again.</h2>".into());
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
        .exchange_code(&settings.google_client_id, &settings.google_client_secret, &redirect, &code)
        .await
    {
        Ok(acc) => {
            let _ = st.pipeline.store.upsert_account(&acc);
            let safe_title = escape_html(&acc.channel_title);
            Html(format!(
                "<html><body style='background:#f8fafc;color:#0f172a;font-family:\"Google Sans\",\"Noto Sans Arabic\",sans-serif;text-align:center;padding:60px'>\
                <h2>Connected YouTube Channel: {safe_title}</h2>\
                <p>You can close this tab and return to ClipFlow.</p>\
                <script>setTimeout(()=>window.close(), 1500);</script></body></html>"
            ))
        }
        Err(e) => {
            let safe_e = escape_html(&e.to_string());
            Html(format!("<h2>OAuth Error</h2><pre>{safe_e}</pre>"))
        }
    }
}

async fn serve_embedded_ui(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let target = if path.is_empty() { "index.html" } else { path };
    if let Some(file) = EmbeddedUi::get(target) {
        let mime = mime_guess::from_path(target).first_or_octet_stream();
        let hv = HeaderValue::from_str(mime.as_ref()).unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
        return ([(header::CONTENT_TYPE, hv)], file.data.into_owned()).into_response();
    }
    if let Some(index) = EmbeddedUi::get("index.html") {
        return ([(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"))], index.data.into_owned())
            .into_response();
    }
    (StatusCode::NOT_FOUND, "Frontend not built yet. Run `bun run build` in frontend/.").into_response()
}
