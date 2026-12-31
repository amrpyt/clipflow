//! Manual check of the hook pipeline against a real video. Downloads a short section,
//! so it is ignored by default:
//! `CLIPFLOW_LIVE_URL=... CLIPFLOW_LIVE_DIR=... cargo test live_hook -- --ignored --nocapture`

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::adapters::speech_detector::{analyze_speech, snap_moments};
use crate::adapters::tool_locator::ToolPaths;
use crate::adapters::yt_dlp::YtDlpAdapter;
use crate::domain::clip::QualityPreset;
use crate::domain::hook_intro::suggest_hook_moments;
use crate::domain::sentences::split_sentences;
use crate::ports::media_source::{MediaSourcePort, SectionDownloadRequest};

#[tokio::test]
#[ignore = "needs network, YouTube and FFmpeg"]
async fn live_hook() {
    let url = std::env::var("CLIPFLOW_LIVE_URL").expect("CLIPFLOW_LIVE_URL");
    let dir = std::path::PathBuf::from(std::env::var("CLIPFLOW_LIVE_DIR").expect("LIVE_DIR"));
    let (from, to) = (1200.0, 1440.0);
    let tools = ToolPaths::discover();
    let ffmpeg = tools.ffmpeg.clone().expect("ffmpeg");
    let source = YtDlpAdapter::new(tools);

    let segments = source.fetch_transcript(&url, None).await.unwrap();
    let in_range: Vec<_> = segments
        .iter()
        .filter(|s| s.start_sec >= from && s.end_sec <= to)
        .collect();
    let timed = in_range.iter().filter(|s| !s.words.is_empty()).count();
    println!(
        "captions: {} total, {} in range, {timed} with word timing",
        segments.len(),
        in_range.len()
    );
    let sentences: Vec<_> = split_sentences(&segments)
        .into_iter()
        .filter(|s| s.start_sec >= from && s.end_sec <= to)
        .collect();
    let mut lengths: Vec<f64> = sentences.iter().map(|s| s.end_sec - s.start_sec).collect();
    lengths.sort_by(f64::total_cmp);
    println!(
        "sentences: {}, median {:.2} s, longest {:.2} s",
        lengths.len(),
        lengths.get(lengths.len() / 2).copied().unwrap_or(0.0),
        lengths.last().copied().unwrap_or(0.0)
    );

    let media = source
        .download_section(
            SectionDownloadRequest {
                url,
                start_sec: from,
                end_sec: to,
                quality: QualityPreset::Mp4480,
                output_dir: dir,
                cookies_file: None,
            },
            Arc::new(AtomicBool::new(false)),
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();
    println!("file: {}", media.file_path.display());
    let origin = media.media_origin_us as f64 / 1e6;
    let duration = source.probe_duration(&media.file_path).await.unwrap();

    let asked = suggest_hook_moments(&segments, from, to, 4);
    let mut snapped = asked.clone();
    snap_moments(
        &ffmpeg,
        &media.file_path,
        origin,
        duration,
        &mut snapped,
        &AtomicBool::new(false),
    );
    for (a, s) in asked.iter().zip(&snapped) {
        println!(
            "moment {:.2}-{:.2} -> {:.2}-{:.2} (file {:.2}-{:.2}) {}",
            a.start_sec,
            a.end_sec,
            s.start_sec,
            s.end_sec,
            s.start_sec - origin,
            s.end_sec - origin,
            a.label
        );
        let file = |t: f64| t - origin;
        let from = (file(a.start_sec) - 2.5).max(0.0);
        let profile = analyze_speech(
            &ffmpeg,
            &media.file_path,
            from,
            file(a.end_sec) + 3.0,
            &AtomicBool::new(false),
        )
        .unwrap();
        let mut sorted = profile.energy.clone();
        sorted.sort_by(f32::total_cmp);
        let loud = sorted[sorted.len() * 3 / 4];
        let db = |t: f64| {
            let i = ((file(t) - from) / profile.frame_sec) as usize;
            20.0 * (profile.energy[i.min(profile.energy.len() - 1)].max(1.0) / loud).log10()
        };
        println!(
            "  level vs speech: start {:.0} -> {:.0} dB, end {:.0} -> {:.0} dB",
            db(a.start_sec),
            db(s.start_sec),
            db(a.end_sec),
            db(s.end_sec)
        );
    }
}
