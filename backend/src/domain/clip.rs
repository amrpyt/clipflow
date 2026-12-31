//! Transcript models, bulk timestamp parser, and manual ChatGPT/Gemini prompt builders.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QualityPreset {
    #[default]
    Mp41080,
    Mp4720,
    Mp4480,
    Best,
}

impl QualityPreset {
    /// Strict HLS-only format selector used by our parallel segment downloader so `yt-dlp -g`
    /// never returns non-HLS HTTPS URLs prematurely before trying HLS-capable YouTube clients.
    pub fn hls_format_arg(self) -> &'static str {
        match self {
            Self::Mp41080 => {
                "bv*[height<=1080][vcodec^=avc][protocol^=m3u8]+ba[protocol^=m3u8]/bv*[height<=1080][protocol^=m3u8]+ba[protocol^=m3u8]/b[height<=1080][protocol^=m3u8]"
            }
            Self::Mp4720 => {
                "bv*[height<=720][vcodec^=avc][protocol^=m3u8]+ba[protocol^=m3u8]/bv*[height<=720][protocol^=m3u8]+ba[protocol^=m3u8]/b[height<=720][protocol^=m3u8]"
            }
            Self::Mp4480 => {
                "bv*[height<=480][vcodec^=avc][protocol^=m3u8]+ba[protocol^=m3u8]/bv*[height<=480][protocol^=m3u8]+ba[protocol^=m3u8]/b[height<=480][protocol^=m3u8]"
            }
            Self::Best => {
                "bv*[vcodec^=avc][protocol^=m3u8]+ba[protocol^=m3u8]/bv*[protocol^=m3u8]+ba[protocol^=m3u8]/b[protocol^=m3u8]"
            }
        }
    }

    /// Format selector preferring muxed or dual-stream HLS (`m3u8`) first so our parallel segment
    /// downloader runs at 10x–20x+ speed instead of YouTube-throttled single-connection HTTPS (~1x).
    pub fn format_arg(self) -> &'static str {
        match self {
            Self::Mp41080 => {
                "bv*[height<=1080][vcodec^=avc][protocol^=m3u8]+ba[protocol^=m3u8]/bv*[height<=1080][protocol^=m3u8]+ba[protocol^=m3u8]/b[height<=1080][protocol^=m3u8]/bv*[height<=1080][ext=mp4]+ba[ext=m4a]/bv*[height<=1080]+ba/b[height<=1080]/b"
            }
            Self::Mp4720 => {
                "bv*[height<=720][vcodec^=avc][protocol^=m3u8]+ba[protocol^=m3u8]/bv*[height<=720][protocol^=m3u8]+ba[protocol^=m3u8]/b[height<=720][protocol^=m3u8]/bv*[height<=720][ext=mp4]+ba[ext=m4a]/bv*[height<=720]+ba/b[height<=720]/b"
            }
            Self::Mp4480 => {
                "bv*[height<=480][vcodec^=avc][protocol^=m3u8]+ba[protocol^=m3u8]/bv*[height<=480][protocol^=m3u8]+ba[protocol^=m3u8]/b[height<=480][protocol^=m3u8]/bv*[height<=480][ext=mp4]+ba[ext=m4a]/bv*[height<=480]+ba/b[height<=480]/b"
            }
            Self::Best => {
                "bv*[vcodec^=avc][protocol^=m3u8]+ba[protocol^=m3u8]/bv*[protocol^=m3u8]+ba[protocol^=m3u8]/b[protocol^=m3u8]/bv*+ba/b"
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptSegment {
    pub start_sec: f64,
    pub end_sec: f64,
    pub text: String,
    /// Per-word start times, when the captions carry them (YouTube auto captions).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<TranscriptWord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptWord {
    pub start_sec: f64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoMetadata {
    pub url: String,
    pub video_id: String,
    pub title: String,
    pub channel: String,
    pub duration_sec: f64,
    #[serde(default)]
    pub is_live: bool,
    pub thumbnail_url: Option<String>,
    pub stream_url: Option<String>,
}

/// Format seconds into `HH:MM:SS` or `MM:SS`.
pub fn fmt_time(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

/// Parse `MM:SS` or `HH:MM:SS` into seconds.
pub fn parse_timestamp(raw: &str) -> Option<f64> {
    let parts: Vec<&str> = raw.trim().split(':').collect();
    match parts.as_slice() {
        [m, s] => {
            let mm = m.parse::<f64>().ok()?;
            let ss = s.parse::<f64>().ok()?;
            (mm >= 0.0 && ss >= 0.0).then_some(mm * 60.0 + ss)
        }
        [h, m, s] => {
            let hh = h.parse::<f64>().ok()?;
            let mm = m.parse::<f64>().ok()?;
            let ss = s.parse::<f64>().ok()?;
            (hh >= 0.0 && mm >= 0.0 && ss >= 0.0).then_some(hh * 3600.0 + mm * 60.0 + ss)
        }
        _ => None,
    }
}

/// Format transcript segments cleanly for pasting into ChatGPT / Gemini.
pub fn format_transcript_text(segments: &[TranscriptSegment]) -> String {
    let mut buf = String::with_capacity(segments.len() * 48);
    for seg in segments {
        buf.push('[');
        buf.push_str(&fmt_time(seg.start_sec));
        buf.push_str("] ");
        buf.push_str(seg.text.trim());
        buf.push('\n');
    }
    buf
}

/// Build a ready-to-paste SEO + A/B Testing Titles & Thumbnail Prompts template for ChatGPT / Gemini.
pub fn build_seo_ab_prompt(clip_title: &str, clip_transcript: &str) -> String {
    format!(
        "أنت خبير Senior YouTube SEO و A/B Testing للصور المصغرة والعناوين.\n\
        اسم الكليب المبدئي: \"{clip_title}\"\n\n\
        بناءً على محتوى المقطع بالأسفل، جهّزلي الآتي بالـ Best Practices لليوتيوب:\n\
        1. أقوى 3 عناوين مختلفة (لعمل A/B Testing) بتشد الانتباه بدون Clickbait مضلل.\n\
        2. 3 برومبتس احترافية جاهزة لتوليد الصور المصغرة (Thumbnails Prompts بالإنجليزي لمولدات الصور) متناسقة مع كل عنوان من الـ 3.\n\
        3. وصف (Description) احترافي متوافق مع SEO شامل هوك قوي وCTA.\n\
        4. قائمة Tags مفصولة بفواصل (أقوى 15 تاج).\n\n\
        --- نص المقطع ---\n\
        {clip_transcript}"
    )
}
