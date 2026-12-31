use std::collections::HashMap;
use std::path::PathBuf;

use crate::adapters::auto_editor::parse_v3_segments;
use crate::adapters::ffmpeg_compositor::generate_rounded_mask_png;
use crate::adapters::yt_dlp::{parse_json3_transcript, parse_vtt_transcript};
use crate::domain::clip::{
    ClipPromptOptions, PromptVideoFormat, build_clip_finder_prompt, build_seo_ab_prompt,
    parse_bulk_timestamps,
};
use crate::domain::template::{
    BackgroundSpec, FrameStyle, LogoOverlay, SilenceConfig, VideoTemplate,
};
use crate::ports::silence::KeptSegment;

fn run_ffmpeg_fixture(command: &mut std::process::Command, description: &str) {
    let mut output = command.output().expect("FFmpeg fixture process must start");
    // On Windows, rapid sequential FFmpeg launches can occasionally return a
    // transient nonzero exit with no diagnostic output. Retry only that case;
    // real FFmpeg errors with stderr still fail immediately.
    for _ in 0..2 {
        if output.status.success() || !output.stderr.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
        output = command.output().expect("FFmpeg fixture process must start");
    }
    assert!(
        output.status.success(),
        "FFmpeg fixture generation failed for {description}: status={}, stdout={}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn parses_bulk_timestamps_in_arabic_and_english_formats() {
    let raw = r#"
    1. 10:15 - 30:22 | مكالمة قوية جداً
    2. [01:02:10 → 01:15:00] رد مفحم
    05:00 to 08:30
    https://youtu.be/abc123 01:00 - 02:30 | كليب من رابط مختلف
    https://www.youtube.com/watch?v=xyz789 | فيديو كامل
    invalid line
    "#;
    let parsed = parse_bulk_timestamps(raw);
    assert_eq!(parsed.len(), 5);
    assert_eq!(parsed[0].start_sec, 615.0);
    assert_eq!(parsed[0].end_sec, 1822.0);
    assert_eq!(parsed[0].title, "مكالمة قوية جداً");
    assert_eq!(parsed[1].start_sec, 3730.0);
    assert_eq!(parsed[1].end_sec, 4500.0);
    assert_eq!(parsed[2].start_sec, 300.0);
    assert_eq!(parsed[2].end_sec, 510.0);
    assert_eq!(parsed[3].url.as_deref(), Some("https://youtu.be/abc123"));
    assert_eq!(parsed[3].start_sec, 60.0);
    assert_eq!(parsed[3].end_sec, 150.0);
    assert_eq!(
        parsed[4].url.as_deref(),
        Some("https://www.youtube.com/watch?v=xyz789")
    );
    assert_eq!(parsed[4].start_sec, 0.0);
    assert_eq!(parsed[4].end_sec, 0.0);
    assert_eq!(parsed[4].title, "فيديو كامل");
}

#[test]
fn parses_auto_editor_v3_and_builds_single_pass_filtergraph() {
    let v3 = r#"{"timebase":"30/1","v":[[{"offset":0,"dur":45},{"offset":90,"dur":60}]]}"#;
    let segs = parse_v3_segments(v3).unwrap();
    assert_eq!(segs.len(), 2);
    assert!((segs[0].start_sec - 0.0).abs() < 1e-6);
    assert!((segs[0].end_sec - 1.5).abs() < 1e-6);
    assert!((segs[1].start_sec - 3.0).abs() < 1e-6);
    assert!((segs[1].end_sec - 5.0).abs() < 1e-6);

    let tpl = VideoTemplate {
        id: "t1".into(),
        name: "Podcast Style".into(),
        frame: FrameStyle {
            scale_pct: 88.0,
            corner_radius_px: 28,
            canvas_width: 1920,
            canvas_height: 1080,
        },
        background: BackgroundSpec::SolidColor {
            hex: "#12121a".into(),
        },
        logos: vec![LogoOverlay {
            asset_id: "logo1".into(),
            x_pct: 4.0,
            y_pct: 4.0,
            width_pct: 12.0,
            opacity: 0.9,
        }],
        silence: SilenceConfig::default(),
        normalize_audio: true,
        created_at: String::new(),
    };
    let mut assets = HashMap::new();
    let logo_dir = tempfile::tempdir().unwrap();
    let logo = logo_dir.path().join("logo.png");
    image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 255, 255, 255]))
        .save(&logo)
        .unwrap();
    assets.insert("logo1".into(), logo);

    let doc = crate::domain::composition::CompositionDocument::from_v1(&tpl);
    let plan = crate::domain::edit_plan::EditPlan::build(
        0,
        0,
        5_000_000,
        5_000_000,
        Some(&[
            crate::domain::edit_plan::TimeIntervalUs {
                start_us: 0,
                end_us: 1_500_000,
            },
            crate::domain::edit_plan::TimeIntervalUs {
                start_us: 3_000_000,
                end_us: 5_000_000,
            },
        ]),
    )
    .unwrap();
    let built = crate::adapters::render_plan::compile_render_plan(
        &doc,
        &Default::default(),
        Some(&plan),
        &assets,
        false,
        Some(PathBuf::from("a.txt")),
        logo_dir.path(),
    )
    .unwrap();
    assert!(
        built
            .script
            .contains("select='between(n,0,44)+between(n,90,149)'")
    );
    assert!(built.script.contains("alphamerge"));
    assert!(built.script.contains("overlay="));
    assert_eq!(built.audio_out_label.as_deref(), Some("[a_out]"));
    for f in built.temp_files {
        let _ = std::fs::remove_file(f);
    }
}

#[test]
fn generates_rounded_corner_mask_png() {
    let tmp = tempfile::NamedTempFile::new().unwrap();
    let mask_path = tmp.path().with_extension("png");
    generate_rounded_mask_png(320, 180, 24, &mask_path).unwrap();
    let img = image::open(&mask_path).unwrap().to_luma8();
    assert_eq!(img.dimensions(), (320, 180));
    assert_eq!(
        img.get_pixel(0, 0)[0],
        0,
        "corner pixel must be transparent"
    );
    assert_eq!(
        img.get_pixel(160, 90)[0],
        255,
        "center pixel must be opaque"
    );
    let _ = std::fs::remove_file(&mask_path);
}

#[test]
fn parses_json3_and_vtt_transcripts_and_builds_prompts() {
    let json3 =
        r#"{"events":[{"tStartMs":1500,"dDurationMs":2000,"segs":[{"utf8":"مرحبا بكم"}]}]}"#;
    let segs = parse_json3_transcript(json3);
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].text, "مرحبا بكم");

    assert!(segs[0].words.is_empty(), "no offsets means no word timing");
    let timed = parse_json3_transcript(
        r#"{"events":[{"tStartMs":1500,"dDurationMs":2000,"segs":[{"utf8":"مرحبا"},{"utf8":" بكم","tOffsetMs":400}]}]}"#,
    );
    let words: Vec<(f64, &str)> = timed[0]
        .words
        .iter()
        .map(|w| (w.start_sec, w.text.as_str()))
        .collect();
    assert_eq!(words, [(1.5, "مرحبا"), (1.9, "بكم")]);

    let vtt = "WEBVTT\n\n00:00:01.000 --> 00:00:03.500\n<c>أهلاً</c> بالجميع\n";
    let segs2 = parse_vtt_transcript(vtt);
    assert_eq!(segs2.len(), 1);
    assert_eq!(segs2[0].text, "أهلاً بالجميع");

    let clip_prompt =
        build_clip_finder_prompt("مناظرة", "مكالمات", &segs, &ClipPromptOptions::default());
    assert!(clip_prompt.contains("HH:MM:SS - HH:MM:SS"));
    assert!(clip_prompt.contains("CLIP:"));
    assert!(clip_prompt.contains("HOOK:"));

    let shorts_prompt = build_clip_finder_prompt(
        "مناظرة",
        "أقوى الردود",
        &segs,
        &ClipPromptOptions {
            video_format: PromptVideoFormat::Shorts,
            duration_hint: "30-45 ثانية".into(),
            clip_count: 4,
            include_hooks: true,
            hook_count_per_clip: 2,
            include_seo: true,
            extra_notes: "ركز على الجمل الحاسمة".into(),
        },
    );
    assert!(shorts_prompt.contains("Shorts"));
    assert!(shorts_prompt.contains("30-45 ثانية"));
    assert!(shorts_prompt.contains("DESC:"));

    let structured = "\
=== CLIP 1 ===
CLIP: 01:10:00 - 01:25:00 | أقوى مواجهة في البث
HOOK: 01:12:10 - 01:12:16 | سؤال صادم
HOOK: 01:20:00 - 01:20:06 | الرد القاطع
HOOK: 02:30:00 - 02:30:05 | خارج نطاق المقطع
DESC: حوار قوي يناقش الفكرة كاملة باختصار.
TAGS: مناظرة، حوار، يوتيوب
";
    let parsed = parse_bulk_timestamps(structured);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].start_sec, 4200.0);
    assert_eq!(parsed[0].end_sec, 5100.0);
    assert_eq!(parsed[0].hooks.len(), 2);
    assert_eq!(parsed[0].hooks[0].label, "سؤال صادم");
    assert_eq!(
        parsed[0].description.as_deref(),
        Some("حوار قوي يناقش الفكرة كاملة باختصار.")
    );
    assert_eq!(parsed[0].tags, vec!["مناظرة", "حوار", "يوتيوب"]);

    let seo_prompt = build_seo_ab_prompt("كليب 1", "مرحبا بكم");
    assert!(seo_prompt.contains("A/B Testing"));
    let _ = KeptSegment {
        start_sec: 0.0,
        end_sec: 1.0,
    };

    let (pct, msg) = crate::adapters::yt_dlp::parse_ffmpeg_dl_progress(
        "frame= 420 fps=90 time=00:05:00.00 bitrate=1200kbits/s speed=4.2x",
        600.0,
    )
    .unwrap();
    assert!((pct - 0.5).abs() < 1e-4);
    assert!(msg.contains("05:00 / 10:00"));
    assert!(msg.contains("4.2x"));
}

#[test]
fn builds_o1_ram_concat_audio_manifest_and_matches_60fps_with_dynaudnorm() {
    use crate::adapters::ffmpeg_compositor::{build_concat_audio_manifest, parse_fps_fraction};

    // 1. Real FPS fraction parser
    assert!((parse_fps_fraction("60/1").unwrap().as_f64() - 60.0).abs() < 1e-3);
    assert_eq!(
        parse_fps_fraction("30000/1001").unwrap(),
        crate::domain::edit_plan::RationalFps {
            num: 30000,
            den: 1001
        }
    );

    // 2. O(1) RAM concat audio manifest for 250 silence cuts (no asplit=250!)
    let segs: Vec<KeptSegment> = (0..250)
        .map(|i| KeptSegment {
            start_sec: i as f64 * 2.0,
            end_sec: i as f64 * 2.0 + 1.2,
        })
        .collect();
    let manifest =
        build_concat_audio_manifest(std::path::Path::new("D:\\clips\\in'put.mp4"), &segs);
    assert!(manifest.contains("inpoint 0.0000"));
    assert!(manifest.contains("outpoint 1.2000"));
    assert_eq!(manifest.matches("inpoint ").count(), 250);

    // 3. Filtergraph at 60fps with normalize_audio=true uses dynaudnorm and r=60 (NO asplit!)
    let tpl = VideoTemplate {
        id: "t60".into(),
        name: "60fps Debate".into(),
        frame: FrameStyle {
            scale_pct: 88.0,
            corner_radius_px: 28,
            canvas_width: 1920,
            canvas_height: 1080,
        },
        background: BackgroundSpec::SolidColor {
            hex: "#12121a".into(),
        },
        logos: Vec::new(),
        silence: SilenceConfig::default(),
        normalize_audio: true,
        created_at: String::new(),
    };
    let doc = crate::domain::composition::CompositionDocument::from_v1(&tpl);
    let plan = crate::domain::edit_plan::EditPlan {
        media_origin_us: 0,
        trim_start_us: 0,
        trim_end_us: 500_000_000,
        kept_intervals: segs
            .iter()
            .map(|s| crate::domain::edit_plan::TimeIntervalUs {
                start_us: (s.start_sec * 1e6).round() as i64,
                end_us: (s.end_sec * 1e6).round() as i64,
            })
            .collect(),
    };
    let probe = crate::adapters::render_plan::SourceProbe {
        fps: crate::domain::edit_plan::RationalFps { num: 60, den: 1 },
        has_audio: true,
        ..Default::default()
    };
    let temp_dir = tempfile::tempdir().unwrap();
    let built = crate::adapters::render_plan::compile_render_plan(
        &doc,
        &probe,
        Some(&plan),
        &HashMap::new(),
        false,
        Some(PathBuf::from("a.txt")),
        temp_dir.path(),
    )
    .unwrap();
    assert!(
        !built.script.contains("asplit="),
        "must NOT use O(N) asplit for audio cuts"
    );
    assert!(
        built.script.contains("r=60/1"),
        "background must match 60fps source"
    );
    assert!(
        built.script.contains("dynaudnorm"),
        "voice leveling filter must be enabled"
    );
    for f in built.temp_files {
        let _ = std::fs::remove_file(f);
    }
}

#[test]
fn yt_dlp_section_args_include_resilient_retries_and_reconnect() {
    let args = crate::adapters::yt_dlp::build_download_args(
        "https://youtu.be/abc",
        10.0,
        70.0,
        crate::domain::clip::QualityPreset::Mp41080,
        std::path::Path::new("out.%(ext)s"),
        None,
        None,
    );
    assert!(args.contains(&"--retries".to_string()));
    assert!(args.contains(&"--fragment-retries".to_string()));
    assert!(args.contains(&"--progress".to_string()));
    assert!(!args.contains(&"--force-keyframes-at-cuts".to_string()));
    assert!(args.iter().any(|a| a.contains("-reconnect 1")));
}

#[test]
fn regression_download_section_preserves_fractional_seconds() {
    let args = crate::adapters::yt_dlp::build_download_args(
        "https://youtu.be/abc",
        10.8,
        30.9,
        crate::domain::clip::QualityPreset::Mp41080,
        std::path::Path::new("out.%(ext)s"),
        None,
        None,
    );
    assert!(
        args.windows(2)
            .any(|p| p[0] == "--download-sections" && p[1] == "*10.800000-30.900000")
    );
}

#[tokio::test]
async fn regression_failed_source_probe_stops_pipeline_before_render() {
    use crate::adapters::{
        auto_editor::AutoEditorAdapter, ffmpeg_compositor::FfmpegCompositor,
        sqlite_store::SqliteStore, tool_locator::ToolPaths, youtube_api::YoutubeApiAdapter,
        yt_dlp::YtDlpAdapter,
    };
    use crate::domain::{
        clip::QualityPreset,
        job::{BulkJob, JobStage},
    };
    use crate::ports::repository::StorePort;
    use crate::services::pipeline::PipelineService;
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("original.mp4");
    std::fs::write(&source, b"original").unwrap();
    let store = Arc::new(SqliteStore::open(&dir.path().join("test.db")).unwrap());
    let mut settings = store.get_settings().unwrap();
    settings.output_dir = dir.path().join("out").to_string_lossy().into_owned();
    store.save_settings(&settings).unwrap();
    let tools = ToolPaths {
        yt_dlp: None,
        ffmpeg: None,
        ffprobe: None,
        auto_editor: None,
        deno: None,
    };
    let pipeline = PipelineService::new(
        store.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools)),
        Arc::new(YoutubeApiAdapter::new()),
    );
    for (id, start, end) in [("probe-full", 0.0, 0.0), ("probe-range", 1.0, 3.0)] {
        pipeline
            .enqueue(BulkJob {
                id: id.into(),
                url: String::new(),
                title: "probe".into(),
                start_sec: start,
                end_sec: end,
                quality: QualityPreset::Mp4720,
                template_id: None,
                composition_snapshot: None,
                local_source_path: Some(source.to_string_lossy().into_owned()),
                silence_override: Some(SilenceConfig {
                    enabled: false,
                    ..SilenceConfig::default()
                }),
                target_account_id: None,
                hook_intro: None,
                auto_publish: None,
                stage: JobStage::Queued,
                progress: 0.0,
                status_message: String::new(),
                raw_file_path: None,
                output_file_path: None,
                youtube_video_id: None,
                youtube_url: None,
                error: None,
                warnings: Vec::new(),
                download_only: false,
                created_at: crate::domain::time::utc_now_rfc3339(),
            })
            .unwrap();
        let job = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let job = store.get_job(id).unwrap().unwrap();
                if matches!(job.stage, JobStage::Failed | JobStage::Ready) {
                    break job;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(job.stage, JobStage::Failed);
        assert!(
            job.error
                .as_deref()
                .unwrap_or("")
                .contains("could not determine source duration"),
            "{:?}",
            job.error
        );
        assert!(job.output_file_path.is_none());
    }
    assert_eq!(std::fs::read(&source).unwrap(), b"original");
}

