//! Automatic first-run portable tool bootstrapper (`yt-dlp`, `ffmpeg` + `ffprobe`).
//!
//! Lets ClipFlow ship as ONE single ~10 MB `ClipFlow.exe`. On first launch on a fresh PC,
//! missing tools are downloaded cleanly into `%LOCALAPPDATA%\ClipFlow\tools\` with live progress.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio_stream::StreamExt;

use crate::adapters::process::BoundedCommand;
use crate::adapters::release_integrity::{
    MAX_RELEASE_DOWNLOAD, ReleaseSelector, resolve_github_asset,
};
use crate::adapters::tool_locator::{ToolPaths, bg_command, find_tool, managed_tools_dir};

// Only mirrors with independently fetched GitHub Release SHA-256 digests can be used.
// Gyan's plain ZIP endpoint is intentionally excluded until a trusted checksum is available.
const FFMPEG_MIRRORS: &[(&str, &str, ReleaseSelector, &str)] = &[
    // BtbN's repository moved to the FFmpeg-Builds organisation. The "shared" builds keep
    // the libraries in DLLs both programs use, so they take about half the disk space.
    (
        "FFmpeg-Builds",
        "FFmpeg-Builds",
        ReleaseSelector::Tag("latest"),
        "ffmpeg-n8.1-latest-win64-gpl-shared-8.1.zip",
    ),
    (
        "FFmpeg-Builds",
        "FFmpeg-Builds",
        ReleaseSelector::Tag("latest"),
        "ffmpeg-master-latest-win64-gpl-shared.zip",
    ),
    (
        "yt-dlp",
        "FFmpeg-Builds",
        ReleaseSelector::Tag("latest"),
        "ffmpeg-master-latest-win64-gpl.zip",
    ),
];

async fn resolve_github_asset_with_retry(
    client: &reqwest::Client,
    owner: &str,
    repo: &str,
    selector: ReleaseSelector,
    asset_name: &str,
    tool_label: &str,
) -> Result<crate::adapters::release_integrity::VerifiedReleaseAsset, String> {
    let mut last_err = String::new();
    for attempt in 1..=3u32 {
        match resolve_github_asset(client, owner, repo, selector, asset_name).await {
            Ok(asset) => return Ok(asset),
            Err(e) => {
                last_err = format!("{tool_label}: {e}");
                if attempt < 3 {
                    tokio::time::sleep(std::time::Duration::from_secs(u64::from(attempt) * 2))
                        .await;
                }
            }
        }
    }
    Err(last_err)
}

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
        let missing: Vec<String> = ToolPaths::discover()
            .missing()
            .into_iter()
            .map(String::from)
            .collect();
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
            let missing: Vec<String> = ToolPaths::discover()
                .missing()
                .into_iter()
                .map(String::from)
                .collect();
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
        let missing: Vec<String> = ToolPaths::discover()
            .missing()
            .into_iter()
            .map(String::from)
            .collect();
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
                let still_missing: Vec<String> = ToolPaths::discover()
                    .missing()
                    .into_iter()
                    .map(String::from)
                    .collect();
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

