use std::collections::HashMap;
use std::convert::Infallible;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use crate::api::AppState;
use crate::domain::auth::{PublicYoutubeAccount, PublishRequest, YoutubeAccount};
use crate::domain::clip::QualityPreset;
use crate::domain::composition::ChannelBinding;
use crate::domain::error::DomainError;
use crate::domain::hook_intro::HookIntroConfig;
use crate::domain::job::{BulkJob, JobStage};
use crate::domain::template::SilenceConfig;
pub(super) async fn list_jobs(
    State(st): State<AppState>,
) -> Result<Json<Vec<BulkJob>>, DomainError> {
    Ok(Json(st.pipeline.store.list_jobs()?))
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

pub(super) async fn enqueue_bulk(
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
            warnings: Vec::new(),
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

pub(super) async fn cancel_job(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.cancel_job(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn retry_job(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BulkJob>, DomainError> {
    Ok(Json(st.pipeline.retry_job(&id)?))
}

pub(super) async fn reveal_job_file(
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
    crate::api::system::reveal_in_os(&path);
    Ok(Json(json!({ "ok": true, "path": path_str })))
}

pub(super) async fn clear_finished_jobs(
    State(st): State<AppState>,
) -> Result<Json<Value>, DomainError> {
    let removed = st.pipeline.clear_finished_jobs()?;
    Ok(Json(json!({ "removed": removed })))
}

pub(super) async fn delete_job(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.delete_job(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn stream_job_video(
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

pub(super) async fn publish_job(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PublishRequest>,
) -> Result<Json<Value>, DomainError> {
    // Spawned: a closed tab or reloaded page must not abort a transfer halfway.
    let uploaded = tokio::spawn(async move { st.pipeline.publish_job(&id, req).await })
        .await
        .map_err(|e| DomainError::Tool(format!("upload task failed: {e}")))??;
    Ok(Json(json!(uploaded)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ResolveUploadRequest {
    video_id: Option<String>,
    #[serde(default)]
    confirmed_not_uploaded: bool,
}

pub(super) async fn resolve_upload(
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

pub(super) async fn job_events_sse(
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

pub(super) async fn list_accounts(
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

pub(super) async fn delete_account(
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

pub(super) async fn youtube_auth_url(
    State(st): State<AppState>,
) -> Result<Json<Value>, DomainError> {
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
pub(super) struct OAuthCallbackQuery {
    code: Option<String>,
    error: Option<String>,
    state: Option<String>,
}

pub(super) async fn youtube_auth_callback(
    State(st): State<AppState>,
    Query(q): Query<OAuthCallbackQuery>,
) -> Html<String> {
    let state = q.state.as_deref().unwrap_or_default();
    if !consume_oauth_state(&st.oauth_states, q.state.as_deref()) {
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
            state,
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
            if let Some(cb) = &st.desktop_tx {
                cb(crate::desktop::DesktopCommand::Focus);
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
