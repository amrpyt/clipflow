//! Pure domain models, local retention scorer, and ChatGPT/Gemini round-trip protocol
//! for Dynamic Hook Intros ("تشاهدون في هذا الفيديو...").

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

use crate::domain::clip::{TranscriptSegment, fmt_time, parse_timestamp};
use crate::domain::sentences::{Sentence, split_sentences};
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
    /// Colour grade for the hook clips. Everything goes through `curves` lookup tables:
    /// `colorbalance` looks the same but costs several times more per frame.
    pub fn ffmpeg_filter(self) -> Option<&'static str> {
        match self {
            // Gentle teal/orange: cool shadows, natural skin, shadow detail kept
            Self::CinematicContrast => Some(
                "curves=m='0/0.015 0.25/0.23 0.5/0.52 0.75/0.79 1/0.99':r='0/0 0.25/0.232 0.5/0.508 0.75/0.762 1/1':b='0/0.01 0.25/0.272 0.5/0.492 0.75/0.732 1/0.985',eq=contrast=1.03:saturation=1.02,unsharp=5:5:0.6:5:5:0.0",
            ),
            // Documentary B&W with a little film grain
            Self::Monochrome => Some(
                "hue=s=0,curves=m='0/0.01 0.25/0.21 0.5/0.52 0.75/0.81 1/0.98',unsharp=5:5:0.6:5:5:0.0,noise=alls=4:allf=t+u",
            ),
            // Dramatic tension: desaturated, cool, low-key without crushing blacks
            Self::DramaticNoir => Some(
                "hue=s=0.62,curves=m='0/0.01 0.25/0.21 0.5/0.49 0.75/0.77 1/0.96':r='0/0 0.25/0.232 0.5/0.5 1/1':b='0/0.015 0.25/0.282 0.5/0.52 1/1',unsharp=5:5:0.5:5:5:0.0",
            ),
            // Warm cinema: soft golden midtones
            Self::WarmHighlight => Some(
                "curves=m='0/0.015 0.5/0.53 1/0.99':r='0/0 0.5/0.524 0.75/0.778 1/1':b='0/0 0.5/0.476 0.75/0.722 1/0.98',eq=contrast=1.03:saturation=1.04,unsharp=5:5:0.5:5:5:0.0",
            ),
            Self::None => None,
        }
    }

    /// Edge darkening, as the angle FFmpeg's `vignette` takes.
    pub fn vignette_angle(self) -> Option<&'static str> {
        match self {
            Self::CinematicContrast | Self::WarmHighlight => Some("PI/7"),
            Self::Monochrome => Some("PI/6"),
            Self::DramaticNoir => Some("PI/5.5"),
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
    ZoomIn,
    Blur,
    SlideUp,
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
    /// Move each moment into the pauses around it so no sentence is chopped.
    #[serde(default = "default_snap_to_speech")]
    pub snap_to_speech: bool,
}

fn default_snap_to_speech() -> bool {
    true
}

/// Order moments and fuse the ones that overlap, so nothing is heard twice.
pub fn merge_overlapping(moments: &mut Vec<HookMoment>) {
    moments.sort_by(|a, b| a.start_sec.total_cmp(&b.start_sec));
    moments.dedup_by(|next, kept| {
        let overlaps = next.start_sec < kept.end_sec;
        if overlaps {
            kept.end_sec = kept.end_sec.max(next.end_sec);
        }
        overlaps
    });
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
            snap_to_speech: default_snap_to_speech(),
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
    // Numbers count over the whole transcript, so they survive a change of range.
    let transcript: String = split_sentences(segments)
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            clip_end_sec <= clip_start_sec
                || (s.end_sec > clip_start_sec && s.start_sec < clip_end_sec)
        })
        .map(|(i, s)| {
            let speaker = if s.new_speaker { ">> " } else { "" };
            let time = fmt_time(s.start_sec);
            format!("[{}] ({time}) {speaker}{}\n", i + 1, s.text)
        })
        .collect();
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
        1. اختار أقوى {count} لقطات مثيرة من الجمل المرقمة تحت فقط.\n\
        2. كل لقطة جملة كاملة، أو جملتين ورا بعض لو المعنى ما يكملش غير بيهم (من 3 إلى 10 ثواني).\n\
        3. تجنّب أول 10 ثواني من بداية المقطع عشان الكلام ما يتكررش مباشرة بعد الانترو.\n\
        4. اكتب أرقام الجمل مش التوقيتات، بهذا الشكل القياسي فقط:\n\
        HOOK: 12 | وصف قصير للقطة\n\
        (أو لجملتين ورا بعض: HOOK: 12-13 | وصف قصير)\n\n\
        علامة >> قبل الجملة معناها إن متكلم تاني بدأ. السؤال ورد المتكلم التاني عليه لقطة قوية.\n\n\
        --- الجمل المرقمة ---\n\
        {transcript}"
    )
}

