//! Listen to a stretch of audio: FFmpeg decodes it, `earshot` marks the speech.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::adapters::process;
use crate::adapters::tool_locator::bg_command;
use crate::adapters::tool_locator::ffmpeg_friendly_path;
use crate::domain::edit_plan::KeptSegment;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::hook_intro::HookMoment;
use crate::domain::speech::SpeechProfile;

/// Audio read around a moment so the cut has somewhere to move.
pub const LOOK_BEHIND_SEC: f64 = 2.5;
pub const LOOK_AHEAD_SEC: f64 = 3.0;

pub fn analyze_speech(
    ffmpeg: &Path,
    source: &Path,
    from_sec: f64,
    to_sec: f64,
    cancel: &AtomicBool,
) -> AppResult<SpeechProfile> {
    let mut cmd = bg_command(ffmpeg);
    cmd.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-ss"])
        .arg(format!("{from_sec:.6}"))
        .arg("-t")
        .arg(format!("{:.6}", (to_sec - from_sec).max(0.1)))
        .arg("-i")
        .arg(ffmpeg_friendly_path(source))
        .args(["-map", "0:a:0", "-ac", "1", "-ar"])
        .arg(earshot::SAMPLE_RATE.to_string())
        .args(["-f", "s16le", "pipe:1"]);
    let output = process::output(
        &mut cmd,
        Duration::from_secs(120),
        Some(cancel),
        32 * 1024 * 1024,
    )
    .map_err(|error| DomainError::Tool(format!("speech analysis failed: {error}")))?;
    if !output.status.success() {
        return Err(DomainError::Tool(format!(
            "speech analysis failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }

    let samples: Vec<i16> = output
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|bytes| i16::from_le_bytes(*bytes))
        .collect();
    let speech = earshot::segments(samples.as_slice(), &earshot::SegmenterOptions::default())
        .map(|segment| KeptSegment {
            start_sec: from_sec + f64::from(segment.start_secs()),
            end_sec: from_sec + f64::from(segment.end_secs()),
        })
        .collect();
    let energy = samples
        .chunks(earshot::FRAME_SIZE)
        .map(|frame| {
            let sum: f32 = frame.iter().map(|&v| f32::from(v).powi(2)).sum();
            (sum / frame.len() as f32).sqrt()
        })
        .collect();
    Ok(SpeechProfile {
        offset_sec: from_sec,
        frame_sec: earshot::FRAME_SIZE as f64 / earshot::SAMPLE_RATE as f64,
        energy,
        speech,
    })
}

/// Snap one `[start, end)` range of `source` (file time) into pauses. Audio that
/// cannot be analyzed leaves the range as it was.
pub fn snap_range(
    ffmpeg: &Path,
    source: &Path,
    start: f64,
    end: f64,
    cancel: &AtomicBool,
) -> (f64, f64) {
    let from = (start - LOOK_BEHIND_SEC).max(0.0);
    match analyze_speech(ffmpeg, source, from, end + LOOK_AHEAD_SEC, cancel) {
        Ok(profile) => profile.snap(start, end),
        Err(error) => {
            tracing::warn!("hook cut left as requested: {error}");
            (start, end)
        }
    }
}

/// Snap every hook moment. Moments use the video's clock; `origin_sec` is where
/// `source` starts on that clock and `duration_sec` is its length.
pub fn snap_moments(
    ffmpeg: &Path,
    source: &Path,
    origin_sec: f64,
    duration_sec: f64,
    moments: &mut [HookMoment],
    cancel: &AtomicBool,
) {
    for moment in moments {
        let (start, end) = (moment.start_sec - origin_sec, moment.end_sec - origin_sec);
        if start < 0.0 || end <= start || start >= duration_sec {
            continue;
        }
        let (start, end) = snap_range(ffmpeg, source, start, end.min(duration_sec), cancel);
        moment.start_sec = origin_sec + start;
        moment.end_sec = origin_sec + end.min(duration_sec);
    }
}

#[cfg(all(test, windows))]
pub(crate) mod tests {
    use super::*;
    use crate::adapters::tool_locator::find_tool;

    /// Three sentences with clear pauses, spoken by the Windows built-in voice.
    pub(crate) fn spoken_fixture(path: &Path) -> bool {
        let script = format!(
            "Add-Type -AssemblyName System.Speech; \
             $v = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
             $v.SetOutputToWaveFile('{}'); \
             $v.SpeakSsml('<speak version=\"1.0\" xmlns=\"http://www.w3.org/2001/10/synthesis\" xml:lang=\"en-US\">\
             I will tell you a secret that nobody knows about this story.<break time=\"1200ms\"/>\
             And that is exactly why everything changed for all of us.<break time=\"1200ms\"/>\
             Thank you very much for watching until the end.</speak>'); \
             $v.Dispose()",
            path.display()
        );
        let mut cmd = bg_command(Path::new("powershell.exe"));
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        process::output(&mut cmd, Duration::from_secs(60), None, 1024 * 1024)
            .is_ok_and(|out| out.status.success())
            && path.is_file()
    }

    #[test]
    fn a_cut_in_the_middle_of_a_spoken_sentence_grows_to_the_whole_sentence() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("speech.wav");
        let Some(ffmpeg) = find_tool("ffmpeg") else {
            panic!("ffmpeg is required for this test");
        };
        if !spoken_fixture(&wav) {
            eprintln!("skipped: no Windows speech voice available");
            return;
        }
        let cancel = AtomicBool::new(false);
        let profile = analyze_speech(&ffmpeg, &wav, 0.0, 30.0, &cancel).unwrap();

        // Sentences are the voiced runs separated by the long breaks.
        let mut sentences: Vec<(f64, f64)> = Vec::new();
        for s in &profile.speech {
            match sentences.last_mut() {
                Some(last) if s.start_sec - last.1 < 0.8 => last.1 = s.end_sec,
                _ => sentences.push((s.start_sec, s.end_sec)),
            }
        }
        assert_eq!(sentences.len(), 3, "speech: {:?}", profile.speech);

        let (from, to) = sentences[1];
        let middle = (from + to) / 2.0;
        let (start, end) = profile.snap(middle - 0.3, middle + 0.3);
        println!("sentence {from:.2}-{to:.2}, cut snapped to {start:.2}-{end:.2}");
        for &(s, e) in &sentences {
            for cut in [start, end] {
                assert!(
                    cut <= s + 0.05 || cut >= e - 0.05,
                    "cut {cut} inside {s}-{e}"
                );
            }
        }
        assert!(
            start <= from && end >= to,
            "{start}-{end} lost words of {from}-{to}"
        );
        assert!(start > sentences[0].1 - 0.05 && end < sentences[2].0 + 0.05);
    }
}
