//! Transcript models, bulk timestamp parser, and manual ChatGPT/Gemini prompt builders.

use crate::domain::hook_intro::HookMoment;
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedClipRange {
    pub url: Option<String>,
    pub title: String,
    pub start_sec: f64,
    pub end_sec: f64,
    #[serde(default)]
    pub hooks: Vec<HookMoment>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PromptVideoFormat {
    #[default]
    Long,
    Shorts,
    Mixed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipPromptOptions {
    #[serde(default)]
    pub video_format: PromptVideoFormat,
    #[serde(default)]
    pub duration_hint: String,
    #[serde(default = "default_clip_count")]
    pub clip_count: usize,
    #[serde(default = "default_true")]
    pub include_hooks: bool,
    #[serde(default = "default_hook_count_per_clip")]
    pub hook_count_per_clip: usize,
    #[serde(default = "default_true")]
    pub include_seo: bool,
    #[serde(default)]
    pub extra_notes: String,
}

fn default_clip_count() -> usize {
    5
}
fn default_true() -> bool {
    true
}
fn default_hook_count_per_clip() -> usize {
    3
}

impl Default for ClipPromptOptions {
    fn default() -> Self {
        Self {
            video_format: PromptVideoFormat::Long,
            duration_hint: String::new(),
            clip_count: 5,
            include_hooks: true,
            hook_count_per_clip: 3,
            include_seo: true,
            extra_notes: String::new(),
        }
    }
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

/// Extract multiple clip ranges (with optional nested `HOOK:`, `DESC:`, `TAGS:` lines from
/// ClipFlow's All-in-One AI prompt) and/or standalone YouTube URLs from pasted text.
///
/// Supports both:
/// - All-in-One structured blocks:
///   `CLIP: 01:10:00 - 01:28:30 | عنوان المقطع`
///   `HOOK: 01:14:20 - 01:14:27 | أقوى لحظة`
///   `DESC: وصف يوتيوب جاهز`
///   `TAGS: وسم1، وسم2`
/// - Classic single-line format:
///   `10:15 - 30:22 | مكالمة مثيرة`
///   `https://youtu.be/abc123 10:15 - 30:22 | عنوان الكليب`
pub fn parse_bulk_timestamps(input: &str) -> Vec<ParsedClipRange> {
    static TS_RE: OnceLock<Regex> = OnceLock::new();
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    let ts_re = TS_RE.get_or_init(|| {
        Regex::new(r"(\d{1,2}:\d{2}(?::\d{2})?(?:\.\d{1,3})?)\s*(?:-|–|—|→|->|to|إلى|الى|ل)\s*(\d{1,2}:\d{2}(?::\d{2})?(?:\.\d{1,3})?)")
            .expect("valid timestamp regex")
    });
    let url_re = URL_RE.get_or_init(|| Regex::new(r"https?://[^\s|]+").expect("valid url regex"));

    let normalize_digits = |raw: &str| -> String {
        raw.chars()
            .map(|c| match c {
                '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
                '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
                _ => c,
            })
            .collect()
    };

    let mut out: Vec<ParsedClipRange> = Vec::new();
    for (idx, raw_line) in input.lines().enumerate() {
        let trimmed = raw_line
            .trim()
            .trim_start_matches(['-', '*', '•', ' '])
            .trim();
        if trimmed.is_empty() || trimmed.starts_with("===") || trimmed.starts_with("---") {
            continue;
        }
        let normalized = normalize_digits(trimmed);
        let upper = normalized.to_ascii_uppercase();

        // Nested HOOK line attached to the most recently parsed clip (strictly within clip range).
        let hook_body = if upper.starts_with("HOOK:") || upper.starts_with("HOOK ") {
            Some(
                normalized
                    .split_once(':')
                    .map(|(_, r)| r.trim())
                    .unwrap_or_else(|| normalized[4..].trim()),
            )
        } else if normalized.starts_with("هوك:") {
            Some(normalized.trim_start_matches("هوك:").trim())
        } else {
            None
        };
        if let Some(body) = hook_body {
            if let Some(parent) = out.last_mut()
                && let Some(caps) = ts_re.captures(body)
                && let (Some(a), Some(b)) = (caps.get(1), caps.get(2))
                && let (Some(hs), Some(he)) =
                    (parse_timestamp(a.as_str()), parse_timestamp(b.as_str()))
                && he > hs
            {
                let in_range = parent.end_sec <= parent.start_sec
                    || (hs + 0.5 >= parent.start_sec && he <= parent.end_sec + 0.5);
                if in_range && parent.hooks.len() < 8 {
                    let clamped_s = if parent.end_sec > parent.start_sec {
                        hs.max(parent.start_sec)
                    } else {
                        hs
                    };
                    let clamped_e = if parent.end_sec > parent.start_sec {
                        he.min(parent.end_sec)
                    } else {
                        he
                    };
                    if clamped_e > clamped_s + 0.4 {
                        let label = body[b.end()..]
                            .trim()
                            .trim_start_matches(['|', '-', '–', ':', ']', ')'])
                            .trim()
                            .chars()
                            .take(100)
                            .collect::<String>();
                        parent.hooks.push(HookMoment {
                            start_sec: clamped_s,
                            end_sec: clamped_e,
                            label: if label.is_empty() {
                                format!("لقطة #{}", parent.hooks.len() + 1)
                            } else {
                                label
                            },
                        });
                    }
                }
            }
            continue;
        }

        // Nested DESC line attached to the current clip.
        if upper.starts_with("DESC:") || normalized.starts_with("الوصف:") {
            if let Some(parent) = out.last_mut() {
                let desc = normalized
                    .split_once(':')
                    .map(|(_, r)| r.trim())
                    .unwrap_or("")
                    .to_string();
                if !desc.is_empty() {
                    parent.description = Some(desc);
                }
            }
            continue;
        }

        // Nested TAGS line attached to the current clip.
        if upper.starts_with("TAGS:")
            || normalized.starts_with("التاجز:")
            || normalized.starts_with("الوسوم:")
        {
            if let Some(parent) = out.last_mut() {
                let raw_tags = normalized.split_once(':').map(|(_, r)| r).unwrap_or("");
                parent.tags = raw_tags
                    .split([',', '،', '#'])
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .collect();
            }
            continue;
        }

        let cleaned = if upper.starts_with("CLIP:") {
            normalized
                .split_once(':')
                .map(|(_, r)| r.trim())
                .unwrap_or(&normalized)
        } else if normalized.starts_with("مقطع:") {
            normalized.trim_start_matches("مقطع:").trim()
        } else {
            normalized.as_str()
        };

        let url_match = url_re.find(cleaned);
        let url = url_match.map(|m| m.as_str().trim_end_matches([',', ')', ']']).to_string());
        let without_url = match url_match {
            Some(m) => format!("{} {}", &cleaned[..m.start()], &cleaned[m.end()..]),
            None => cleaned.to_string(),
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
                remainder.chars().take(120).collect()
            };
            out.push(ParsedClipRange {
                url,
                title,
                start_sec,
                end_sec,
                hooks: Vec::new(),
                description: None,
                tags: Vec::new(),
            });
        } else if let Some(u) = url {
            let remainder = without_url
                .trim()
                .trim_start_matches(['|', '-', '–', ':', ']', ')'])
                .trim();
            let title = if remainder.is_empty() {
                format!("Video {}", idx + 1)
            } else {
                remainder.chars().take(120).collect()
            };
            out.push(ParsedClipRange {
                url: Some(u),
                title,
                start_sec: 0.0,
                end_sec: 0.0,
                hooks: Vec::new(),
                description: None,
                tags: Vec::new(),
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

/// Build a dynamic, all-in-one Senior YouTube Strategist prompt (Long / Shorts / Mixed +
/// per-clip Hooks + optional SEO) so the user completes clip discovery + hooks + SEO in ONE round-trip.
pub fn build_clip_finder_prompt(
    video_title: &str,
    goal: &str,
    segments: &[TranscriptSegment],
    options: &ClipPromptOptions,
) -> String {
    let transcript = format_transcript_text(segments);
    let format_desc = match options.video_format {
        PromptVideoFormat::Long => {
            "فيديوهات طويلة عرضية (YouTube Long 16:9) بقصة مكتملة وتصاعد مشوّق"
        }
        PromptVideoFormat::Shorts => {
            "مقاطع قصيرة عمودية (YouTube Shorts / Reels 9:16) بإيقاع سريع وذروة فورية"
        }
        PromptVideoFormat::Mixed => {
            "مزيج متوازن: مقاطع طويلة مكتملة (16:9) + مقاطع قصيرة حادة (Shorts 9:16)"
        }
    };
    let duration_line = if !options.duration_hint.trim().is_empty() {
        options.duration_hint.trim().to_string()
    } else {
        match options.video_format {
            PromptVideoFormat::Long => {
                "من 8 إلى 25 دقيقة لكل مقطع (بداية ونهاية طبيعية غير مبتورة)".into()
            }
            PromptVideoFormat::Shorts => "من 30 إلى 60 ثانية لكل مقطع (لا يتجاوز 60 ثانية)".into(),
            PromptVideoFormat::Mixed => "الطويل 8–20 دقيقة، والقصير 30–60 ثانية".into(),
        }
    };
    let count_line = if options.clip_count == 0 {
        "استخرج كل المقاطع القوية المتاحة بدون حشو.".to_string()
    } else {
        format!(
            "استخرج أقوى {} مقاطع فقط مرتبة من الأعلى احتمالاً للانتشار إلى الأقل.",
            options.clip_count.clamp(1, 20)
        )
    };
    let hook_count = options.hook_count_per_clip.clamp(1, 5);
    let hook_rules = if options.include_hooks {
        format!(
            "- أسفل كل مقطع، أضف {hook_count} لقطات هوك (HOOK) لانترو «تشاهدون في هذا الفيديو»، مدة كل لقطة 4 إلى 8 ثوانٍ، وبشرط صارم أن تقع توقيتاتها **داخل حدود بداية ونهاية نفس المقطع فقط**.\n"
        )
    } else {
        String::new()
    };
    let seo_rules = if options.include_seo {
        "- أسفل كل مقطع، أضف سطر `DESC:` (وصف يوتيوب جاهز وجذاب من سطرين) وسطر `TAGS:` (أقوى 8 كلمات مفتاحية مفصولة بفاصلة).\n"
    } else {
        ""
    };
    let hook_template = if options.include_hooks {
        "HOOK: HH:MM:SS - HH:MM:SS | جملة مشوّقة أو سؤال صادم داخل وقت المقطع\nHOOK: HH:MM:SS - HH:MM:SS | رد قاطع أو ذروة الحوار داخل وقت المقطع\n"
    } else {
        ""
    };
    let seo_template = if options.include_seo {
        "DESC: وصف جاهز للنشر يشرح الفكرة ويشجع على المتابعة\nTAGS: كلمة1، كلمة2، كلمة3، كلمة4\n"
    } else {
        ""
    };
    let extra = if options.extra_notes.trim().is_empty() {
        String::new()
    } else {
        format!(
            "توجيهات إضافية من صاحب القناة: {}\n",
            options.extra_notes.trim()
        )
    };

    format!(
        "أنت خبير Senior YouTube Strategist ومخرج مونتاج متخصص في رفع معدل الاحتفاظ بالمشاهدين (Retention) ونسبة النقر (CTR).\n\
        الفيديو الأصلي: \"{video_title}\"\n\
        صيغة المقاطع المطلوبة: {format_desc}\n\
        المدة المستهدفة: {duration_line}\n\
        الهدف والأسلوب: {goal}\n\
        {extra}\n\
        القواعد الصارمة:\n\
        - {count_line}\n\
        - التزم بالتوقيتات الحقيقية الموجودة في الترانسكريبت فقط (لا تخترع توقيتات).\n\
        {hook_rules}{seo_rules}- أخرج «الزتونة» مباشرة في بلوك واحد جاهز للنسخ واللصق داخل برنامج ClipFlow بهذا التنسيق الحرفي بدون أي شروحات بين السطور:\n\n\
        === CLIP 1 ===\n\
        CLIP: HH:MM:SS - HH:MM:SS | عنوان قوي وجذاب (واضح بدون تضليل)\n\
        {hook_template}{seo_template}\n\
        بعد انتهاء كل البلوكات، يمكنك إضافة سطرين في النهاية لترشيح أفضل مقطع للبدء به.\n\n\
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