#[tokio::test]
async fn regression_cancelled_attempt_must_stop_before_retry() {
    use crate::adapters::{
        auto_editor::AutoEditorAdapter, ffmpeg_compositor::FfmpegCompositor,
        sqlite_store::SqliteStore, tool_locator::ToolPaths, youtube_api::YoutubeApiAdapter,
    };
    use crate::domain::{
        clip::{QualityPreset, TranscriptSegment, VideoMetadata},
        error::{AppResult, DomainError},
        job::{BulkJob, JobStage},
    };
    use crate::ports::{
        media_source::{AcquisitionResult, MediaSourcePort, SectionDownloadRequest},
        repository::StorePort,
    };
    use crate::services::pipeline::PipelineService;
    use std::{
        path::Path,
        sync::{Arc, atomic::AtomicBool},
    };
    struct BlockedMedia {
        entered: tokio::sync::Notify,
        release: tokio::sync::Notify,
    }
    #[async_trait::async_trait]
    impl MediaSourcePort for BlockedMedia {
        async fn fetch_metadata(&self, _: &str, _: Option<&str>) -> AppResult<VideoMetadata> {
            unreachable!()
        }
        async fn fetch_transcript(
            &self,
            _: &str,
            _: Option<&str>,
        ) -> AppResult<Vec<TranscriptSegment>> {
            unreachable!()
        }
        async fn extract_frame_png(&self, _: &str, _: f64) -> AppResult<Vec<u8>> {
            unreachable!()
        }
        async fn download_section(
            &self,
            _: SectionDownloadRequest,
            _: Arc<AtomicBool>,
            _: Box<dyn Fn(f32, String) + Send + Sync>,
        ) -> AppResult<AcquisitionResult> {
            self.entered.notify_one();
            self.release.notified().await;
            Err(DomainError::Tool("stopped".into()))
        }
        async fn probe_duration(&self, _: &Path) -> AppResult<f64> {
            unreachable!()
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open(&dir.path().join("test.db")).unwrap());
    let mut settings = store.get_settings().unwrap();
    settings.output_dir = dir.path().join("out").to_string_lossy().into_owned();
    store.save_settings(&settings).unwrap();
    let media = Arc::new(BlockedMedia {
        entered: Default::default(),
        release: Default::default(),
    });
    let tools = ToolPaths {
        yt_dlp: None,
        ffmpeg: None,
        ffprobe: None,
        auto_editor: None,
        deno: None,
    };
    let pipeline = PipelineService::new(
        store.clone(),
        media.clone(),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools)),
        Arc::new(YoutubeApiAdapter::new()),
    );
    let job = BulkJob {
        id: "cancel-race".into(),
        url: "https://youtu.be/test".into(),
        title: "race".into(),
        start_sec: 0.0,
        end_sec: 0.0,
        quality: QualityPreset::Mp4720,
        template_id: None,
        composition_snapshot: None,
        local_source_path: None,
        silence_override: None,
        target_account_id: None,
        hook_intro: None,
        auto_publish: None,
        stage: JobStage::Queued,
        progress: 0.0,
        status_message: String::new(),
        raw_file_path: None,
        output_file_path: None,
        youtube_video_id: None,
        youtube_url: None,
        error: None,
        warnings: Vec::new(),
        download_only: false,
        created_at: crate::domain::time::utc_now_rfc3339(),
    };
    pipeline.enqueue(job.clone()).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), media.entered.notified())
        .await
        .unwrap();
    pipeline.cancel_job(&job.id).unwrap();
    assert!(
        pipeline.retry_job(&job.id).is_err(),
        "retry must not overlap a cancelled but still running attempt"
    );
    media.release.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if pipeline.retry_job(&job.id).is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), media.entered.notified())
        .await
        .unwrap();
    assert_eq!(
        store.get_job(&job.id).unwrap().unwrap().stage,
        JobStage::Downloading
    );
    pipeline.cancel_job(&job.id).unwrap();
    assert_eq!(
        pipeline.clear_finished_jobs().unwrap(),
        0,
        "clear must not remove active cancelled jobs"
    );
    let (deleted, ()) = tokio::join!(pipeline.delete_job(&job.id), async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(
            store.get_job(&job.id).unwrap().is_some(),
            "delete must await the worker"
        );
        media.release.notify_one();
    });
    deleted.unwrap();
    assert!(store.get_job(&job.id).unwrap().is_none());
}

#[tokio::test]
async fn regression_fractional_long_gop_acquisition_and_render() {
    use crate::adapters::{
        ffmpeg_compositor::FfmpegCompositor, tool_locator::ToolPaths, yt_dlp::YtDlpAdapter,
    };
    use crate::domain::{
        clip::QualityPreset, composition::CompositionDocument, edit_plan::EditPlan,
    };
    use crate::ports::{
        compositor::{RenderRequest, VideoCompositorPort},
        media_source::{MediaSourcePort, SectionDownloadRequest},
    };
    use std::sync::{Arc, atomic::AtomicBool};
    let tools = ToolPaths::discover();
    let (Some(ffmpeg), Some(ffprobe), Some(_)) = (&tools.ffmpeg, &tools.ffprobe, &tools.yt_dlp)
    else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.mp4");
    let status = std::process::Command::new(ffmpeg)
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=30:duration=6",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=6",
            "-c:v",
            "libx264",
            "-g",
            "90",
            "-keyint_min",
            "90",
            "-sc_threshold",
            "0",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
        ])
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success());
    let bytes = std::fs::read(&source).unwrap();
    let app = axum::Router::new().route(
        "/source.mp4",
        axum::routing::get(move || {
            let bytes = bytes.clone();
            async move { ([(axum::http::header::CONTENT_TYPE, "video/mp4")], bytes) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let media = YtDlpAdapter::new(tools.clone());
    let cancel = Arc::new(AtomicBool::new(false));
    let acq = media
        .download_section(
            SectionDownloadRequest {
                url: format!("http://{addr}/source.mp4"),
                start_sec: 1.8,
                end_sec: 3.9,
                quality: QualityPreset::Mp4720,
                output_dir: dir.path().join("acquisition"),
                cookies_file: None,
            },
            cancel.clone(),
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();
    server.abort();
    assert_eq!(acq.media_origin_us, 1_800_000);
    let dur = media.probe_duration(&acq.file_path).await.unwrap();
    let plan = EditPlan::build(
        acq.media_origin_us,
        acq.requested_start_us,
        acq.requested_end_us,
        (dur * 1e6).round() as i64,
        None,
    )
    .unwrap();
    assert_eq!(plan.total_output_us(), 2_100_000);
    let mut doc = CompositionDocument::neutral();
    doc.canvas.width = 320;
    doc.canvas.height = 180;
    let output = dir.path().join("final.mp4");
    let compositor = FfmpegCompositor::new(tools.clone());
    compositor
        .render_single_pass(
            RenderRequest {
                input_video: acq.file_path,
                output_video: output.clone(),
                template: None,
                composition: Some(doc),
                asset_paths: HashMap::new(),
                kept_segments: None,
                edit_plan: Some(plan),
            },
            cancel,
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();
    let probe = std::process::Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=nb_frames,duration",
            "-of",
            "json",
        ])
        .arg(&output)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let data: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
    assert_eq!(data["streams"][0]["nb_frames"], "63", "{data}");
    let duration: f64 = data["streams"][0]["duration"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((duration - 2.1).abs() < 0.034, "{data}");
    assert!(source.is_file());
}

#[test]
fn youtube_chunked_upload_splits_into_valid_256kb_aligned_content_ranges() {
    use crate::adapters::youtube_api::compute_upload_chunks;

    let total = 20 * 1024 * 1024 + 500; // ~20 MB
    let chunks = compute_upload_chunks(total, 8 * 1024 * 1024);
    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0], (0, 8 * 1024 * 1024 - 1));
    assert_eq!(chunks[1], (8 * 1024 * 1024, 16 * 1024 * 1024 - 1));
    assert_eq!(chunks[2], (16 * 1024 * 1024, total - 1));
}

#[test]
fn parses_hls_and_selects_exact_overlapping_segments() {
    use crate::adapters::hls::{
        HlsFallbackReason, parse_vod_playlist, select_overlapping_segments,
    };

    let vod = "\
#EXTM3U
#EXT-X-VERSION:3
#EXT-X-MEDIA-SEQUENCE:10
#EXTINF:5.000,
seg0.ts
#EXTINF:5.000,
/abs/seg1.ts
#EXTINF:5.000,
https://cdn.example/seg2.ts
#EXTINF:5.000,
seg3.ts
#EXT-X-ENDLIST
";
    let segs = parse_vod_playlist("https://host.test/live/index.m3u8", vod)
        .unwrap()
        .segments;
    assert_eq!(segs.len(), 4);
    assert_eq!(segs[0].sequence, 10);
    assert_eq!(segs[0].url, "https://host.test/live/seg0.ts");
    assert_eq!(segs[1].url, "https://host.test/abs/seg1.ts");
    assert_eq!(segs[2].url, "https://cdn.example/seg2.ts");

    // Request exact [5s, 10s): must reject edge-only seg0 [0..5) and seg2 [10..15)!
    let (selected, origin_us) = select_overlapping_segments(&segs, 5_000_000, 10_000_000);
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].sequence, 11);
    assert_eq!(origin_us, 5_000_000);

    // Unsupported playlists must fail with typed fallback reasons
    assert_eq!(
        parse_vod_playlist(
            "https://h/p.m3u8",
            "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128\n#EXTINF:5,\na.ts\n#EXT-X-ENDLIST"
        ),
        Err(HlsFallbackReason::Encrypted)
    );
    assert_eq!(
        parse_vod_playlist("https://h/p.m3u8", "#EXTM3U\n#EXTINF:5,\na.ts\n"),
        Err(HlsFallbackReason::LivePlaylist)
    );
    assert_eq!(
        parse_vod_playlist(
            "https://h/p.m3u8",
            "#EXTM3U\n#EXT-X-DISCONTINUITY\n#EXTINF:5,\na.ts\n#EXT-X-ENDLIST"
        )
        .unwrap()
        .segments
        .len(),
        1
    );
    assert_eq!(
        parse_vod_playlist(
            "https://h/p.m3u8",
            "#EXTM3U\n#EXT-X-BYTERANGE:100@0\n#EXTINF:5,\na.ts\n#EXT-X-ENDLIST"
        ),
        Err(HlsFallbackReason::ByteRange)
    );
    assert_eq!(
        parse_vod_playlist(
            "https://h/p.m3u8",
            "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:5,\na.ts\n#EXT-X-ENDLIST"
        )
        .unwrap()
        .init_map_url
        .as_deref(),
        Some("https://h/init.mp4")
    );
}

#[test]
fn hls_local_playlist_preserves_discontinuity_boundaries_and_sequence_after_selection() {
    use crate::adapters::hls::{parse_vod_playlist, select_overlapping_segments, write_local_m3u8};

    let body = "\\
#EXTM3U
#EXT-X-VERSION:6
#EXT-X-DISCONTINUITY-SEQUENCE:7
#EXTINF:5.0,
seg0.m4s
#EXT-X-DISCONTINUITY
#EXTINF:5.0,
seg1.m4s
#EXTINF:5.0,
seg2.m4s
#EXT-X-DISCONTINUITY
#EXTINF:5.0,
seg3.m4s
#EXT-X-ENDLIST
";
    let parsed = parse_vod_playlist("https://cdn.example.com/live.m3u8", body).unwrap();
    let dir = tempfile::tempdir().unwrap();

    let paths = parsed
        .segments
        .iter()
        .map(|s| dir.path().join(s.url.rsplit('/').next().unwrap()))
        .collect::<Vec<_>>();
    let all_playlist =
        write_local_m3u8(dir.path(), "all.m3u8", None, &parsed.segments, &paths).unwrap();
    let all = std::fs::read_to_string(all_playlist).unwrap();
    assert!(
        all.lines()
            .any(|line| line == "#EXT-X-DISCONTINUITY-SEQUENCE:7")
    );
    assert_eq!(
        all.lines()
            .filter(|line| *line == "#EXT-X-DISCONTINUITY")
            .count(),
        2,
        "every source timestamp reset must survive local playlist rewriting"
    );

    let (selected, _) = select_overlapping_segments(&parsed.segments, 5_000_000, 10_000_000);
    let selected_paths = vec![paths[1].clone()];
    let selected_playlist = write_local_m3u8(
        dir.path(),
        "selected.m3u8",
        None,
        &selected,
        &selected_paths,
    )
    .unwrap();
    let selected_text = std::fs::read_to_string(selected_playlist).unwrap();
    assert!(
        selected_text
            .lines()
            .any(|line| line == "#EXT-X-DISCONTINUITY-SEQUENCE:8")
    );
    assert!(
        !selected_text
            .lines()
            .any(|line| line == "#EXT-X-DISCONTINUITY")
    );
}

