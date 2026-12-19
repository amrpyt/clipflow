use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path as FsPath, PathBuf};

use axum::Json;
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::api::AppState;
use crate::api::media::validate_preview_url;
use crate::api::system::read_bounded_field;
use crate::domain::composition::{ChannelBinding, CompositionDocument, validate_asset_id};
use crate::domain::error::DomainError;
use crate::domain::profile::AutomationProfile;
use crate::domain::template::{MediaAsset, VideoTemplate};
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

pub(super) async fn list_templates(
    State(st): State<AppState>,
) -> Result<Json<Vec<VideoTemplate>>, DomainError> {
    Ok(Json(st.pipeline.store.list_templates()?))
}

pub(super) async fn upsert_template(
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

pub(super) async fn delete_template(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_template(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PreviewBody {
    template: VideoTemplate,
    sample_url: Option<String>,
    at_sec: Option<f64>,
}

pub(super) async fn preview_template(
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

pub(super) async fn list_assets(
    State(st): State<AppState>,
) -> Result<Json<Vec<MediaAsset>>, DomainError> {
    Ok(Json(st.pipeline.store.list_assets()?))
}

pub(super) async fn upload_asset(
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
                } else if kind == "audio" {
                    25 * 1024 * 1024
                } else {
                    15 * 1024 * 1024
                };
                bytes = Some(read_bounded_field(field, max_bytes).await?);
            }
            _ => {}
        }
    }

    if !matches!(
        kind.as_str(),
        "logo" | "background" | "thumbnail" | "video" | "audio"
    ) {
        return Err(DomainError::InvalidInput("unsupported asset kind".into()));
    }
    let data = bytes.ok_or_else(|| DomainError::InvalidInput("missing `file` field".into()))?;
    let ext = if kind == "video" {
        validate_uploaded_video_bytes(&data)?
    } else if kind == "audio" {
        validate_uploaded_audio_bytes(&data)?
    } else {
        validate_uploaded_image(&data)?
    };
    std::fs::create_dir_all(&st.assets_dir)?;
    let id = uuid::Uuid::new_v4().to_string();
    let dest = st.assets_dir.join(format!("{id}.{ext}"));
    std::fs::write(&dest, data)?;
    if kind == "video" || kind == "audio" {
        let stream_sel = if kind == "video" { "v:0" } else { "a:0" };
        let probe_ok = crate::adapters::tool_locator::find_tool("ffprobe")
            .and_then(|fp| {
                use crate::adapters::process::BoundedCommand;
                crate::adapters::tool_locator::bg_command(&fp)
                    .args([
                        "-v",
                        "error",
                        "-select_streams",
                        stream_sel,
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
            return Err(DomainError::InvalidInput(if kind == "video" {
                "uploaded file does not contain a valid video stream".into()
            } else {
                "uploaded file does not contain a valid audio stream".into()
            }));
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

pub(crate) fn validate_uploaded_audio_bytes(data: &[u8]) -> Result<&'static str, DomainError> {
    if data.len() < 12 {
        return Err(DomainError::InvalidInput(
            "uploaded file is too small to be an audio clip".into(),
        ));
    }
    if data.len() > 25 * 1024 * 1024 {
        return Err(DomainError::InvalidInput(
            "audio file exceeds 25 MB limit".into(),
        ));
    }
    if data.starts_with(b"RIFF") && &data[8..12] == b"WAVE" {
        return Ok("wav");
    }
    if data.starts_with(b"ID3") || (data[0] == 0xFF && (data[1] & 0xE0) == 0xE0) {
        return Ok("mp3");
    }
    if &data[4..8] == b"ftyp" {
        return Ok("m4a");
    }
    if data.starts_with(b"OggS") {
        return Ok("ogg");
    }
    if data.starts_with(b"fLaC") {
        return Ok("flac");
    }
    Err(DomainError::InvalidInput(
        "only MP3, WAV, M4A, OGG, and FLAC audio files are supported".into(),
    ))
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

pub(super) async fn delete_asset(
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

pub(super) async fn list_compositions(
    State(st): State<AppState>,
) -> Result<Json<Vec<CompositionDocument>>, DomainError> {
    Ok(Json(st.pipeline.store.list_compositions()?))
}

pub(super) async fn save_composition(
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

pub(super) async fn list_composition_revisions(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<CompositionDocument>>, DomainError> {
    Ok(Json(st.pipeline.store.list_composition_revisions(&id)?))
}

pub(super) async fn delete_composition(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_composition(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EditorPreviewBody {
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

pub(super) async fn preview_composition(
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

pub(super) async fn list_bindings(
    State(st): State<AppState>,
) -> Result<Json<Vec<ChannelBinding>>, DomainError> {
    Ok(Json(st.pipeline.store.list_channel_bindings()?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SaveBindingBody {
    channel_key: String,
    template_id: String,
}

pub(super) async fn save_binding(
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

pub(super) async fn delete_binding(
    State(st): State<AppState>,
    Path(channel): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_channel_binding(&channel)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn list_profiles(
    State(st): State<AppState>,
) -> Result<Json<Vec<AutomationProfile>>, DomainError> {
    Ok(Json(st.pipeline.store.list_profiles()?))
}

pub(super) async fn save_profile(
    State(st): State<AppState>,
    Json(mut profile): Json<AutomationProfile>,
) -> Result<Json<AutomationProfile>, DomainError> {
    profile.name = profile.name.trim().to_string();
    profile.validate()?;
    if profile.id.trim().is_empty() {
        profile.id = uuid::Uuid::new_v4().to_string();
    }
    // Moments are always clip-specific; never persist old moments inside a reusable profile.
    profile.hook_intro.moments.clear();
    profile.updated_at = crate::domain::time::utc_now_rfc3339();
    st.pipeline.store.upsert_profile(&profile)?;
    Ok(Json(profile))
}

pub(super) async fn delete_profile(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_profile(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn serve_asset_file(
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

#[cfg(test)]
#[test]
fn preview_time_respects_duration() {
    assert_eq!(preview_time(Some(0.25), 0.75).unwrap(), 0.25);
    assert!(preview_time(Some(-1.0), 10.0).is_err());
    assert!(preview_time(Some(2.0), 2.0).is_err());
}