/// Parse ChatGPT / Gemini responses into [`HookMoment`]s, optionally enforcing strict clip window `[clip_start, clip_end]`.
pub fn parse_hook_response_in_range(
    input: &str,
    segments: &[TranscriptSegment],
    clip_start_sec: Option<f64>,
    clip_end_sec: Option<f64>,
) -> Vec<HookMoment> {
    let all = parse_hook_response(input, &split_sentences(segments));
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

/// Parse ChatGPT / Gemini responses (even with markdown bullets, bolding, or Arabic dashes) into
/// [`HookMoment`]s. A `HOOK:` line names sentence numbers; timestamps are still understood.
pub fn parse_hook_response(input: &str, sentences: &[Sentence]) -> Vec<HookMoment> {
    static TIMES: OnceLock<Regex> = OnceLock::new();
    static NUMBERS: OnceLock<Regex> = OnceLock::new();
    let times = TIMES.get_or_init(|| {
        Regex::new(r"(\d{1,2}:\d{2}(?::\d{2})?)\s*(?:-|–|—|→|->|to|إلى|الى|ل)\s*(\d{1,2}:\d{2}(?::\d{2})?)")
            .expect("valid hook time regex")
    });
    let numbers = NUMBERS.get_or_init(|| {
        Regex::new(r"(?i)HOOK\s*\d*\s*:\s*\[?\s*(\d{1,5})\s*\]?(?:\s*(?:-|–|—|,|،|\+|to|إلى|الى)\s*\[?\s*(\d{1,5})\s*\]?)?")
            .expect("valid hook number regex")
    });

    let mut out = Vec::new();
    for line in input.lines() {
        let cleaned = line.replace("**", "").replace('`', "");
        let trimmed = cleaned.trim();
        let found = if let Some(caps) = times.captures(trimmed) {
            parse_timestamp(&caps[1])
                .zip(parse_timestamp(&caps[2]))
                .map(|(start, end)| (start, end, caps.get(0).map_or(0, |m| m.end())))
        } else {
            numbers.captures(trimmed).and_then(|caps| {
                let end_of_match = caps.get(0).map_or(0, |m| m.end());
                // `HOOK: 03 :..` is a broken timestamp, not sentence 3.
                if trimmed[end_of_match..].starts_with(':') {
                    return None;
                }
                let first: usize = caps[1].parse().ok()?;
                let last: usize = caps
                    .get(2)
                    .map_or(Some(first), |m| m.as_str().parse().ok())?;
                let start = sentences.get(first.checked_sub(1)?)?;
                let end = sentences.get(last.checked_sub(1)?)?;
                Some((start.start_sec, end.end_sec, end_of_match))
            })
        };
        if let Some((start_sec, end_sec, label_from)) = found
            && end_sec > start_sec
        {
            let label = trimmed[label_from..]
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

    let sentences = split_sentences(segments);
    let mut scored: Vec<(f64, &Sentence)> = sentences
        .iter()
        .filter(|s| {
            s.start_sec >= min_start && s.end_sec <= max_end && s.end_sec - s.start_sec >= 1.5
        })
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
        picked.push(HookMoment {
            start_sec: seg.start_sec,
            end_sec: seg.end_sec,
            label: seg.text.trim().chars().take(55).collect(),
        });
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
    fn overlapping_moments_are_fused() {
        let moment = |start_sec, end_sec| HookMoment {
            start_sec,
            end_sec,
            label: String::new(),
        };
        let mut moments = vec![moment(20.0, 24.0), moment(10.0, 15.0), moment(14.0, 18.0)];
        merge_overlapping(&mut moments);
        assert_eq!(moments, vec![moment(10.0, 18.0), moment(20.0, 24.0)]);
    }

    #[test]
    fn default_hook_config_keeps_silence_removal_disabled() {
        assert!(!HookIntroConfig::default().silence.enabled);
    }
}