#[test]
fn regression_hls_mux_does_not_double_apply_long_stream_origin_drift() {
    use crate::adapters::tool_locator::ToolPaths;
    use std::process::Command;

    let tools = ToolPaths::discover();
    let Some(ffmpeg) = tools.ffmpeg.as_deref() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.mp4");
    let video_segment = dir.path().join("video.ts");
    let audio_segment = dir.path().join("audio.ts");

    // The content is only 12s, but its source PTS origins represent a clip selected
    // after 30 minutes from separate audio/video playlists whose EXTINF sums differ
    // by 384ms. FFmpeg's HLS demuxer already honors the segment PTS; applying the
    // cumulative EXTINF difference again shifts audio twice.
    let generated = Command::new(ffmpeg)
        .args([
            "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
            "color=c=black:s=160x90:r=10:d=12,drawbox=x=0:y=0:w=160:h=90:color=white:t=fill:enable='lt(mod(t\\,3)\\,0.2)'",
            "-f", "lavfi", "-i",
            "aevalsrc=if(lt(mod(t\\,3)\\,0.2)\\,0.8*sin(2*PI*1000*t)\\,0):s=48000:d=12",
            "-c:v", "libx264", "-preset", "ultrafast", "-g", "100", "-c:a", "aac",
            "-b:a", "64k", "-shortest",
        ])
        .arg(&source)
        .status()
        .unwrap();
    assert!(generated.success(), "could not generate sync fixture");

    for (stream, offset, segment) in [
        ("0:v:0", "1800.000", &video_segment),
        ("0:a:0", "1799.616", &audio_segment),
    ] {
        let is_video = stream == "0:v:0";
        let mut command = Command::new(ffmpeg);
        command
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-itsoffset",
                offset,
                "-i",
            ])
            .arg(&source)
            .args(["-map", stream]);
        if is_video {
            command.args(["-an", "-c:v", "copy"]);
        } else {
            command.args(["-vn", "-c:a", "copy"]);
        }
        let result = command
            .args(["-mpegts_copyts", "1", "-f", "mpegts"])
            .arg(segment)
            .status()
            .unwrap();
        assert!(
            result.success(),
            "could not generate timestamped HLS segment"
        );
    }

    let video_playlist = dir.path().join("video.m3u8");
    let audio_playlist = dir.path().join("audio.m3u8");
    for (playlist, segment) in [(&video_playlist, "video.ts"), (&audio_playlist, "audio.ts")] {
        std::fs::write(
            playlist,
            format!(
                "#EXTM3U\n#EXT-X-VERSION:6\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-TARGETDURATION:12\n#EXT-X-MEDIA-SEQUENCE:0\n#EXTINF:12.000000,\n{segment}\n#EXT-X-ENDLIST\n"
            ),
        )
        .unwrap();
    }

    let output = dir.path().join("muxed.mp4");
    let muxed = crate::adapters::yt_dlp::build_hls_mux_command(
        ffmpeg,
        &video_playlist,
        Some(&audio_playlist),
        &output,
    )
    .status()
    .unwrap();
    assert!(muxed.success(), "could not mux timestamped HLS fixture");

    let video_log = Command::new(ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(&output)
        .args([
            "-vf",
            "blackdetect=d=0.1:pix_th=0.1",
            "-an",
            "-f",
            "null",
            "-",
        ])
        .output()
        .unwrap();
    let audio_log = Command::new(ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(&output)
        .args([
            "-vn",
            "-af",
            "silencedetect=noise=-30dB:d=0.5",
            "-f",
            "null",
            "-",
        ])
        .output()
        .unwrap();
    assert!(video_log.status.success());
    assert!(audio_log.status.success());

    let parse_events = |bytes: &[u8], key: &str| -> Vec<f64> {
        String::from_utf8_lossy(bytes)
            .lines()
            .filter_map(|line| {
                line.split_once(&format!("{key}:"))
                    .and_then(|(_, value)| value.split_whitespace().next())
                    .and_then(|value| value.parse::<f64>().ok())
            })
            .collect()
    };
    let video_events = parse_events(&video_log.stderr, "black_end");
    let audio_events = parse_events(&audio_log.stderr, "silence_end");
    assert!(
        video_events.len() >= 3,
        "video flash events were not detected"
    );
    assert!(
        audio_events.len() >= 3,
        "audio pulse events were not detected"
    );
    let max_drift = video_events
        .iter()
        .zip(audio_events.iter())
        .map(|(video, audio)| (video - audio).abs())
        .fold(0.0f64, f64::max);
    assert!(
        max_drift <= 0.15,
        "HLS audio/video drifted by {max_drift:.3}s; cumulative EXTINF offset must not be applied twice (video={video_events:?}, audio={audio_events:?})"
    );
}

#[tokio::test]
async fn hls_bounded_downloader_handles_429_invalid_html_and_cancellation() {
    use crate::adapters::hls::{HlsSegment, download_segments_to_dir};
    use axum::Router;
    use axum::http::{HeaderValue, StatusCode, header};
    use axum::response::IntoResponse;
    use axum::routing::get;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    let hits_seg0 = Arc::new(AtomicUsize::new(0));
    let h0 = hits_seg0.clone();

    // Valid minimal MPEG-TS packet (188 bytes starting with 0x47 sync byte, repeated 4x = 752 bytes)
    let mut valid_ts = Vec::with_capacity(188 * 4);
    for _ in 0..4 {
        valid_ts.push(0x47);
        valid_ts.extend_from_slice(&[0u8; 187]);
    }
    let ts_ok = valid_ts.clone();
    let ts_ok2 = valid_ts.clone();

    let app = Router::new()
        .route(
            "/seg0.ts",
            get(move || {
                let h0 = h0.clone();
                let ts_ok = ts_ok.clone();
                async move {
                    if h0.fetch_add(1, Ordering::SeqCst) == 0 {
                        // First hit returns 429 with Retry-After: 0
                        (
                            StatusCode::TOO_MANY_REQUESTS,
                            [(header::RETRY_AFTER, HeaderValue::from_static("0"))],
                            "rate limited",
                        )
                            .into_response()
                    } else {
                        (StatusCode::OK, ts_ok).into_response()
                    }
                }
            }),
        )
        .route(
            "/seg1.ts",
            get(move || async move { (StatusCode::OK, ts_ok2.clone()).into_response() }),
        )
        .route(
            "/bad.ts",
            get(|| async { (StatusCode::OK, "<html><body>Not a video</body></html>") }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    // 1. Valid segments with 429 retry-after must succeed and leave 0 .part files
    let work1 = tempfile::tempdir().unwrap();
    let segs = vec![
        HlsSegment {
            sequence: 0,
            url: format!("http://{addr}/seg0.ts"),
            start_us: 0,
            duration_us: 5_000_000,
            discontinuity_before: false,
            discontinuity_sequence: 0,
        },
        HlsSegment {
            sequence: 1,
            url: format!("http://{addr}/seg1.ts"),
            start_us: 5_000_000,
            duration_us: 5_000_000,
            discontinuity_before: false,
            discontinuity_sequence: 0,
        },
    ];
    let paths = download_segments_to_dir(
        &segs,
        work1.path(),
        Arc::new(AtomicBool::new(false)),
        Arc::new(|_, _| {}),
    )
    .await
    .unwrap();
    assert_eq!(paths.len(), 2);
    assert!(
        hits_seg0.load(Ordering::SeqCst) >= 2,
        "must have retried after 429"
    );
    let leftover_parts: Vec<_> = std::fs::read_dir(work1.path())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("part"))
        .collect();
    assert!(leftover_parts.is_empty(), "no .part files may remain");

    // 2. HTML error body must be rejected as invalid MPEG-TS
    let work2 = tempfile::tempdir().unwrap();
    let bad_segs = vec![HlsSegment {
        sequence: 0,
        url: format!("http://{addr}/bad.ts"),
        start_us: 0,
        duration_us: 5_000_000,
        discontinuity_before: false,
        discontinuity_sequence: 0,
    }];
    let bad_res = download_segments_to_dir(
        &bad_segs,
        work2.path(),
        Arc::new(AtomicBool::new(false)),
        Arc::new(|_, _| {}),
    )
    .await;
    assert!(
        bad_res.is_err(),
        "HTML body must be rejected as non-MPEG-TS"
    );

    // 3. Pre-cancelled flag exits cleanly without downloading
    let work3 = tempfile::tempdir().unwrap();
    let cancel_res = download_segments_to_dir(
        &segs,
        work3.path(),
        Arc::new(AtomicBool::new(true)),
        Arc::new(|_, _| {}),
    )
    .await;
    assert!(cancel_res.is_err());

    server.abort();
}

#[test]
fn edit_plan_trims_spillover_intersects_silence_and_maps_source_to_output() {
    use crate::domain::edit_plan::{EditPlan, TimeIntervalUs};

    // Suppose HLS downloaded segments starting at 10.0s (origin=10s) of total duration 20s (10s..30s).
    // User requested [13.0s, 27.0s) -> local trim bounds [3.0s, 17.0s).
    let speech = vec![
        TimeIntervalUs {
            start_us: 1_000_000,
            end_us: 6_000_000,
        }, // clipped to [3s, 6s) = 3s
        TimeIntervalUs {
            start_us: 9_000_000,
            end_us: 12_000_000,
        }, // kept as [9s, 12s) = 3s
        TimeIntervalUs {
            start_us: 15_000_000,
            end_us: 19_000_000,
        }, // clipped to [15s, 17s) = 2s
    ];
    let plan = EditPlan::build(
        10_000_000,
        13_000_000,
        27_000_000,
        20_000_000,
        Some(&speech),
    )
    .unwrap();
    assert_eq!(plan.kept_intervals.len(), 3);
    assert_eq!(plan.total_output_us(), 8_000_000);
    // Source 14.0s (local 4.0s) -> output 1.0s
    assert_eq!(plan.map_source_to_output_us(14_000_000), Some(1_000_000));
    // Source 17.0s (local 7.0s, in silence gap) -> None
    assert_eq!(plan.map_source_to_output_us(17_000_000), None);
    // Source 20.0s (local 10.0s) -> 3.0s + 1.0s = 4.0s
    assert_eq!(plan.map_source_to_output_us(20_000_000), Some(4_000_000));

    // All-silent result must return an explicit validation error (never 0s corrupt file)
    let empty_err = EditPlan::build(0, 0, 10_000_000, 10_000_000, Some(&[]));
    assert!(empty_err.is_err());
}

#[test]
fn composition_v2_validation_migration_and_sqlite_revisions_guard_assets() {
    use crate::adapters::sqlite_store::SqliteStore;
    use crate::domain::composition::{
        CURRENT_SCHEMA_VERSION, ChannelBinding, CompositionDocument, ImageLayer, LayerSpec,
        LayerTransform,
    };
    use crate::ports::repository::StorePort;

    // 1. V1 -> V2 lossless migration preserves top-left logo anchor & exact opacity
    let v1 = VideoTemplate {
        id: "tpl-v1".into(),
        name: "Channel A".into(),
        frame: FrameStyle {
            scale_pct: 88.0,
            corner_radius_px: 27,
            canvas_width: 1920,
            canvas_height: 1080,
        },
        background: BackgroundSpec::SolidColor {
            hex: "#101018".into(),
        },
        logos: vec![
            LogoOverlay {
                asset_id: "asset_a".into(),
                x_pct: 80.0,
                y_pct: 5.0,
                width_pct: 12.0,
                opacity: 0.5,
            },
            LogoOverlay {
                asset_id: "asset_b".into(),
                x_pct: 5.0,
                y_pct: 5.0,
                width_pct: 10.0,
                opacity: 0.0,
            },
        ],
        silence: SilenceConfig::default(),
        normalize_audio: true,
        created_at: "2026-12-11T00:00:00Z".into(),
    };
    let mut v2 = CompositionDocument::from_v1(&v1);
    assert_eq!(v2.schema_version, CURRENT_SCHEMA_VERSION);
    v2.validate().unwrap();
    match &v2.layers[1] {
        LayerSpec::Image(img) => {
            assert_eq!(img.transform.anchor_x, 0.0);
            assert_eq!(img.transform.anchor_y, 0.0);
            assert!((img.opacity - 0.5).abs() < 1e-6);
        }
        _ => panic!("expected image layer"),
    }
    match &v2.layers[2] {
        LayerSpec::Image(img) => assert_eq!(img.opacity, 0.0, "0% opacity must never be clamped"),
        _ => panic!("expected image layer"),
    }

    // 2. Validation rejects future schemaVersion, odd canvas, invalid opacity, path traversal assetId
    let mut bad = v2.clone();
    bad.schema_version = 99;
    assert!(bad.validate().is_err());

    let mut bad_dim = v2.clone();
    bad_dim.canvas.width = 1921;
    assert!(bad_dim.validate().is_err());

    let mut bad_asset = v2.clone();
    bad_asset.layers.push(LayerSpec::Image(ImageLayer {
        id: "evil".into(),
        asset_id: "../secret.png".into(),
        visible: true,
        locked: false,
        transform: LayerTransform {
            x: 0.5,
            y: 0.5,
            width: 0.1,
            height: None,
            anchor_x: 0.5,
            anchor_y: 0.5,
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            fit: "contain".into(),
        },
        opacity: 0.5,
    }));
    assert!(bad_asset.validate().is_err());

    // 3. SQLite immutable revisions + asset-in-use guard + channel binding
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("test.db")).unwrap();
    v2.revision_id = "rev-1".into();
    v2.created_at = "2026-12-11T01:00:00Z".into();
    store.save_composition_revision(&v2).unwrap();

    let mut v2_rev2 = v2.clone();
    v2_rev2.revision_id = "rev-2".into();
    v2_rev2.name = "Channel A v2".into();
    v2_rev2.created_at = "2026-12-11T02:00:00Z".into();
    store.save_composition_revision(&v2_rev2).unwrap();

    let revs = store.list_composition_revisions("tpl-v1").unwrap();
    assert_eq!(revs.len(), 2);
    assert_eq!(revs[0].revision_id, "rev-2");
    assert_eq!(revs[1].revision_id, "rev-1");
    assert!(store.asset_is_referenced("asset_a").unwrap());
    assert!(!store.asset_is_referenced("unused_asset").unwrap());

    store
        .upsert_channel_binding(&ChannelBinding {
            channel_key: "UC_TEST".into(),
            template_id: "tpl-v1".into(),
            updated_at: "2026-12-11T02:00:00Z".into(),
        })
        .unwrap();
    assert_eq!(store.list_channel_bindings().unwrap().len(), 1);
}

#[tokio::test]
async fn regression_hls_failed_sibling_leaves_no_detached_downloads() {
    use crate::adapters::hls::{HlsSegment, download_dual_streams};
    use axum::{Router, http::StatusCode, routing::get};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    let slow_started = Arc::new(tokio::sync::Notify::new());
    let app = Router::new()
        .route(
            "/slow",
            get({
                let started = slow_started.clone();
                move || {
                    let started = started.clone();
                    async move {
                        started.notify_one();
                        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                        let mut bytes = vec![0u8; 376];
                        bytes[0] = 0x47;
                        bytes[188] = 0x47;
                        bytes
                    }
                }
            }),
        )
        .route(
            "/bad",
            get(move || {
                let started = slow_started.clone();
                async move {
                    started.notified().await;
                    StatusCode::FORBIDDEN
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let video_dir = dir.path().join("video");
    let audio_dir = dir.path().join("audio");
    let segment = |name| HlsSegment {
        sequence: 0,
        url: format!("http://{addr}/{name}"),
        start_us: 0,
        duration_us: 1_000_000,
        discontinuity_before: false,
        discontinuity_sequence: 0,
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let progress = Arc::new(AtomicUsize::new(0));
    let count = progress.clone();
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        download_dual_streams(
            (&[segment("slow")], &video_dir),
            (&[segment("bad")], &audio_dir),
            Arc::new(AtomicUsize::new(0)),
            cancel.clone(),
            Arc::new(move |_, _| {
                count.fetch_add(1, Ordering::SeqCst);
            }),
        ),
    )
    .await
    .unwrap();
    assert!(result.is_err());
    assert!(
        !cancel.load(Ordering::SeqCst),
        "fallback must not be mistaken for user cancellation"
    );
    let at_return = progress.load(Ordering::SeqCst);
    tokio::time::sleep(std::time::Duration::from_millis(350)).await;
    assert_eq!(
        progress.load(Ordering::SeqCst),
        at_return,
        "sibling kept working after return"
    );
    assert!(
        !video_dir.join("seg_00000.ts").exists(),
        "failed sibling should stop pending download"
    );
    server.abort();
}

#[tokio::test]
async fn render_plan_pixel_verifies_logo_opacity_0_25_50_75_100_and_transparent_png() {
    use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
    use crate::adapters::tool_locator::ToolPaths;
    use crate::domain::composition::{
        AudioPolicy, CURRENT_SCHEMA_VERSION, CanvasBackground, CanvasSpec, CompositionDocument,
        CropRect, ExportPolicy, ImageLayer, LayerSpec, LayerTransform, SourceVideoLayer,
    };
    use crate::ports::compositor::VideoCompositorPort;

    let tools = ToolPaths::discover();
    if tools.ffmpeg.is_none() {
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let frame_path = dir.path().join("src.png");
    let logo_path = dir.path().join("logo_transparent.png");

    // Dark blue-black source frame (16, 16, 24)
    image::RgbImage::from_pixel(640, 360, image::Rgb([16, 16, 24]))
        .save(&frame_path)
        .unwrap();

    // 200x200 PNG with transparent outer border (alpha=0) and solid pure red center (255, 0, 0, 255)
    let mut logo_img = image::RgbaImage::from_pixel(200, 200, image::Rgba([0, 0, 0, 0]));
    for y in 60..140 {
        for x in 60..140 {
            logo_img.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
        }
    }
    logo_img.save(&logo_path).unwrap();

    let mut assets = HashMap::new();
    assets.insert("logo_red".into(), logo_path);
    let compositor = FfmpegCompositor::new(tools.clone());

    let mut measured_red = Vec::new();
    for &op in &[0.0f32, 0.25, 0.50, 0.75, 1.0] {
        let doc = CompositionDocument {
            schema_version: CURRENT_SCHEMA_VERSION,
            template_id: "op-test".into(),
            revision_id: format!("rev-{op}"),
            name: "Opacity Gate".into(),
            canvas: CanvasSpec {
                width: 640,
                height: 360,
                fps_mode: "source".into(),
                fixed_fps: None,
                background: CanvasBackground::Solid {
                    color: "#101018".into(),
                },
            },
            layers: vec![
                LayerSpec::SourceVideo(SourceVideoLayer {
                    id: "main".into(),
                    visible: true,
                    locked: false,
                    crop: CropRect {
                        left: 0.1,
                        top: 0.0,
                        right: 0.1,
                        bottom: 0.0,
                    },
                    transform: LayerTransform {
                        x: 0.5,
                        y: 0.5,
                        width: 1.0,
                        height: Some(1.0),
                        anchor_x: 0.5,
                        anchor_y: 0.5,
                        rotation_deg: 0.0,
                        flip_h: false,
                        flip_v: false,
                        fit: "contain".into(),
                    },
                    opacity: 1.0,
                    corner_radius: 0.0,
                    border: None,
                }),
                LayerSpec::Image(ImageLayer {
                    id: "logo".into(),
                    asset_id: "logo_red".into(),
                    visible: true,
                    locked: false,
                    transform: LayerTransform {
                        x: 0.5,
                        y: 0.5,
                        width: 0.3125,
                        height: None, // 200px wide on 640px canvas -> centered at (320, 180)
                        anchor_x: 0.5,
                        anchor_y: 0.5,
                        rotation_deg: 0.0,
                        flip_h: false,
                        flip_v: false,
                        fit: "contain".into(),
                    },
                    opacity: op,
                }),
            ],
            audio_policy: AudioPolicy::default(),
            silence: SilenceConfig::default(),
            export_policy: ExportPolicy::default(),
            captions: Default::default(),
            created_at: String::new(),
        };

        let png_bytes = compositor
            .render_composition_preview(&frame_path, &doc, &assets)
            .await
            .unwrap();
        let img = image::load_from_memory(&png_bytes).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (640, 360));

        // Center pixel (320, 180) is inside the opaque red box
        let center_r = img.get_pixel(320, 180)[0];
        // Border pixel (230, 180) is inside the transparent PNG margin -> must stay dark background!
        let border_r = img.get_pixel(230, 180)[0];
        assert!(
            border_r <= 28,
            "transparent PNG border leaked at op={op}: border_r={border_r}"
        );
        measured_red.push(center_r);
    }

    // 0% -> invisible (~16), 50% -> ~135, 100% -> ~255, strictly monotonic!
    assert!(
        measured_red[0] <= 24,
        "0% logo must be invisible, got R={}",
        measured_red[0]
    );
    assert!(
        (110..=160).contains(&measured_red[2]),
        "50% logo must blend to ~135 red, got R={}",
        measured_red[2]
    );
    assert!(
        measured_red[4] >= 225,
        "100% logo must be full red, got R={}",
        measured_red[4]
    );
    assert!(
        measured_red[0] < measured_red[1]
            && measured_red[1] < measured_red[2]
            && measured_red[2] < measured_red[3]
            && measured_red[3] < measured_red[4],
        "opacity progression must be strictly monotonic: {measured_red:?}"
    );
}

#[tokio::test]
async fn end_to_end_smoke_test_auto_editor_and_single_pass_compositor() {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use crate::adapters::auto_editor::AutoEditorAdapter;
    use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
    use crate::adapters::tool_locator::ToolPaths;
    use crate::adapters::yt_dlp::YtDlpAdapter;
    use crate::ports::compositor::{RenderRequest, VideoCompositorPort};
    use crate::ports::media_source::MediaSourcePort;
    use crate::ports::silence::SilenceAnalyzerPort;

    let tools = ToolPaths::discover();
    let (Some(ffmpeg), Some(_ffprobe), Some(_ae)) =
        (&tools.ffmpeg, &tools.ffprobe, &tools.auto_editor)
    else {
        // Skip only in CI/minimal environments where media binaries are not installed.
        return;
    };

    let dir = tempfile::tempdir().unwrap();
    let input_mp4 = dir.path().join("input_with_silence.mp4");
    let output_mp4 = dir.path().join("rendered_output.mp4");
    let logo_png = dir.path().join("logo.png");
    let bg_png = dir.path().join("bg.png");
    let sample_frame = dir.path().join("frame.png");

    // Create a synthetic 6-second MP4: 2s tone -> 2s complete silence -> 2s tone.
    let gen_out = tokio::process::Command::new(ffmpeg)
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=30:duration=6",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=44100:cl=stereo:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=660:duration=2",
            "-filter_complex",
            "[1:a][2:a][3:a]concat=n=3:v=0:a=1[aout]",
            "-map",
            "0:v",
            "-map",
            "[aout]",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            input_mp4.to_str().unwrap(),
        ])
        .output()
        .await
        .unwrap();
    assert!(
        gen_out.status.success(),
        "ffmpeg synthetic input failed: {}",
        String::from_utf8_lossy(&gen_out.stderr)
    );

    // Create synthetic PNG logo & background image.
    image::RgbaImage::from_pixel(120, 60, image::Rgba([255, 60, 80, 230]))
        .save(&logo_png)
        .unwrap();
    image::RgbImage::from_pixel(1280, 720, image::Rgb([18, 22, 34]))
        .save(&bg_png)
        .unwrap();
    image::RgbImage::from_pixel(640, 360, image::Rgb([80, 120, 180]))
        .save(&sample_frame)
        .unwrap();

    let tpl = VideoTemplate {
        id: "smoke".into(),
        name: "Smoke Test".into(),
        frame: FrameStyle {
            scale_pct: 85.0,
            corner_radius_px: 28,
            canvas_width: 1280,
            canvas_height: 720,
        },
        background: BackgroundSpec::ImageAsset {
            asset_id: "bg1".into(),
        },
        logos: vec![LogoOverlay {
            asset_id: "logo1".into(),
            x_pct: 80.0,
            y_pct: 5.0,
            width_pct: 12.0,
            opacity: 0.9,
        }],
        silence: SilenceConfig::default(),
        normalize_audio: true,
        created_at: String::new(),
    };
    let mut assets = HashMap::new();
    assets.insert("logo1".into(), logo_png);
    assets.insert("bg1".into(), bg_png);

    // 1. Run real auto-editor silence analysis.
    let ae = AutoEditorAdapter::new(tools.clone());
    let kept = ae
        .analyze_kept_segments(&input_mp4, &tpl.silence, Arc::new(AtomicBool::new(false)))
        .await
        .unwrap();
    assert!(!kept.is_empty(), "auto-editor should keep speech segments");
    let kept_total: f64 = kept.iter().map(|s| s.end_sec - s.start_sec).sum();
    assert!(
        kept_total < 5.2,
        "expected silence cut to shorten 6s clip, got {kept_total:.2}s"
    );

    // 2. Run real FFmpeg preview screenshot.
    let compositor = FfmpegCompositor::new(tools.clone());
    let preview_bytes = compositor
        .render_preview_frame(&sample_frame, &tpl, &assets)
        .await
        .unwrap();
    let decoded = image::load_from_memory(&preview_bytes).unwrap();
    assert_eq!(decoded.width(), 1280);
    assert_eq!(decoded.height(), 720);

    // 3. Run real single-pass FFmpeg render (silence cut + scale + rounded corners + bg + logo).
    let cancel = Arc::new(AtomicBool::new(false));
    let out = compositor
        .render_single_pass(
            RenderRequest {
                input_video: input_mp4,
                output_video: output_mp4,
                template: Some(tpl),
                composition: None,
                asset_paths: assets,
                kept_segments: Some(kept.clone()),
                edit_plan: None,
            },
            cancel,
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();
    assert!(out.exists());

    let ytdlp = YtDlpAdapter::new(tools);
    let final_dur = ytdlp.probe_duration(&out).await.unwrap();
    assert!(
        final_dur > 2.5 && final_dur < 5.3,
        "expected final duration ~4.0-4.6s, got {final_dur:.2}s"
    );
}

#[test]
fn snapshot_isolation_preserves_original_revision_after_template_edit() {
    use crate::adapters::sqlite_store::SqliteStore;
    use crate::domain::clip::QualityPreset;
    use crate::domain::composition::{CompositionDocument, ImageLayer, LayerSpec, LayerTransform};
    use crate::domain::job::{BulkJob, JobStage};
    use crate::ports::repository::StorePort;

    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("snap.db")).unwrap();

    // Save rev1 with 50% logo opacity
    let mut rev1 = CompositionDocument::neutral();
    rev1.template_id = "tpl-snap".into();
    rev1.revision_id = "rev-1".into();
    rev1.name = "قالب القناة".into();
    rev1.layers.push(LayerSpec::Image(ImageLayer {
        id: "logo-1".into(),
        asset_id: "11111111-1111-4111-8111-111111111111".into(),
        visible: true,
        locked: false,
        transform: LayerTransform {
            x: 0.85,
            y: 0.15,
            width: 0.15,
            height: None,
            anchor_x: 0.5,
            anchor_y: 0.5,
            rotation_deg: 0.0,
            flip_h: false,
            flip_v: false,
            fit: "contain".into(),
        },
        opacity: 0.5,
    }));
    store.save_composition_revision(&rev1).unwrap();

    // Enqueue a job pinned to rev1 snapshot
    let job = BulkJob {
        id: "job-snap-1".into(),
        url: "https://youtube.com/watch?v=test".into(),
        title: "Clip 1".into(),
        start_sec: 10.0,
        end_sec: 30.0,
        quality: QualityPreset::Mp41080,
        template_id: Some("tpl-snap".into()),
        composition_snapshot: Some(rev1.clone()),
        local_source_path: None,
        silence_override: None,
        target_account_id: None,
        hook_intro: None,
        auto_publish: None,
        stage: JobStage::Queued,
        progress: 0.0,
        status_message: String::new(),
        raw_file_path: None,
        output_file_path: None,
        youtube_video_id: None,
        youtube_url: None,
        error: None,
        warnings: Vec::new(),
        download_only: false,
        created_at: crate::domain::time::utc_now_rfc3339(),
    };
    store.upsert_job(&job).unwrap();

    // Edit template and save rev2 with 100% opacity and 9:16 canvas
    let mut rev2 = rev1.clone();
    rev2.revision_id = "rev-2".into();
    rev2.canvas.width = 1080;
    rev2.canvas.height = 1920;
    if let LayerSpec::Image(ref mut img) = rev2.layers[1] {
        img.opacity = 1.0;
    }
    store.save_composition_revision(&rev2).unwrap();

    // Latest template is rev2, while queued job MUST still hold rev1 (50% opacity, 1920x1080)
    let latest = store.get_latest_composition("tpl-snap").unwrap().unwrap();
    assert_eq!(latest.revision_id, "rev-2");
    assert_eq!(latest.canvas.width, 1080);

    let loaded_job = store.get_job("job-snap-1").unwrap().unwrap();
    let snap = loaded_job.composition_snapshot.unwrap();
    assert_eq!(snap.revision_id, "rev-1");
    assert_eq!(snap.canvas.width, 1920);
    match &snap.layers[1] {
        LayerSpec::Image(img) => assert!((img.opacity - 0.5).abs() < 1e-6),
        _ => panic!("expected image layer"),
    }
}

#[tokio::test]
async fn captions_retime_ass_rtl_burnin_and_ffmpeg_waveform_extraction() {
    use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
    use crate::adapters::tool_locator::ToolPaths;
    use crate::domain::captions::{
        CaptionCue, CaptionStyle, format_ass_subtitle, format_srt, retime_captions_for_edit_plan,
    };
    use crate::domain::composition::CompositionDocument;
    use crate::domain::edit_plan::{EditPlan, TimeIntervalUs};
    use crate::ports::compositor::VideoCompositorPort;

    // 1. Pure domain caption retiming across a silence cut (remove 2s..4s)
    let plan = EditPlan::build(
        0,
        0,
        6_000_000,
        6_000_000,
        Some(&[
            TimeIntervalUs {
                start_us: 0,
                end_us: 2_000_000,
            },
            TimeIntervalUs {
                start_us: 4_000_000,
                end_us: 6_000_000,
            },
        ]),
    )
    .unwrap();
    let cues = vec![
        CaptionCue {
            start_us: 500_000,
            end_us: 1_500_000,
            text: "أهلاً بكم".into(),
        },
        CaptionCue {
            start_us: 2_500_000,
            end_us: 3_500_000,
            text: "صمت محذوف".into(),
        },
        CaptionCue {
            start_us: 4_500_000,
            end_us: 5_500_000,
            text: "بعد قص السكتات".into(),
        },
    ];
    let retimed = retime_captions_for_edit_plan(&cues, &plan);
    assert_eq!(
        retimed.len(),
        2,
        "cue inside removed silence must be dropped"
    );
    assert_eq!(retimed[0].start_us, 500_000);
    assert_eq!(
        retimed[1].start_us, 2_500_000,
        "second cue must shift earlier by 2s removed silence"
    );
    assert_eq!(retimed[1].end_us, 3_500_000);

    let srt = format_srt(&retimed);
    assert!(srt.contains("00:00:02,500 --> 00:00:03,500"));
    assert!(srt.contains("بعد قص السكتات"));

    let style = CaptionStyle {
        enabled: true,
        ..CaptionStyle::default()
    };
    let ass = format_ass_subtitle(&retimed, &style, 1280, 720);
    assert!(
        ass.contains("\u{202B}أهلاً بكم\u{202C}"),
        "Arabic RTL directional marks must be present"
    );

    // 2. Real FFmpeg waveform extraction + Arabic caption burn-in preview
    let tools = ToolPaths::discover();
    let Some(ffmpeg) = &tools.ffmpeg else { return };
    let dir = tempfile::tempdir().unwrap();
    let wav_mp4 = dir.path().join("tone_silence.mp4");
    let frame_png = dir.path().join("frame.png");
    image::RgbImage::from_pixel(640, 360, image::Rgb([24, 30, 48]))
        .save(&frame_png)
        .unwrap();

    let gen_out = tokio::process::Command::new(ffmpeg)
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=1",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=44100:cl=mono:d=1",
            "-filter_complex",
            "[0:a][1:a]concat=n=2:v=0:a=1[a]",
            "-map",
            "[a]",
            "-c:a",
            "aac",
            wav_mp4.to_str().unwrap(),
        ])
        .output()
        .await
        .unwrap();
    assert!(gen_out.status.success());

    let compositor = FfmpegCompositor::new(tools.clone());
    let peaks = compositor
        .extract_waveform_peaks(&wav_mp4, 40)
        .await
        .unwrap();
    assert_eq!(peaks.len(), 40);
    let first_half_max = peaks[0..18].iter().copied().fold(0.0f32, f32::max);
    let second_half_max = peaks[22..40].iter().copied().fold(0.0f32, f32::max);
    assert!(
        first_half_max > 0.7,
        "first half tone should have strong peak, got {first_half_max}"
    );
    assert!(
        second_half_max < 0.05,
        "second half silence should be near zero, got {second_half_max}"
    );

    // Burn-in Arabic caption preview
    let mut doc = CompositionDocument::neutral();
    doc.canvas.width = 640;
    doc.canvas.height = 360;
    doc.captions.enabled = true;
    doc.captions.sample_text = "تجربة الترجمة العربية".into();
    let png = compositor
        .render_composition_preview(&frame_png, &doc, &std::collections::HashMap::new())
        .await
        .unwrap();
    assert!(png.len() > 1000);
}

#[test]
fn self_update_semver_comparison_handles_v_prefix_and_ordering() {
    use crate::adapters::self_update::{is_newer_version, parse_semver};

    assert_eq!(parse_semver("v2.0.1"), (2, 0, 1));
    assert_eq!(parse_semver("2.10.3-beta"), (2, 10, 3));
    assert!(is_newer_version("v2.0.2", "2.0.1"));
    assert!(is_newer_version("2.1.0", "2.0.9"));
    assert!(!is_newer_version("v2.0.1", "2.0.1"));
    assert!(!is_newer_version("v1.9.9", "2.0.1"));
}

#[tokio::test]
async fn local_video_silence_cut_preserves_original_file() {
    use crate::adapters::auto_editor::AutoEditorAdapter;
    use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
    use crate::adapters::sqlite_store::SqliteStore;
    use crate::adapters::tool_locator::ToolPaths;
    use crate::adapters::youtube_api::YoutubeApiAdapter;
    use crate::adapters::yt_dlp::YtDlpAdapter;
    use crate::domain::clip::QualityPreset;
    use crate::domain::job::{BulkJob, JobStage};
    use crate::domain::template::SilenceConfig;
    use crate::ports::media_source::MediaSourcePort;
    use crate::ports::repository::StorePort;
    use crate::services::pipeline::PipelineService;
    use std::sync::Arc;

    let tools = ToolPaths::discover();
    let (Some(ffmpeg), Some(_), Some(_)) = (&tools.ffmpeg, &tools.ffprobe, &tools.auto_editor)
    else {
        return;
    };

    let dir = tempfile::tempdir().unwrap();
    let local_input = dir.path().join("my_original_recording.mp4");
    let out_dir = dir.path().join("out");

    // Generate 6s synthetic local recording: 2s tone -> 2s silence -> 2s tone
    let gen_out = tokio::process::Command::new(ffmpeg)
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=30:duration=6",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=44100:cl=stereo:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=660:duration=2",
            "-filter_complex",
            "[1:a][2:a][3:a]concat=n=3:v=0:a=1[aout]",
            "-map",
            "0:v",
            "-map",
            "[aout]",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            local_input.to_str().unwrap(),
        ])
        .output()
        .await
        .unwrap();
    assert!(gen_out.status.success());
    let orig_size = std::fs::metadata(&local_input).unwrap().len();

    let store = Arc::new(SqliteStore::open(&dir.path().join("local.db")).unwrap());
    let mut settings = store.get_settings().unwrap();
    settings.output_dir = out_dir.to_string_lossy().into_owned();
    store.save_settings(&settings).unwrap();

    let media = Arc::new(YtDlpAdapter::new(tools.clone()));
    let silence = Arc::new(AutoEditorAdapter::new(tools.clone()));
    let compositor = Arc::new(FfmpegCompositor::new(tools.clone()));
    let publisher = Arc::new(YoutubeApiAdapter::new());
    let pipeline =
        PipelineService::new(store.clone(), media.clone(), silence, compositor, publisher);

    let job = BulkJob {
        id: "local-job-1".into(),
        url: String::new(),
        title: "تسجيل محلي".into(),
        start_sec: 0.0,
        end_sec: 0.0,
        quality: QualityPreset::Mp4720,
        template_id: None,
        composition_snapshot: None,
        local_source_path: Some(local_input.to_string_lossy().into_owned()),
        silence_override: Some(SilenceConfig {
            enabled: true,
            ..SilenceConfig::default()
        }),
        target_account_id: None,
        hook_intro: None,
        auto_publish: None,
        stage: JobStage::Queued,
        progress: 0.0,
        status_message: String::new(),
        raw_file_path: None,
        output_file_path: None,
        youtube_video_id: None,
        youtube_url: None,
        error: None,
        warnings: Vec::new(),
        download_only: false,
        created_at: crate::domain::time::utc_now_rfc3339(),
    };
    pipeline.enqueue(job).unwrap();

    // Wait for background pipeline to finish (<= 30s)
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let final_job = loop {
        let j = store.get_job("local-job-1").unwrap().unwrap();
        if matches!(j.stage, JobStage::Ready | JobStage::Failed) {
            break j;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "local job timed out in stage {:?}",
            j.stage
        );
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    };

    assert_eq!(
        final_job.stage,
        JobStage::Ready,
        "local job failed: {:?}",
        final_job.error
    );
    let out_path = std::path::PathBuf::from(final_job.output_file_path.unwrap());
    assert!(out_path.is_file(), "rendered output must exist");

    // CRITICAL SAFETY CHECK: original local file MUST remain untouched on disk!
    assert!(
        local_input.is_file(),
        "original local video MUST NOT be deleted!"
    );
    assert_eq!(std::fs::metadata(&local_input).unwrap().len(), orig_size);

    // Silence must have been removed (~4s instead of 6s)
    let out_dur = media.probe_duration(&out_path).await.unwrap();
    assert!(
        out_dur > 2.5 && out_dur < 5.3,
        "expected silence-cut duration ~4s, got {out_dur:.2}s"
    );
}

