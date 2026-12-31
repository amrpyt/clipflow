//! Classify yt-dlp failures.

pub fn is_bot_or_format_error(stderr: &str) -> bool {
    let low = stderr.to_lowercase();
    low.contains("sign in to confirm")
        || low.contains("not a bot")
        || low.contains("http error 403")
        || low.contains("requested format is not available")
        || low.contains("only images are available")
        || low.contains("ffmpeg exited with code")
        || low.contains("cookies")
}

/// Detect transient DNS / Wi-Fi / TLS / rate-limit errors where retrying after a short backoff succeeds.
pub fn is_transient_network_error(stderr: &str) -> bool {
    let low = stderr.to_lowercase();
    low.contains("getaddrinfo failed")
        || low.contains("failed to resolve")
        || low.contains("temporary failure in name resolution")
        || low.contains("name or service not known")
        || low.contains("transporterror")
        || low.contains("connection reset")
        || low.contains("connection aborted")
        || low.contains("connection refused")
        || low.contains("remote end closed")
        || low.contains("timed out")
        || low.contains("timeout")
        || low.contains("ssl")
        || low.contains("http error 429")
        || low.contains("http error 502")
        || low.contains("http error 503")
        || low.contains("http error 504")
        || low.contains("unable to download api page")
        || low.contains("unable to download webpage")
        || low.contains("network is unreachable")
}
