use std::path::PathBuf;

use axum::Json;
use axum::body::Body;
use axum::extract::{Multipart, Path, State, multipart::Field};
use axum::response::Response;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::adapters::self_update::{APP_VERSION, UpdateInfo, apply_latest_update, check_update};
use crate::adapters::tool_locator::ToolPaths;
use crate::adapters::tools_bootstrap::BootstrapState;
use crate::api::AppState;
use crate::domain::auth::{AppSettings, PublicAppSettings};
use crate::domain::error::DomainError;
pub(super) async fn health(State(st): State<AppState>) -> Json<Value> {
    let exe = std::env::current_exe()
        .ok()
        .map(|p| {
            crate::adapters::tool_locator::ffmpeg_friendly_path(&p)
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_default();
    let enc = st.pipeline.compositor.detected_encoder();
    Json(json!({
        "ok": true,
        "app": "clipflow",
        "pid": std::process::id(),
        "version": APP_VERSION,
        "desktop": st.desktop_tx.is_some(),
        "exe": exe,
        "encoder": enc,
        "encoderLabel": enc.label(),
        "tools": ToolPaths::discover().status(),
        "bootstrap": st.bootstrapper.snapshot(),
    }))
}

pub(super) async fn api_check_update() -> Result<Json<UpdateInfo>, DomainError> {
    Ok(Json(check_update().await?))
}

pub(super) async fn api_apply_update(
    State(st): State<AppState>,
) -> Result<Json<Value>, DomainError> {
    let lease = st.pipeline.begin_update()?;
    let info = apply_latest_update(st.port).await?;
    if info.update_available {
        lease.commit();
        if let Some(cb) = st.desktop_tx.clone() {
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(150)).await;
                cb(crate::desktop::DesktopCommand::Shutdown);
            });
        }
    }
    Ok(Json(
        json!({ "restarting": info.update_available, "latestVersion": info.latest_version }),
    ))
}

