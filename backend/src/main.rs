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

    // Single-instance guard: if ClipFlow is already running on this port, open the browser and exit cleanly.
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            if std::env::var("CLIPFLOW_NO_OPEN").is_err() {
                let _ = open::that(&url);
            }
            return Ok(());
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

    tracing::info!("ClipFlow starting on {url}");
    tracing::info!("Detected GPU/CPU encoder: {}", compositor.detected_encoder().label());

    let pipeline = PipelineService::new(store, media, silence, compositor, publisher);
    let state = AppState { pipeline, bootstrapper, assets_dir, port };

    let app = api::router(state).layer(CorsLayer::permissive());

    if std::env::var("CLIPFLOW_NO_OPEN").is_err() {
        let _ = open::that(&url);
    }

    axum::serve(listener, app).await?;
    Ok(())
}