#[test]
fn per_item_template_and_channel_isolation_in_bulk_jobs() {
    use crate::adapters::sqlite_store::SqliteStore;
    use crate::domain::clip::QualityPreset;
    use crate::domain::composition::CompositionDocument;
    use crate::domain::job::{BulkJob, JobStage};
    use crate::ports::repository::StorePort;

    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("multi.db")).unwrap();

    let mut tpl_a = CompositionDocument::neutral();
    tpl_a.template_id = "tpl-a".into();
    tpl_a.revision_id = "rev-a".into();
    tpl_a.name = "قالب قناة أ".into();

    let mut tpl_b = CompositionDocument::neutral();
    tpl_b.template_id = "tpl-b".into();
    tpl_b.revision_id = "rev-b".into();
    tpl_b.name = "قالب قناة ب".into();
    tpl_b.canvas.width = 1080;
    tpl_b.canvas.height = 1920;

    let job_a = BulkJob {
        id: "job-a".into(),
        url: "https://youtu.be/aaa".into(),
        title: "فيديو أ".into(),
        start_sec: 0.0,
        end_sec: 30.0,
        quality: QualityPreset::Mp41080,
        template_id: Some("tpl-a".into()),
        composition_snapshot: Some(tpl_a),
        local_source_path: None,
        silence_override: None,
        target_account_id: Some("acc-channel-1".into()),
        hook_intro: None,
        auto_publish: None,
        stage: JobStage::Queued,
        progress: 0.0,
        status_message: String::new(),
        raw_file_path: None,
        output_file_path: None,
        youtube_video_id: None,
        youtube_url: None,
        error: None,
        warnings: Vec::new(),
        download_only: false,
        created_at: crate::domain::time::utc_now_rfc3339(),
    };
    let job_b = BulkJob {
        id: "job-b".into(),
        url: "https://youtu.be/bbb".into(),
        title: "فيديو ب".into(),
        start_sec: 10.0,
        end_sec: 40.0,
        quality: QualityPreset::Mp41080,
        template_id: Some("tpl-b".into()),
        composition_snapshot: Some(tpl_b),
        local_source_path: None,
        silence_override: None,
        target_account_id: Some("acc-channel-2".into()),
        hook_intro: None,
        auto_publish: None,
        stage: JobStage::Queued,
        progress: 0.0,
        status_message: String::new(),
        raw_file_path: None,
        output_file_path: None,
        youtube_video_id: None,
        youtube_url: None,
        error: None,
        warnings: Vec::new(),
        download_only: false,
        created_at: crate::domain::time::utc_now_rfc3339(),
    };
    store.upsert_job(&job_a).unwrap();
    store.upsert_job(&job_b).unwrap();

    let loaded_a = store.get_job("job-a").unwrap().unwrap();
    let loaded_b = store.get_job("job-b").unwrap().unwrap();
    assert_eq!(loaded_a.target_account_id.as_deref(), Some("acc-channel-1"));
    assert_eq!(loaded_b.target_account_id.as_deref(), Some("acc-channel-2"));
    assert_eq!(loaded_a.composition_snapshot.unwrap().canvas.width, 1920);
    assert_eq!(loaded_b.composition_snapshot.unwrap().canvas.width, 1080);
}

