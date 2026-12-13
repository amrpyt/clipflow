//! Pure domain Arabic captions & subtitle retiming after silence cuts (zero I/O).

use serde::{Deserialize, Serialize};

use crate::domain::edit_plan::EditPlan;

/// Styling and layout policy for burned-in Arabic/English captions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionStyle {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_font_size")]
    pub font_size: u32,
    #[serde(default = "default_text_color")]
    pub text_color: String,
    #[serde(default = "default_bg_color")]
    pub bg_color: String,
    #[serde(default = "default_bg_opacity")]
    pub bg_opacity: f32,
    /// Vertical position from top (0.1..=0.95; default 0.84 = bottom third).
    #[serde(default = "default_pos_y")]
    pub position_y: f32,
    #[serde(default = "default_max_chars")]
    pub max_chars_per_line: usize,
    #[serde(default = "default_rtl")]
    pub rtl: bool,
    /// Optional sample caption text used in Template Studio preview.
    #[serde(default)]
    pub sample_text: String,
    /// Source-media-relative subtitle cues in integer microseconds.
    /// Empty by default for existing projects and templates.
    #[serde(default)]
    pub cues: Vec<CaptionCue>,
}

fn default_font_size() -> u32 {
    46
}
fn default_text_color() -> String {
    "#FFFFFF".into()
}
fn default_bg_color() -> String {
    "#0F1018".into()
}
fn default_bg_opacity() -> f32 {
    0.72
}
fn default_pos_y() -> f32 {
    0.84
}
fn default_max_chars() -> usize {
    34
}
fn default_rtl() -> bool {
    true
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self {
            enabled: false,
            font_size: default_font_size(),
            text_color: default_text_color(),
            bg_color: default_bg_color(),
            bg_opacity: default_bg_opacity(),
            position_y: default_pos_y(),
            max_chars_per_line: default_max_chars(),
            rtl: default_rtl(),
            sample_text: "معاينة شكل الترجمة".into(),
            cues: Vec::new(),
        }
    }
}

/// A single timed subtitle cue in microseconds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionCue {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
}

/// Validate persisted/imported subtitle cues before they reach FFmpeg or storage.
pub fn validate_caption_cues(cues: &[CaptionCue]) -> Result<(), String> {
    if cues.len() > 10_000 {
        return Err("caption cue count exceeds 10,000".into());
    }
    for (index, cue) in cues.iter().enumerate() {
        if cue.start_us < 0 || cue.end_us <= cue.start_us || cue.end_us > 86_400_000_000 {
            return Err(format!("caption cue {} has invalid timing", index + 1));
        }
        if cue.text.trim().is_empty()
            || cue.text.len() > 4096
            || cue
                .text
                .chars()
                .any(|c| c == '\0' || (c.is_control() && c != '\n' && c != '\r' && c != '\t'))
        {
            return Err(format!("caption cue {} has invalid text", index + 1));
        }
    }
    Ok(())
}

/// Retime source-relative caption cues through an [`EditPlan`]'s retained speech intervals.
///
/// Any portion of a cue falling inside removed silence or outside trim bounds is dropped;
/// overlapping parts are mapped cleanly into contiguous output timeline timestamps.
pub fn retime_captions_for_edit_plan(cues: &[CaptionCue], plan: &EditPlan) -> Vec<CaptionCue> {
    let mut out = Vec::new();
    let mut ordered: Vec<_> = cues.iter().collect();
    ordered.sort_by_key(|cue| (cue.start_us, cue.end_us));
    for cue in ordered {
        let text = cue.text.trim();
        if text.is_empty() || cue.end_us <= cue.start_us {
            continue;
        }
        let local_start = cue.start_us - plan.media_origin_us;
        let local_end = cue.end_us - plan.media_origin_us;

        let mut out_cursor = 0i64;
        let mut mapped_start: Option<i64> = None;
        let mut mapped_end: i64 = 0;

        for iv in &plan.kept_intervals {
            let a = local_start.max(iv.start_us);
            let b = local_end.min(iv.end_us);
            if b > a {
                let s = out_cursor + (a - iv.start_us);
                let e = out_cursor + (b - iv.start_us);
                if mapped_start.is_none() {
                    mapped_start = Some(s);
                }
                mapped_end = e;
            }
            out_cursor += (iv.end_us - iv.start_us).max(0);
        }

        if let Some(s) = mapped_start
            && mapped_end > s
        {
            out.push(CaptionCue {
                start_us: s,
                end_us: mapped_end,
                text: text.to_string(),
            });
        }
    }
    out
}

