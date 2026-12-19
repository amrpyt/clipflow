//! Pure domain models, local retention scorer, and ChatGPT/Gemini round-trip protocol
//! for Dynamic Hook Intros ("تشاهدون في هذا الفيديو...").

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

use crate::domain::clip::{TranscriptSegment, fmt_time, format_transcript_text, parse_timestamp};
use crate::domain::template::SilenceConfig;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookMoment {
    pub start_sec: f64,
    pub end_sec: f64,
    #[serde(default)]
    pub label: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CornerPosition {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

impl CornerPosition {
    /// ASS `\an` alignment tag (1=BL, 3=BR, 7=TL, 9=TR).
    pub fn ass_alignment(self) -> u8 {
        match self {
            Self::BottomLeft => 1,
            Self::BottomRight => 3,
            Self::TopLeft => 7,
            Self::TopRight => 9,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HookVisualFilter {
    #[default]
    CinematicContrast,
    Monochrome,
    DramaticNoir,
    WarmHighlight,
    None,
}

impl HookVisualFilter {
    /// Broadcast-grade FFmpeg video color grading applied ONLY to hook intro clips.
    /// Fast native filters (curves/colorbalance/unsharp/vignette) — zero slow per-pixel `geq`.
    pub fn ffmpeg_filter(self) -> Option<&'static str> {
        match self {
            // Cinematic Teal/Orange grade: cool deep shadows, warm skin highlights, subtle crispness & vignette
            Self::CinematicContrast => Some(
                "curves=r='0/0 0.25/0.22 0.75/0.80 1/1':g='0/0 0.5/0.50 1/1':b='0/0.03 0.25/0.27 0.75/0.71 1/0.96',colorbalance=rs=-0.03:bs=0.06:rh=0.05:bh=-0.04,eq=contrast=1.08:saturation=1.14,unsharp=5:5:0.45:5:5:0.0,vignette=PI/5.2",
            ),
            // Documentary B&W: punchy S-curve monochrome + subtle film grain + vignette
            Self::Monochrome => Some(
                "hue=s=0,curves=all='0/0 0.22/0.16 0.5/0.50 0.78/0.85 1/1',unsharp=5:5:0.4:5:5:0.0,noise=alls=5:allf=t+u,vignette=PI/4.6",
            ),
            // Dramatic Tension: moody low-key exposure, cool desaturated shadows, deep contrast
            Self::DramaticNoir => Some(
                "hue=s=0.52,curves=all='0/0 0.25/0.17 0.55/0.50 0.85/0.86 1/0.96',colorbalance=rs=-0.04:gs=-0.01:bs=0.07,unsharp=5:5:0.35:5:5:0.0,vignette=PI/4.0",
            ),
            // Warm Cinema: balanced golden warmth without blowing out skin tones
            Self::WarmHighlight => Some(
                "colorbalance=rm=0.05:gm=0.01:bm=-0.05:rh=0.06:bh=-0.05,eq=contrast=1.07:saturation=1.10,unsharp=5:5:0.35:5:5:0.0,vignette=PI/5.5",
            ),
            Self::None => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HookBackgroundAudioPreset {
    #[default]
    None,
    ClockTick,
    Heartbeat,
    SuspenseDrone,
    TensionPulse,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookBackgroundAudioConfig {
    #[serde(default)]
    pub preset: HookBackgroundAudioPreset,
    #[serde(default = "default_bg_audio_volume")]
    pub volume: f64,
    #[serde(default)]
    pub asset_id: Option<String>,
}

fn default_bg_audio_volume() -> f64 {
    0.24
}

impl Default for HookBackgroundAudioConfig {
    fn default() -> Self {
        Self {
            preset: HookBackgroundAudioPreset::None,
            volume: default_bg_audio_volume(),
            asset_id: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HookTransition {
    #[default]
    WhiteFlash,
    FastDipToBlack,
    Crossfade,
    Glitch,
    LightPulse,
    SmoothLeft,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookIntroConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub moments: Vec<HookMoment>,
    #[serde(default = "default_badge_text")]
    pub badge_text: String,
    #[serde(default)]
    pub badge_position: CornerPosition,
    #[serde(default)]
    pub visual_filter: HookVisualFilter,
    #[serde(default)]
    pub transition: HookTransition,
    #[serde(default)]
    pub opening_impact: bool,
    #[serde(default = "default_hook_silence")]
    pub silence: SilenceConfig,
    #[serde(default)]
    pub background_audio: HookBackgroundAudioConfig,
}

fn default_badge_text() -> String {
    "تشاهدون في هذه الحلقة".into()
}

fn default_hook_silence() -> SilenceConfig {
    SilenceConfig {
        enabled: false,
        ..SilenceConfig::default()
    }
}

impl Default for HookIntroConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            moments: Vec::new(),
            badge_text: default_badge_text(),
            badge_position: CornerPosition::TopRight,
            visual_filter: HookVisualFilter::CinematicContrast,
            transition: HookTransition::WhiteFlash,
            opening_impact: false,
            silence: default_hook_silence(),
            background_audio: HookBackgroundAudioConfig::default(),
        }
    }
}

/// Build a strict, machine-parseable ChatGPT/Gemini prompt to extract top high-retention hook moments.
pub fn build_hook_finder_prompt(
    video_title: &str,
    clip_start_sec: f64,
    clip_end_sec: f64,
    hook_count: usize,
    segments: &[TranscriptSegment],
) -> String {
    let count = hook_count.clamp(1, 6);
    let filtered: Vec<TranscriptSegment> = if clip_end_sec > clip_start_sec {
        segments
            .iter()
            .filter(|s| s.end_sec > clip_start_sec && s.start_sec < clip_end_sec)
            .cloned()
            .collect()
    } else {
        segments.to_vec()
    };
    let transcript = format_transcript_text(&filtered);
    let range_note = if clip_end_sec > clip_start_sec {
        format!(
            "نطاق المقطع المحدد فقط: من {} إلى {} (ممنوع تماماً اختيار أي توقيت خارج هذا النطاق!)",
            fmt_time(clip_start_sec),
            fmt_time(clip_end_sec)
        )
    } else {
        "نطاق المقطع: الفيديو كامل".into()
    };

    format!(
        "أنت مونتير يوتيوب محترف (Senior YouTube Retention Editor) متخصص في صناعة انترو الهوك (تشاهدون في هذه الحلقة).\n\
        الفيديو: \"{video_title}\"\n\
        {range_note}\n\n\
        قواعد صارمة:\n\
        1. اختار أقوى {count} لقطات سريعة ومثيرة (كل لقطة من 3 إلى 6 ثواني فقط) من داخل النطاق المحدد أعلاه فقط لا غير.\n\
        2. تجنّب أول 10 ثواني من بداية المقطع عشان الكلام ما يتكررش مباشرة بعد الانترو.\n\
        3. استخدم نفس التوقيتات المكتوبة في الترانسكريبت بالضبط، واكتب النتيجة بهذا الشكل القياسي فقط:\n\
        HOOK: MM:SS - MM:SS | وصف قصير للقطة\n\
        (أو HOOK: HH:MM:SS - HH:MM:SS | وصف قصير)\n\n\
        --- الترانسكريبت بالتوقيت ---\n\
        {transcript}"
    )
}

/// Parse ChatGPT / Gemini responses into [`HookMoment`]s, optionally enforcing strict clip window `[clip_start, clip_end]`.
pub fn parse_hook_response_in_range(
    input: &str,
    clip_start_sec: Option<f64>,
    clip_end_sec: Option<f64>,
) -> Vec<HookMoment> {
    let all = parse_hook_response(input);
    match (clip_start_sec, clip_end_sec) {
        (Some(cs), Some(ce)) if ce > cs => all
            .into_iter()
            .filter(|m| m.start_sec >= cs - 1.0 && m.end_sec <= ce + 1.0)
            .map(|mut m| {
                m.start_sec = m.start_sec.max(cs);
                m.end_sec = m.end_sec.min(ce);
                m
            })
            .filter(|m| m.end_sec > m.start_sec + 0.5)
            .collect(),
        _ => all,
    }
}

/// Parse ChatGPT / Gemini responses (even with markdown bullets, bolding, or Arabic dashes) into [`HookMoment`]s.
pub fn parse_hook_response(input: &str) -> Vec<HookMoment> {
    static HOOK_RE: OnceLock<Regex> = OnceLock::new();
    let re = HOOK_RE.get_or_init(|| {
        Regex::new(r"(\d{1,2}:\d{2}(?::\d{2})?)\s*(?:-|–|—|→|->|to|إلى|الى|ل)\s*(\d{1,2}:\d{2}(?::\d{2})?)")
            .expect("valid hook regex")
    });

    let mut out = Vec::new();
    for line in input.lines() {
        let cleaned = line.replace("**", "").replace('`', "");
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(caps) = re.captures(trimmed)
            && let (Some(a), Some(b)) = (caps.get(1), caps.get(2))
            && let (Some(start_sec), Some(end_sec)) =
                (parse_timestamp(a.as_str()), parse_timestamp(b.as_str()))
            && end_sec > start_sec
        {
            let label = trimmed[b.end()..]
                .trim()
                .trim_start_matches(['|', '-', '–', ':', ']', ')'])
                .trim()
                .chars()
                .take(80)
                .collect::<String>();
            out.push(HookMoment {
                start_sec,
                end_sec: end_sec.min(start_sec + 15.0), // cap single hook clip at 15s for punchy retention
                label,
            });
        }
    }
    out
}

/// Local zero-API heuristic retention scorer: picks `count` well-spaced high-energy hook moments from transcript.
pub fn suggest_hook_moments(
    segments: &[TranscriptSegment],
    clip_start_sec: f64,
    clip_end_sec: f64,
    count: usize,
) -> Vec<HookMoment> {
    const TRIGGERS: &[&str] = &[
        "مفاجأ",
        "اعتراف",
        "صدمة",
        "مستحيل",
        "دليل",
        "فضيحة",
        "كارثة",
        "خطير",
        "تحدي",
        "سؤال",
        "لحظة",
        "حقيقة",
        "كذب",
        "اتحداك",
        "أقوى",
        "مشكلة",
        "سر",
        "ليه",
        "إزاي",
        "شوف",
        "اسمع",
        "shock",
        "secret",
        "proof",
        "impossible",
        "wait",
        "listen",
        "truth",
    ];

    let min_start = clip_start_sec + 10.0; // avoid repeating the opening 10s
    let max_end = if clip_end_sec > clip_start_sec {
        clip_end_sec
    } else {
        f64::INFINITY
    };

    let mut scored: Vec<(f64, &TranscriptSegment)> = segments
        .iter()
        .filter(|s| s.start_sec >= min_start && s.end_sec <= max_end && s.end_sec > s.start_sec)
        .map(|s| {
            let text = s.text.trim();
            let low = text.to_lowercase();
            let mut score = 1.0f64;
            for kw in TRIGGERS {
                if low.contains(kw) {
                    score += 3.0;
                }
            }
            if text.contains('!') || text.contains('؟') || text.contains('?') {
                score += 2.0;
            }
            let dur = (s.end_sec - s.start_sec).max(0.5);
            let density = (text.chars().count() as f64) / dur;
            score += (density / 18.0).min(2.0);
            (score, s)
        })
        .collect();

    scored.sort_by(|a, b| b.0.total_cmp(&a.0));

    let target = count.clamp(1, 5);
    let mut picked: Vec<HookMoment> = Vec::with_capacity(target);
    for (_, seg) in scored {
        if picked.len() >= target {
            break;
        }
        // Keep at least 12s spacing between chosen hook moments for variety
        if picked
            .iter()
            .any(|p| (p.start_sec - seg.start_sec).abs() < 12.0)
        {
            continue;
        }
        let s = seg.start_sec;
        let e = (seg.end_sec.max(s + 3.5)).min(s + 5.5).min(max_end);
        if e > s + 1.0 {
            picked.push(HookMoment {
                start_sec: s,
                end_sec: e,
                label: seg.text.trim().chars().take(55).collect(),
            });
        }
    }
    picked.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_hook_config_defaults_hook_silence_removal_to_off() {
        let config: HookIntroConfig = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(config.enabled);
        assert!(!config.silence.enabled);
        assert_eq!(config.silence.threshold_db, -28.0);
    }

    #[test]
    fn default_hook_config_keeps_silence_removal_disabled() {
        assert!(!HookIntroConfig::default().silence.enabled);
    }
}