#[test]
fn parses_hls_v6_playlist_with_ext_x_map_init_segment() {
    use crate::adapters::hls::parse_vod_playlist;

    let body = "\
#EXTM3U
#EXT-X-VERSION:6
#EXT-X-PLAYLIST-TYPE:VOD
#EXT-X-TARGETDURATION:6
#EXT-X-MAP:URI=\"https://cdn.example.com/init.seg\"
#EXTINF:5.138,
https://cdn.example.com/seg0.ts
#EXTINF:5.138,
https://cdn.example.com/seg1.ts
#EXT-X-ENDLIST
";
    let parsed = parse_vod_playlist("https://cdn.example.com/index.m3u8", body).unwrap();
    assert_eq!(
        parsed.init_map_url.as_deref(),
        Some("https://cdn.example.com/init.seg")
    );
    assert_eq!(parsed.segments.len(), 2);
    assert_eq!(parsed.segments[1].start_us, 5_138_000);
}

#[tokio::test]
async fn silence_cut_long_gop_has_zero_echo_and_tight_av_sync() {
    use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
    use crate::adapters::tool_locator::ToolPaths;
    use crate::ports::compositor::{RenderRequest, VideoCompositorPort};
    use crate::ports::silence::KeptSegment;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    let tools = ToolPaths::discover();
    let (Some(ffmpeg), Some(ffprobe)) = (&tools.ffmpeg, &tools.ffprobe) else {
        return;
    };

    let dir = tempfile::tempdir().unwrap();
    let input_mp4 = dir.path().join("long_gop_8s.mp4");
    let output_mp4 = dir.path().join("synced_4s.mp4");

    // 8-second video with 5-second keyframe interval (-g 150 at 30fps) — the exact long-GOP pattern of YouTube livestreams!
    let gen_out = tokio::process::Command::new(ffmpeg)
        .args([
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=30:duration=8",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=8",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "150",
            "-keyint_min",
            "150",
            "-sc_threshold",
            "0",
            "-c:a",
            "aac",
            input_mp4.to_str().unwrap(),
        ])
        .output()
        .await
        .unwrap();
    assert!(gen_out.status.success());

    // Keep 4 non-keyframe segments of 1.0s each -> exact expected output = 4.00s for BOTH video and audio!
    let kept = vec![
        KeptSegment {
            start_sec: 0.5,
            end_sec: 1.5,
        },
        KeptSegment {
            start_sec: 2.5,
            end_sec: 3.5,
        },
        KeptSegment {
            start_sec: 4.5,
            end_sec: 5.5,
        },
        KeptSegment {
            start_sec: 6.5,
            end_sec: 7.5,
        },
    ];

    let compositor = FfmpegCompositor::new(tools.clone());
    compositor
        .render_single_pass(
            RenderRequest {
                input_video: input_mp4,
                output_video: output_mp4.clone(),
                template: None,
                composition: None,
                asset_paths: std::collections::HashMap::new(),
                kept_segments: Some(kept),
                edit_plan: None,
            },
            Arc::new(AtomicBool::new(false)),
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();

    // Probe video and audio stream durations independently via ffprobe
    let probe_stream = |sel: &str| -> f64 {
        let out = std::process::Command::new(ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                sel,
                "-show_entries",
                "stream=duration",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
            ])
            .arg(&output_mp4)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse::<f64>()
            .unwrap()
    };
    let v_dur = probe_stream("v:0");
    let a_dur = probe_stream("a:0");

    // Must be ~4.00s (ZERO keyframe seek-back / ZERO repeated echo!) AND |v_dur - a_dur| < 50ms!
    assert!(
        (3.85..=4.15).contains(&v_dur),
        "video duration drifted: {v_dur:.3}s"
    );
    assert!(
        (3.85..=4.15).contains(&a_dur),
        "audio duration had keyframe seek-back/echo: {a_dur:.3}s"
    );
    assert!(
        (v_dur - a_dur).abs() < 0.05,
        "A/V desync exceeded 50ms: video={v_dur:.3}s audio={a_dur:.3}s"
    );
}

#[test]
fn bot_check_detector_and_hls_v6_discontinuity_tolerance() {
    use crate::adapters::hls::parse_vod_playlist;
    use crate::adapters::yt_dlp::is_bot_or_format_error;

    assert!(is_bot_or_format_error(
        "ERROR: [youtube] xyz: Sign in to confirm you're not a bot."
    ));
    assert!(is_bot_or_format_error("ERROR: HTTP Error 403: Forbidden"));
    assert!(is_bot_or_format_error(
        "ERROR: Requested format is not available"
    ));
    assert!(!is_bot_or_format_error("ERROR: Video unavailable"));

    let m3u8 = "\
#EXTM3U
#EXT-X-VERSION:6
#EXT-X-TARGETDURATION:6
#EXT-X-MAP:URI=\"init.mp4\"
#EXTINF:5.0,
seg0.m4s
#EXT-X-DISCONTINUITY
#EXTINF:5.0,
seg1.m4s
#EXT-X-ENDLIST
";
    let parsed = parse_vod_playlist("https://cdn.example.com/live/master.m3u8", m3u8).unwrap();
    assert_eq!(parsed.segments.len(), 2);
    assert_eq!(parsed.segments[1].start_us, 5_000_000);
}

#[test]
fn render_plan_handles_video_only_no_audio_and_hidden_blurred_source() {
    use crate::adapters::render_plan::{SourceProbe, compile_render_plan};
    use crate::domain::composition::{CanvasBackground, CompositionDocument, LayerSpec};
    use crate::domain::edit_plan::RationalFps;

    let mut doc = CompositionDocument::neutral();
    doc.canvas.background = CanvasBackground::BlurredSource { sigma: 18.0 };
    for l in &mut doc.layers {
        if let LayerSpec::SourceVideo(v) = l {
            v.visible = false;
        }
    }
    let probe = SourceProbe {
        fps: RationalFps { num: 30, den: 1 },
        has_audio: false,
        ..Default::default()
    };
    let temp_dir = tempfile::tempdir().unwrap();
    let built = compile_render_plan(
        &doc,
        &probe,
        None,
        &std::collections::HashMap::new(),
        false,
        None,
        temp_dir.path(),
    )
    .unwrap();
    assert!(
        built.audio_out_label.is_none(),
        "silent video must not map audio"
    );
    assert!(
        !built.script.contains("[v_fg_in]"),
        "hidden SourceVideo must not emit dangling split output"
    );
}

#[test]
fn sqlite_upsert_account_deduplicates_by_channel_id() {
    use crate::adapters::sqlite_store::SqliteStore;
    use crate::domain::auth::YoutubeAccount;
    use crate::ports::repository::StorePort;

    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("test.db")).unwrap();

    let acc1 = YoutubeAccount {
        id: "id-1".into(),
        channel_id: "UC_SAME".into(),
        channel_title: "My Channel".into(),
        access_token: "tok1".into(),
        refresh_token: Some("ref1".into()),
        expires_at_epoch: 1000,
    };
    let acc2 = YoutubeAccount {
        id: "id-2".into(),
        channel_id: "UC_SAME".into(),
        channel_title: "My Channel Updated".into(),
        access_token: "tok2".into(),
        refresh_token: Some("ref2".into()),
        expires_at_epoch: 2000,
    };
    store.upsert_account(&acc1).unwrap();
    store.upsert_account(&acc2).unwrap();

    let all = store.list_accounts().unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].id, "id-2");
    assert_eq!(all[0].channel_title, "My Channel Updated");
}