/// Wrap text cleanly by word boundaries for Arabic & Latin scripts.
pub fn wrap_caption_lines(text: &str, max_chars: usize) -> Vec<String> {
    let limit = max_chars.clamp(12, 80);
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let cur_len = current.chars().count();
        let word_len = word.chars().count();
        if cur_len > 0 && cur_len + 1 + word_len > limit {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Format cues into standard `.srt` subtitle text.
pub fn format_srt(cues: &[CaptionCue]) -> String {
    let mut out = String::new();
    for (idx, cue) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            idx + 1,
            fmt_srt_ts(cue.start_us),
            fmt_srt_ts(cue.end_us),
            cue.text.trim()
        ));
    }
    out
}

fn fmt_srt_ts(us: i64) -> String {
    let total_ms = (us.max(0)) / 1_000;
    let ms = total_ms % 1_000;
    let total_s = total_ms / 1_000;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

fn fmt_ass_ts(us: i64) -> String {
    let total_cs = (us.max(0)) / 10_000;
    let cs = total_cs % 100;
    let total_s = total_cs / 100;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

fn hex_to_ass_color(hex: &str, alpha_0_to_1: f32) -> String {
    let clean: String = hex
        .trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(6)
        .collect();
    let (r, g, b) = if clean.len() == 6 {
        (
            u8::from_str_radix(&clean[0..2], 16).unwrap_or(255),
            u8::from_str_radix(&clean[2..4], 16).unwrap_or(255),
            u8::from_str_radix(&clean[4..6], 16).unwrap_or(255),
        )
    } else {
        (255, 255, 255)
    };
    // ASS alpha is inverted: 00 = opaque, FF = fully transparent.
    let a = ((1.0 - alpha_0_to_1.clamp(0.0, 1.0)) * 255.0).round() as u8;
    format!("&H{a:02X}{b:02X}{g:02X}{r:02X}")
}

/// Generate a libass-compatible `.ass` subtitle script with Arabic RTL directional marks and pill box.
pub fn format_ass_subtitle(
    cues: &[CaptionCue],
    style: &CaptionStyle,
    canvas_w: u32,
    canvas_h: u32,
) -> String {
    let font_size = style.font_size.clamp(16, 120);
    let primary = hex_to_ass_color(&style.text_color, 1.0);
    let back = hex_to_ass_color(&style.bg_color, style.bg_opacity);
    let pos_y = style.position_y.clamp(0.08, 0.95);
    let margin_v = ((1.0 - pos_y) * canvas_h as f32).round().max(16.0) as u32;
    let margin_lr = (canvas_w / 14).max(24);
    let border_style = if style.bg_opacity > 0.02 { 3 } else { 1 };

    let mut out = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {canvas_w}\nPlayResY: {canvas_h}\nWrapStyle: 2\nScaledBorderAndShadow: yes\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: Default,Segoe UI,{font_size},{primary},{primary},{back},{back},-1,0,0,0,100,100,0,0,{border_style},10,0,2,{margin_lr},{margin_lr},{margin_v},1\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    );

    for cue in cues {
        let wrapped = wrap_caption_lines(&cue.text, style.max_chars_per_line);
        if wrapped.is_empty() {
            continue;
        }
        let body = wrapped
            .into_iter()
            .map(|line| {
                let escaped = line
                    .replace('\\', "\\\\")
                    .replace('{', "(")
                    .replace('}', ")");
                if style.rtl {
                    format!("\u{202B}{escaped}\u{202C}")
                } else {
                    escaped
                }
            })
            .collect::<Vec<_>>()
            .join("\\N");
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
            fmt_ass_ts(cue.start_us),
            fmt_ass_ts(cue.end_us),
            body
        ));
    }
    out
}
