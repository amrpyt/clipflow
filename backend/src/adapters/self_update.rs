//! Automatic GitHub Releases self-updater for standalone `ClipFlow.exe`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio_stream::StreamExt;

use crate::adapters::release_integrity::{
    MAX_RELEASE_DOWNLOAD, ReleaseSelector, VerifiedReleaseAsset, resolve_github_asset,
};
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

fn old_exe_path(exe: &std::path::Path) -> PathBuf {
    let mut s = exe.as_os_str().to_os_string();
    s.push(".old");
    PathBuf::from(s)
}

/// A separate publisher-controlled Ed25519 key authenticates the exact release
/// version, asset URL and digest. GitHub metadata alone is not a signature.
fn release_signature_message(version: &str, url: &str, digest: &[u8; 32]) -> Vec<u8> {
    let mut message = b"ClipFlow release signature v1\0".to_vec();
    for field in [version.as_bytes(), url.as_bytes(), digest.as_slice()] {
        message.extend_from_slice(&(field.len() as u64).to_be_bytes());
        message.extend_from_slice(field);
    }
    message
}

fn verify_release_signature(
    key: &[u8; 32],
    version: &str,
    url: &str,
    digest: &[u8; 32],
    signature: &[u8],
) -> AppResult<()> {
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key)
        .verify(&release_signature_message(version, url, digest), signature)
        .map_err(|_| DomainError::InvalidInput("invalid ClipFlow publisher signature".into()))
}

fn trusted_release_key() -> AppResult<[u8; 32]> {
    let key = include_str!("../../release-public-key.hex").trim();
    crate::adapters::release_integrity::parse_sha256_digest(&format!("sha256:{key}"))
        .map_err(|_| DomainError::InvalidInput("invalid configured release signing key".into()))
}

async fn download_release_signature(client: &reqwest::Client, url: &str) -> AppResult<Vec<u8>> {
    let response = client
        .get(url)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| DomainError::Tool(format!("signature fetch failed: {e}")))?;
    if !response.status().is_success() || response.content_length().is_some_and(|n| n != 64) {
        return Err(DomainError::InvalidInput(
            "invalid release signature response".into(),
        ));
    }
    let mut stream = response.bytes_stream();
    let mut signature = Vec::with_capacity(64);
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|e| DomainError::Tool(format!("signature transfer failed: {e}")))?;
        if chunk.len() > 64 - signature.len() {
            return Err(DomainError::InvalidInput(
                "invalid release signature length".into(),
            ));
        }
        signature.extend_from_slice(&chunk);
    }
    if signature.len() != 64 {
        return Err(DomainError::InvalidInput(
            "invalid release signature length".into(),
        ));
    }
    Ok(signature)
}

fn unique_new_exe_path(exe: &std::path::Path) -> PathBuf {
    let mut s = exe.as_os_str().to_os_string();
    s.push(format!(".{}.new", uuid::Uuid::new_v4()));
    PathBuf::from(s)
}

fn powershell_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

struct WatchdogScriptArgs<'a> {
    exe: &'a std::path::Path,
    old: &'a std::path::Path,
    failed: &'a std::path::Path,
    port: u16,
    expected_version: Option<&'a str>,
    args: &'a [String],
    pid_file: Option<&'a std::path::Path>,
    marker_file: Option<&'a std::path::Path>,
    script_file: &'a std::path::Path,
    parent_pid: Option<u32>,
    headless: bool,
}