#[test]
fn hook_intro_prompt_parser_and_local_suggester() {
    use crate::domain::clip::TranscriptSegment;
    use crate::domain::hook_intro::{
        build_hook_finder_prompt, parse_hook_response, suggest_hook_moments,
    };

    let segs = vec![
        TranscriptSegment {
            start_sec: 2.0,
            end_sec: 5.0,
            text: "أهلاً بكم في البث".into(),
            words: Vec::new(),
        },
        TranscriptSegment {
            start_sec: 15.0,
            end_sec: 19.0,
            text: "مفاجأة خطيرة واعتراف صادم!".into(),
            words: Vec::new(),
        },
        TranscriptSegment {
            start_sec: 35.0,
            end_sec: 39.0,
            text: "مستحيل! فين الدليل على الكلام ده؟".into(),
            words: Vec::new(),
        },
        TranscriptSegment {
            start_sec: 60.0,
            end_sec: 64.0,
            text: "تحدي مفتوح ورد قاضي!".into(),
            words: Vec::new(),
        },
    ];
    let prompt = build_hook_finder_prompt("مناظرة قوية", 0.0, 120.0, 3, &segs);
    assert!(prompt.contains("HOOK: 12-13"));
    assert!(prompt.contains("[2] (00:15)"), "{prompt}");
    assert!(prompt.contains("مفاجأة خطيرة"));

    let ai_reply = "\
إليك أقوى 3 هوكات:
- **HOOK: 00:15 - 00:19 | اعتراف صادم**
- HOOK: 00:35 → 00:39 | سؤال خطير
3) `01:00 إلى 01:04` - رد قاضي
";
    let sentences = crate::domain::sentences::split_sentences(&segs);
    let parsed = parse_hook_response(ai_reply, &sentences);
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[0].start_sec, 15.0);
    assert_eq!(parsed[0].end_sec, 19.0);
    assert_eq!(parsed[1].start_sec, 35.0);
    assert_eq!(parsed[2].start_sec, 60.0);

    let numbered = parse_hook_response(
        "- **HOOK: 2 | اعتراف**\nHOOK 2: [3-4] | مع بعض\nHOOK: 99 | مش موجود",
        &sentences,
    );
    let ranges: Vec<(f64, f64)> = numbered.iter().map(|m| (m.start_sec, m.end_sec)).collect();
    assert_eq!(ranges, [(15.0, 19.0), (35.0, 50.0)]);
    assert_eq!(numbered[0].label, "اعتراف");

    let suggested = suggest_hook_moments(&segs, 0.0, 120.0, 3);
    assert_eq!(suggested.len(), 3);
    assert!(suggested.iter().all(|m| m.start_sec >= 10.0));
}

