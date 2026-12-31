//! Hook rendering and in-hook silence removal.

use super::probe::probe_duration_sec;
use super::probe::probe_has_audio;
use super::render::render_hook_intro_and_prepend_with_audio;
use super::silence::detect_silence_spans;
use super::silence::kept_segments_from_silence_spans;
use super::silence::parse_silence_spans;
use crate::adapters::process;
use crate::adapters::tool_locator::bg_command;
use crate::domain::hook_intro::HookBackgroundAudioPreset;
use crate::domain::hook_intro::HookIntroConfig;
use crate::domain::hook_intro::HookTransition;
use crate::domain::template::SilenceConfig;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[test]
#[ignore = "requires FFmpeg and FFprobe"]
fn renders_hook_effects() {
    use crate::domain::hook_intro::{HookMoment, HookVisualFilter};
    let ffmpeg = std::path::Path::new("ffmpeg");
    let probe = std::path::Path::new("ffprobe");
    let temp = tempfile::tempdir().unwrap();
    let raw = temp.path().join("source.mp4");
    let main = temp.path().join("main.mp4");
    assert!(
        bg_command(ffmpeg)
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=30:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=d=2:r=48000",
                "-ac",
                "2",
                "-c:v",
                "libx264"
            ])
            .arg(&raw)
            .status()
            .unwrap()
            .success()
    );
    for (transition, bg_preset) in [
        (HookTransition::Glitch, HookBackgroundAudioPreset::ClockTick),
        (
            HookTransition::LightPulse,
            HookBackgroundAudioPreset::Heartbeat,
        ),
        (
            HookTransition::SmoothLeft,
            HookBackgroundAudioPreset::SuspenseDrone,
        ),
        (
            HookTransition::Crossfade,
            HookBackgroundAudioPreset::TensionPulse,
        ),
        (HookTransition::WhiteFlash, HookBackgroundAudioPreset::None),
        (HookTransition::ZoomIn, HookBackgroundAudioPreset::None),
        (HookTransition::Blur, HookBackgroundAudioPreset::None),
        (HookTransition::SlideUp, HookBackgroundAudioPreset::None),
        (
            HookTransition::FastDipToBlack,
            HookBackgroundAudioPreset::ClockTick,
        ),
    ] {
        std::fs::copy(&raw, &main).unwrap();
        let cfg = HookIntroConfig {
            enabled: true,
            opening_impact: true,
            transition,
            visual_filter: HookVisualFilter::CinematicContrast,
            background_audio: crate::domain::hook_intro::HookBackgroundAudioConfig {
                preset: bg_preset,
                volume: 0.24,
                asset_id: None,
            },
            moments: [0.1, 1.1]
                .map(|start_sec| HookMoment {
                    start_sec,
                    end_sec: start_sec + 0.8,
                    label: String::new(),
                })
                .to_vec(),
            ..Default::default()
        };
        render_hook_intro_and_prepend_with_audio(
            ffmpeg,
            probe,
            &raw,
            0.0,
            &main,
            &cfg,
            None,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!((probe_duration_sec(probe, &main) - 3.6).abs() < 0.2);
        assert!(probe_has_audio(probe, &main));
    }
}

fn test_silence_config() -> SilenceConfig {
    SilenceConfig {
        enabled: true,
        threshold_db: -32.0,
        margin_before: 0.1,
        margin_after: 0.2,
        min_cut: 0.25,
        min_clip: 0.2,
    }
}

#[test]
fn parses_closed_and_trailing_silence_spans() {
    let stderr = "silence_start: 1.000000\nsilence_end: 2.000000 | silence_duration: 1.000000\nsilence_start: 4.500000";
    assert_eq!(
        parse_silence_spans(stderr, 6.0),
        vec![(1.0, 2.0), (4.5, 6.0)]
    );
}

#[test]
fn removes_silence_but_keeps_configured_speech_margins() {
    let kept =
        kept_segments_from_silence_spans(6.0, &[(1.0, 2.0), (4.0, 5.0)], &test_silence_config());
    assert_eq!(kept, vec![(0.0, 1.1), (1.8, 4.1), (4.8, 6.0)]);
}

#[test]
fn no_detected_silence_keeps_the_complete_hook() {
    assert_eq!(
        kept_segments_from_silence_spans(4.0, &[], &test_silence_config()),
        vec![(0.0, 4.0)]
    );
}

#[test]
#[ignore = "requires FFmpeg; set CLIPFLOW_TEST_FFMPEG to run the real silencedetect integration"]
fn detects_silence_in_a_generated_audio_fixture() {
    let ffmpeg = std::env::var_os("CLIPFLOW_TEST_FFMPEG")
        .map(std::path::PathBuf::from)
        .or_else(|| crate::adapters::tool_locator::find_tool("ffmpeg"))
        .expect("FFmpeg is required for this integration test");
    let temp = tempfile::tempdir().unwrap();
    let wav = temp.path().join("speech-silence-speech.wav");
    let mut generate = bg_command(&ffmpeg);
    generate
        .args([
            "-nostdin",
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=1",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=channel_layout=mono:sample_rate=48000:duration=1",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=1000:sample_rate=48000:duration=2",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=channel_layout=mono:sample_rate=48000:duration=1",
            "-filter_complex",
            "[0:a][1:a][2:a][3:a]concat=n=4:v=0:a=1[a]",
            "-map",
            "[a]",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(&wav);
    let generated =
        process::output(&mut generate, Duration::from_secs(60), None, 1024 * 1024).unwrap();
    assert!(
        generated.status.success(),
        "fixture generation failed: {}",
        String::from_utf8_lossy(&generated.stderr)
    );

    let cancel = AtomicBool::new(false);
    let spans =
        detect_silence_spans(&ffmpeg, &wav, 0.0, 5.0, &test_silence_config(), &cancel).unwrap();
    assert_eq!(spans.len(), 2, "detected spans: {spans:?}");
    assert!((spans[0].0 - 1.0).abs() < 0.05, "first start: {spans:?}");
    assert!((spans[0].1 - 2.0).abs() < 0.05, "first end: {spans:?}");
    assert!((spans[1].0 - 4.0).abs() < 0.05, "second start: {spans:?}");
    assert!((spans[1].1 - 5.0).abs() < 0.05, "second end: {spans:?}");
}
