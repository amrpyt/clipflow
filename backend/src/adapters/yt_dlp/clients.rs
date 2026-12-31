//! Player clients to try, and the short-lived extraction cache.

use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::Duration;

use crate::adapters::tool_locator::managed_tools_dir;

/// YouTube player clients tried automatically if default client hits bot-check / 403 / empty formats.
/// `web_embedded` (with Deno JS runtime) is tried first because YouTube's 2026 anti-bot checks allow it
/// even on VPN/datacenter IPs where `default`, `tv_simply`, and `mweb` require sign-in.
const BOT_FALLBACK_CLIENTS: &[&str] = &[
    "web_embedded",
    "mweb",
    "tv_simply",
    "web_safari",
    "android_vr",
];

pub(super) fn build_yt_attempts(
    cookies: Option<&str>,
) -> Vec<(Option<&str>, Option<&'static str>)> {
    let mut attempts: Vec<(Option<&str>, Option<&'static str>)> = vec![(cookies, None)];
    if cookies.is_some() {
        attempts.push((None, None));
    }
    for &client in BOT_FALLBACK_CLIENTS {
        attempts.push((cookies, Some(client)));
        if cookies.is_some() && matches!(client, "web_embedded" | "mweb") {
            attempts.push((None, Some(client)));
        }
    }
    attempts
}

/// Player client (`None` = yt-dlp's default) of the last successful lookup. Kept on disk
/// so the first lookup after a restart skips the rejected clients too.
static LAST_GOOD: LazyLock<Mutex<Option<Option<&'static str>>>> = LazyLock::new(|| {
    let saved = std::fs::read_to_string(last_good_file()).ok();
    Mutex::new(saved.and_then(|name| parse_client(&name)))
});

fn last_good_file() -> PathBuf {
    managed_tools_dir().with_file_name("yt-client.txt")
}

/// Only names we still try are accepted.
fn parse_client(name: &str) -> Option<Option<&'static str>> {
    let name = name.trim();
    if name == "default" {
        return Some(None);
    }
    let known = BOT_FALLBACK_CLIENTS.iter().find(|c| **c == name);
    known.map(|c| Some(*c))
}

pub(super) fn remember_client(client: Option<&'static str>) {
    let mut last = LAST_GOOD.lock().unwrap_or_else(PoisonError::into_inner);
    if *last != Some(client) {
        *last = Some(client);
        // Losing this only costs time on the next start.
        let _ = std::fs::write(last_good_file(), client.unwrap_or("default"));
    }
}

pub(super) fn is_last_good(client: Option<&'static str>) -> bool {
    *LAST_GOOD.lock().unwrap_or_else(PoisonError::into_inner) == Some(client)
}

/// Like [`build_yt_attempts`], starting with what worked last time instead of failing
/// our way to it (each rejected attempt costs seconds).
pub(super) fn attempts_best_first(
    cookies: Option<&str>,
) -> Vec<(Option<&str>, Option<&'static str>)> {
    let mut attempts = build_yt_attempts(cookies);
    attempts.sort_by_key(|(_, client)| !is_last_good(*client));
    attempts
}

#[derive(Clone, Debug)]
pub(super) struct CachedExtract {
    pub(super) cached_at: std::time::Instant,
    pub(super) caption_candidates: Vec<(String, String)>,
    pub(super) waveform_stream_url: Option<String>,
}

static EXTRACT_CACHE: std::sync::OnceLock<
    std::sync::Mutex<std::collections::HashMap<String, CachedExtract>>,
> = std::sync::OnceLock::new();

pub(super) fn cache_extract(
    url: &str,
    caption_candidates: Vec<(String, String)>,
    waveform_stream_url: Option<String>,
) {
    let map = EXTRACT_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        let now = std::time::Instant::now();
        guard.retain(|_, v| now.duration_since(v.cached_at) < Duration::from_secs(300));
        if guard.len() >= 16
            && let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, v)| v.cached_at)
                .map(|(k, _)| k.clone())
        {
            guard.remove(&oldest_key);
        }
        guard.insert(
            url.trim().to_string(),
            CachedExtract {
                cached_at: now,
                caption_candidates,
                waveform_stream_url,
            },
        );
    }
}

pub(super) fn get_cached_extract(url: &str) -> Option<CachedExtract> {
    let map = EXTRACT_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    let guard = map.lock().ok()?;
    let entry = guard.get(url.trim())?;
    if entry.cached_at.elapsed() < Duration::from_secs(300) {
        Some(entry.clone())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::parse_client;

    #[test]
    fn saved_client_is_restored_only_if_still_known() {
        assert_eq!(parse_client("default\n"), Some(None));
        assert_eq!(parse_client("web_embedded"), Some(Some("web_embedded")));
        assert_eq!(parse_client("retired_client"), None);
    }
}