pub(super) async fn api_shutdown(State(st): State<AppState>) -> Result<Json<Value>, DomainError> {
    st.pipeline.begin_shutdown()?;
    let desktop_tx = st.desktop_tx.clone();
    tokio::spawn(async move {
        st.pipeline.await_shutdown().await;
        if let Some(cb) = desktop_tx {
            cb(crate::desktop::DesktopCommand::Shutdown);
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        std::process::exit(0);
    });
    Ok(Json(json!({ "ok": true, "shuttingDown": true })))
}

pub(super) async fn api_focus(State(st): State<AppState>) -> Json<Value> {
    if let Some(cb) = &st.desktop_tx {
        let focused = cb(crate::desktop::DesktopCommand::Focus);
        return Json(json!({ "ok": true, "focused": focused }));
    }
    Json(json!({ "ok": true, "focused": false }))
}

pub(super) async fn get_bootstrap(State(st): State<AppState>) -> Json<BootstrapState> {
    Json(st.bootstrapper.snapshot())
}

pub(super) async fn start_bootstrap(State(st): State<AppState>) -> Json<BootstrapState> {
    st.bootstrapper.ensure_started();
    Json(st.bootstrapper.snapshot())
}

pub(super) async fn update_ytdlp() -> Result<Json<Value>, DomainError> {
    let path = crate::adapters::tools_bootstrap::update_ytdlp_now()
        .await
        .map_err(DomainError::Tool)?;
    Ok(Json(json!({
        "ok": true,
        "path": path.to_string_lossy(),
    })))
}

pub(super) async fn get_settings(
    State(st): State<AppState>,
) -> Result<Json<PublicAppSettings>, DomainError> {
    Ok(Json(PublicAppSettings::from(
        &st.pipeline.store.get_settings()?,
    )))
}

pub(super) async fn save_settings(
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

pub(super) async fn upload_cookies(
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

pub(super) async fn auto_import_cookies(
    State(st): State<AppState>,
) -> Result<Json<Value>, DomainError> {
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
#[serde(rename_all = "camelCase")]
pub(super) struct InspectLocalBody {
    file_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct OpenFolderBody {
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

pub(super) async fn pick_local_folder() -> Result<Json<Value>, DomainError> {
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

#[cfg(any(windows, test))]
pub(crate) fn format_windows_explorer_select_arg(path: &std::path::Path) -> String {
    let clean = crate::adapters::tool_locator::ffmpeg_friendly_path(path);
    let win_path = clean
        .to_string_lossy()
        .replace('/', "\\")
        .trim_start_matches(r"\\?\")
        .replace('"', "");
    format!("/select,\"{win_path}\"")
}

pub(super) fn reveal_in_os(path: &std::path::Path) {
    let clean = crate::adapters::tool_locator::ffmpeg_friendly_path(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("explorer.exe");
        if clean.is_file() {
            // Windows Explorer requires `/select,"C:\path with spaces\file.mp4"` (NOT `"/select,..."`).
            cmd.raw_arg(format_windows_explorer_select_arg(&clean));
        } else {
            let win_dir = clean
                .to_string_lossy()
                .replace('/', "\\")
                .trim_start_matches(r"\\?\")
                .to_string();
            cmd.arg(&win_dir);
        }
        let _ = cmd.spawn();
    }
    #[cfg(not(windows))]
    {
        let target = if clean.is_file() {
            clean.parent().unwrap_or(&clean)
        } else {
            &clean
        };
        let _ = open::that(target);
    }
}

pub(super) async fn open_local_folder(
    Json(body): Json<OpenFolderBody>,
) -> Result<Json<Value>, DomainError> {
    let path = validate_reveal_path(&body.path)?;
    reveal_in_os(&path);
    Ok(Json(json!({ "ok": true })))
}

fn open_native_folder_dialog() -> Result<Option<PathBuf>, DomainError> {
    #[cfg(windows)]
    {
        Ok(rfd::FileDialog::new()
            .set_title("اختر مجلد حفظ الفيديوهات — ClipFlow")
            .pick_folder())
    }
    #[cfg(not(windows))]
    {
        Err(DomainError::Tool(
            "folder picker supported on Windows".into(),
        ))
    }
}

pub(super) async fn pick_local_video(
    State(st): State<AppState>,
) -> Result<Json<Value>, DomainError> {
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
        let mut files = st.playback_files.lock().unwrap();
        files.push_front((id.clone(), path));
        files.truncate(128);
        result.0["previewId"] = json!(id);
    }
    Ok(result)
}

pub(super) async fn local_preview(
    State(st): State<AppState>,
    Path(id): Path<String>,
    req: axum::extract::Request,
) -> Result<Response, DomainError> {
    let path = st
        .playback_files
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

pub(super) async fn inspect_local_video(
    State(st): State<AppState>,
    Json(body): Json<InspectLocalBody>,
) -> Result<Json<Value>, DomainError> {
    let path = PathBuf::from(body.file_path.trim());
    inspect_local_path(&st, path).await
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
        let mut files = st.preview_files.lock().unwrap();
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
        Ok(rfd::FileDialog::new()
            .set_title("اختر فيديو من جهازك — ClipFlow")
            .add_filter(
                "Video Files",
                &["mp4", "mkv", "mov", "webm", "avi", "m4v", "ts"],
            )
            .pick_file())
    }
    #[cfg(not(windows))]
    {
        Err(DomainError::InvalidInput(
            "Native file dialog is supported on Windows".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::format_windows_explorer_select_arg;
    use std::path::Path;

    #[test]
    fn windows_explorer_select_quotes_path_after_comma_for_spaces_and_arabic() {
        let raw = Path::new(r"\\?\C:/Users/Amrem/Downloads/ClipFlow/مقطع تجريبي, 1.mp4");
        assert_eq!(
            format_windows_explorer_select_arg(raw),
            r#"/select,"C:\Users\Amrem\Downloads\ClipFlow\مقطع تجريبي, 1.mp4""#
        );
    }
}