#[tokio::test]
async fn auto_publish_executes_after_render_and_preserves_file_on_failure() {
    use async_trait::async_trait;
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use crate::adapters::auto_editor::AutoEditorAdapter;
    use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
    use crate::adapters::sqlite_store::SqliteStore;
    use crate::adapters::tool_locator::ToolPaths;
    use crate::adapters::yt_dlp::YtDlpAdapter;
    use crate::domain::auth::{PublishRequest, YoutubeAccount};
    use crate::domain::clip::QualityPreset;
    use crate::domain::error::{AppResult, DomainError};
    use crate::domain::job::{BulkJob, JobStage};
    use crate::domain::template::SilenceConfig;
    use crate::ports::repository::StorePort;
    use crate::ports::youtube_publisher::{UploadedVideo, YoutubePublisherPort};
    use crate::services::pipeline::PipelineService;

    struct MockPublisher {
        should_fail: bool,
        blocked: Option<Arc<tokio::sync::Notify>>,
    }
    #[async_trait]
    impl YoutubePublisherPort for MockPublisher {
        fn build_oauth_url(&self, _: &str, _: &str, _: &str) -> String {
            String::new()
        }
        async fn exchange_code(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: &str,
            _: &str,
        ) -> AppResult<YoutubeAccount> {
            Err(DomainError::Youtube("unused".into()))
        }
        async fn refresh_if_needed(
            &self,
            _: &str,
            _: &str,
            acc: &YoutubeAccount,
        ) -> AppResult<YoutubeAccount> {
            // Yield while refreshing so simultaneous requests reach the reservation race.
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            Ok(acc.clone())
        }
        async fn upload_video(
            &self,
            _: &YoutubeAccount,
            _: &Path,
            _: &PublishRequest,
            _: Box<dyn Fn(f32, String) + Send + Sync>,
        ) -> AppResult<UploadedVideo> {
            if let Some(entered) = &self.blocked {
                entered.notify_one();
                std::future::pending::<()>().await;
            }
            if self.should_fail {
                Err(DomainError::Youtube("simulated quota error".into()))
            } else {
                Ok(UploadedVideo {
                    video_id: "VID_AUTO_123".into(),
                    url: "https://youtu.be/VID_AUTO_123".into(),
                })
            }
        }
        async fn set_thumbnail(
            &self,
            _: &YoutubeAccount,
            _: &str,
            _: Vec<u8>,
            _: &str,
        ) -> AppResult<()> {
            Ok(())
        }
    }

    let tools = ToolPaths::discover();
    let Some(ffmpeg) = &tools.ffmpeg else { return };
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.mp4");
    let gen_status = std::process::Command::new(ffmpeg)
        .args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=30:duration=2",
            "-an",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&src)
        .status()
        .unwrap();
    assert!(gen_status.success());

    let account = YoutubeAccount {
        id: "acc-auto".into(),
        channel_id: "UC_AUTO".into(),
        channel_title: "Auto Channel".into(),
        access_token: "tok".into(),
        refresh_token: Some("ref".into()),
        expires_at_epoch: crate::domain::time::unix_timestamp() + 3600,
    };

    // Case 1: Auto-publish SUCCEEDS -> stage becomes Done, youtube_url set, local rendered file deleted!
    let store1 = Arc::new(SqliteStore::open(&dir.path().join("db1.db")).unwrap());
    let mut s1 = store1.get_settings().unwrap();
    s1.output_dir = dir.path().join("out1").to_string_lossy().into_owned();
    store1.save_settings(&s1).unwrap();
    store1.upsert_account(&account).unwrap();

    let pipe1 = PipelineService::new(
        store1.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools.clone())),
        Arc::new(MockPublisher {
            should_fail: false,
            blocked: None,
        }),
    );
    let job1 = BulkJob {
        id: "auto-ok-1".into(),
        url: String::new(),
        title: "Auto Publish Success".into(),
        start_sec: 0.0,
        end_sec: 0.0,
        quality: QualityPreset::Mp41080,
        template_id: None,
        composition_snapshot: None,
        local_source_path: Some(src.to_string_lossy().into_owned()),
        silence_override: Some(SilenceConfig {
            enabled: false,
            ..SilenceConfig::default()
        }),
        target_account_id: Some("acc-auto".into()),
        hook_intro: None,
        auto_publish: Some(PublishRequest {
            account_id: "acc-auto".into(),
            title: String::new(),
            description: "desc".into(),
            tags: vec!["tag1".into()],
            privacy_status: "unlisted".into(),
            publish_at: None,
            delete_local_after_upload: true,
            thumbnail_asset_id: None,
        }),
        stage: JobStage::Queued,
        progress: 0.0,
        status_message: String::new(),
        raw_file_path: None,
        output_file_path: None,
        youtube_video_id: None,
        youtube_url: None,
        error: None,
        warnings: Vec::new(),
        download_only: false,
        created_at: crate::domain::time::utc_now_rfc3339(),
    };
    pipe1.enqueue(job1).unwrap();
    let mut final1 = None;
    for _ in 0..80 {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        if let Some(j) = store1.get_job("auto-ok-1").unwrap()
            && matches!(j.stage, JobStage::Done | JobStage::Failed)
        {
            final1 = Some(j);
            break;
        }
    }
    let j1 = final1.expect("job1 should finish");
    assert_eq!(j1.stage, JobStage::Done);
    assert_eq!(j1.youtube_video_id.as_deref(), Some("VID_AUTO_123"));
    assert!(
        j1.output_file_path.is_none(),
        "delete_local_after_upload should clear output_file_path"
    );

    // Case 2: Auto-publish FAILS -> stage stays Ready and rendered file is PRESERVED on disk!
    let store2 = Arc::new(SqliteStore::open(&dir.path().join("db2.db")).unwrap());
    let mut s2 = store2.get_settings().unwrap();
    s2.output_dir = dir.path().join("out2").to_string_lossy().into_owned();
    store2.save_settings(&s2).unwrap();
    store2.upsert_account(&account).unwrap();

    let pipe2 = PipelineService::new(
        store2.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools.clone())),
        Arc::new(MockPublisher {
            should_fail: true,
            blocked: None,
        }),
    );
    let job2 = BulkJob {
        id: "auto-fail-2".into(),
        url: String::new(),
        title: "Auto Publish Fallback".into(),
        start_sec: 0.0,
        end_sec: 0.0,
        quality: QualityPreset::Mp41080,
        template_id: None,
        composition_snapshot: None,
        local_source_path: Some(src.to_string_lossy().into_owned()),
        silence_override: Some(SilenceConfig {
            enabled: false,
            ..SilenceConfig::default()
        }),
        target_account_id: Some("acc-auto".into()),
        hook_intro: None,
        auto_publish: Some(PublishRequest {
            account_id: "acc-auto".into(),
            title: "Auto Publish Fallback".into(),
            description: String::new(),
            tags: Vec::new(),
            privacy_status: "unlisted".into(),
            publish_at: None,
            delete_local_after_upload: true,
            thumbnail_asset_id: None,
        }),
        stage: JobStage::Queued,
        progress: 0.0,
        status_message: String::new(),
        raw_file_path: None,
        output_file_path: None,
        youtube_video_id: None,
        youtube_url: None,
        error: None,
        warnings: Vec::new(),
        download_only: false,
        created_at: crate::domain::time::utc_now_rfc3339(),
    };
    pipe2.enqueue(job2).unwrap();
    let mut final2 = None;
    for _ in 0..80 {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        if let Some(j) = store2.get_job("auto-fail-2").unwrap()
            && j.stage == JobStage::Ready
            && j.error.is_some()
        {
            final2 = Some(j);
            break;
        }
    }
    let j2 = final2.expect("job2 should fall back to Ready with error");
    assert_eq!(j2.stage, JobStage::Ready);
    let preserved = j2
        .output_file_path
        .as_deref()
        .map(Path::new)
        .is_some_and(Path::is_file);
    assert!(
        preserved,
        "rendered video MUST be preserved on disk if auto-publish fails"
    );
    // Two simultaneous requests must not publish the same rendered video twice.
    let pipe3 = PipelineService::new(
        store2.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools.clone())),
        Arc::new(MockPublisher {
            should_fail: false,
            blocked: None,
        }),
    );
    let mut req = j2.auto_publish.clone().unwrap();
    req.delete_local_after_upload = false;
    let (a, b) = tokio::join!(
        pipe3.publish_job(&j2.id, req.clone()),
        pipe3.publish_job(&j2.id, req.clone()),
    );
    assert_ne!(a.is_ok(), b.is_ok(), "exactly one publish may succeed");
    assert_eq!(
        store2.get_job(&j2.id).unwrap().unwrap().stage,
        JobStage::Done
    );

    // Cancel an in-flight upload, preserve its local output and block blind republishing.
    let mut interrupted = j2.clone();
    interrupted.id = "upload-cancel".into();
    store2.upsert_job(&interrupted).unwrap();
    let entered = Arc::new(tokio::sync::Notify::new());
    let pipe4 = PipelineService::new(
        store2.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools.clone())),
        Arc::new(MockPublisher {
            should_fail: false,
            blocked: Some(entered.clone()),
        }),
    );
    req.delete_local_after_upload = true;
    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        tokio::join!(pipe4.publish_job(&interrupted.id, req.clone()), async {
            entered.notified().await;
            pipe4.cancel_job(&interrupted.id).unwrap();
        })
    })
    .await
    .unwrap();
    assert!(result.is_err());
    let interrupted = store2.get_job(&interrupted.id).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(interrupted.stage).unwrap(),
        "uploadUncertain"
    );
    assert!(
        interrupted
            .output_file_path
            .as_deref()
            .map(Path::new)
            .is_some_and(Path::is_file)
    );
    assert!(
        pipe4
            .publish_job(&interrupted.id, req.clone())
            .await
            .is_err()
    );
    assert!(pipe4.retry_job(&interrupted.id).is_err());
    assert!(pipe4.delete_job(&interrupted.id).await.is_err());
    assert!(pipe4.resolve_upload(&interrupted.id, None, false).is_err());
    assert!(
        pipe4
            .resolve_upload(&interrupted.id, Some("bad-id"), false)
            .is_err()
    );
    assert_eq!(
        pipe4
            .resolve_upload(&interrupted.id, None, true)
            .unwrap()
            .stage,
        JobStage::Ready
    );
    // Restart must not treat a possibly completed remote upload as a render cancellation.
    let mut restart = interrupted.clone();
    restart.id = "upload-restart".into();
    restart.stage = JobStage::Uploading;
    store2.upsert_job(&restart).unwrap();
    let recovered = PipelineService::new(
        store2.clone(),
        Arc::new(YtDlpAdapter::new(tools.clone())),
        Arc::new(AutoEditorAdapter::new(tools.clone())),
        Arc::new(FfmpegCompositor::new(tools.clone())),
        Arc::new(MockPublisher {
            should_fail: false,
            blocked: None,
        }),
    );
    assert_eq!(
        store2.get_job(&restart.id).unwrap().unwrap().stage,
        JobStage::UploadUncertain
    );
    let confirmed = recovered
        .resolve_upload(&restart.id, Some("abcdefghijk"), false)
        .unwrap();
    assert_eq!(confirmed.stage, JobStage::Done);
    assert_eq!(confirmed.youtube_video_id.as_deref(), Some("abcdefghijk"));
    assert!(
        confirmed
            .output_file_path
            .as_deref()
            .map(Path::new)
            .is_some_and(Path::is_file)
    );
    let _ = AtomicBool::new(false);
}
#[tokio::test]
async fn regression_rounding_opacity_and_preview_export_agree() {
    use crate::adapters::{ffmpeg_compositor::FfmpegCompositor, tool_locator::ToolPaths};
    use crate::domain::{
        composition::{CompositionDocument, LayerSpec},
        edit_plan::EditPlan,
    };
    use crate::ports::compositor::{RenderRequest, VideoCompositorPort};
    use std::sync::{Arc, atomic::AtomicBool};
    let tools = ToolPaths::discover();
    let ff = tools
        .ffmpeg
        .as_ref()
        .expect("FFmpeg required for media gate");
    let dir = tempfile::tempdir().unwrap();
    let frame = dir.path().join("frame.png");
    image::RgbImage::from_pixel(320, 180, image::Rgb([240, 0, 0]))
        .save(&frame)
        .unwrap();
    let source = dir.path().join("source.mkv");
    assert!(
        std::process::Command::new(ff)
            .args([
                "-y",
                "-v",
                "error",
                "-loop",
                "1",
                "-framerate",
                "24000/1001",
                "-i"
            ])
            .arg(&frame)
            .args(["-t", "2", "-c:v", "ffv1"])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );
    let mut doc = CompositionDocument::neutral();
    doc.canvas.width = 320;
    doc.canvas.height = 180;
    if let LayerSpec::SourceVideo(layer) = &mut doc.layers[0] {
        layer.opacity = 0.5;
        layer.corner_radius = 0.2;
    }
    let compositor = FfmpegCompositor::new(tools.clone());
    let preview = compositor
        .render_composition_preview(&frame, &doc, &HashMap::new())
        .await
        .unwrap();
    let preview = image::load_from_memory(&preview).unwrap().to_rgb8();
    let red = preview.get_pixel(160, 90)[0];
    assert!(
        (100..=155).contains(&red),
        "half opacity with rounded corners: red={red}"
    );
    let output = dir.path().join("out.mp4");
    let plan = EditPlan::build(0, 0, 1_234_567, 2_002_000, None).unwrap();
    compositor
        .render_single_pass(
            RenderRequest {
                input_video: source,
                output_video: output.clone(),
                template: None,
                composition: Some(doc),
                asset_paths: HashMap::new(),
                kept_segments: None,
                edit_plan: Some(plan),
            },
            Arc::new(AtomicBool::new(false)),
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();
    let decoded = std::process::Command::new(ff)
        .args(["-v", "error", "-i"])
        .arg(output)
        .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    let frame = image::load_from_memory(&decoded.stdout).unwrap().to_rgb8();
    assert!(frame.get_pixel(160, 90)[0].abs_diff(red) <= 12);
}

#[tokio::test]
async fn regression_crop_and_rounded_corners_have_no_black_bars() {
    use crate::adapters::{ffmpeg_compositor::FfmpegCompositor, tool_locator::ToolPaths};
    use crate::domain::{
        composition::{CanvasBackground, CompositionDocument, CropRect, LayerSpec},
        edit_plan::EditPlan,
    };
    use crate::ports::compositor::{RenderRequest, VideoCompositorPort};
    use std::sync::{Arc, atomic::AtomicBool};

    let tools = ToolPaths::discover();
    let ff = tools
        .ffmpeg
        .as_ref()
        .expect("FFmpeg required for media gate");
    let dir = tempfile::tempdir().unwrap();
    let frame = dir.path().join("frame.png");
    image::RgbImage::from_pixel(320, 180, image::Rgb([240, 0, 0]))
        .save(&frame)
        .unwrap();
    let source = dir.path().join("source.mkv");
    assert!(
        std::process::Command::new(ff)
            .args([
                "-y",
                "-v",
                "error",
                "-loop",
                "1",
                "-framerate",
                "24000/1001",
                "-i"
            ])
            .arg(&frame)
            .args(["-t", "2", "-c:v", "ffv1"])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );

    let mut doc = CompositionDocument::neutral();
    doc.canvas.width = 320;
    doc.canvas.height = 180;
    doc.canvas.background = CanvasBackground::Solid {
        color: "#00FF00".into(),
    };
    if let LayerSpec::SourceVideo(layer) = &mut doc.layers[0] {
        layer.transform.x = 0.5;
        layer.transform.y = 0.5;
        layer.transform.width = 0.8;
        layer.transform.height = Some(0.8);
        layer.transform.fit = "contain".into();
        layer.crop = CropRect {
            left: 0.1,
            right: 0.1,
            top: 0.25,
            bottom: 0.25,
        };
        layer.corner_radius = 0.08;
    }

    let compositor = FfmpegCompositor::new(tools.clone());
    let assert_clean_frame = |img: &image::RgbImage, label: &str| {
        // Center must be cropped red video.
        let center = img.get_pixel(160, 90);
        assert!(
            center[0] > 180 && center[1] < 50,
            "{label}: center should be red, got {center:?}"
        );
        // Regions where old letterbox bars lived must show the green background, NOT black.
        for (x, y) in [(160, 26), (160, 152)] {
            let px = img.get_pixel(x, y);
            assert!(
                px[1] > 180 && px[0] < 50,
                "{label}: ({x},{y}) should be green background (no black bar), got {px:?}"
            );
        }
        // Tight rounded outer corners of visible cropped frame (32..288, 45..135) must be green.
        for (x, y) in [(33, 46), (286, 46), (33, 133), (286, 133)] {
            let px = img.get_pixel(x, y);
            assert!(
                px[1] > 180 && px[0] < 50,
                "{label}: rounded corner ({x},{y}) should show green background, got {px:?}"
            );
        }
    };

    let preview_bytes = compositor
        .render_composition_preview(&frame, &doc, &HashMap::new())
        .await
        .unwrap();
    let preview_img = image::load_from_memory(&preview_bytes).unwrap().to_rgb8();
    assert_clean_frame(&preview_img, "preview");

    let output = dir.path().join("out_crop.mp4");
    let plan = EditPlan::build(0, 0, 1_000_000, 2_000_000, None).unwrap();
    compositor
        .render_single_pass(
            RenderRequest {
                input_video: source.clone(),
                output_video: output.clone(),
                template: None,
                composition: Some(doc.clone()),
                asset_paths: HashMap::new(),
                kept_segments: None,
                edit_plan: Some(plan),
            },
            Arc::new(AtomicBool::new(false)),
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();
    let decoded = std::process::Command::new(ff)
        .args(["-v", "error", "-i"])
        .arg(output)
        .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    let export_img = image::load_from_memory(&decoded.stdout).unwrap().to_rgb8();
    assert_clean_frame(&export_img, "export");

    // Also verify `height: None` + `"cover"` + `"fill"` compile and render cleanly.
    for (fit, h) in [("contain", None), ("cover", Some(0.8)), ("fill", Some(0.8))] {
        let mut variant = doc.clone();
        if let LayerSpec::SourceVideo(layer) = &mut variant.layers[0] {
            layer.transform.fit = fit.into();
            layer.transform.height = h;
        }
        let bytes = compositor
            .render_composition_preview(&frame, &variant, &HashMap::new())
            .await
            .unwrap();
        let img = image::load_from_memory(&bytes).unwrap().to_rgb8();
        let center = img.get_pixel(160, 90);
        assert!(
            center[0] > 180 && center[1] < 50,
            "variant fit={fit} height={h:?}: center should be red, got {center:?}"
        );
    }
}

#[tokio::test]
async fn regression_hls_parent_drop_cleans_partial_synchronously() {
    use crate::adapters::hls::{HlsSegment, download_segments_to_dir};
    use axum::{
        Router,
        body::{Body, Bytes},
        routing::get,
    };
    use std::sync::{Arc, atomic::AtomicBool};
    use std::time::Duration;
    let app = Router::new().route(
        "/slow",
        get(|| async {
            let stream = tokio_stream::StreamExt::map(
                tokio_stream::wrappers::IntervalStream::new(tokio::time::interval(
                    Duration::from_millis(300),
                )),
                |_| {
                    let mut bytes = vec![0u8; 376];
                    bytes[0] = 0x47;
                    bytes[188] = 0x47;
                    Ok::<_, std::io::Error>(Bytes::from(bytes))
                },
            );
            Body::from_stream(stream)
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let segments = [HlsSegment {
        sequence: 0,
        url: format!("http://{addr}/slow"),
        start_us: 0,
        duration_us: 1_000_000,
        discontinuity_before: false,
        discontinuity_sequence: 0,
    }];
    let part = dir.path().join("seg_00000.part");
    let mut task = Box::pin(download_segments_to_dir(
        &segments,
        dir.path(),
        Arc::new(AtomicBool::new(false)),
        Arc::new(|_, _| {}),
    ));
    tokio::select! {
        _ = &mut task => panic!("stream must remain in flight"),
        _ = tokio::time::timeout(Duration::from_secs(5), async {
            while !part.exists() {tokio::time::sleep(Duration::from_millis(10)).await;}
        }) => {}
    }
    assert!(part.exists());
    drop(task);
    assert!(
        !part.exists(),
        "parent drop must remove partial before returning"
    );
    server.abort();
}

#[tokio::test]
async fn regression_hls_real_parallelism_and_throughput() {
    use crate::adapters::hls::{HlsSegment, download_segments_with_workers};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    use std::time::{Duration, Instant};
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let a = active.clone();
    let p = peak.clone();
    let app = axum::Router::new().route(
        "/segment",
        axum::routing::get(move || {
            let a = a.clone();
            let p = p.clone();
            async move {
                let n = a.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(n, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(180)).await;
                a.fetch_sub(1, Ordering::SeqCst);
                let mut data = vec![0u8; 188 * 1024];
                for chunk in data.as_chunks_mut::<188>().0 {
                    chunk[0] = 0x47;
                }
                data
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let segs: Vec<_> = (0..16)
        .map(|i| HlsSegment {
            sequence: i,
            url: format!("http://{addr}/segment"),
            start_us: i as i64 * 1_000_000,
            duration_us: 1_000_000,
            discontinuity_before: false,
            discontinuity_sequence: 0,
        })
        .collect();
    let mut times = Vec::new();
    for n in [1, 8] {
        peak.store(0, Ordering::SeqCst);
        let dir = tempfile::tempdir().unwrap();
        let bytes = Arc::new(AtomicUsize::new(0));
        let start = Instant::now();
        let paths = download_segments_with_workers(
            &segs,
            dir.path(),
            n,
            bytes.clone(),
            Arc::new(AtomicBool::new(false)),
            Arc::new(|_, _| {}),
        )
        .await
        .unwrap();
        times.push(start.elapsed().as_secs_f64());
        let concurrency = peak.load(Ordering::SeqCst);
        println!(
            "HLS workers={n}, peak={concurrency}, seconds={:.3}, bytes={}",
            times.last().unwrap(),
            bytes.load(Ordering::SeqCst)
        );
        assert_eq!(paths.len(), 16);
        assert_eq!(bytes.load(Ordering::SeqCst), 16 * 188 * 1024);
        assert!(concurrency <= n && (n == 1 || concurrency >= 4));
    }
    assert!(times[1] < times[0] * 0.75, "parallel speedup: {times:?}");
    server.abort();
}

#[tokio::test]
async fn regression_cut_matrix_zero_fractional_eof_and_formats() {
    use crate::adapters::{
        ffmpeg_compositor::FfmpegCompositor, tool_locator::ToolPaths, yt_dlp::YtDlpAdapter,
    };
    use crate::domain::{composition::CompositionDocument, edit_plan::EditPlan};
    use crate::ports::{
        compositor::{RenderRequest, VideoCompositorPort},
        media_source::MediaSourcePort,
    };
    use std::sync::{Arc, atomic::AtomicBool};
    let tools = ToolPaths::discover();
    let ff = tools.ffmpeg.as_ref().expect("FFmpeg required").clone();
    let fp = tools.ffprobe.as_ref().expect("FFprobe required").clone();
    let dir = tempfile::tempdir().unwrap();
    let media = YtDlpAdapter::new(tools.clone());
    let compositor = FfmpegCompositor::new(tools.clone());
    for (ext, rate, fps, audio, start, end) in [
        ("mp4", "24", 24.0_f64, true, 0.0_f64, 1.375_f64),
        ("webm", "30000/1001", 30000.0 / 1001.0, true, 1.234, 3.97),
        ("mkv", "60", 60.0, false, 2.111, 4.0),
    ] {
        let source = dir.path().join(format!("source.{ext}"));
        let mut cmd = std::process::Command::new(&ff);
        cmd.args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc2=size=320x180:rate={rate}:duration=4"),
        ]);
        if audio {
            cmd.args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=44100:duration=4",
            ]);
        }
        if ext == "webm" {
            cmd.args([
                "-c:v",
                "libvpx-vp9",
                "-deadline",
                "realtime",
                "-cpu-used",
                "8",
                "-threads",
                "1",
                "-c:a",
                "libopus",
            ]);
        } else {
            cmd.args(["-c:v", "libx264", "-preset", "ultrafast", "-threads", "1"]);
            if audio {
                cmd.args(["-c:a", "aac"]);
            }
        }
        cmd.arg(&source);
        run_ffmpeg_fixture(&mut cmd, ext);
        let duration = media.probe_duration(&source).await.unwrap();
        let plan = EditPlan::build(
            0,
            (start * 1e6) as i64,
            (end * 1e6) as i64,
            (duration * 1e6).round() as i64,
            None,
        )
        .unwrap();
        let expected = ((end.min(duration) * fps).round() - (start * fps).round()) / fps;
        let mut doc = CompositionDocument::neutral();
        doc.canvas.width = 320;
        doc.canvas.height = 180;
        let out = dir.path().join(format!("out-{ext}.mp4"));
        compositor
            .render_single_pass(
                RenderRequest {
                    input_video: source.clone(),
                    output_video: out.clone(),
                    template: None,
                    composition: Some(doc),
                    asset_paths: HashMap::new(),
                    kept_segments: None,
                    edit_plan: Some(plan),
                },
                Arc::new(AtomicBool::new(false)),
                Box::new(|_, _| {}),
            )
            .await
            .unwrap();
        let probe = std::process::Command::new(&fp)
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type,duration,nb_frames,avg_frame_rate",
                "-of",
                "json",
            ])
            .arg(&out)
            .output()
            .unwrap();
        let data: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        let streams = data["streams"].as_array().unwrap();
        let v = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
        let got: f64 = v["duration"].as_str().unwrap().parse().unwrap();
        println!(
            "{ext} {rate} requested={:.6} expected={expected:.6} got={got:.6} {data}",
            end - start
        );
        assert!(
            (got - expected).abs() <= 1.0 / fps + 0.002,
            "{ext} duration mismatch"
        );
        assert_eq!(streams.iter().any(|s| s["codec_type"] == "audio"), audio);
        if audio {
            let a = streams.iter().find(|s| s["codec_type"] == "audio").unwrap();
            let ad: f64 = a["duration"].as_str().unwrap().parse().unwrap();
            assert!(
                (ad - got).abs() <= 1.0 / fps + 0.025,
                "{ext} A/V mismatch: {data}"
            );
        }
        assert!(source.exists());
    }
}

#[tokio::test]
async fn regression_real_hls_acquisition_mux_and_render() {
    use crate::adapters::{
        ffmpeg_compositor::FfmpegCompositor, tool_locator::ToolPaths, yt_dlp::YtDlpAdapter,
    };
    use crate::domain::{
        clip::QualityPreset, composition::CompositionDocument, edit_plan::EditPlan,
    };
    use crate::ports::{
        compositor::{RenderRequest, VideoCompositorPort},
        media_source::{MediaSourcePort, SectionDownloadRequest},
    };
    use std::sync::{Arc, atomic::AtomicBool};
    let tools = ToolPaths::discover();
    let ff = tools.ffmpeg.as_ref().expect("FFmpeg required");
    let dir = tempfile::tempdir().unwrap();
    let media_dir = dir.path().join("media");
    std::fs::create_dir_all(&media_dir).unwrap();
    assert!(
        std::process::Command::new(ff)
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=30:duration=6",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=6",
                "-c:v",
                "libx264",
                "-g",
                "30",
                "-keyint_min",
                "30",
                "-sc_threshold",
                "0",
                "-c:a",
                "aac",
                "-f",
                "hls",
                "-hls_time",
                "1",
                "-hls_list_size",
                "0",
                "-hls_segment_filename"
            ])
            .arg(media_dir.join("segment-%02d.ts"))
            .arg(media_dir.join("index.m3u8"))
            .status()
            .unwrap()
            .success()
    );
    let app = axum::Router::new().fallback_service(tower_http::services::ServeDir::new(&media_dir));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let media = YtDlpAdapter::new(tools.clone());
    let cancel = Arc::new(AtomicBool::new(false));
    let acq = media
        .download_section(
            SectionDownloadRequest {
                url: format!("http://{addr}/index.m3u8"),
                start_sec: 1.25,
                end_sec: 4.75,
                quality: QualityPreset::Best,
                output_dir: dir.path().join("download"),
                cookies_file: None,
            },
            cancel.clone(),
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();
    server.abort();
    assert!(
        acq.fallback_reason.is_none(),
        "fast path not used: {:?}",
        acq.fallback_reason
    );
    assert_eq!(acq.media_origin_us, 1_000_000);
    let duration = media.probe_duration(&acq.file_path).await.unwrap();
    let plan = EditPlan::build(
        acq.media_origin_us,
        acq.requested_start_us,
        acq.requested_end_us,
        (duration * 1e6).round() as i64,
        None,
    )
    .unwrap();
    assert_eq!(plan.total_output_us(), 3_500_000);
    let mut doc = CompositionDocument::neutral();
    doc.canvas.width = 320;
    doc.canvas.height = 180;
    let output = dir.path().join("out.mp4");
    let compositor = FfmpegCompositor::new(tools.clone());
    compositor
        .render_single_pass(
            RenderRequest {
                input_video: acq.file_path,
                output_video: output.clone(),
                template: None,
                composition: Some(doc),
                asset_paths: HashMap::new(),
                kept_segments: None,
                edit_plan: Some(plan),
            },
            cancel,
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();
    let got = media.probe_duration(&output).await.unwrap();
    assert!((got - 3.5).abs() < 0.04, "HLS output duration {got}");
    println!("HLS origin=1.0s requested=3.5s exported={got:.6}s");
}
#[test]
fn regression_caption_cues_retime_through_trim_and_silence() {
    use crate::domain::{
        captions::{CaptionCue, retime_captions_for_edit_plan, validate_caption_cues},
        edit_plan::{EditPlan, TimeIntervalUs},
    };
    let cues = vec![
        CaptionCue {
            start_us: 500_000,
            end_us: 1_500_000,
            text: "مرحبا بالعالم".into(),
        },
        CaptionCue {
            start_us: 1_400_000,
            end_us: 2_000_000,
            text: "Second cue".into(),
        },
        CaptionCue {
            start_us: 2_800_000,
            end_us: 3_000_000,
            text: "outside".into(),
        },
    ];
    validate_caption_cues(&cues).unwrap();
    let plan = EditPlan::build(
        0,
        0,
        3_000_000,
        3_000_000,
        Some(&[
            TimeIntervalUs {
                start_us: 0,
                end_us: 800_000,
            },
            TimeIntervalUs {
                start_us: 1_200_000,
                end_us: 2_700_000,
            },
        ]),
    )
    .unwrap();
    let retimed = retime_captions_for_edit_plan(&cues, &plan);
    assert_eq!(
        retimed,
        vec![
            CaptionCue {
                start_us: 500_000,
                end_us: 1_100_000,
                text: "مرحبا بالعالم".into()
            },
            CaptionCue {
                start_us: 1_000_000,
                end_us: 1_600_000,
                text: "Second cue".into()
            },
        ]
    );
    assert!(
        validate_caption_cues(&[CaptionCue {
            start_us: -1,
            end_us: 1,
            text: "bad".into()
        }])
        .is_err()
    );
    assert!(
        validate_caption_cues(&[CaptionCue {
            start_us: 10,
            end_us: 10,
            text: "bad".into()
        }])
        .is_err()
    );
}

#[tokio::test]
async fn regression_caption_cues_are_burned_into_real_exports() {
    use crate::adapters::{ffmpeg_compositor::FfmpegCompositor, tool_locator::ToolPaths};
    use crate::domain::{
        captions::CaptionCue,
        composition::CompositionDocument,
        edit_plan::{EditPlan, TimeIntervalUs},
    };
    use crate::ports::compositor::{RenderRequest, VideoCompositorPort};
    use std::sync::{Arc, atomic::AtomicBool};
    let tools = ToolPaths::discover();
    let ff = tools.ffmpeg.as_ref().expect("FFmpeg required").clone();
    let fp = tools.ffprobe.as_ref().expect("FFprobe required").clone();
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("caption-source.mkv");
    assert!(
        std::process::Command::new(&ff)
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=0x203050:s=640x360:r=30:d=3",
                "-c:v",
                "ffv1"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );

    let mut doc = CompositionDocument::neutral();
    doc.canvas.width = 640;
    doc.canvas.height = 360;
    doc.captions.enabled = true;
    doc.captions.sample_text = "Preview sample only".into();
    doc.captions.cues = vec![
        CaptionCue {
            start_us: 500_000,
            end_us: 1_500_000,
            text: "مرحبا بالعالم".into(),
        },
        CaptionCue {
            start_us: 1_400_000,
            end_us: 2_000_000,
            text: "This is a subtitle".into(),
        },
    ];
    let plan = EditPlan::build(
        0,
        0,
        3_000_000,
        3_000_000,
        Some(&[
            TimeIntervalUs {
                start_us: 0,
                end_us: 800_000,
            },
            TimeIntervalUs {
                start_us: 1_200_000,
                end_us: 2_700_000,
            },
        ]),
    )
    .unwrap();
    let output = dir.path().join("caption-output.mp4");
    let compositor = FfmpegCompositor::new(tools.clone());
    compositor
        .render_single_pass(
            RenderRequest {
                input_video: source.clone(),
                output_video: output.clone(),
                template: None,
                composition: Some(doc.clone()),
                asset_paths: HashMap::new(),
                kept_segments: None,
                edit_plan: Some(plan),
            },
            Arc::new(AtomicBool::new(false)),
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();

    let baseline = dir.path().join("caption-baseline.mp4");
    let mut without = doc.clone();
    without.captions.enabled = false;
    compositor
        .render_single_pass(
            RenderRequest {
                input_video: dir.path().join("caption-source.mkv"),
                output_video: baseline.clone(),
                template: None,
                composition: Some(without),
                asset_paths: HashMap::new(),
                kept_segments: None,
                edit_plan: Some(
                    EditPlan::build(
                        0,
                        0,
                        3_000_000,
                        3_000_000,
                        Some(&[
                            TimeIntervalUs {
                                start_us: 0,
                                end_us: 800_000,
                            },
                            TimeIntervalUs {
                                start_us: 1_200_000,
                                end_us: 2_700_000,
                            },
                        ]),
                    )
                    .unwrap(),
                ),
            },
            Arc::new(AtomicBool::new(false)),
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();

    let sample_only = dir.path().join("caption-sample-only.mp4");
    let mut sample_doc = doc.clone();
    sample_doc.captions.cues.clear();
    sample_doc.captions.sample_text = "THIS PREVIEW SAMPLE MUST NOT EXPORT".into();
    compositor
        .render_single_pass(
            RenderRequest {
                input_video: dir.path().join("caption-source.mkv"),
                output_video: sample_only.clone(),
                template: None,
                composition: Some(sample_doc),
                asset_paths: HashMap::new(),
                kept_segments: None,
                edit_plan: Some(
                    EditPlan::build(
                        0,
                        0,
                        3_000_000,
                        3_000_000,
                        Some(&[
                            TimeIntervalUs {
                                start_us: 0,
                                end_us: 800_000,
                            },
                            TimeIntervalUs {
                                start_us: 1_200_000,
                                end_us: 2_700_000,
                            },
                        ]),
                    )
                    .unwrap(),
                ),
            },
            Arc::new(AtomicBool::new(false)),
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();

    let extract = |path: &std::path::Path, at: &str| {
        let out = std::process::Command::new(&ff)
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-ss", at])
            .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "png", "-"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "frame extraction failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        image::load_from_memory(&out.stdout).unwrap().to_rgb8()
    };
    let preview_frame = dir.path().join("caption-preview-frame.png");
    let preview_extract = std::process::Command::new(&ff)
        .args(["-y", "-v", "error", "-i"])
        .arg(&source)
        .args(["-ss", "0.7"])
        .args(["-frames:v", "1", "-c:v", "png"])
        .arg(&preview_frame)
        .status()
        .unwrap();
    assert!(preview_extract.success());
    let preview_png = compositor
        .render_composition_preview(&preview_frame, &doc, &HashMap::new())
        .await
        .unwrap();
    let preview = image::load_from_memory(&preview_png).unwrap().to_rgb8();
    let exported_preview_time = extract(&output, "0.7");
    let sample_frame = extract(&sample_only, "0.7");
    let baseline_frame = extract(&baseline, "0.7");
    assert_eq!(
        sample_frame.pixels().map(|p| p.0).collect::<Vec<_>>(),
        baseline_frame.pixels().map(|p| p.0).collect::<Vec<_>>(),
        "sampleText is preview-only and must never burn into production export"
    );
    let preview_mae = preview
        .pixels()
        .zip(exported_preview_time.pixels())
        .map(|(a, b)| (0..3).map(|i| a[i].abs_diff(b[i]) as u64).sum::<u64>())
        .sum::<u64>() as f64
        / (preview.width() as f64 * preview.height() as f64 * 3.0);
    println!("caption preview/export frame MAE={preview_mae:.3}");
    assert!(
        preview_mae < 18.0,
        "caption preview should visually match the burned-in export frame"
    );
    let mut differences = Vec::new();
    for at in ["0.2", "0.7", "1.3", "2.0"] {
        let with = extract(&output, at);
        let plain = extract(&baseline, at);
        let diff = with
            .pixels()
            .zip(plain.pixels())
            .filter(|(a, b)| a.0 != b.0)
            .count();
        let bright = with
            .pixels()
            .filter(|p| p[0] > 170 && p[1] > 170 && p[2] > 170)
            .count();
        differences.push(diff);
        println!("caption frame {at}s: {diff} changed pixels, {bright} bright text pixels");
        if at == "2.0" {
            assert_eq!(
                bright, 0,
                "no subtitle glyphs may remain after the final retimed cue"
            );
        }
    }
    assert_eq!(
        differences[0], 0,
        "no caption should appear before first cue"
    );
    assert!(
        differences[1] > 100,
        "Arabic caption must be rendered by libass font"
    );
    assert!(
        differences[2] > 100,
        "retimed caption must remain visible after silence removal"
    );
    assert!(
        differences[3] < 10_000,
        "post-caption frame should differ only by small codec/filter rounding, not a subtitle line"
    );
    let probe = std::process::Command::new(fp)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type,duration",
            "-of",
            "json",
        ])
        .arg(&output)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let data: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
    let duration: f64 = data["format"]["duration"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (duration - 2.3).abs() < 0.04,
        "subtitle export duration should follow the same cut plan: {data}"
    );
    println!("subtitle export duration={duration:.6}s; Arabic glyph rendering and retiming PASS");
}

#[tokio::test]
async fn regression_caption_burnin_supports_mp4_webm_and_mkv_sources() {
    use crate::adapters::{ffmpeg_compositor::FfmpegCompositor, tool_locator::ToolPaths};
    use crate::domain::{captions::CaptionCue, composition::CompositionDocument};
    use crate::ports::compositor::{RenderRequest, VideoCompositorPort};
    use std::sync::{Arc, atomic::AtomicBool};

    let tools = ToolPaths::discover();
    let ff = tools.ffmpeg.as_ref().expect("FFmpeg required").clone();
    let fp = tools.ffprobe.as_ref().expect("FFprobe required").clone();
    let dir = tempfile::tempdir().unwrap();
    let compositor = FfmpegCompositor::new(tools);
    for (ext, codec_args) in [
        (
            "mp4",
            vec![
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
            ],
        ),
        (
            "webm",
            vec![
                "-c:v",
                "libvpx",
                "-deadline",
                "realtime",
                "-cpu-used",
                "8",
                "-b:v",
                "200k",
            ],
        ),
        ("mkv", vec!["-c:v", "ffv1"]),
    ] {
        let source = dir.path().join(format!("caption-source.{ext}"));
        let mut create = std::process::Command::new(&ff);
        create.args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x203050:s=640x360:r=30:d=1.5",
        ]);
        create.args(codec_args).args(["-threads", "1"]).arg(&source);
        run_ffmpeg_fixture(&mut create, ext);

        let mut doc = CompositionDocument::neutral();
        doc.canvas.width = 640;
        doc.canvas.height = 360;
        doc.captions.enabled = true;
        doc.captions.cues = vec![CaptionCue {
            start_us: 200_000,
            end_us: 800_000,
            text: "اختبار الترجمة العربية".into(),
        }];
        let output = dir.path().join(format!("caption-{ext}-out.mp4"));
        compositor
            .render_single_pass(
                RenderRequest {
                    input_video: source,
                    output_video: output.clone(),
                    template: None,
                    composition: Some(doc),
                    asset_paths: HashMap::new(),
                    kept_segments: None,
                    edit_plan: None,
                },
                Arc::new(AtomicBool::new(false)),
                Box::new(|_, _| {}),
            )
            .await
            .unwrap();

        let frame = std::process::Command::new(&ff)
            .args(["-v", "error", "-i"])
            .arg(&output)
            .args([
                "-ss",
                "0.4",
                "-frames:v",
                "1",
                "-f",
                "image2pipe",
                "-vcodec",
                "png",
                "-",
            ])
            .output()
            .unwrap();
        assert!(frame.status.success());
        let image = image::load_from_memory(&frame.stdout).unwrap().to_rgb8();
        let bright = image
            .pixels()
            .filter(|p| p[0] > 170 && p[1] > 170 && p[2] > 170)
            .count();
        assert!(
            bright > 100,
            "Arabic subtitle not visible for {ext}: {bright}"
        );
        let probe = std::process::Command::new(&fp)
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "default=nw=1:nk=1",
            ])
            .arg(&output)
            .output()
            .unwrap();
        let duration: f64 = String::from_utf8_lossy(&probe.stdout)
            .trim()
            .parse()
            .unwrap();
        assert!(
            (duration - 1.5).abs() < 0.04,
            "{ext} output duration {duration}"
        );
        println!(
            "{ext} subtitle burn-in PASS; duration={duration:.6}s; bright glyph pixels={bright}"
        );
    }
}

