//! Player clients to try, and the short-lived extraction cache.

use std::time::Duration;

/// YouTube player clients tried automatically if default client hits bot-check / 403 / empty formats.
/// `web_embedded` (with a JS runtime) is tried first because YouTube's 2026 anti-bot checks allow it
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