fn build_update_watchdog_script(config: &WatchdogScriptArgs<'_>) -> String {
    let exe = powershell_literal(&config.exe.to_string_lossy());
    let old = powershell_literal(&config.old.to_string_lossy());
    let failed = powershell_literal(&config.failed.to_string_lossy());
    let script = powershell_literal(&config.script_file.to_string_lossy());
    let pid_file = config
        .pid_file
        .map(|path| powershell_literal(&path.to_string_lossy()))
        .unwrap_or_else(|| "''".into());
    let marker_file = config
        .marker_file
        .map(|path| powershell_literal(&path.to_string_lossy()))
        .unwrap_or_else(|| "''".into());
    let expected_version = config
        .expected_version
        .map(powershell_literal)
        .unwrap_or_else(|| "''".into());
    let args = config
        .args
        .iter()
        .map(|arg| powershell_literal(arg))
        .collect::<Vec<_>>()
        .join(",");
    let parent_pid = config.parent_pid.unwrap_or(0);
    let headless_line = if config.headless {
        "$env:CLIPFLOW_NO_OPEN = '1'\n"
    } else {
        "Remove-Item Env:CLIPFLOW_NO_OPEN -ErrorAction SilentlyContinue\n"
    };
    format!(
        r#"$ErrorActionPreference = 'Stop'
$exe = {exe}
$old = {old}
$failed = {failed}
$script = {script}
$pidFile = {pid_file}
$markerFile = {marker_file}
$expectedVersion = {expected_version}
$argsList = @({args})
$parentPid = {parent_pid}
if ($parentPid -ne 0) {{
  $previous = Get-Process -Id $parentPid -ErrorAction SilentlyContinue
  if ($null -ne $previous -and -not $previous.WaitForExit(15000)) {{ exit 1 }}
}}
$env:CLIPFLOW_UPDATE_WATCHDOG = '1'
{headless_line}$env:CLIPFLOW_PORT = '{port}'
$env:CLIPFLOW_WATCHDOG_PORT = '{port}'
$env:CLIPFLOW_WATCHDOG_MARKER = $markerFile
$p = $null
$healthy = $false
try {{
  if ($argsList.Count -gt 0) {{
    $p = Start-Process -FilePath $exe -ArgumentList $argsList -PassThru -WindowStyle Hidden -WorkingDirectory (Split-Path -Parent $exe)
  }} else {{
    $p = Start-Process -FilePath $exe -PassThru -WindowStyle Hidden -WorkingDirectory (Split-Path -Parent $exe)
  }}
  if ($pidFile -ne '') {{ Set-Content -LiteralPath $pidFile -Value $p.Id -Encoding ASCII }}
  for ($i = 0; $i -lt 180; $i++) {{
    if ($p.HasExited) {{ break }}
    try {{
      $request = [System.Net.HttpWebRequest]::Create('http://127.0.0.1:{port}/api/health')
      $request.Proxy = $null
      $request.Timeout = 1000
      $response = $request.GetResponse()
      $status = [int]$response.StatusCode
      $reader = New-Object System.IO.StreamReader($response.GetResponseStream())
      $content = $reader.ReadToEnd()
      $reader.Close()
      $response.Close()
      if ($status -eq 200) {{
        if ($expectedVersion -eq '') {{
          $healthy = $true
        }} else {{
          try {{
            $health = $content | ConvertFrom-Json
            if ($health.ok -eq $true -and $health.app -eq 'clipflow' -and $health.pid -eq $p.Id -and $health.version -eq $expectedVersion) {{ $healthy = $true }}
          }} catch {{}}
        }}
        if ($healthy) {{ break }}
      }}
    }} catch {{}}
    Start-Sleep -Milliseconds 500
  }}
}} catch {{}}
if ($healthy) {{
  for ($r = 0; $r -lt 10; $r++) {{
    if (-not (Test-Path -LiteralPath $old)) {{ break }}
    try {{ Remove-Item -LiteralPath $old -Force -ErrorAction Stop; break }} catch {{ Start-Sleep -Milliseconds 500 }}
  }}
}} else {{
  if ($null -ne $p -and -not $p.HasExited) {{
    Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
    try {{ $p.WaitForExit() }} catch {{}}
  }}
  if (Test-Path -LiteralPath $old) {{
    try {{
      [System.IO.File]::Replace($old, $exe, $failed, $true)
      if (Test-Path -LiteralPath $failed) {{ Remove-Item -LiteralPath $failed -Force }}
      if ($argsList.Count -eq 0) {{
        Remove-Item Env:CLIPFLOW_UPDATE_WATCHDOG -ErrorAction SilentlyContinue
        Start-Process -FilePath $exe -WindowStyle Hidden -WorkingDirectory (Split-Path -Parent $exe)
      }}
    }} catch {{}}
  }}
}}
if ($pidFile -ne '' -and (Test-Path -LiteralPath $pidFile)) {{ Remove-Item -LiteralPath $pidFile -Force }}
if (Test-Path -LiteralPath $script) {{ Remove-Item -LiteralPath $script -Force }}
"#,
        port = config.port
    )
}

fn spawn_update_watchdog(
    exe: &std::path::Path,
    old: &std::path::Path,
    port: u16,
    expected_version: &str,
) -> AppResult<()> {
    let failed = {
        let mut path = exe.as_os_str().to_os_string();
        path.push(format!(".{}.failed", uuid::Uuid::new_v4()));
        PathBuf::from(path)
    };
    let script = std::env::temp_dir().join(format!(
        "clipflow-update-watchdog-{}.ps1",
        uuid::Uuid::new_v4()
    ));
    let body = build_update_watchdog_script(&WatchdogScriptArgs {
        exe,
        old,
        failed: &failed,
        port,
        expected_version: Some(expected_version),
        args: &[],
        pid_file: None,
        marker_file: None,
        script_file: &script,
        parent_pid: Some(std::process::id()),
        headless: std::env::var_os("CLIPFLOW_NO_OPEN").is_some(),
    });
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&script)?;
    // Write UTF-8 BOM so Windows PowerShell 5.1 preserves Arabic/Unicode user profile paths.
    use std::io::Write;
    if let Err(error) = file
        .write_all(b"\xEF\xBB\xBF")
        .and_then(|_| file.write_all(body.as_bytes()))
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let _ = std::fs::remove_file(&script);
        return Err(error.into());
    }
    drop(file);
    // The supervisor must outlive the app and must not inherit its owned scratch
    // directory, which the restarted instance reclaims under the data-root lock.
    let mut command = std::process::Command::new("powershell.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    match command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script)
        .spawn()
    {
        Ok(_) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&script);
            Err(DomainError::Tool(format!(
                "could not start isolated update rollback watchdog: {error}"
            )))
        }
    }
}

