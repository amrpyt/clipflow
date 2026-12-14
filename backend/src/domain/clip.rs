//! Transcript models, bulk timestamp parser, and manual ChatGPT/Gemini prompt builders.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedClipRange {
    pub url: Option<String>,
    pub title: String,
    pub start_sec: f64,
    pub end_sec: f64,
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

/// Extract multiple clip ranges and/or standalone YouTube URLs from pasted text.
///
/// Accepts formats such as:
/// - `10:15 - 30:22 | مكالمة مثيرة`
/// - `https://youtu.be/abc123 10:15 - 30:22 | عنوان الكليب`
/// - `https://www.youtube.com/watch?v=abc123 | عنوان الفيديو` (full video: `start_sec=0, end_sec=0`)
/// - `https://youtu.be/abc123` (full video)
pub fn parse_bulk_timestamps(input: &str) -> Vec<ParsedClipRange> {
    static TS_RE: OnceLock<Regex> = OnceLock::new();
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    let ts_re = TS_RE.get_or_init(|| {
        Regex::new(r"(\d{1,2}:\d{2}(?::\d{2})?)\s*(?:-|–|—|→|->|to|إلى|الى|ل)\s*(\d{1,2}:\d{2}(?::\d{2})?)")
            .expect("valid timestamp regex")
    });
    let url_re = URL_RE.get_or_init(|| Regex::new(r"https?://[^\s|]+").expect("valid url regex"));

    let mut out = Vec::new();
    for (idx, line) in input.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let url_match = url_re.find(trimmed);
        let url = url_match.map(|m| m.as_str().trim_end_matches([',', ')', ']']).to_string());
        let without_url = match url_match {
            Some(m) => format!("{} {}", &trimmed[..m.start()], &trimmed[m.end()..]),
            None => trimmed.to_string(),
        };

        if let Some(caps) = ts_re.captures(&without_url)
            && let (Some(a), Some(b)) = (caps.get(1), caps.get(2))
            && let (Some(start_sec), Some(end_sec)) =
                (parse_timestamp(a.as_str()), parse_timestamp(b.as_str()))
            && end_sec > start_sec
        {
            let remainder = without_url[b.end()..]
                .trim()
                .trim_start_matches(['|', '-', '–', ':', ']', ')'])
                .trim();
            let title = if remainder.is_empty() {
                format!(
                    "Clip {} ({} - {})",
                    idx + 1,
                    fmt_time(start_sec),
                    fmt_time(end_sec)
                )
            } else {
                remainder.chars().take(90).collect()
            };
            out.push(ParsedClipRange {
                url,
                title,
                start_sec,
                end_sec,
            });
        } else if let Some(u) = url {
            let remainder = without_url
                .trim()
                .trim_start_matches(['|', '-', '–', ':', ']', ')'])
                .trim();
            let title = if remainder.is_empty() {
                format!("Video {}", idx + 1)
            } else {
                remainder.chars().take(90).collect()
            };
            out.push(ParsedClipRange {
                url: Some(u),
                title,
                start_sec: 0.0,
                end_sec: 0.0,
            });
        }
    }
    out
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

/// Build a ready-to-paste Senior YouTube Strategist prompt for discovering viral clips.
pub fn build_clip_finder_prompt(
    video_title: &str,
    goal: &str,
    segments: &[TranscriptSegment],
) -> String {
    let transcript = format_transcript_text(segments);
    format!(
        "أنت خبير Senior YouTube Strategist ومتخصص في قنوات الكليبنج والانتشار (Retention & CTR).\n\
        الفيديو الأصلي: \"{video_title}\"\n\
        نوع المقاطع المطلوبة: {goal}\n\n\
        المطلوب منك:\n\
        1. استخرج كل المقاطع المطابقة لطلبي من الترانسكريبت بالأسفل.\n\
        2. رتّبهم من الأقوى للأضعف حسب توقعك للمشاهدات والـ Retention وقوة الهوك (Hook).\n\
        3. اكتب كل مقطع في سطر بهذا الشكل الدقيق عشان أقدر أنسخه مباشرة للبرنامج:\n\
        MM:SS - MM:SS | عنوان مقترح جذاب\n\
        (أو HH:MM:SS - HH:MM:SS | عنوان مقترح جذاب)\n\
        وبعد القائمة اكتبلي سبب اختيارك لأقوى 3 مقاطع.\n\n\
        --- الترانسكريبت بالتوقيت ---\n\
        {transcript}"
    )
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
