#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! ClipFlow — Local Portable YouTube Clipping & Automation Studio.

mod adapters;
mod api;
mod domain;
mod ports;
mod services;

#[cfg(test)]
mod security_tests;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use axum::http::{HeaderValue, Method, header};
use tower_http::cors::CorsLayer;

use crate::adapters::auto_editor::AutoEditorAdapter;
use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
use crate::adapters::sqlite_store::SqliteStore;
use crate::adapters::tool_locator::ToolPaths;
use crate::adapters::tools_bootstrap::ToolsBootstrapper;
use crate::adapters::youtube_api::YoutubeApiAdapter;
use crate::adapters::yt_dlp::YtDlpAdapter;
use crate::api::AppState;
use crate::services::worker_pool::PipelineService;

fn data_root() -> PathBuf {
    crate::adapters::tool_locator::app_data_root()
}

/// One process owns each data directory, even when different HTTP ports are requested.
pub(crate) fn lock_data_root(root: &std::path::Path) -> std::io::Result<std::fs::File> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("instance.lock"))?;
    file.try_lock().map_err(std::io::Error::other)?;
    Ok(file)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = data_root();
    let db_path = root.join("clipflow.db");
    let assets_dir = root.join("assets");
    std::fs::create_dir_all(&assets_dir)?;

    let port: u16 = std::env::var("CLIPFLOW_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3845);

    let addr = format!("127.0.0.1:{port}");
    let url = format!("http://{addr}");

    // Smart single-instance & version takeover BEFORE opening clipflow.log (so secondary launches never truncate active logs).
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            if should_take_over_running_instance(&url).await {
                terminate_other_instances(&url).await;
                let mut bound = None;
                for _ in 0..60 {
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    if let Ok(l) = tokio::net::TcpListener::bind(&addr).await {
                        bound = Some(l);
                        break;
                    }
                }
                match bound {
                    Some(l) => l,
                    None => {
                        if std::env::var("CLIPFLOW_NO_OPEN").is_err() {
                            open_app_window(&url);
                        }
                        return Ok(());
                    }
                }
            } else {
                if std::env::var("CLIPFLOW_NO_OPEN").is_err() {
                    open_app_window(&url);
                }
                return Ok(());
            }
        }
        Err(e) => return Err(e.into()),
    };

    let _data_lock = lock_data_root(&root)?;
    // Reclaim any leftover `.old` update backup left behind by AV locks after a healthy non-watchdog boot.
    if std::env::var_os("CLIPFLOW_UPDATE_WATCHDOG").is_none()
        && let Ok(cur_exe) = std::env::current_exe()
    {
        let mut stale_old = cur_exe.into_os_string();
        stale_old.push(".old");
        let stale_path = PathBuf::from(stale_old);
        if stale_path.is_file() {
            let _ = std::fs::remove_file(&stale_path);
        }
    }
    // The exclusive data-root lock makes previous process-owned scratch safe
    // to reclaim. Never scan or delete the user's ambient TEMP directory.
    let _scratch = crate::adapters::workspace::ProcessScratch::start_under_locked_data_root(&root)?;
    _scratch.activate()?;

    // Log to `%LOCALAPPDATA%\ClipFlow\clipflow.log` in release (no console window), stdout in debug.
    let filter =
        tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    #[cfg(not(debug_assertions))]
    {
        if let Ok(log_file) = std::fs::File::create(root.join("clipflow.log")) {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(log_file))
                .try_init();
        }
    }
    #[cfg(debug_assertions)]
    {
        let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
    }

    let tools = ToolPaths::discover();
    let bootstrapper = ToolsBootstrapper::new();
    if !tools.missing().is_empty() {
        bootstrapper.ensure_started();
    }

    let store = Arc::new(SqliteStore::open(&db_path)?);
    let media = Arc::new(YtDlpAdapter::new(tools.clone()));
    let silence = Arc::new(AutoEditorAdapter::new(tools.clone()));
    let compositor = Arc::new(FfmpegCompositor::new(tools.clone()));
    let publisher = Arc::new(YoutubeApiAdapter::new());

    tracing::info!(
        "ClipFlow v{} starting on {url}",
        crate::adapters::self_update::APP_VERSION
    );

    let pipeline = PipelineService::try_new_with_workspace_root(
        store,
        media,
        silence,
        compositor,
        publisher,
        root.join("job-workspaces"),
    )?;
    let state = AppState::new(pipeline, bootstrapper, assets_dir, port);

    let allowed_origins: Vec<HeaderValue> = api::allowed_local_origins(port)
        .into_iter()
        .map(|origin| HeaderValue::from_str(&origin).unwrap())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(allowed_origins)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::CONTENT_TYPE, header::ACCEPT, header::RANGE]);

    let app = api::router(state).layer(cors);

    if std::env::var("CLIPFLOW_NO_OPEN").is_err() {
        open_app_window(&url);
    }

    axum::serve(listener, app).await?;
    Ok(())
}

