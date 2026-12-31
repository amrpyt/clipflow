//! Never let yt-dlp rewrite the user's cookies file.

use std::path::Path;

/// Per-invocation temporary copy of `cookies.txt`.
///
/// `yt-dlp` writes back to `--cookies` on exit; without an isolated copy per process, parallel
/// downloads race on the file and YouTube cookie rotation truncates the user's saved `cookies.txt`.
pub(super) struct ScopedCookies {
    pub(super) path_str: String,
    pub(super) _temp: Option<tempfile::TempPath>,
}

impl std::ops::Deref for ScopedCookies {
    type Target = str;
    fn deref(&self) -> &str {
        &self.path_str
    }
}

fn clone_cookies_isolated(source: &Path) -> ScopedCookies {
    if let Ok(temp) = crate::adapters::workspace::managed_temp_path(".tmp-cookies-", ".txt")
        && std::fs::copy(source, &temp).is_ok()
    {
        let path_str = crate::adapters::tool_locator::ffmpeg_friendly_path(&temp)
            .to_string_lossy()
            .into_owned();
        return ScopedCookies {
            path_str,
            _temp: Some(temp),
        };
    }
    ScopedCookies {
        path_str: source.to_string_lossy().into_owned(),
        _temp: None,
    }
}

pub(super) fn effective_cookies(configured: Option<&str>) -> Option<ScopedCookies> {
    if let Some(c) = configured
        .map(str::trim)
        .filter(|s| !s.is_empty() && Path::new(s).is_file())
    {
        return Some(clone_cookies_isolated(Path::new(c)));
    }
    // Portable fallback: check `cookies.txt` next to `clipflow.exe`.
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let beside = dir.join("cookies.txt");
        if beside.is_file() {
            return Some(clone_cookies_isolated(&beside));
        }
    }
    None
}
