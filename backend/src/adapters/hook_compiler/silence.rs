//! Optional dead-air removal inside each hook moment.

use crate::adapters::process;
use crate::adapters::tool_locator::bg_command;
use crate::domain::error::AppResult;
use crate::domain::error::DomainError;
use crate::domain::template::SilenceConfig;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

fn parse_silence_timestamp(line: &str, marker: &str) -> Option<f64> {
    let (_, tail) = line.split_once(marker)?;
    let token = tail
        .trim_start()
        .split(|ch: char| ch.is_whitespace() || ch == '|')
        .next()?;
    let value = token.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

pub(super) fn parse_silence_spans(stderr: &str, duration_sec: f64) -> Vec<(f64, f64)> {
    if !duration_sec.is_finite() || duration_sec <= 0.0 {
        return Vec::new();
    }
    let mut open_start = None;
    let mut spans = Vec::new();
    for line in stderr.lines() {
        if let Some(start) = parse_silence_timestamp(line, "silence_start:") {
            open_start = Some(start.clamp(0.0, duration_sec));
        }
        if let Some(end) = parse_silence_timestamp(line, "silence_end:")
            && let Some(start) = open_start.take()
        {
            let end = end.clamp(start, duration_sec);
            if end > start {
                spans.push((start, end));
            }
        }
    }
    if let Some(start) = open_start {
        let start = start.clamp(0.0, duration_sec);
        if duration_sec > start {
            spans.push((start, duration_sec));
        }
    }
    spans
}

pub(super) fn kept_segments_from_silence_spans(
    duration_sec: f64,
    spans: &[(f64, f64)],
    cfg: &SilenceConfig,
) -> Vec<(f64, f64)> {
    if !duration_sec.is_finite() || duration_sec <= 0.0 {
        return Vec::new();
    }
    let margin_before = cfg.margin_before.clamp(0.0, 2.0);
    let margin_after = cfg.margin_after.clamp(0.0, 2.0);
    let min_clip = cfg.min_clip.clamp(0.05, 10.0);
    let mut cursor = 0.0;
    let mut kept = Vec::new();

    for (raw_start, raw_end) in spans {
        let start = raw_start.clamp(cursor, duration_sec);
        let end = raw_end.clamp(start, duration_sec);
        let cut_start = (start + margin_before).min(end);
        let cut_end = (end - margin_after).max(cut_start);
        if cut_start - cursor >= min_clip {
            kept.push((cursor, cut_start));
        }
        cursor = cursor.max(cut_end);
    }

    if duration_sec - cursor >= min_clip {
        kept.push((cursor, duration_sec));
    }
    if kept.is_empty() {
        vec![(0.0, duration_sec)]
    } else {
        kept
    }
}

pub(super) fn detect_silence_spans(
    ffmpeg: &Path,
    raw_source: &Path,
    start_sec: f64,
    end_sec: f64,
    cfg: &SilenceConfig,
    cancel: &AtomicBool,
) -> AppResult<Vec<(f64, f64)>> {
    let duration_sec = end_sec - start_sec;
    if !cfg.enabled || duration_sec <= 0.05 {
        return Ok(Vec::new());
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(DomainError::Tool("Cancelled by user".into()));
    }

    let threshold_db = cfg.threshold_db.clamp(-80.0, 0.0);
    let min_cut = cfg.min_cut.clamp(0.05, 10.0);
    let mut cmd = bg_command(ffmpeg);
    cmd.args([
        "-nostdin",
        "-hide_banner",
        "-nostats",
        "-loglevel",
        "info",
        "-ss",
    ])
    .arg(format!("{start_sec:.6}"))
    .arg("-i")
    .arg(crate::adapters::tool_locator::ffmpeg_friendly_path(
        raw_source,
    ))
    .arg("-t")
    .arg(format!("{duration_sec:.6}"))
    .args(["-map", "0:a:0", "-af"])
    .arg(format!(
        "silencedetect=noise={threshold_db:.2}dB:d={min_cut:.3}"
    ))
    .args(["-f", "null", "-"]);

    let output = process::output(
        &mut cmd,
        Duration::from_secs(120),
        Some(cancel),
        1024 * 1024,
    )
    .map_err(|error| DomainError::Tool(format!("hook silence detection failed: {error}")))?;
    if !output.status.success() {
        return Err(DomainError::Tool(format!(
            "hook silence detection failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(parse_silence_spans(
        &String::from_utf8_lossy(&output.stderr),
        duration_sec,
    ))
}