async fn download_verified_asset(
    client: &reqwest::Client,
    url: &str,
    expected_sha256: &[u8; 32],
    new_path: &std::path::Path,
    idle_timeout: std::time::Duration,
) -> AppResult<()> {
    let mut created_by_this_call = false;
    let result: AppResult<()> = async {
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|e| DomainError::Tool(format!("update download failed: {e}")))?;
        if !response.status().is_success() {
            return Err(DomainError::Tool(format!(
                "update download HTTP {}",
                response.status()
            )));
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_RELEASE_DOWNLOAD)
        {
            return Err(DomainError::InvalidInput(
                "update file exceeds safe download limit".into(),
            ));
        }

        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(new_path)
            .await?;
        created_by_this_call = true;
        let mut stream = response.bytes_stream();
        let mut hasher = Sha256::new();
        let mut bytes_read = 0_u64;
        let mut header_buf = Vec::with_capacity(2);
        while let Some(chunk) = tokio::time::timeout(idle_timeout, stream.next())
            .await
            .map_err(|_| DomainError::Tool("update download stalled".into()))?
        {
            let chunk =
                chunk.map_err(|e| DomainError::Tool(format!("update transfer failed: {e}")))?;
            bytes_read = bytes_read.saturating_add(chunk.len() as u64);
            if bytes_read > MAX_RELEASE_DOWNLOAD {
                return Err(DomainError::InvalidInput(
                    "update file exceeds safe download limit".into(),
                ));
            }
            if header_buf.len() < 2 {
                let take = (2 - header_buf.len()).min(chunk.len());
                header_buf.extend_from_slice(&chunk[..take]);
            }
            hasher.update(&chunk);
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        file.sync_all().await?;
        drop(file);
        if bytes_read < 1_000_000 || header_buf != b"MZ" {
            return Err(DomainError::InvalidInput(
                "update is not a valid Windows executable".into(),
            ));
        }
        if hasher.finalize().as_slice() != expected_sha256 {
            return Err(DomainError::InvalidInput(
                "update SHA-256 mismatch; no files replaced".into(),
            ));
        }
        Ok(())
    }
    .await;
    if result.is_err() && created_by_this_call {
        let _ = tokio::fs::remove_file(new_path).await;
    }
    result
}

async fn download_signed_release(
    client: &reqwest::Client,
    key: &[u8; 32],
    version: &str,
    asset: &VerifiedReleaseAsset,
    signature_asset: &VerifiedReleaseAsset,
    new_path: &std::path::Path,
) -> AppResult<()> {
    if signature_asset.url != format!("{}.sig", asset.url) {
        return Err(DomainError::InvalidInput(
            "signature belongs to a different release".into(),
        ));
    }
    let signature = download_release_signature(client, &signature_asset.url).await?;
    if Sha256::digest(&signature).as_slice() != signature_asset.sha256 {
        return Err(DomainError::InvalidInput(
            "release signature asset SHA-256 mismatch".into(),
        ));
    }
    verify_release_signature(key, version, &asset.url, &asset.sha256, &signature)?;
    download_verified_asset(
        client,
        &asset.url,
        &asset.sha256,
        new_path,
        std::time::Duration::from_secs(30),
    )
    .await
}