/// Check if the instance currently listening on `url` is an older ClipFlow instance
/// (or a same-version copy running from a different executable path, e.g. portable vs installed).
async fn should_take_over_running_instance(url: &str) -> bool {
    let client = match reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(2))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    let Ok(resp) = client.get(format!("{url}/api/health")).send().await else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }
    let Ok(body) = resp.json::<serde_json::Value>().await else {
        return false;
    };
    let is_clipflow = body.get("app").and_then(|v| v.as_str()) == Some("clipflow")
        || (body.get("ok").and_then(|v| v.as_bool()) == Some(true) && body.get("tools").is_some());
    if !is_clipflow {
        return false;
    }
    let running_ver = body.get("version").and_then(|v| v.as_str()).unwrap_or("");
    if should_replace_running_version(running_ver) {
        return true;
    }
    // If the exact same version is already running from a DIFFERENT exe path (e.g. user ran Setup
    // while an old portable copy from Downloads was still running in background), hand off cleanly.
    if let (Some(running_sv), Some(current_sv), Some(running_exe), Ok(current_exe)) = (
        crate::adapters::self_update::parse_semver_strict(running_ver),
        crate::adapters::self_update::parse_semver_strict(
            crate::adapters::self_update::APP_VERSION,
        ),
        body.get("exe").and_then(|v| v.as_str()),
        std::env::current_exe(),
    ) && running_sv == current_sv
    {
        let cur_clean = crate::adapters::tool_locator::ffmpeg_friendly_path(&current_exe);
        return !running_exe.eq_ignore_ascii_case(&cur_clean.to_string_lossy());
    }
    false
}

/// Refuse to replace a newer, equal or unparseable running version.
pub(crate) fn should_replace_running_version(running: &str) -> bool {
    let Some(running_ver) = crate::adapters::self_update::parse_semver_strict(running) else {
        return false;
    };
    let Some(current_ver) = crate::adapters::self_update::parse_semver_strict(
        crate::adapters::self_update::APP_VERSION,
    ) else {
        return false;
    };
    current_ver > running_ver
}

/// Gracefully ask the verified old ClipFlow instance to exit; never kill every
/// process named ClipFlow.exe, which could belong to another installation/job.
async fn terminate_other_instances(url: &str) {
    if let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(2))
        .build()
    {
        let _ = client.post(format!("{url}/api/app/shutdown")).send().await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(350)).await;
}

/// Open ClipFlow as a clean standalone Desktop App window (Edge/Chrome `--app=` mode) with browser fallback.
fn open_app_window(url: &str) {
    #[cfg(windows)]
    {
        let edge_candidates = [
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ];
        for browser in edge_candidates {
            if std::path::Path::new(browser).is_file()
                && std::process::Command::new(browser)
                    .arg(format!("--app={url}"))
                    .arg("--window-size=1320,860")
                    .spawn()
                    .is_ok()
            {
                return;
            }
        }
    }
    let _ = open::that(url);
}