async fn run_bootstrap(
    state: Arc<Mutex<BootstrapState>>,
    missing: Vec<String>,
) -> Result<(), String> {
    let tools_dir = managed_tools_dir();
    std::fs::create_dir_all(&tools_dir).map_err(|e| format!("failed to create tools dir: {e}"))?;

    let client = reqwest::Client::builder()
        .user_agent("ClipFlow/2.0")
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;

    let need_ytdlp = missing.iter().any(|m| m == "yt-dlp");
    let need_deno = missing.iter().any(|m| m == "deno");
    let need_ff = missing.iter().any(|m| m == "ffmpeg" || m == "ffprobe");

    if need_ytdlp {
        set_progress(&state, 0.08, "تحميل محرك يوتيوب (yt-dlp)... 1/3");
        install_latest_ytdlp(&client, &tools_dir, &state, 0.08, 0.25).await?;
    }

    if need_ff {
        set_progress(&state, 0.50, "تحميل محرك الرندر (FFmpeg)... 2/3");
        let zip_path = tools_dir.join("ffmpeg-essentials.zip");
        let mut last_err = String::new();
        let mut downloaded_ok = false;
        for (i, &(owner, repo, selector, asset_name)) in FFMPEG_MIRRORS.iter().enumerate() {
            let label = if i == 0 {
                "تحميل محرك الرندر (FFmpeg)..."
            } else {
                "جاري التحميل من سيرفر احتياطي (FFmpeg)..."
            };
            let verified =
                match resolve_github_asset(&client, owner, repo, selector, asset_name).await {
                    Ok(asset) => asset,
                    Err(e) => {
                        last_err = format!("{owner}/{repo} rejected: {e}");
                        tracing::warn!("{last_err}");
                        continue;
                    }
                };
            match download_file_atomic(
                &client,
                &verified.url,
                &zip_path,
                b"PK",
                &verified.sha256,
                &state,
                0.50,
                0.88,
                label,
            )
            .await
            {
                Ok(()) => {
                    downloaded_ok = true;
                    break;
                }
                Err(e) => {
                    tracing::warn!("FFmpeg mirror {owner}/{repo} failed: {e}");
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
        tokio::task::spawn_blocking(move || {
            extract_ffmpeg_binaries(&zip_clone, &ext_clone, &tools_clone)
        })
        .await
        .map_err(|e| format!("extract join error: {e}"))??;

        let _ = std::fs::remove_file(&zip_path);
        let _ = std::fs::remove_dir_all(&extract_dir);
    }

    if need_deno {
        set_progress(
            &state,
            0.91,
            "تحميل مشغل جافاسكربت لفك تحدي يوتيوب (Deno)... 3/3",
        );
        let deno_zip = tools_dir.join("deno.zip");
        let asset = resolve_github_asset_with_retry(
            &client,
            "denoland",
            "deno",
            ReleaseSelector::Latest,
            "deno-x86_64-pc-windows-msvc.zip",
            "Deno",
        )
        .await?;
        download_file_atomic(
            &client,
            &asset.url,
            &deno_zip,
            b"PK",
            &asset.sha256,
            &state,
            0.91,
            0.97,
            "تحميل مشغل يوتيوب (Deno)...",
        )
        .await?;
        let zip_clone = deno_zip.clone();
        let tools_clone = tools_dir.clone();
        tokio::task::spawn_blocking(move || {
            extract_single_binary(&zip_clone, &tools_clone, "deno.exe")
        })
        .await
        .map_err(|e| format!("deno extract join error: {e}"))??;
        let _ = std::fs::remove_file(&deno_zip);
    }

    Ok(())
}

/// Download the newest `yt-dlp` into `%LOCALAPPDATA%\ClipFlow\tools\` so users can
/// recover immediately whenever YouTube changes its player API.
pub async fn update_ytdlp_now() -> Result<PathBuf, String> {
    let tools_dir = managed_tools_dir();
    std::fs::create_dir_all(&tools_dir).map_err(|e| format!("failed to create tools dir: {e}"))?;
    let client = reqwest::Client::builder()
        .user_agent("ClipFlow/3.0")
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let state = Arc::new(Mutex::new(BootstrapState {
        ready: false,
        downloading: true,
        progress: 0.0,
        step: "تحديث محرك يوتيوب (yt-dlp)...".into(),
        missing: vec![],
        error: None,
    }));
    install_latest_ytdlp(&client, &tools_dir, &state, 0.0, 1.0).await
}

/// Earlier versions shipped the single-file `yt-dlp`, which unpacks itself on every run.
/// Swap it for the folder build; the old one keeps working until that succeeds.
pub async fn upgrade_single_file_ytdlp() {
    let app_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let mut ours = vec![managed_tools_dir()];
    ours.extend(app_dir);
    if find_tool("yt-dlp").is_some_and(|exe| is_own_single_file(&exe, &ours))
        && let Err(e) = update_ytdlp_now().await
    {
        tracing::warn!("could not switch to the faster yt-dlp build: {e}");
    }
}

/// A `yt-dlp` the user installed themselves (on `PATH`) is left alone.
fn is_own_single_file(exe: &Path, ours: &[PathBuf]) -> bool {
    ours.iter().any(|dir| exe.starts_with(dir)) && !exe.with_file_name("_internal").is_dir()
}

/// Download, verify and install the folder build of `yt-dlp` (about 3 s faster per call
/// than the single file).
async fn install_latest_ytdlp(
    client: &reqwest::Client,
    tools_dir: &Path,
    state: &Arc<Mutex<BootstrapState>>,
    p_start: f32,
    p_end: f32,
) -> Result<PathBuf, String> {
    // Setup, the background upgrade and the update button would share the same files.
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = ONE_AT_A_TIME.lock().await;

    let asset = resolve_github_asset_with_retry(
        client,
        "yt-dlp",
        "yt-dlp",
        ReleaseSelector::Latest,
        "yt-dlp_win.zip",
        "yt-dlp",
    )
    .await?;
    let zip = tools_dir.join("yt-dlp_win.zip");
    download_file_atomic(
        client,
        &asset.url,
        &zip,
        b"PK",
        &asset.sha256,
        state,
        p_start,
        p_end,
        "تحميل محرك يوتيوب (yt-dlp)...",
    )
    .await?;
    let (zip_clone, tools_clone) = (zip.clone(), tools_dir.to_path_buf());
    let installed = tokio::task::spawn_blocking(move || {
        let unpacked = tools_clone.join(format!("tmp-extract-{}", uuid::Uuid::new_v4()));
        let result = unpack(&zip_clone, &unpacked)
            .and_then(|()| install_ytdlp_folder(&unpacked, &tools_clone));
        let _ = std::fs::remove_dir_all(&unpacked);
        result
    })
    .await
    .map_err(|e| format!("yt-dlp extract join error: {e}"))?;
    let _ = std::fs::remove_file(&zip);
    installed?;
    Ok(tools_dir.join("yt-dlp.exe"))
}

/// Swap in `yt-dlp.exe` together with the `_internal` libraries beside it. Fails, leaving
/// the old version in place, while a running `yt-dlp` still holds those libraries.
fn install_ytdlp_folder(unpacked: &Path, tools_dir: &Path) -> Result<(), String> {
    let new_libs = unpacked.join("_internal");
    let new_exe = unpacked.join("yt-dlp.exe");
    if !new_libs.is_dir() || !new_exe.is_file() {
        return Err("yt-dlp archive is missing its program or libraries".into());
    }
    let libs = tools_dir.join("_internal");
    let backup = tools_dir.join(format!("_internal.{}.backup", uuid::Uuid::new_v4()));
    let had_libs = libs.is_dir();
    if had_libs {
        std::fs::rename(&libs, &backup)
            .map_err(|e| format!("yt-dlp is busy, try the update again later: {e}"))?;
    }
    let result = std::fs::rename(&new_libs, &libs)
        .map_err(|e| format!("failed to activate yt-dlp libraries: {e}"))
        .and_then(|()| install_verified_files(&[(new_exe, tools_dir.join("yt-dlp.exe"))]));
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&libs);
        if had_libs {
            let _ = std::fs::rename(&backup, &libs);
        }
    } else {
        if had_libs {
            let _ = std::fs::remove_dir_all(&backup);
        }
        // The archive carries the release date, which could lose to an older bundled copy.
        if let Ok(exe) = std::fs::File::options()
            .write(true)
            .open(tools_dir.join("yt-dlp.exe"))
        {
            let _ = exe.set_modified(std::time::SystemTime::now());
        }
    }
    result
}

/// Stage all verified executables before touching installed versions; roll back
/// every affected path if any move fails.
pub(crate) fn install_verified_files(files: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    for (src, dest) in files {
        if !std::fs::symlink_metadata(src).is_ok_and(|m| m.file_type().is_file()) {
            return Err(format!(
                "verified tool source missing or not regular: {}",
                src.display()
            ));
        }
        if std::fs::symlink_metadata(dest).is_ok_and(|m| !m.file_type().is_file()) {
            return Err(format!(
                "tool destination is not a regular file: {}",
                dest.display()
            ));
        }
    }
    let nonce = uuid::Uuid::new_v4();
    let mut staged = Vec::new();
    for (src, dest) in files {
        let name = dest
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| "invalid executable destination name".to_string())?;
        let staging = dest.with_file_name(format!("{name}.{nonce}.new"));
        if let Err(e) = std::fs::rename(src, &staging) {
            for (temp, _) in &staged {
                let _ = std::fs::remove_file(temp);
            }
            return Err(format!("failed to stage verified binary: {e}"));
        }
        staged.push((staging, dest.clone()));
    }
    let mut backups = Vec::new();
    let mut installed = Vec::new();
    let result: Result<(), String> = (|| {
        for (_, dest) in &staged {
            if dest.exists() {
                let name = dest
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("binary");
                let backup = dest.with_file_name(format!("{name}.{nonce}.backup"));
                std::fs::rename(dest, &backup)
                    .map_err(|e| format!("failed to back up existing binary: {e}"))?;
                backups.push((dest.clone(), backup));
            }
        }
        for (temp, dest) in &staged {
            std::fs::rename(temp, dest)
                .map_err(|e| format!("failed to activate verified binary: {e}"))?;
            installed.push(dest.clone());
        }
        Ok(())
    })();
    if let Err(e) = result {
        for dest in installed {
            let _ = std::fs::remove_file(dest);
        }
        let mut rollback_error = String::new();
        for (dest, backup) in backups.iter().rev() {
            if let Err(restore) = std::fs::rename(backup, dest) {
                rollback_error = format!("; backup preserved at {}: {restore}", backup.display());
            }
        }
        for (temp, _) in staged {
            let _ = std::fs::remove_file(temp);
        }
        return Err(format!("{e}{rollback_error}"));
    }
    for (_, backup) in backups {
        let _ = std::fs::remove_file(backup);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn download_file_atomic(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_magic: &[u8],
    expected_sha256: &[u8; 32],
    state: &Arc<Mutex<BootstrapState>>,
    p_start: f32,
    p_end: f32,
    label: &str,
) -> Result<(), String> {
    let mut last_err = String::new();
    for attempt in 1..=3u32 {
        match download_file_atomic_once(
            client,
            url,
            dest,
            expected_magic,
            expected_sha256,
            state,
            p_start,
            p_end,
            label,
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = e;
                if attempt < 3 {
                    set_progress(
                        state,
                        p_start,
                        format!("إعادة محاولة {label} ({attempt}/2)…"),
                    );
                    tokio::time::sleep(std::time::Duration::from_secs(u64::from(attempt) * 2))
                        .await;
                }
            }
        }
    }
    Err(last_err)
}

#[allow(clippy::too_many_arguments)]
async fn download_file_atomic_once(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_magic: &[u8],
    expected_sha256: &[u8; 32],
    state: &Arc<Mutex<BootstrapState>>,
    p_start: f32,
    p_end: f32,
    label: &str,
) -> Result<(), String> {
    let resp = tokio::time::timeout(std::time::Duration::from_secs(30), client.get(url).send())
        .await
        .map_err(|_| format!("انتهت مهلة الاتصال أثناء تحميل {label}"))?
        .map_err(|e| format!("{label}: download failed ({url}): {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("{label}: HTTP {} downloading {url}", resp.status()));
    }
    let total = resp.content_length().unwrap_or(0);
    if total > MAX_RELEASE_DOWNLOAD {
        return Err(format!("{label}: download exceeds safe size limit"));
    }
    let part = dest.with_extension("part");
    if std::fs::symlink_metadata(&part).is_ok() {
        std::fs::remove_file(&part)
            .map_err(|e| format!("cannot remove stale tool staging file: {e}"))?;
    }
    let mut file = tokio::fs::File::create(&part)
        .await
        .map_err(|e| format!("create file failed: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut digest = Sha256::new();
    let mut header_buf: Vec<u8> = Vec::with_capacity(expected_magic.len());
    let mut stream = resp.bytes_stream();
    let res: Result<(), String> = async {
        while let Some(chunk) =
            tokio::time::timeout(std::time::Duration::from_secs(30), stream.next())
                .await
                .map_err(|_| format!("توقف التحميل (انتهت المهلة) أثناء {label}"))?
        {
            let bytes = chunk.map_err(|e| format!("{label}: stream error: {e}"))?;
            downloaded = downloaded.saturating_add(bytes.len() as u64);
            if downloaded > MAX_RELEASE_DOWNLOAD {
                return Err(format!("{label}: download exceeds safe size limit"));
            }
            digest.update(&bytes);
            if header_buf.len() < expected_magic.len() {
                let need = expected_magic.len() - header_buf.len();
                header_buf.extend_from_slice(&bytes[..bytes.len().min(need)]);
            }
            tokio::io::AsyncWriteExt::write_all(&mut file, &bytes)
                .await
                .map_err(|e| format!("write error: {e}"))?;
            if total > 0 {
                let frac = (downloaded as f32 / total as f32).clamp(0.0, 1.0);
                let mb = downloaded as f64 / (1024.0 * 1024.0);
                let tot_mb = total as f64 / (1024.0 * 1024.0);
                set_progress(
                    state,
                    p_start + frac * (p_end - p_start),
                    format!("{label} ({mb:.1} / {tot_mb:.1} MB)"),
                );
            } else {
                let mb = downloaded as f64 / (1024.0 * 1024.0);
                set_progress(
                    state,
                    (p_start + (p_end - p_start) * 0.5).min(p_end),
                    format!("{label} ({mb:.1} MB)"),
                );
            }
        }
        tokio::io::AsyncWriteExt::flush(&mut file)
            .await
            .map_err(|e| format!("flush error: {e}"))?;
        if downloaded < 16_384 || !header_buf.starts_with(expected_magic) {
            return Err(format!("الملف المحمّل غير صالح أو تالف ({label})"));
        }
        if digest.finalize().as_slice() != expected_sha256 {
            return Err(format!(
                "{label}: SHA-256 mismatch; downloaded file rejected"
            ));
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
    tokio::task::spawn_blocking(move || install_verified_files(&[(part_clone, dest_clone)]))
        .await
        .map_err(|e| format!("rename join error: {e}"))?
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })?;
    Ok(())
}

fn extract_ffmpeg_binaries(
    zip_path: &Path,
    extract_dir: &Path,
    tools_dir: &Path,
) -> Result<(), String> {
    unpack(zip_path, extract_dir)?;

    // Keep the two programs and the libraries beside them; drop ffplay and the docs.
    let files = walk_files(extract_dir);
    let name_of = |p: &PathBuf| p.file_name().and_then(|n| n.to_str()).map(str::to_owned);
    let locate = |wanted: &str| {
        files
            .iter()
            .find(|p| name_of(p).is_some_and(|n| n.eq_ignore_ascii_case(wanted)))
            .cloned()
            .ok_or_else(|| format!("{wanted} missing inside verified archive"))
    };
    let ffmpeg = locate("ffmpeg.exe")?;
    let mut install: Vec<(PathBuf, PathBuf)> = files
        .iter()
        .filter(|p| p.parent() == ffmpeg.parent())
        .filter_map(|p| name_of(p).map(|n| (p.clone(), n)))
        .filter(|(_, n)| n.to_ascii_lowercase().ends_with(".dll"))
        .map(|(p, n)| (p, tools_dir.join(n)))
        .collect();
    // The programs go last, so they never appear without their libraries.
    install.push((ffmpeg, tools_dir.join("ffmpeg.exe")));
    install.push((locate("ffprobe.exe")?, tools_dir.join("ffprobe.exe")));
    install_verified_files(&install)
}

/// Extract a verified zip with the `tar` that ships with Windows.
fn unpack(zip_path: &Path, into: &Path) -> Result<(), String> {
    let tar_bin = if Path::new(r"C:\Windows\System32\tar.exe").is_file() {
        PathBuf::from(r"C:\Windows\System32\tar.exe")
    } else {
        PathBuf::from("tar")
    };
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let out = bg_command(&tar_bin)
        .args(["-xf"])
        .arg(zip_path)
        .args(["-C"])
        .arg(into)
        .bounded_output(120)
        .map_err(|e| format!("tar extract failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "tar failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

fn extract_single_binary(
    zip_path: &Path,
    tools_dir: &Path,
    target_name: &str,
) -> Result<(), String> {
    let tmp_dir = tools_dir.join(format!("tmp-extract-{}", uuid::Uuid::new_v4()));
    let res = unpack(zip_path, &tmp_dir).and_then(|()| {
        let found = walk_files(&tmp_dir).into_iter().find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(target_name))
        });
        match found {
            Some(src) => install_verified_files(&[(src, tools_dir.join(target_name))]),
            None => Err(format!("{target_name} missing after extract")),
        }
    });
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

#[cfg(test)]
mod tests {
    use super::install_ytdlp_folder;
    use super::is_own_single_file;

    #[test]
    fn only_our_single_file_yt_dlp_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("yt-dlp.exe");
        let ours = [dir.path().to_path_buf()];
        assert!(is_own_single_file(&exe, &ours));
        assert!(!is_own_single_file(&exe, &[dir.path().join("elsewhere")]));
        std::fs::create_dir(dir.path().join("_internal")).unwrap();
        assert!(!is_own_single_file(&exe, &ours));
    }

    #[test]
    fn folder_build_replaces_program_and_libraries_together() {
        let dir = tempfile::tempdir().unwrap();
        let (tools, new) = (dir.path().join("tools"), dir.path().join("new"));
        std::fs::create_dir_all(tools.join("_internal")).unwrap();
        std::fs::create_dir_all(new.join("_internal")).unwrap();
        std::fs::write(tools.join("yt-dlp.exe"), b"old").unwrap();
        std::fs::write(tools.join("_internal/stale.pyd"), b"old").unwrap();
        std::fs::write(new.join("yt-dlp.exe"), b"new").unwrap();
        std::fs::write(new.join("_internal/fresh.pyd"), b"new").unwrap();

        install_ytdlp_folder(&new, &tools).unwrap();

        assert_eq!(std::fs::read(tools.join("yt-dlp.exe")).unwrap(), b"new");
        assert!(tools.join("_internal/fresh.pyd").is_file());
        assert!(!tools.join("_internal/stale.pyd").exists());
        assert_eq!(std::fs::read_dir(&tools).unwrap().count(), 2);
    }

    #[test]
    fn incomplete_archive_keeps_the_installed_version() {
        let dir = tempfile::tempdir().unwrap();
        let (tools, new) = (dir.path().join("tools"), dir.path().join("new"));
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(tools.join("yt-dlp.exe"), b"old").unwrap();
        std::fs::write(new.join("yt-dlp.exe"), b"new").unwrap();

        assert!(install_ytdlp_folder(&new, &tools).is_err());
        assert_eq!(std::fs::read(tools.join("yt-dlp.exe")).unwrap(), b"old");
    }
}
