//! Validate a bulk request, pick each clip's template and queue the jobs.

use crate::api::AppState;
use crate::domain::auth::PublishRequest;
use crate::domain::auth::YoutubeAccount;
use crate::domain::clip::QualityPreset;
use crate::domain::composition::ChannelBinding;
use crate::domain::error::DomainError;
use crate::domain::hook_intro::HookIntroConfig;
use crate::domain::job::BulkJob;
use crate::domain::job::JobStage;
use crate::domain::template::SilenceConfig;
use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde::Serialize;
use sha2::Digest;
use sha2::Sha256;
use std::path::Path as FsPath;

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
    download_only: bool,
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
        let neutral = item.force_neutral || item.download_only;
        let mut resolved_tid = if neutral {
            None
        } else {
            explicit.or(batch).map(str::to_owned)
        };
        if resolved_tid.is_none()
            && !neutral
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
            hook_intro: item.hook_intro.filter(|_| !item.download_only),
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
            download_only: item.download_only,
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
