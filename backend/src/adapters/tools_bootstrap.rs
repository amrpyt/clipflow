//! Automatic first-run portable tool bootstrapper (`yt-dlp`, `auto-editor`, `ffmpeg` + `ffprobe`).
//!
//! Lets ClipFlow ship as ONE single ~10 MB `ClipFlow.exe`. On first launch on a fresh PC,
//! missing tools are downloaded cleanly into `%LOCALAPPDATA%\ClipFlow\tools\` with live progress.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tokio_stream::StreamExt;
use serde::Serialize;

use crate::adapters::tool_locator::{ToolPaths, bg_command, managed_tools_dir};

const YT_DLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
const AUTO_EDITOR_URL: &str =
    "https://github.com/WyattBlue/auto-editor/releases/latest/download/auto-editor-windows-x86_64.exe";
const DENO_URL: &str = "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip";
const FFMPEG_MIRRORS: &[&str] = &[
    "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
    "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip",
    "https://github.com/amrpyt/clipflow/releases/download/v2.0.0/ClipFlow-v2.0.0-Windows-x64.zip",
    "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip",
];

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapState {
    pub ready: bool,
    pub downloading: bool,
    pub progress: f32,
    pub step: String,
    pub missing: Vec<String>,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct ToolsBootstrapper {
    state: Arc<Mutex<BootstrapState>>,
}

impl ToolsBootstrapper {
    pub fn new() -> Self {
        let missing: Vec<String> = ToolPaths::discover().missing().into_iter().map(String::from).collect();
        let ready = missing.is_empty();
        Self {
            state: Arc::new(Mutex::new(BootstrapState {
                ready,
                downloading: false,
                progress: if ready { 1.0 } else { 0.0 },
                step: if ready {
                    "جاهز للعمل".into()
                } else {
                    "جاري تجهيز محرك الفيديو لأول مرة فقط...".into()
                },
                missing,
                error: None,
            })),
        }
    }

    pub fn snapshot(&self) -> BootstrapState {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if !s.downloading {
            let missing: Vec<String> = ToolPaths::discover().missing().into_iter().map(String::from).collect();
            s.ready = missing.is_empty();
            s.missing = missing;
            if s.ready {
                s.progress = 1.0;
            }
        }
        s
    }

    /// Spawn background download of any missing tools (idempotent — safe to call multiple times).
    pub fn ensure_started(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let missing: Vec<String> = ToolPaths::discover().missing().into_iter().map(String::from).collect();
        if missing.is_empty() {
            guard.ready = true;
            guard.downloading = false;
            guard.progress = 1.0;
            guard.missing.clear();
            guard.error = None;
            return;
        }
        if guard.downloading {
            return;
        }
        guard.downloading = true;
        guard.ready = false;
        guard.error = None;
        guard.progress = 0.03;
        guard.missing = missing.clone();
        guard.step = "جاري تجهيز محرك الفيديو لأول مرة فقط...".into();
        drop(guard);

        let state = Arc::clone(&self.state);
        tokio::spawn(async move {
            if let Err(err) = run_bootstrap(Arc::clone(&state), missing).await {
                tracing::error!("Tool bootstrap failed: {err}");
                let mut g = state.lock().unwrap_or_else(|e| e.into_inner());
                g.downloading = false;
                g.error = Some(err);
            } else {
                let mut g = state.lock().unwrap_or_else(|e| e.into_inner());
                let still_missing: Vec<String> =
                    ToolPaths::discover().missing().into_iter().map(String::from).collect();
                g.downloading = false;
                g.missing = still_missing.clone();
                g.ready = still_missing.is_empty();
                g.progress = if g.ready { 1.0 } else { g.progress };
                g.step = if g.ready {
                    "تم تجهيز كل الأدوات بنجاح!".into()
                } else {
                    "تعذر العثور على بعض الأدوات بعد التحميل".into()
                };
            }
        });
    }
}

fn set_progress(state: &Arc<Mutex<BootstrapState>>, progress: f32, step: impl Into<String>) {
    let mut g = state.lock().unwrap_or_else(|e| e.into_inner());
    g.progress = progress.clamp(0.0, 0.99);
    g.step = step.into();
}

async fn run_bootstrap(state: Arc<Mutex<BootstrapState>>, missing: Vec<String>) -> Result<(), String> {
    let tools_dir = managed_tools_dir();
    std::fs::create_dir_all(&tools_dir).map_err(|e| format!("failed to create tools dir: {e}"))?;

    let client = reqwest::Client::builder()
        .user_agent("ClipFlow/2.0")
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    let need_ytdlp = missing.iter().any(|m| m == "yt-dlp");
    let need_ae = missing.iter().any(|m| m == "auto-editor");
    let need_deno = missing.iter().any(|m| m == "deno");
    let need_ff = missing.iter().any(|m| m == "ffmpeg" || m == "ffprobe");

    if need_ytdlp {
        set_progress(&state, 0.08, "تحميل محرك يوتيوب (yt-dlp)... 1/4");
        download_file_atomic(
            &client,
            YT_DLP_URL,
            &tools_dir.join("yt-dlp.exe"),
            b"MZ",
            &state,
            0.08,
            0.25,
            "تحميل محرك يوتيوب (yt-dlp)...",
        )
        .await?;
    }

    if need_ae {
        set_progress(&state, 0.28, "تحميل محرك قص السكتات (auto-editor)... 2/4");
        download_file_atomic(
            &client,
            AUTO_EDITOR_URL,
            &tools_dir.join("auto-editor.exe"),
            b"MZ",
            &state,
            0.28,
            0.48,
            "تحميل محرك قص السكتات (auto-editor)...",
        )
        .await?;
    }

    if need_ff {
        set_progress(&state, 0.50, "تحميل محرك الرندر (FFmpeg)... 3/4");
        let zip_path = tools_dir.join("ffmpeg-essentials.zip");
        let mut last_err = String::new();
        let mut downloaded_ok = false;
        for (i, mirror) in FFMPEG_MIRRORS.iter().enumerate() {
            let label = if i == 0 {
                "تحميل محرك الرندر (FFmpeg)..."
            } else {
                "جاري التحميل من سيرفر احتياطي (FFmpeg)..."
            };
            match download_file_atomic(&client, mirror, &zip_path, b"PK", &state, 0.50, 0.88, label).await {
                Ok(()) => {
                    downloaded_ok = true;
                    break;
                }
                Err(e) => {
                    tracing::warn!("FFmpeg mirror {} failed: {e}", mirror);
                    last_err = e;
                }
            }
        }
        if !downloaded_ok {
            return Err(format!("فشل تحميل FFmpeg من كل السيرفرات: {last_err}"));
        }

        set_progress(&state, 0.90, "فك ضغط وتنظيف الملفات المؤقتة...");
        let extract_dir = tools_dir.join("ff-tmp");
        let _ = std::fs::remove_dir_all(&extract_dir);
        std::fs::create_dir_all(&extract_dir).map_err(|e| e.to_string())?;

        let zip_clone = zip_path.clone();
        let ext_clone = extract_dir.clone();
        let tools_clone = tools_dir.clone();
        tokio::task::spawn_blocking(move || extract_ffmpeg_binaries(&zip_clone, &ext_clone, &tools_clone))
            .await
            .map_err(|e| format!("extract join error: {e}"))??;

        let _ = std::fs::remove_file(&zip_path);
        let _ = std::fs::remove_dir_all(&extract_dir);
    }

    if need_deno {
        set_progress(&state, 0.91, "تحميل مشغل جافاسكربت لفك تحدي يوتيوب (Deno)... 4/4");
        let deno_zip = tools_dir.join("deno.zip");
        download_file_atomic(
            &client,
            DENO_URL,
            &deno_zip,
            b"PK",
            &state,
            0.91,
            0.97,
            "تحميل مشغل يوتيوب (Deno)...",
        )
        .await?;
        let zip_clone = deno_zip.clone();
        let tools_clone = tools_dir.clone();
        tokio::task::spawn_blocking(move || extract_single_binary(&zip_clone, &tools_clone, "deno.exe"))
            .await
            .map_err(|e| format!("deno extract join error: {e}"))??;
        let _ = std::fs::remove_file(&deno_zip);
    }

    Ok(())
}

fn rename_with_retry(from: &Path, to: &Path) -> Result<(), String> {
    let mut last_err = String::new();
    for attempt in 0..10 {
        if to.exists() {
            let _ = std::fs::remove_file(to);
        }
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e.to_string();
                if attempt < 9 {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
            }
        }
    }
    Err(format!("rename failed after retries: {last_err}"))
}

