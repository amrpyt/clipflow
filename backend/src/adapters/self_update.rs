//! Automatic GitHub Releases self-updater for standalone `ClipFlow.exe`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::adapters::tool_locator::bg_command;
use crate::domain::error::{AppResult, DomainError};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/amrpyt/clipflow/releases/latest";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub download_url: Option<String>,
    pub release_url: String,
    pub notes: String,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// Remove leftover `<exe>.old` created during a previous self-update.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_exe_path(&exe);
        if old.is_file() {
            let _ = std::fs::remove_file(old);
        }
    }
}

fn old_exe_path(exe: &std::path::Path) -> PathBuf {
    let mut s = exe.as_os_str().to_os_string();
    s.push(".old");
    PathBuf::from(s)
}

fn new_exe_path(exe: &std::path::Path) -> PathBuf {
    let mut s = exe.as_os_str().to_os_string();
    s.push(".new");
    PathBuf::from(s)
}

pub fn parse_semver(raw: &str) -> (u32, u32, u32) {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split('.').map(|p| {
        p.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(0)
    });
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    parse_semver(latest) > parse_semver(current)
}

pub async fn check_update() -> AppResult<UpdateInfo> {
    let client = reqwest::Client::builder()
        .user_agent(format!("ClipFlow/{APP_VERSION}"))
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| DomainError::Tool(e.to_string()))?;

    let resp = client
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| DomainError::Tool(format!("فشل فحص التحديثات: {e}")))?;

    if !resp.status().is_success() {
        return Err(DomainError::Tool(format!("GitHub API HTTP {}", resp.status())));
    }

    let rel: GhRelease = resp
        .json()
        .await
        .map_err(|e| DomainError::Tool(format!("invalid GitHub release JSON: {e}")))?;

    let latest_clean = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let download_url = rel
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case("ClipFlow.exe"))
        .map(|a| a.browser_download_url);

    let update_available = download_url.is_some() && is_newer_version(&latest_clean, APP_VERSION);

    Ok(UpdateInfo {
        current_version: APP_VERSION.to_string(),
        latest_version: latest_clean,
        update_available,
        download_url,
        release_url: rel.html_url,
        notes: rel.body,
    })
}

/// Download the latest `ClipFlow.exe`, swap it in place atomically, and trigger a clean restart.
pub async fn apply_latest_update() -> AppResult<UpdateInfo> {
    let info = check_update().await?;
    if !info.update_available {
        return Ok(info);
    }
    let url = info
        .download_url
        .as_deref()
        .ok_or_else(|| DomainError::NotFound("لا يوجد ملف ClipFlow.exe في آخر إصدار".into()))?;

    if !url.starts_with("https://github.com/amrpyt/clipflow/releases/") {
        return Err(DomainError::InvalidInput("untrusted update URL".into()));
    }

    let exe = std::env::current_exe().map_err(|e| DomainError::Tool(e.to_string()))?;
    let new_path = new_exe_path(&exe);
    let old_path = old_exe_path(&exe);

    let client = reqwest::Client::builder()
        .user_agent(format!("ClipFlow/{APP_VERSION}"))
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| DomainError::Tool(e.to_string()))?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| DomainError::Tool(format!("فشل تحميل التحديث: {e}")))?;
    if !resp.status().is_success() {
        return Err(DomainError::Tool(format!("Update download HTTP {}", resp.status())));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| DomainError::Tool(format!("فشل قراءة ملف التحديث: {e}")))?;

    // Validate Windows PE executable magic bytes ("MZ") and reasonable size (> 1 MB).
    if bytes.len() < 1_000_000 || !bytes.starts_with(b"MZ") {
        return Err(DomainError::InvalidInput("ملف التحديث غير صالح".into()));
    }

    tokio::fs::write(&new_path, &bytes).await?;
    if old_path.exists() {
        let _ = std::fs::remove_file(&old_path);
    }
    // On Windows, a running .exe can be renamed even while executing!
    std::fs::rename(&exe, &old_path)
        .map_err(|e| DomainError::Tool(format!("تعذر استبدال الملف الحالي: {e}")))?;
    if let Err(e) = std::fs::rename(&new_path, &exe) {
        let _ = std::fs::rename(&old_path, &exe);
        return Err(DomainError::Tool(format!("تعذر تفعيل النسخة الجديدة: {e}")));
    }

    // Spawn delayed relaunch of the updated binary and exit this process cleanly after responding.
    let exe_str = exe.to_string_lossy().into_owned();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        #[cfg(windows)]
        {
            // `ping -n 2 127.0.0.1` works reliably under CREATE_NO_WINDOW (unlike `timeout`, which fails without a console).
            let _ = bg_command(std::path::Path::new("cmd"))
                .args(["/C", "ping", "-n", "2", "127.0.0.1", ">NUL", "&", "start", "", &exe_str])
                .spawn();
        }
        std::process::exit(0);
    });

    Ok(info)
}
