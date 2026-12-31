//! Axum HTTP REST + SSE API and embedded static UI serving.

mod accounts;
mod enqueue;
mod jobs;
mod media;
mod publish;
mod system;
mod templates;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::body::Body;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderValue, Method, Request, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use rust_embed::Embed;
use serde_json::json;

use crate::adapters::tools_bootstrap::ToolsBootstrapper;
use crate::desktop::DesktopCommand;
use crate::domain::error::DomainError;
use crate::services::pipeline::PipelineService;

pub type DesktopCommandCallback = Arc<dyn Fn(DesktopCommand) -> bool + Send + Sync>;

#[cfg(test)]
pub(crate) use accounts::{consume_oauth_state, issue_oauth_state};
#[cfg(test)]
pub(crate) use enqueue::{EnqueueBulkBody, select_channel_binding, validate_bulk_request};
#[cfg(test)]
pub(crate) use media::validate_preview_url;
#[cfg(test)]
pub(crate) use system::{preserve_blank_secret, read_bounded_field, validate_reveal_path};
#[cfg(test)]
pub(crate) use templates::{
    checked_asset_path, validate_uploaded_image, validate_uploaded_video_bytes,
};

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
    pub playback_files: Arc<Mutex<VecDeque<(String, PathBuf)>>>,
    pub preview_files: Arc<Mutex<VecDeque<PathBuf>>>,
    pub desktop_tx: Option<DesktopCommandCallback>,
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
            playback_files: Arc::new(Mutex::new(VecDeque::new())),
            preview_files: Arc::new(Mutex::new(VecDeque::new())),
            desktop_tx: None,
        }
    }

    pub fn with_desktop_callback(mut self, cb: DesktopCommandCallback) -> Self {
        self.desktop_tx = Some(cb);
        self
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
        .route("/health", get(system::health))
        .route(
            "/app/update",
            get(system::api_check_update).post(system::api_apply_update),
        )
        .route("/app/shutdown", post(system::api_shutdown))
        .route("/app/focus", post(system::api_focus))
        .route(
            "/tools/bootstrap",
            get(system::get_bootstrap).post(system::start_bootstrap),
        )
        .route("/tools/update-ytdlp", post(system::update_ytdlp))
        .route(
            "/settings",
            get(system::get_settings).put(system::save_settings),
        )
        .route("/settings/cookies", post(system::upload_cookies))
        .route(
            "/settings/cookies/auto-import",
            post(system::auto_import_cookies),
        )
        .route("/videos/waveform", post(media::video_waveform))
        .route("/local/preview/{id}", get(system::local_preview))
        .route("/videos/analyze", post(media::analyze_video))
        .route("/videos/transcript", post(media::fetch_transcript))
        .route("/videos/prompt/clips", post(media::build_clip_prompt))
        .route("/videos/prompt/seo", post(media::build_seo_prompt))
        .route("/videos/prompt/hooks", post(media::build_hook_prompt))
        .route("/videos/parse-bulk", post(media::parse_bulk))
        .route("/videos/parse-hooks", post(media::parse_hooks))
        .route("/videos/suggest-hooks", post(media::suggest_hooks))
        .route("/videos/hook-preview", get(media::preview_hook_clip))
        .route("/videos/srt", post(media::export_srt))
        .route("/local/pick-video", post(system::pick_local_video))
        .route("/local/pick-folder", post(system::pick_local_folder))
        .route("/local/open-folder", post(system::open_local_folder))
        .route("/local/inspect", post(system::inspect_local_video))
        .route(
            "/templates",
            get(templates::list_templates).post(templates::upsert_template),
        )
        .route(
            "/templates/{id}",
            put(templates::upsert_template).delete(templates::delete_template),
        )
        .route("/templates/preview", post(templates::preview_template))
        .route(
            "/compositions",
            get(templates::list_compositions).post(templates::save_composition),
        )
        .route("/compositions/{id}", delete(templates::delete_composition))
        .route(
            "/compositions/{id}/revisions",
            get(templates::list_composition_revisions),
        )
        .route("/editor/preview", post(templates::preview_composition))
        .route(
            "/template-bindings",
            get(templates::list_bindings).put(templates::save_binding),
        )
        .route(
            "/template-bindings/{channel}",
            delete(templates::delete_binding),
        )
        .route(
            "/profiles",
            get(templates::list_profiles).post(templates::save_profile),
        )
        .route("/profiles/{id}", delete(templates::delete_profile))
        .route(
            "/assets",
            get(templates::list_assets)
                .post(templates::upload_asset)
                .layer(DefaultBodyLimit::max(155 * 1024 * 1024)),
        )
        .route("/assets/{id}", delete(templates::delete_asset))
        .route("/assets/{id}/file", get(templates::serve_asset_file))
        .route("/jobs", get(jobs::list_jobs))
        .route("/jobs/bulk", post(enqueue::enqueue_bulk))
        .route("/jobs/clear-finished", post(jobs::clear_finished_jobs))
        .route("/jobs/{id}", delete(jobs::delete_job))
        .route("/jobs/{id}/video", get(jobs::stream_job_video))
        .route("/jobs/{id}/thumb", get(jobs::job_thumbnail))
        .route("/jobs/{id}/waveform", get(media::job_waveform))
        .route("/jobs/{id}/reveal", post(jobs::reveal_job_file))
        .route("/jobs/{id}/cancel", post(jobs::cancel_job))
        .route("/jobs/{id}/retry", post(jobs::retry_job))
        .route("/jobs/{id}/publish", post(publish::publish_job))
        .route("/jobs/{id}/resolve-upload", post(publish::resolve_upload))
        .route("/jobs/events", get(jobs::job_events_sse))
        .route("/accounts", get(accounts::list_accounts))
        .route("/accounts/{id}", delete(accounts::delete_account))
        .route("/auth/youtube/url", get(accounts::youtube_auth_url))
        .route(
            "/auth/youtube/callback",
            get(accounts::youtube_auth_callback),
        );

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

pub fn allowed_local_origins(port: u16) -> Vec<String> {
    let mut origins = vec![
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
    ];
    // The Vite dev server. A release build must not trust whatever else uses that port.
    if cfg!(debug_assertions) {
        origins.push("http://127.0.0.1:5173".to_owned());
        origins.push("http://localhost:5173".to_owned());
    }
    origins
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
        if !allowed_local_origins(port)
            .iter()
            .any(|allowed| value.eq_ignore_ascii_case(allowed))
        {
            return false;
        }
    }
    // No-cors requests (`<img>`, `<video>`, forms) may carry no Origin, but browsers
    // still label where they came from. Only our own UI may reach the API.
    let Some(site) = req.headers().get("sec-fetch-site") else {
        return true;
    };
    if site == "same-origin" || site == "none" {
        return true;
    }
    let navigates_here = req.method() == Method::GET || req.method() == Method::HEAD;
    // Google redirects back to the callback, which is protected by its `state` token.
    navigates_here
        && (!req.uri().path().starts_with("/api/")
            || req.uri().path() == "/api/auth/youtube/callback")
}

async fn serve_embedded_ui(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let target = if path.is_empty() { "index.html" } else { path };
    if let Some(file) = EmbeddedUi::get(target) {
        let mime = mime_guess::from_path(target).first_or_octet_stream();
        let hv = HeaderValue::from_str(mime.as_ref())
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
        if target == "index.html" {
            return (
                [
                    (header::CONTENT_TYPE, hv),
                    (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
                ],
                file.data.into_owned(),
            )
                .into_response();
        }
        return ([(header::CONTENT_TYPE, hv)], file.data.into_owned()).into_response();
    }
    if let Some(index) = EmbeddedUi::get("index.html") {
        return (
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("text/html; charset=utf-8"),
                ),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            ],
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