#[allow(clippy::too_many_arguments)]
async fn download_file_atomic(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_magic: &[u8],
    state: &Arc<Mutex<BootstrapState>>,
    p_start: f32,
    p_end: f32,
    label: &str,
) -> Result<(), String> {
    let resp = tokio::time::timeout(std::time::Duration::from_secs(30), client.get(url).send())
        .await
        .map_err(|_| format!("انتهت مهلة الاتصال أثناء تحميل {label}"))?
        .map_err(|e| format!("download failed ({url}): {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} downloading {url}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);
    let part = dest.with_extension("part");
    let mut file = tokio::fs::File::create(&part)
        .await
        .map_err(|e| format!("create file failed: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut header_buf: Vec<u8> = Vec::with_capacity(expected_magic.len());
    let mut stream = resp.bytes_stream();
    let res: Result<(), String> = async {
        while let Some(chunk) = tokio::time::timeout(std::time::Duration::from_secs(30), stream.next())
            .await
            .map_err(|_| format!("توقف التحميل (انتهت المهلة) أثناء {label}"))?
        {
            let bytes = chunk.map_err(|e| format!("stream error: {e}"))?;
            if header_buf.len() < expected_magic.len() {
                let need = expected_magic.len() - header_buf.len();
                header_buf.extend_from_slice(&bytes[..bytes.len().min(need)]);
            }
            tokio::io::AsyncWriteExt::write_all(&mut file, &bytes)
                .await
                .map_err(|e| format!("write error: {e}"))?;
            downloaded += bytes.len() as u64;
            if total > 0 {
                let frac = (downloaded as f32 / total as f32).clamp(0.0, 1.0);
                let mb = downloaded as f64 / (1024.0 * 1024.0);
                let tot_mb = total as f64 / (1024.0 * 1024.0);
                set_progress(
                    state,
                    p_start + frac * (p_end - p_start),
                    format!("{label} ({mb:.1} / {tot_mb:.1} MB)"),
                );
            }
        }
        tokio::io::AsyncWriteExt::flush(&mut file)
            .await
            .map_err(|e| format!("flush error: {e}"))?;
        if downloaded < 16_384 || !header_buf.starts_with(expected_magic) {
            return Err(format!("الملف المحمّل غير صالح أو تالف ({label})"));
        }
        Ok(())
    }
    .await;

    drop(file);
    if let Err(e) = res {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }

    let part_clone = part.clone();
    let dest_clone = dest.to_path_buf();
    tokio::task::spawn_blocking(move || rename_with_retry(&part_clone, &dest_clone))
        .await
        .map_err(|e| format!("rename join error: {e}"))?
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })?;
    Ok(())
}

fn extract_ffmpeg_binaries(zip_path: &Path, extract_dir: &Path, tools_dir: &Path) -> Result<(), String> {
    let tar_bin = if Path::new(r"C:\Windows\System32\tar.exe").is_file() {
        PathBuf::from(r"C:\Windows\System32\tar.exe")
    } else {
        PathBuf::from("tar")
    };
    let out = bg_command(&tar_bin)
        .args(["-xf"])
        .arg(zip_path)
        .args(["-C"])
        .arg(extract_dir)
        .output()
        .map_err(|e| format!("tar extract failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("tar failed: {}", String::from_utf8_lossy(&out.stderr)));
    }

    // Locate ffmpeg.exe and ffprobe.exe inside extracted subfolder and move only those two (drop ffplay/docs!)
    let mut found_ffmpeg = false;
    let mut found_ffprobe = false;
    for entry in walk_files(extract_dir) {
        if let Some(name) = entry.file_name().and_then(|n| n.to_str()) {
            if name.eq_ignore_ascii_case("ffmpeg.exe") {
                let dst = tools_dir.join("ffmpeg.exe");
                rename_with_retry(&entry, &dst)?;
                found_ffmpeg = true;
            } else if name.eq_ignore_ascii_case("ffprobe.exe") {
                let dst = tools_dir.join("ffprobe.exe");
                rename_with_retry(&entry, &dst)?;
                found_ffprobe = true;
            }
        }
    }
    if !found_ffmpeg || !found_ffprobe {
        return Err("ffmpeg.exe or ffprobe.exe missing inside downloaded archive".into());
    }
    Ok(())
}

fn extract_single_binary(zip_path: &Path, tools_dir: &Path, target_name: &str) -> Result<(), String> {
    let tar_bin = if Path::new(r"C:\Windows\System32\tar.exe").is_file() {
        PathBuf::from(r"C:\Windows\System32\tar.exe")
    } else {
        PathBuf::from("tar")
    };
    let tmp_dir = tools_dir.join(format!("tmp-extract-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let out = bg_command(&tar_bin)
        .args(["-xf"])
        .arg(zip_path)
        .args(["-C"])
        .arg(&tmp_dir)
        .output()
        .map_err(|e| format!("tar extract failed: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&tmp_dir);
        return Err(format!("tar failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let found = walk_files(&tmp_dir)
        .into_iter()
        .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(target_name)));
    let res = match found {
        Some(src) => rename_with_retry(&src, &tools_dir.join(target_name)),
        None => Err(format!("{target_name} missing after extract")),
    };
    let _ = std::fs::remove_dir_all(&tmp_dir);
    res
}

fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                out.extend(walk_files(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}
