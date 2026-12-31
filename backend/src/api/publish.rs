//! Publish a finished job and resolve uncertain uploads.

use crate::api::AppState;
use crate::domain::auth::PublishRequest;
use crate::domain::error::DomainError;
use crate::domain::job::BulkJob;
use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;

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
