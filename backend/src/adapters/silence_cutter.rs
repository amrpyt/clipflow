//! Silence cutting with tools already on hand: FFmpeg finds the quiet parts and
//! the voice detector rescues anything a quiet speaker said in them.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use async_trait::async_trait;

use crate::adapters::process;
use crate::adapters::speech_detector::analyze_speech;
use crate::adapters::tool_locator::{ToolPaths, bg_command, ffmpeg_friendly_path, find_tool};
use crate::domain::error::{AppResult, DomainError};
use crate::domain::silence_cut::kept_from_silences;
use crate::domain::template::SilenceConfig;
use crate::ports::silence::{KeptSegment, SilenceAnalyzerPort};

/// Voice detection holds the whole sound in memory, so very long files skip it.
const MAX_GUARDED_SEC: f64 = 15.0 * 60.0;

#[derive(Clone)]
pub struct SilenceCutter {
    tools: ToolPaths,
}

impl SilenceCutter {
    pub fn new(tools: ToolPaths) -> Self {
        Self { tools }
    }
}

#[async_trait]
impl SilenceAnalyzerPort for SilenceCutter {
    async fn analyze_kept_segments(
        &self,
        media_path: &Path,
        cfg: &SilenceConfig,
        cancel: Arc<AtomicBool>,
    ) -> AppResult<Vec<KeptSegment>> {
        let ffmpeg = self
            .tools
            .ffmpeg
            .clone()
            .or_else(|| find_tool("ffmpeg"))
            .ok_or_else(|| {
                DomainError::Tool("ffmpeg.exe not found yet — wait for first-run setup".into())
            })?;
        let media = media_path.to_path_buf();
        let cfg = cfg.clone();

        tokio::task::spawn_blocking(move || {
            let mut cmd = bg_command(&ffmpeg);
            cmd.args(["-nostdin", "-hide_banner", "-nostats", "-i"])
                .arg(ffmpeg_friendly_path(&media))
                .args(["-vn", "-sn", "-dn", "-af"])
                .arg(format!(
                    "silencedetect=noise={:.1}dB:d={:.3}",
                    cfg.threshold_db,
                    cfg.min_cut.max(0.01)
                ))
                .args(["-f", "null", "-"]);
            let out = process::output(
                &mut cmd,
                Duration::from_secs(3600),
                Some(&cancel),
                16 * 1024 * 1024,
            )
            .map_err(|e| DomainError::Tool(format!("silence detection failed: {e}")))?;
            let log = String::from_utf8_lossy(&out.stderr);
            if !out.status.success() {
                return Err(DomainError::Tool(format!(
                    "silence detection failed: {}",
                    log.lines().last().unwrap_or("").trim()
                )));
            }
            let duration = parse_duration(&log)
                .ok_or_else(|| DomainError::Tool("could not read the clip length".into()))?;
            let mut silences = parse_silences(&log, duration);
            if duration <= MAX_GUARDED_SEC && !silences.is_empty() {
                match analyze_speech(&ffmpeg, &media, 0.0, duration, &cancel) {
                    Ok(profile) => silences = profile.protect_speech(&silences, 0.0),
                    Err(error) => tracing::warn!("cutting by volume only: {error}"),
                }
            }
            Ok(kept_from_silences(
                &silences,
                duration,
                cfg.margin_before,
                cfg.margin_after,
                cfg.min_clip,
            ))
        })
        .await
        .map_err(|e| DomainError::Tool(format!("task join error: {e}")))?
    }
}

fn parse_duration(log: &str) -> Option<f64> {
    let text = log.split("Duration: ").nth(1)?.split(',').next()?;
    let mut parts = text.trim().split(':');
    let hours: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

fn parse_silences(log: &str, duration: f64) -> Vec<(f64, f64)> {
    let value = |line: &str, key: &str| -> Option<f64> {
        line.split(key)
            .nth(1)?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    let mut out = Vec::new();
    let mut open = None;
    for line in log.lines() {
        if let Some(start) = value(line, "silence_start: ") {
            open = Some(start.max(0.0));
        } else if let Some(end) = value(line, "silence_end: ")
            && let Some(start) = open.take()
        {
            out.push((start, end.min(duration)));
        }
    }
    if let Some(start) = open {
        out.push((start, duration));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_length_and_quiet_parts_from_the_ffmpeg_log() {
        let log = "  Duration: 00:01:02.50, start: 0.0\n\
            [silencedetect @ 1] silence_start: -0.01\n\
            [silencedetect @ 1] silence_end: 1.5 | silence_duration: 1.5\n\
            [silencedetect @ 1] silence_start: 60\n";
        assert_eq!(parse_duration(log), Some(62.5));
        assert_eq!(parse_silences(log, 62.5), [(0.0, 1.5), (60.0, 62.5)]);
    }

    #[tokio::test]
    async fn a_quiet_gap_between_two_tones_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let ffmpeg = find_tool("ffmpeg").expect("ffmpeg");
        let wav = dir.path().join("tone.wav");
        // One second of tone, two of silence, one of tone.
        let made = bg_command(&ffmpeg)
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg("sine=frequency=440:duration=4,volume=0:enable='between(t,1,3)'")
            .arg(&wav)
            .status()
            .unwrap();
        assert!(made.success());
        let cfg = SilenceConfig {
            enabled: true,
            threshold_db: -30.0,
            margin_before: 0.1,
            margin_after: 0.1,
            min_cut: 0.25,
            min_clip: 0.2,
        };
        let kept = SilenceCutter::new(ToolPaths::discover())
            .analyze_kept_segments(&wav, &cfg, Arc::new(AtomicBool::new(false)))
            .await
            .unwrap();
        assert_eq!(kept.len(), 2, "{kept:?}");
        assert!((kept[0].end_sec - 1.1).abs() < 0.15, "{kept:?}");
        assert!((kept[1].start_sec - 2.9).abs() < 0.15, "{kept:?}");
    }
}
