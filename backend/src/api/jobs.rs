//! The job queue: list, cancel, retry, delete, play the result, live events.

use crate::api::AppState;
use crate::domain::error::DomainError;
use crate::domain::job::BulkJob;
use axum::Json;
use axum::body::Body;
use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::response::sse::Event;
use axum::response::sse::KeepAlive;
use axum::response::sse::Sse;
use serde_json::Value;
use serde_json::json;
use std::convert::Infallible;
use std::path::PathBuf;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

pub(super) async fn list_jobs(
    State(st): State<AppState>,
) -> Result<Json<Vec<BulkJob>>, DomainError> {
    Ok(Json(st.pipeline.store.list_jobs()?))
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

/// One small frame of the finished file, for lists.
pub(super) async fn job_thumbnail(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Response, DomainError> {
    let path = st
        .pipeline
        .store
        .get_job(&id)?
        .and_then(|job| job.output_file_path)
        .ok_or_else(|| DomainError::NotFound("no finished video".into()))?;
    let ffmpeg = crate::adapters::tool_locator::ToolPaths::discover()
        .ffmpeg
        .ok_or_else(|| DomainError::Tool("ffmpeg not found".into()))?;
    let jpeg = tokio::task::spawn_blocking(move || small_frame(&ffmpeg, &PathBuf::from(path)))
        .await
        .map_err(|e| DomainError::Tool(format!("thumbnail join error: {e}")))??;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "private, max-age=86400"),
        ],
        jpeg,
    )
        .into_response())
}

fn small_frame(ffmpeg: &std::path::Path, video: &std::path::Path) -> Result<Vec<u8>, DomainError> {
    let mut cmd = crate::adapters::tool_locator::bg_command(ffmpeg);
    cmd.args(["-nostdin", "-loglevel", "error", "-ss", "0.5", "-i"])
        .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(video))
        .args(["-frames:v", "1", "-vf", "scale=320:-2"])
        .args(["-f", "image2", "-c:v", "mjpeg", "pipe:1"]);
    let out = crate::adapters::process::output(
        &mut cmd,
        std::time::Duration::from_secs(20),
        None,
        4 * 1024 * 1024,
    )
    .map_err(|e| DomainError::Tool(format!("thumbnail failed: {e}")))?;
    if out.status.success() && !out.stdout.is_empty() {
        Ok(out.stdout)
    } else {
        Err(DomainError::NotFound("no frame to show".into()))
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::tool_locator::{bg_command, find_tool};

    #[test]
    fn a_finished_video_gives_a_small_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let ffmpeg = find_tool("ffmpeg").expect("ffmpeg");
        let video = dir.path().join("v.mp4");
        let made = bg_command(&ffmpeg)
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg("testsrc=size=640x360:rate=30:duration=1")
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&video)
            .status()
            .unwrap();
        assert!(made.success());
        let jpeg = small_frame(&ffmpeg, &video).unwrap();
        assert_eq!(&jpeg[..2], [0xFF, 0xD8]);
    }
}
