//! Read yt-dlp's JSON: video metadata and which stream to preview.

use super::transcript::pick_best_caption_urls;
use super::waveform::pick_lowest_audio_stream_url;
use crate::domain::clip::VideoMetadata;
use crate::domain::error::AppResult;
use crate::domain::error::DomainError;

pub(super) struct ParsedYtExtract {
    pub(super) meta: VideoMetadata,
    pub(super) captions: Vec<(String, String)>,
    pub(super) wave_url: Option<String>,
}

pub(super) fn parse_yt_extract(url: &str, bytes: &[u8]) -> AppResult<ParsedYtExtract> {
    let v: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|e| DomainError::Tool(format!("invalid yt-dlp JSON: {e}")))?;
    let meta = parse_yt_metadata_value(url, &v);
    let captions = pick_best_caption_urls(&v);
    let wave_url = pick_lowest_audio_stream_url(&v);
    Ok(ParsedYtExtract {
        meta,
        captions,
        wave_url,
    })
}

pub(super) fn parse_yt_metadata_value(url: &str, v: &serde_json::Value) -> VideoMetadata {
    let video_id = v["id"].as_str().unwrap_or("").to_string();
    let title = v["title"].as_str().unwrap_or("YouTube Video").to_string();
    let channel = v["channel"]
        .as_str()
        .or_else(|| v["uploader"].as_str())
        .unwrap_or("")
        .to_string();
    let duration_sec = v["duration"].as_f64().unwrap_or_default().max(0.0);
    let thumbnail_url = v["thumbnail"].as_str().map(str::to_string);
    let stream_url = pick_preview_stream_url(v);
    VideoMetadata {
        url: url.to_string(),
        video_id,
        title,
        channel,
        duration_sec,
        is_live: v["is_live"] == true || v["live_status"] == "is_live",
        thumbnail_url,
        stream_url,
    }
}

pub(super) fn pick_preview_stream_url(v: &serde_json::Value) -> Option<String> {
    let formats = v["formats"].as_array()?;
    let mut best: Option<(i64, String)> = None;
    for f in formats {
        if f["vcodec"].as_str().unwrap_or("none") == "none" {
            continue;
        }
        let ext = f["ext"].as_str().unwrap_or("");
        let h = f["height"].as_i64().unwrap_or(9999);
        let proto = f["protocol"].as_str().unwrap_or("");
        if !matches!(proto, "https" | "http") {
            continue;
        }
        let Some(u) = f["url"].as_str() else { continue };
        // Prefer a clear still without fetching a 4K stream when 720p is available.
        let score = if (1..=720).contains(&h) {
            h * 2 + i64::from(ext == "mp4")
        } else {
            -h.max(0)
        };
        if best.as_ref().is_none_or(|(bs, _)| score > *bs) {
            best = Some((score, u.to_string()));
        }
    }
    best.map(|(_, u)| u)
}