#[cfg(windows)]
fn replace_file_atomic(
    target: &std::path::Path,
    replacement: &std::path::Path,
    backup: &std::path::Path,
) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &std::path::Path| -> Vec<u16> {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let target_w = wide(target);
    let replacement_w = wide(replacement);
    let backup_w = wide(backup);
    let result = unsafe {
        windows_sys::Win32::Storage::FileSystem::ReplaceFileW(
            target_w.as_ptr(),
            replacement_w.as_ptr(),
            backup_w.as_ptr(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn replace_binary_transactional(
    exe: &std::path::Path,
    new_path: &std::path::Path,
) -> AppResult<()> {
    let old_path = old_exe_path(exe);
    validate_update_paths(exe, new_path, &old_path)?;
    replace_file_atomic(exe, new_path, &old_path).map_err(|err| {
        DomainError::Tool(format!("atomic Windows update replacement failed: {err}"))
    })
}

#[cfg(not(windows))]
fn replace_binary_transactional(
    exe: &std::path::Path,
    new_path: &std::path::Path,
) -> AppResult<()> {
    let old_path = old_exe_path(exe);
    replace_binary_transactional_with(exe, new_path, &old_path, std::fs::rename)
}

fn validate_update_paths(
    exe: &std::path::Path,
    new_path: &std::path::Path,
    old_path: &std::path::Path,
) -> AppResult<()> {
    if exe.parent() != new_path.parent() || exe.parent() != old_path.parent() {
        return Err(DomainError::InvalidInput(
            "update staging and executable must share the same directory".into(),
        ));
    }
    if old_path.exists() {
        return Err(DomainError::Storage(
            "previous update backup still exists; refusing to overwrite it".into(),
        ));
    }
    if !exe.is_file() || !new_path.is_file() {
        return Err(DomainError::NotFound(
            "current or verified update executable is missing".into(),
        ));
    }
    Ok(())
}

#[cfg(any(test, not(windows)))]
fn replace_binary_transactional_with(
    exe: &std::path::Path,
    new_path: &std::path::Path,
    old_path: &std::path::Path,
    mut rename: impl FnMut(&std::path::Path, &std::path::Path) -> std::io::Result<()>,
) -> AppResult<()> {
    validate_update_paths(exe, new_path, old_path)?;
    rename(exe, old_path)
        .map_err(|e| DomainError::Tool(format!("could not stage current executable: {e}")))?;
    if let Err(install_error) = rename(new_path, exe) {
        return match rename(old_path, exe) {
            Ok(()) => Err(DomainError::Tool(format!(
                "could not activate verified update; previous executable restored: {install_error}"
            ))),
            Err(rollback_error) => Err(DomainError::Storage(format!(
                "update activation failed ({install_error}); rollback also failed ({rollback_error}); backup preserved at {}",
                old_path.display()
            ))),
        };
    }
    Ok(())
}

pub fn parse_semver_strict(raw: &str) -> Option<(u32, u32, u32)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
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
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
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
        return Err(DomainError::Tool(format!(
            "GitHub API HTTP {}",
            resp.status()
        )));
    }

    let rel: GhRelease = resp
        .json()
        .await
        .map_err(|e| DomainError::Tool(format!("invalid GitHub release JSON: {e}")))?;

    let latest_clean = rel
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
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
pub async fn apply_latest_update(port: u16) -> AppResult<UpdateInfo> {
    let info = check_update().await?;
    if !info.update_available {
        return Ok(info);
    }
    let trusted_key = trusted_release_key()?;
    let url = info
        .download_url
        .as_deref()
        .ok_or_else(|| DomainError::NotFound("لا يوجد ملف ClipFlow.exe في آخر إصدار".into()))?;

    if !url.starts_with("https://github.com/amrpyt/clipflow/releases/") {
        return Err(DomainError::InvalidInput("untrusted update URL".into()));
    }

    let client = reqwest::Client::builder()
        .user_agent(format!("ClipFlow/{APP_VERSION}"))
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(1800))
        .build()
        .map_err(|e| DomainError::Tool(e.to_string()))?;

    // Digest is served in the official GitHub Release asset metadata. Never
    // trust PE magic alone or a checksum supplied by the download response.
    let verified_asset = resolve_github_asset(
        &client,
        "amrpyt",
        "clipflow",
        ReleaseSelector::Latest,
        "ClipFlow.exe",
    )
    .await
    .map_err(|e| DomainError::Tool(format!("Unverifiable update: {e}")))?;
    if verified_asset.url != url {
        return Err(DomainError::Tool(
            "GitHub release changed during update verification; retry".into(),
        ));
    }
    let signature_asset = resolve_github_asset(
        &client,
        "amrpyt",
        "clipflow",
        ReleaseSelector::Latest,
        "ClipFlow.exe.sig",
    )
    .await
    .map_err(|e| DomainError::Tool(format!("Missing verified release signature: {e}")))?;
    let exe = std::env::current_exe().map_err(|e| DomainError::Tool(e.to_string()))?;
    if let Some(parent) = exe.parent() {
        let probe = parent.join(format!(
            ".clipflow-write-check-{}.tmp",
            uuid::Uuid::new_v4()
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
        {
            Ok(f) => {
                drop(f);
                let _ = std::fs::remove_file(&probe);
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(DomainError::Storage(format!(
                    "لا توجد صلاحية كتابة في مجلد البرنامج ({}) — حمّل المثبّت الجديد يدوياً من GitHub.",
                    parent.display()
                )));
            }
            Err(_) => {}
        }
    }
    let new_path = unique_new_exe_path(&exe);
    let old_path = old_exe_path(&exe);
    if old_path.exists() {
        return Err(DomainError::Storage(
            "previous update backup still exists; refusing to overwrite it".into(),
        ));
    }
    download_signed_release(
        &client,
        &trusted_key,
        &info.latest_version,
        &verified_asset,
        &signature_asset,
        &new_path,
    )
    .await?;
    // On Windows, a running .exe can be renamed while executing; the backup is
    // retained until the relaunched process has acquired the data-root lock.
    if let Err(error) = replace_binary_transactional(&exe, &new_path) {
        let _ = std::fs::remove_file(&new_path);
        return Err(error);
    }

    if let Err(error) = spawn_update_watchdog(&exe, &old_path, port, &info.latest_version) {
        // The current process is still alive. Restore the previous binary
        // atomically rather than exiting without a recovery supervisor.
        let failed = {
            let mut path = exe.as_os_str().to_os_string();
            path.push(format!(".{}.failed", uuid::Uuid::new_v4()));
            PathBuf::from(path)
        };
        #[cfg(windows)]
        let rollback_res = replace_file_atomic(&exe, &old_path, &failed);
        #[cfg(not(windows))]
        let rollback_res =
            replace_binary_transactional_with(&exe, &old_path, &failed, std::fs::rename)
                .map_err(|e| std::io::Error::other(e.to_string()));
        if let Err(rollback_err) = rollback_res {
            return Err(DomainError::Storage(format!(
                "watchdog could not start ({error}) and atomic rollback failed; previous executable is preserved at {}: {rollback_err}",
                old_path.display(),
            )));
        }
        let _ = std::fs::remove_file(&failed);
        return Err(error);
    }

    // The watchdog waits for the new app's health endpoint before deleting the
    // backup; if startup fails it restores the previous executable.
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        std::process::exit(0);
    });

    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        body::{Body, Bytes},
        routing::get,
    };
    use futures_util::{StreamExt, stream};
    use sha2::Digest;
    use std::{io, sync::Arc};

    #[test]
    fn published_binary_matches_pinned_key() {
        let key = trusted_release_key().unwrap();
        let Some(dir) = std::env::var_os("CLIPFLOW_VERIFY_RELEASE_DIR") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        let bytes = std::fs::read(dir.join("ClipFlow.exe")).unwrap();
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        let sig = std::fs::read(dir.join("ClipFlow.exe.sig")).unwrap();
        let url = format!(
            "https://github.com/amrpyt/clipflow/releases/download/v{APP_VERSION}/ClipFlow.exe"
        );
        verify_release_signature(&key, APP_VERSION, &url, &digest, &sig).unwrap();
        let mut changed = digest;
        changed[0] ^= 1;
        assert!(verify_release_signature(&key, APP_VERSION, &url, &changed, &sig).is_err());
    }

    #[test]
    fn publisher_signature_binds_version_url_digest_and_key() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let publisher = Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap();
        let other = Ed25519KeyPair::from_seed_unchecked(&[43; 32]).unwrap();
        let key: [u8; 32] = publisher.public_key().as_ref().try_into().unwrap();
        let wrong: [u8; 32] = other.public_key().as_ref().try_into().unwrap();
        let version = "2.4.0";
        let url = "https://github.com/amrpyt/clipflow/releases/download/v2.4.0/ClipFlow.exe";
        let digest = [7; 32];
        let signature = publisher.sign(&release_signature_message(version, url, &digest));
        let sig = signature.as_ref();
        assert!(verify_release_signature(&key, version, url, &digest, sig).is_ok());
        assert!(verify_release_signature(&wrong, version, url, &digest, sig).is_err());
        assert!(verify_release_signature(&key, "2.4.1", url, &digest, sig).is_err());
        assert!(
            verify_release_signature(
                &key,
                version,
                "https://example.invalid/ClipFlow.exe",
                &digest,
                sig
            )
            .is_err()
        );
        assert!(verify_release_signature(&key, version, url, &[8; 32], sig).is_err());
        assert!(verify_release_signature(&key, version, url, &digest, &sig[..63]).is_err());
    }

    // Opt-in: use the real isolated Windows executable, not the test runner as
    // a substitute. The same signed-download, ReplaceFileW and watchdog paths
    // used by production run against a loopback release fixture.
    #[cfg(windows)]
    #[tokio::test]
    async fn staged_signed_update_real_process_and_rollback() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        use std::{
            path::Path,
            process::{Command, Stdio},
            time::Duration,
        };
        let Some(candidate) = std::env::var_os("CLIPFLOW_UPDATE_TEST_EXE") else {
            return;
        };
        let candidate = PathBuf::from(candidate).canonicalize().unwrap();
        let staging = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../staging")
            .canonicalize()
            .unwrap();
        assert!(candidate.starts_with(&staging) && candidate.is_file());
        let previous = candidate.with_file_name("clipflow.pre-final.exe");
        assert!(previous.is_file());
        let temp = tempfile::Builder::new()
            .prefix("signed-update-real-")
            .tempdir_in(&staging)
            .unwrap();
        let root = temp.keep(); // retain evidence, including backups if an assertion fails
        let exe = root.join("clipflow.exe");
        let appdata = root.join("appdata");
        let scratch = root.join("tmp");
        std::fs::create_dir_all(&scratch).unwrap();
        std::fs::copy(&previous, &exe).unwrap();
        let tools = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../dist-portable/tools")
            .canonicalize()
            .unwrap();
        let path = std::env::join_paths(std::iter::once(tools).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )))
        .unwrap();
        let port = {
            let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            socket.local_addr().unwrap().port()
        };
        let base = format!("http://127.0.0.1:{port}");
        let health_url = format!("{base}/api/health");
        let shutdown_url = format!("{base}/api/app/shutdown");
        let configure = |command: &mut Command| {
            command
                .env("LOCALAPPDATA", &appdata)
                .env("TEMP", &scratch)
                .env("TMP", &scratch)
                .env("CLIPFLOW_PORT", port.to_string())
                .env("CLIPFLOW_NO_OPEN", "1")
                .env("PATH", &path)
                .current_dir(&root)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
        };
        // Only processes executing this unique owned copy can be cleaned up.
        struct TestProcesses(PathBuf);
        impl Drop for TestProcesses {
            fn drop(&mut self) {
                let path = self.0.to_string_lossy();
                let normal = path.strip_prefix(r"\\?\").unwrap_or(&path);
                let script = format!(
                    "Get-Process -Name clipflow -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq {} }} | Stop-Process -Force -ErrorAction SilentlyContinue",
                    powershell_literal(normal)
                );
                let _ = Command::new("powershell.exe")
                    .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                    .status();
            }
        }
        let _owned_processes = TestProcesses(exe.clone());
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let mut start = Command::new(&exe);
        configure(&mut start);
        let mut first = start.spawn().unwrap();
        let wait_health = |client: reqwest::Client, url: String, previous_pid: Option<u32>| async move {
            for _ in 0..180 {
                if let Ok(response) = client.get(&url).send().await
                    && let Ok(body) = response.json::<serde_json::Value>().await
                    && body["app"] == "clipflow"
                    && body["ok"] == true
                    && previous_pid.is_none_or(|old| {
                        body["pid"]
                            .as_u64()
                            .is_some_and(|pid| pid != u64::from(old))
                    })
                {
                    return body;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            panic!("real staged update health timeout")
        };
        let _ = wait_health(client.clone(), health_url.clone(), None).await;
        let publisher = Ed25519KeyPair::from_seed_unchecked(&[91; 32]).unwrap();
        let key: [u8; 32] = publisher.public_key().as_ref().try_into().unwrap();
        let good = std::fs::read(&candidate).unwrap();
        let mut broken = vec![0_u8; 1_000_000];
        broken[..2].copy_from_slice(b"MZ");
        let mut old_pid = first.id();
        for (index, bytes) in [good.clone(), broken].into_iter().enumerate() {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/clipflow.exe", listener.local_addr().unwrap());
            let digest: [u8; 32] = Sha256::digest(&bytes).into();
            let signature = publisher
                .sign(&release_signature_message(APP_VERSION, &url, &digest))
                .as_ref()
                .to_vec();
            let sig_digest: [u8; 32] = Sha256::digest(&signature).into();
            let data = Arc::new(bytes);
            let sig = Arc::new(signature);
            let app = Router::new()
                .route(
                    "/clipflow.exe",
                    get(move || {
                        let data = data.clone();
                        async move { Body::from(data.as_ref().clone()) }
                    }),
                )
                .route(
                    "/clipflow.exe.sig",
                    get(move || {
                        let sig = sig.clone();
                        async move { Body::from(sig.as_ref().clone()) }
                    }),
                );
            let server = tokio::spawn(async move {
                axum::serve(listener, app).await.unwrap();
            });
            let asset = VerifiedReleaseAsset {
                url: url.clone(),
                sha256: digest,
            };
            let sig_asset = VerifiedReleaseAsset {
                url: format!("{url}.sig"),
                sha256: sig_digest,
            };
            let new_path = unique_new_exe_path(&exe);
            assert!(
                download_signed_release(
                    &client,
                    &[17; 32],
                    APP_VERSION,
                    &asset,
                    &sig_asset,
                    &new_path
                )
                .await
                .is_err()
            );
            assert!(!new_path.exists());
            download_signed_release(&client, &key, APP_VERSION, &asset, &sig_asset, &new_path)
                .await
                .unwrap();
            let old = old_exe_path(&exe);
            let previous_hash: [u8; 32] = Sha256::digest(std::fs::read(&exe).unwrap()).into();
            replace_binary_transactional(&exe, &new_path).unwrap();
            assert_eq!(
                Sha256::digest(std::fs::read(&old).unwrap()).as_slice(),
                previous_hash
            );
            let script = root.join(format!("watchdog-{index}.ps1"));
            let failed = root.join(format!("failed-{index}.exe"));
            let body = build_update_watchdog_script(&WatchdogScriptArgs {
                exe: &exe,
                old: &old,
                failed: &failed,
                port,
                expected_version: Some(APP_VERSION),
                args: &[],
                pid_file: None,
                marker_file: None,
                script_file: &script,
                parent_pid: Some(old_pid),
                headless: true,
            });
            std::fs::write(&script, body).unwrap();
            let mut supervisor = Command::new("powershell.exe");
            configure(&mut supervisor);
            let mut supervisor = supervisor
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(&script)
                .spawn()
                .unwrap();
            assert!(
                client
                    .post(&shutdown_url)
                    .send()
                    .await
                    .unwrap()
                    .status()
                    .is_success()
            );
            let health = wait_health(client.clone(), health_url.clone(), Some(old_pid)).await;
            old_pid = health["pid"].as_u64().unwrap() as u32;
            for _ in 0..150 {
                if supervisor.try_wait().unwrap().is_some() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            assert!(supervisor.try_wait().unwrap().is_some_and(|s| s.success()));
            let actual: [u8; 32] = Sha256::digest(std::fs::read(&exe).unwrap()).into();
            assert_eq!(actual, if index == 0 { digest } else { previous_hash });
            assert!(!old.exists() && !failed.exists());
            println!(
                "staged signed update phase {index} PASS; real PID {old_pid}; artifact {}",
                root.display()
            );
            server.abort();
        }
        assert!(first.wait().unwrap().success());
        assert!(
            client
                .post(&shutdown_url)
                .send()
                .await
                .unwrap()
                .status()
                .is_success()
        );
        for _ in 0..100 {
            if client.get(&health_url).send().await.is_err() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn local_update_server(executable: Vec<u8>) -> (String, tokio::task::JoinHandle<()>) {
        let good = Arc::new(executable);
        let app = Router::new()
            .route(
                "/good",
                get({
                    let good = good.clone();
                    move || {
                        let good = good.clone();
                        async move { Body::from(good.as_ref().clone()) }
                    }
                }),
            )
            .route(
                "/disconnect",
                get(|| async {
                    let chunks = stream::iter(vec![
                        Ok::<_, io::Error>(Bytes::from_static(b"MZpartial")),
                        Err(io::Error::other("fixture disconnected")),
                    ]);
                    Body::from_stream(chunks)
                }),
            )
            .route(
                "/stall",
                get(|| async {
                    let chunks =
                        stream::once(async { Ok::<_, io::Error>(Bytes::from_static(b"MZfirst")) })
                            .chain(stream::once(async {
                                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                                Ok::<_, io::Error>(Bytes::from_static(b"second"))
                            }));
                    Body::from_stream(chunks)
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), task)
    }

    #[tokio::test]
    async fn isolated_update_download_hash_swap_and_rollback() {
        let executable_path = std::env::current_exe().unwrap();
        let executable = std::fs::read(&executable_path).unwrap();
        assert!(executable.len() > 1_000_000 && executable.starts_with(b"MZ"));
        let digest: [u8; 32] = Sha256::digest(&executable).into();
        let (base, server) = local_update_server(executable.clone()).await;
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(2))
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("ClipFlow.exe");
        let old_bytes = b"previous isolated executable".to_vec();
        std::fs::write(&target, &old_bytes).unwrap();
        let staged = unique_new_exe_path(&target);

        download_verified_asset(
            &client,
            &format!("{base}/good"),
            &digest,
            &staged,
            std::time::Duration::from_secs(1),
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read(&staged).unwrap(), executable);
        replace_binary_transactional(&target, &staged).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), executable);
        assert_eq!(std::fs::read(old_exe_path(&target)).unwrap(), old_bytes);

        let rollback_target = dir.path().join("Rollback.exe");
        let rollback_new = dir.path().join("Rollback.new");
        let rollback_old = old_exe_path(&rollback_target);
        let rollback_bytes = b"must be restored".to_vec();
        std::fs::write(&rollback_target, &rollback_bytes).unwrap();
        std::fs::write(&rollback_new, &executable).unwrap();
        let mut moves = 0;
        let failed = replace_binary_transactional_with(
            &rollback_target,
            &rollback_new,
            &rollback_old,
            |from, to| {
                moves += 1;
                if moves == 2 {
                    Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "injected activation failure",
                    ))
                } else {
                    std::fs::rename(from, to)
                }
            },
        );
        assert!(failed.is_err());
        assert_eq!(moves, 3, "rollback move must execute");
        assert_eq!(std::fs::read(&rollback_target).unwrap(), rollback_bytes);
        assert!(!rollback_old.exists());
        server.abort();
    }

    #[tokio::test]
    async fn isolated_update_rejects_bad_hash_disconnect_stall_and_preserves_collision() {
        let executable = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let digest: [u8; 32] = Sha256::digest(&executable).into();
        let (base, server) = local_update_server(executable).await;
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(2))
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();

        let bad_hash = dir.path().join("bad-hash.new");
        assert!(
            download_verified_asset(
                &client,
                &format!("{base}/good"),
                &[0; 32],
                &bad_hash,
                std::time::Duration::from_secs(1)
            )
            .await
            .is_err()
        );
        assert!(!bad_hash.exists());

        let disconnected = dir.path().join("disconnected.new");
        assert!(
            download_verified_asset(
                &client,
                &format!("{base}/disconnect"),
                &digest,
                &disconnected,
                std::time::Duration::from_secs(1)
            )
            .await
            .is_err()
        );
        assert!(!disconnected.exists());

        let stalled = dir.path().join("stalled.new");
        assert!(
            download_verified_asset(
                &client,
                &format!("{base}/stall"),
                &digest,
                &stalled,
                std::time::Duration::from_millis(40)
            )
            .await
            .is_err()
        );
        assert!(!stalled.exists());

        let collision = dir.path().join("pre-existing.new");
        let protected = b"not ours; must survive".to_vec();
        std::fs::write(&collision, &protected).unwrap();
        assert!(
            download_verified_asset(
                &client,
                &format!("{base}/good"),
                &digest,
                &collision,
                std::time::Duration::from_secs(1)
            )
            .await
            .is_err()
        );
        assert_eq!(std::fs::read(&collision).unwrap(), protected);
        server.abort();
    }

    #[tokio::test]
    async fn watchdog_child_server() {
        let Some(port) = std::env::var("CLIPFLOW_WATCHDOG_PORT")
            .ok()
            .and_then(|value| value.parse::<u16>().ok())
        else {
            return;
        };
        let Some(marker) = std::env::var_os("CLIPFLOW_WATCHDOG_MARKER").map(PathBuf::from) else {
            return;
        };
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .unwrap();
        std::fs::write(marker, std::process::id().to_string()).unwrap();
        let until = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
        while tokio::time::Instant::now() < until {
            if let Ok(Ok((mut socket, _))) =
                tokio::time::timeout(std::time::Duration::from_secs(2), listener.accept()).await
            {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let mut request = [0_u8; 1024];
                let _ = socket.read(&mut request).await;
                let body = format!(
                    r#"{{"ok":true,"app":"clipflow","pid":{},"version":"test-version"}}"#,
                    std::process::id()
                );
                let headers = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(headers.as_bytes()).await;
                let _ = socket.write_all(body.as_bytes()).await;
            }
        }
    }

    #[test]
    fn watchdog_script_preserves_headless_flag_only_when_requested() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("ClipFlow.exe");
        let old = dir.path().join("ClipFlow.exe.old");
        let failed = dir.path().join("ClipFlow.exe.failed");
        let script = dir.path().join("w.ps1");
        let desktop_body = build_update_watchdog_script(&WatchdogScriptArgs {
            exe: &exe,
            old: &old,
            failed: &failed,
            port: 3845,
            expected_version: Some("3.0.0"),
            args: &[],
            pid_file: None,
            marker_file: None,
            script_file: &script,
            parent_pid: None,
            headless: false,
        });
        assert!(!desktop_body.contains("CLIPFLOW_NO_OPEN = '1'"));
        assert!(desktop_body.contains("Remove-Item Env:CLIPFLOW_NO_OPEN"));
        let headless_body = build_update_watchdog_script(&WatchdogScriptArgs {
            exe: &exe,
            old: &old,
            failed: &failed,
            port: 3845,
            expected_version: Some("3.0.0"),
            args: &[],
            pid_file: None,
            marker_file: None,
            script_file: &script,
            parent_pid: None,
            headless: true,
        });
        assert!(headless_body.contains("CLIPFLOW_NO_OPEN = '1'"));
    }

    #[test]
    fn watchdog_child_exit() {}

    #[test]
    fn isolated_update_watchdog_keeps_new_binary_on_health_and_rolls_back_on_failure() {
        use std::{
            process::{Child, Command, Stdio},
            time::Instant,
        };

        fn free_port() -> u16 {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        }
        struct TestWatchdog<'a> {
            target: &'a std::path::Path,
            old: &'a std::path::Path,
            port: u16,
            expected_version: Option<&'a str>,
            args: &'a [String],
            pid_file: &'a std::path::Path,
            marker: Option<&'a std::path::Path>,
            script: &'a std::path::Path,
            failed: &'a std::path::Path,
        }
        fn start_watchdog(config: TestWatchdog<'_>) -> Child {
            let body = build_update_watchdog_script(&WatchdogScriptArgs {
                exe: config.target,
                old: config.old,
                failed: config.failed,
                port: config.port,
                expected_version: config.expected_version,
                args: config.args,
                pid_file: Some(config.pid_file),
                marker_file: config.marker,
                script_file: config.script,
                parent_pid: None,
                headless: true,
            });
            std::fs::write(config.script, body).unwrap();
            Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(config.script)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("PowerShell watchdog")
        }
        fn wait_until(mut condition: impl FnMut() -> bool, timeout: std::time::Duration) {
            let until = Instant::now() + timeout;
            while Instant::now() < until {
                if condition() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            assert!(condition(), "watchdog condition timed out");
        }
        fn kill_child(pid_file: &std::path::Path) {
            if let Ok(pid) = std::fs::read_to_string(pid_file) {
                let _ = Command::new("taskkill")
                    .args(["/PID", pid.trim(), "/T", "/F"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }

        let runner = std::env::current_exe().unwrap();
        let runner_bytes = std::fs::read(&runner).unwrap();
        let dir = tempfile::tempdir().unwrap();

        // Healthy new process: only then may the backup be deleted.
        let target = dir.path().join("ClipFlow-healthy.exe");
        let old = old_exe_path(&target);
        let failed = dir.path().join("healthy.failed");
        let script = dir.path().join("healthy.ps1");
        let pid_file = dir.path().join("healthy.pid");
        let marker = dir.path().join("healthy.ready");
        std::fs::write(&target, &runner_bytes).unwrap();
        std::fs::write(&old, b"previous verified binary").unwrap();
        let port = free_port();
        let args = vec![
            "--exact".into(),
            "adapters::self_update::tests::watchdog_child_server".into(),
            "--nocapture".into(),
        ];
        let mut watcher = start_watchdog(TestWatchdog {
            target: &target,
            old: &old,
            port,
            args: &args,
            pid_file: &pid_file,
            expected_version: Some("test-version"),
            marker: Some(&marker),
            script: &script,
            failed: &failed,
        });
        wait_until(
            || marker.exists() && !old.exists(),
            std::time::Duration::from_secs(30),
        );
        assert_eq!(std::fs::read(&target).unwrap(), runner_bytes);
        kill_child(&marker);
        let _ = watcher.wait();

        // Failed startup: the watchdog must atomically restore the backup.
        let target = dir.path().join("ClipFlow-failed.exe");
        let old = old_exe_path(&target);
        let failed = dir.path().join("failed.failed");
        let script = dir.path().join("failed.ps1");
        let pid_file = dir.path().join("failed.pid");
        let old_bytes = b"previous working executable".to_vec();
        std::fs::write(&target, &runner_bytes).unwrap();
        std::fs::write(&old, &old_bytes).unwrap();
        let args = vec![
            "--exact".into(),
            "adapters::self_update::tests::watchdog_child_exit".into(),
            "--nocapture".into(),
        ];
        let mut watcher = start_watchdog(TestWatchdog {
            target: &target,
            old: &old,
            port: free_port(),
            args: &args,
            pid_file: &pid_file,
            expected_version: Some("test-version"),
            marker: None,
            script: &script,
            failed: &failed,
        });
        wait_until(
            || std::fs::read(&target).ok().as_deref() == Some(old_bytes.as_slice()),
            std::time::Duration::from_secs(30),
        );
        assert!(!old.exists());
        assert!(!failed.exists());
        let _ = watcher.wait();
    }
}