#[tokio::test]
async fn looping_video_background_renders_exact_main_duration_without_bg_audio() {
    use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
    use crate::adapters::tool_locator::ToolPaths;
    use crate::domain::composition::{CanvasBackground, CompositionDocument, LayerSpec};
    use crate::ports::compositor::{RenderRequest, VideoCompositorPort};
    use std::sync::{Arc, atomic::AtomicBool};

    let tools = ToolPaths::discover();
    let (Some(ffmpeg), Some(ffprobe)) = (tools.ffmpeg.clone(), tools.ffprobe.clone()) else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let bg_vid = dir.path().join("bg-loop.mp4");
    let main_vid = dir.path().join("main-clip.mp4");
    let out_vid = dir.path().join("rendered-loop-bg.mp4");

    // 1.0s blue background video with 880Hz audio (must loop 3x and stay muted)
    assert!(
        std::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=640x360:r=30:d=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=880:duration=1",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
            ])
            .arg(&bg_vid)
            .status()
            .unwrap()
            .success()
    );
    // 3.0s red main video with 440Hz audio
    assert!(
        std::process::Command::new(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=640x360:r=30:d=3",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=3",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
            ])
            .arg(&main_vid)
            .status()
            .unwrap()
            .success()
    );

    let mut doc = CompositionDocument::neutral();
    doc.canvas.width = 640;
    doc.canvas.height = 360;
    doc.canvas.background = CanvasBackground::Video {
        asset_id: "bg-vid-1".into(),
    };
    if let Some(LayerSpec::SourceVideo(v)) = doc.layers.first_mut() {
        v.transform.width = 0.7;
    }

    let mut asset_paths = HashMap::new();
    asset_paths.insert("bg-vid-1".to_string(), bg_vid);

    let comp = FfmpegCompositor::new(tools);
    let rendered = comp
        .render_single_pass(
            RenderRequest {
                input_video: main_vid,
                output_video: out_vid.clone(),
                template: None,
                composition: Some(doc),
                asset_paths,
                kept_segments: None,
                edit_plan: None,
            },
            Arc::new(AtomicBool::new(false)),
            Box::new(|_, _| {}),
        )
        .await
        .unwrap();
    assert!(rendered.is_file());

    let probe = std::process::Command::new(&ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=nw=1:nk=1",
        ])
        .arg(&rendered)
        .output()
        .unwrap();
    let duration: f64 = String::from_utf8_lossy(&probe.stdout)
        .trim()
        .parse()
        .unwrap();
    assert!(
        (duration - 3.0).abs() < 0.2,
        "looping video background output duration should match 3.0s main clip, got {duration}"
    );
}
