//! The on-screen hook label (ASS subtitle).

use crate::domain::hook_intro::CornerPosition;

pub(super) fn build_hook_badge_ass(
    badge_text: &str,
    pos: CornerPosition,
    cw: u32,
    ch: u32,
    total_dur_sec: f64,
    monochrome: bool,
) -> String {
    let align = pos.ass_alignment();
    let font_size = ((ch as f32 * 0.040).round() as u32).clamp(26, 56);
    let margin_h = ((cw as f32 * 0.035).round() as u32).max(30);
    let margin_v = ((ch as f32 * 0.045).round() as u32).max(30);
    let dur = total_dur_sec.max(1.0);
    let end_ts = fmt_ass_time(dur);
    // Strip non-BMP symbols/emojis (which libass renders as tofu boxes on Windows) and escape ASS braces.
    let cleaned_text: String = badge_text
        .trim()
        .chars()
        .filter(|&c| (c as u32) <= 0xFFFF)
        .collect();
    let escaped_text = cleaned_text
        .trim()
        .replace('\\', " ")
        .replace('{', "(")
        .replace('}', ")")
        .replace('\n', "\\N");
    let has_arabic = escaped_text
        .chars()
        .any(|c| matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF));
    let safe_text = if has_arabic {
        format!("\u{202B}{escaped_text}\u{202C}")
    } else {
        escaped_text
    };

    // Sleek broadcast pill fade-in / fade-out (no distracting 0.65s blinking)
    let fade_tags = "\\fad(220,220)";

    let (primary_color, outline_color, back_color) = if monochrome {
        ("&H0038E8FF", "&H5509090B", "&H7809090B")
    } else {
        ("&H00FFFFFF", "&H5509090B", "&H7809090B")
    };
    format!(
        "[Script Info]\n\
        ScriptType: v4.00+\n\
        PlayResX: {cw}\n\
        PlayResY: {ch}\n\
        ScaledBorderAndShadow: yes\n\n\
        [V4+ Styles]\n\
        Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
        Style: HookBadge,Tahoma,{font_size},{primary_color},&H000000FF,{outline_color},{back_color},1,0,0,0,100,100,0,0,3,8,0,{align},{margin_h},{margin_h},{margin_v},1\n\n\
        [Events]\n\
        Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n\
        Dialogue: 0,0:00:00.00,{end_ts},HookBadge,,0,0,0,,{{{fade_tags}}}{safe_text}\n"
    )
}

fn fmt_ass_time(sec: f64) -> String {
    let cs = (sec.max(0.0) * 100.0).round() as u64;
    let h = cs / 360_000;
    let m = (cs % 360_000) / 6_000;
    let s = (cs % 6_000) / 100;
    let c = cs % 100;
    format!("{h}:{m:02}:{s:02}.{c:02}")
}
