//! Concrete adapters implementing the domain ports.

pub mod ffmpeg_compositor;
pub mod hls;
pub mod hook_compiler;
pub mod pkce;
pub mod process;
pub mod release_integrity;
pub mod render_plan;
pub mod secrets;
pub mod self_update;
pub mod silence_cutter;
pub mod speech_detector;
pub mod sqlite_store;
pub mod tool_locator;
pub mod tools_bootstrap;
pub mod workspace;
pub mod youtube_api;
pub mod yt_dlp;
