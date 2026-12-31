//! Tests.

use super::args::build_hls_mux_command;
use super::clients::build_yt_attempts;
use super::errors::is_transient_network_error;
use super::metadata::parse_yt_metadata_value;
use super::metadata::pick_preview_stream_url;
use super::transcript::pick_best_caption_urls;
use super::waveform::pick_lowest_audio_stream_url;
use super::waveform::sample_hls_segments;
use crate::adapters::tool_locator::ffmpeg_friendly_path;
use crate::domain::clip::VideoMetadata;
use crate::domain::error::AppResult;
use crate::domain::error::DomainError;
use std::path::Path;
use std::path::PathBuf;

#[cfg(test)]
fn parse_yt_metadata(url: &str, bytes: &[u8]) -> AppResult<VideoMetadata> {
    let v: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| DomainError::Tool(format!("invalid yt-dlp JSON: {e}")))?;
    Ok(parse_yt_metadata_value(url, &v))
}

#[cfg(test)]
mod hls_mux_tests {
    use super::*;

    #[test]
    fn regression_hls_mux_command_strips_windows_verbatim_paths_and_has_no_itsoffset() {
        let cmd = build_hls_mux_command(
            Path::new("ffmpeg.exe"),
            Path::new(r"\\?\D:\clipflow\work\v\video.m3u8"),
            Some(Path::new(r"\\?\D:\clipflow\work\a\audio.m3u8")),
            Path::new(r"\\?\D:\clipflow\work\media.mp4"),
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.iter().any(|a| a == r"D:\clipflow\work\v\video.m3u8"));
        assert!(args.iter().any(|a| a == r"D:\clipflow\work\a\audio.m3u8"));
        assert!(args.iter().any(|a| a == r"D:\clipflow\work\media.mp4"));
        assert!(
            !args.iter().any(|a| a.starts_with(r"\\?\")),
            "verbatim path leaked into ffmpeg args: {args:?}"
        );
        assert!(
            !args.iter().any(|a| a == "-itsoffset"),
            "unexpected -itsoffset in HLS mux args: {args:?}"
        );
        assert_eq!(
            ffmpeg_friendly_path(Path::new(r"\\?\UNC\server\share\v.m3u8")),
            PathBuf::from(r"\\server\share\v.m3u8")
        );
    }
}

#[test]
fn preview_stream_prefers_clear_bounded_mp4() {
    let formats = [144, 360, 720, 1080].map(|h| {
        serde_json::json!({
            "height":h,"ext":"mp4","protocol":"https","vcodec":"avc1","url":h.to_string()
        })
    });
    assert_eq!(
        pick_preview_stream_url(&serde_json::json!({"formats":formats})).as_deref(),
        Some("720")
    );
}

#[test]
fn timeline_metadata_never_fabricates_one_second() {
    let parse = |s: &str| {
        parse_yt_metadata("https://www.youtube.com/watch?v=WWhZHBF8hJw", s.as_bytes()).unwrap()
    };
    assert_eq!(parse(r#"{"duration":0.75}"#).duration_sec, 0.75);
    assert_eq!(parse(r#"{"duration":null}"#).duration_sec, 0.0);
    assert_eq!(
        parse(r#"{"live_status":"was_live","duration":11759}"#).duration_sec,
        11759.0
    );
}

#[test]
fn transient_network_detector_catches_dns_and_transport_blips() {
    assert!(is_transient_network_error(
        "ERROR: [youtube] bJl5L8LqPlc: Unable to download API page: Failed to resolve 'www.youtube.com' ([Errno 11001] getaddrinfo failed)"
    ));
    assert!(is_transient_network_error(
        "HTTP Error 503: Service Unavailable"
    ));
    assert!(!is_transient_network_error(
        "ERROR: [youtube] abc: Private video"
    ));
}

#[test]
fn yt_fallback_clients_include_cookieless_web_embedded_and_exclude_dead_tv_embedded() {
    let attempts = build_yt_attempts(Some("cookies.txt"));
    assert!(attempts.iter().all(|(_, c)| *c != Some("tv_embedded")));
    assert!(attempts.contains(&(Some("cookies.txt"), Some("web_embedded"))));
    assert!(attempts.contains(&(None, Some("web_embedded"))));
}

#[test]
fn caption_and_waveform_selectors_handle_sabr_hls_and_ar_orig_priority() {
    let v = serde_json::json!({
        "subtitles": {
            "live_chat": [{ "ext": "json", "url": "https://yt/chat" }]
        },
        "automatic_captions": {
            "en": [{ "ext": "json3", "url": "https://yt/en.json3" }],
            "ar-orig": [
                { "ext": "vtt", "url": "https://yt/ar.vtt" },
                { "ext": "json3", "url": "https://yt/ar.json3" }
            ],
            "ar": [{ "ext": "json3", "url": "https://yt/ar-dup.json3" }]
        },
        "formats": [
            { "format_id": "95", "ext": "mp4", "protocol": "m3u8_native", "vcodec": "avc1", "acodec": "mp4a", "tbr": 2500.0, "url": "https://yt/95.m3u8" },
            { "format_id": "91", "ext": "mp4", "protocol": "m3u8_native", "vcodec": "avc1", "acodec": "mp4a", "tbr": 152.8, "url": "https://yt/91.m3u8" }
        ]
    });
    let caps = pick_best_caption_urls(&v);
    assert_eq!(caps[0], ("json3".into(), "https://yt/ar.json3".into()));
    assert!(!caps.iter().any(|(_, u)| u.contains("chat")));
    assert_eq!(
        pick_lowest_audio_stream_url(&v).as_deref(),
        Some("https://yt/91.m3u8")
    );
}

#[test]
fn hls_waveform_sampler_bounds_long_live_playlists_and_marks_discontinuities() {
    let segs: Vec<crate::adapters::hls::HlsSegment> = (0..2000)
        .map(|i| crate::adapters::hls::HlsSegment {
            sequence: i,
            url: format!("https://yt/seg-{i}.ts"),
            start_us: (i as i64) * 5_000_000,
            duration_us: 5_000_000,
            discontinuity_before: false,
            discontinuity_sequence: 0,
        })
        .collect();
    let sampled = sample_hls_segments(&segs, 60);
    assert_eq!(sampled.len(), 60);
    assert_eq!(sampled.first().unwrap().sequence, 0);
    assert_eq!(sampled.last().unwrap().sequence, 1999);
    assert!(!sampled[0].discontinuity_before);
    assert!(sampled[1].discontinuity_before);
}
