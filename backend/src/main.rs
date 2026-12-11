#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! ClipFlow — Local Portable YouTube Clipping & Automation Studio.

mod adapters;
mod api;
mod domain;
mod ports;
mod services;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use tower_http::cors::CorsLayer;

use crate::adapters::auto_editor::AutoEditorAdapter;
use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
use crate::adapters::sqlite_store::SqliteStore;
use crate::adapters::tool_locator::ToolPaths;
use crate::adapters::tools_bootstrap::ToolsBootstrapper;
use crate::adapters::youtube_api::YoutubeApiAdapter;
use crate::adapters::yt_dlp::YtDlpAdapter;
use crate::api::AppState;
use crate::ports::compositor::VideoCompositorPort;
use crate::services::worker_pool::PipelineService;

fn data_root() -> PathBuf {
    #[cfg(windows)]
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(base).join("ClipFlow");
    }
    #[cfg(not(windows))]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local").join("share").join("clipflow");
    }
    PathBuf::from("clipflow-data")
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    crate::adapters::self_update::cleanup_old_binary();
    let root = data_root();
    let db_path = root.join("clipflow.db");
    let assets_dir = root.join("assets");
    std::fs::create_dir_all(&assets_dir)?;

    // Log to `%LOCALAPPDATA%\ClipFlow\clipflow.log` in release (no console window), stdout in debug.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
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

    let port: u16 = std::env::var("CLIPFLOW_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3845);

    let addr = format!("127.0.0.1:{port}");
    let url = format!("http://{addr}");

    // Smart single-instance & version takeover:
    // - If an OLDER ClipFlow instance is holding port 3845, shut it down automatically and take over!
    // - If the SAME version is already running, just open the app window and exit cleanly.
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            if should_take_over_running_instance(&url).await {
                terminate_other_instances(&url).await;
                let mut bound = None;
                for _ in 0..15 {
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

    tracing::info!("ClipFlow v{} starting on {url}", crate::adapters::self_update::APP_VERSION);
    tracing::info!("Detected GPU/CPU encoder: {}", compositor.detected_encoder().label());

    let pipeline = PipelineService::new(store, media, silence, compositor, publisher);
    let state = AppState { pipeline, bootstrapper, assets_dir, port };

    let app = api::router(state).layer(CorsLayer::permissive());

    if std::env::var("CLIPFLOW_NO_OPEN").is_err() {
        open_app_window(&url);
    }

    axum::serve(listener, app).await?;
    Ok(())
}

/// Check if the instance currently listening on `url` is a different (older) version.
async fn should_take_over_running_instance(url: &str) -> bool {
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
    {
        Ok(c) => c,
        Err(_) => return true,
    };
    let Ok(resp) = client.get(format!("{url}/api/health")).send().await else {
        return true;
    };
    let Ok(body) = resp.json::<serde_json::Value>().await else {
        return true;
    };
    let running_ver = body.get("version").and_then(|v| v.as_str()).unwrap_or("");
    running_ver != crate::adapters::self_update::APP_VERSION
}

/// Gracefully ask the old instance to exit via `/api/app/shutdown`, with a Windows `taskkill` fallback for v2.0.0.
async fn terminate_other_instances(url: &str) {
    if let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
    {
        let _ = client.post(format!("{url}/api/app/shutdown")).send().await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(350)).await;
    #[cfg(windows)]
    {
        let my_pid = std::process::id();
        let _ = crate::adapters::tool_locator::bg_command(std::path::Path::new("taskkill"))
            .args(["/F", "/IM", "ClipFlow.exe", "/FI", &format!("PID ne {my_pid}")])
            .output();
    }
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
