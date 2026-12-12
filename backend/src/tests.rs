use std::collections::HashMap;
use std::path::PathBuf;

use crate::adapters::auto_editor::parse_v3_segments;
use crate::adapters::ffmpeg_compositor::{build_filtergraph, generate_rounded_mask_png};
use crate::adapters::yt_dlp::{parse_json3_transcript, parse_vtt_transcript};
use crate::domain::clip::{build_clip_finder_prompt, build_seo_ab_prompt, parse_bulk_timestamps};
use crate::domain::template::{BackgroundSpec, FrameStyle, LogoOverlay, SilenceConfig, VideoTemplate};
use crate::ports::silence::KeptSegment;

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
    assert_eq!(parsed[4].url.as_deref(), Some("https://www.youtube.com/watch?v=xyz789"));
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
        frame: FrameStyle { scale_pct: 88.0, corner_radius_px: 28, canvas_width: 1920, canvas_height: 1080 },
        background: BackgroundSpec::SolidColor { hex: "#12121a".into() },
        logos: vec![LogoOverlay { asset_id: "logo1".into(), x_pct: 4.0, y_pct: 4.0, width_pct: 12.0, opacity: 0.9 }],
        silence: SilenceConfig::default(),
        normalize_audio: true,
        created_at: String::new(),
    };
    let mut assets = HashMap::new();
    assets.insert("logo1".into(), PathBuf::from("logo.png"));

    let built = build_filtergraph(&tpl, &assets, Some(&segs), false, 30.0, Some(PathBuf::from("a.txt"))).unwrap();
    assert!(built.script.contains("select='between(t,0.0000,1.5000)+between(t,3.0000,5.0000)'"));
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
    assert_eq!(img.get_pixel(0, 0)[0], 0, "corner pixel must be transparent");
    assert_eq!(img.get_pixel(160, 90)[0], 255, "center pixel must be opaque");
    let _ = std::fs::remove_file(&mask_path);
}

#[test]
fn parses_json3_and_vtt_transcripts_and_builds_prompts() {
    let json3 = r#"{"events":[{"tStartMs":1500,"dDurationMs":2000,"segs":[{"utf8":"مرحبا بكم"}]}]}"#;
    let segs = parse_json3_transcript(json3);
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].text, "مرحبا بكم");

    let vtt = "WEBVTT\n\n00:00:01.000 --> 00:00:03.500\n<c>أهلاً</c> بالجميع\n";
    let segs2 = parse_vtt_transcript(vtt);
    assert_eq!(segs2.len(), 1);
    assert_eq!(segs2[0].text, "أهلاً بالجميع");

    let clip_prompt = build_clip_finder_prompt("مناظرة", "مكالمات", &segs);
    assert!(clip_prompt.contains("MM:SS - MM:SS"));
    let seo_prompt = build_seo_ab_prompt("كليب 1", "مرحبا بكم");
    assert!(seo_prompt.contains("A/B Testing"));
    let _ = KeptSegment { start_sec: 0.0, end_sec: 1.0 };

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
    assert!((parse_fps_fraction("60/1").unwrap() - 60.0).abs() < 1e-3);
    assert!((parse_fps_fraction("30000/1001").unwrap() - 29.97).abs() < 0.01);

    // 2. O(1) RAM concat audio manifest for 250 silence cuts (no asplit=250!)
    let segs: Vec<KeptSegment> = (0..250)
        .map(|i| KeptSegment { start_sec: i as f64 * 2.0, end_sec: i as f64 * 2.0 + 1.2 })
        .collect();
    let manifest = build_concat_audio_manifest(std::path::Path::new("D:\\clips\\in'put.mp4"), &segs);
    assert!(manifest.contains("inpoint 0.0000"));
    assert!(manifest.contains("outpoint 1.2000"));
    assert_eq!(manifest.matches("inpoint ").count(), 250);

    // 3. Filtergraph at 60fps with normalize_audio=true uses dynaudnorm and r=60 (NO asplit!)
    let tpl = VideoTemplate {
        id: "t60".into(),
        name: "60fps Debate".into(),
        frame: FrameStyle { scale_pct: 88.0, corner_radius_px: 28, canvas_width: 1920, canvas_height: 1080 },
        background: BackgroundSpec::SolidColor { hex: "#12121a".into() },
        logos: Vec::new(),
        silence: SilenceConfig::default(),
        normalize_audio: true,
        created_at: String::new(),
    };
    let built = build_filtergraph(&tpl, &HashMap::new(), Some(&segs), false, 60.0, Some(PathBuf::from("a.txt"))).unwrap();
    assert!(!built.script.contains("asplit="), "must NOT use O(N) asplit for audio cuts");
    assert!(built.script.contains("r=60.00"), "background must match 60fps source");
    assert!(built.script.contains("dynaudnorm"), "voice leveling filter must be enabled");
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
fn parses_strict_hls_and_selects_exact_overlapping_segments() {
    use crate::adapters::hls::{HlsFallbackReason, parse_vod_ts_playlist, select_overlapping_segments};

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
    let segs = parse_vod_ts_playlist("https://host.test/live/index.m3u8", vod).unwrap();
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
        parse_vod_ts_playlist("https://h/p.m3u8", "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128\n#EXTINF:5,\na.ts\n#EXT-X-ENDLIST"),
        Err(HlsFallbackReason::Encrypted)
    );
    assert_eq!(
        parse_vod_ts_playlist("https://h/p.m3u8", "#EXTM3U\n#EXTINF:5,\na.ts\n"),
        Err(HlsFallbackReason::LivePlaylist)
    );
    assert_eq!(
        parse_vod_ts_playlist("https://h/p.m3u8", "#EXTM3U\n#EXT-X-DISCONTINUITY\n#EXTINF:5,\na.ts\n#EXT-X-ENDLIST"),
        Err(HlsFallbackReason::Discontinuity)
    );
    assert_eq!(
        parse_vod_ts_playlist("https://h/p.m3u8", "#EXTM3U\n#EXT-X-BYTERANGE:100@0\n#EXTINF:5,\na.ts\n#EXT-X-ENDLIST"),
        Err(HlsFallbackReason::ByteRange)
    );
    assert_eq!(
        parse_vod_ts_playlist("https://h/p.m3u8", "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:5,\na.ts\n#EXT-X-ENDLIST"),
        Err(HlsFallbackReason::InitMap)
    );
}

#[tokio::test]
async fn hls_bounded_downloader_handles_429_invalid_html_and_cancellation() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use axum::http::{HeaderValue, StatusCode, header};
    use axum::response::IntoResponse;
    use axum::routing::get;
    use axum::Router;
    use crate::adapters::hls::{HlsSegment, download_segments_to_dir};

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
        .route("/seg1.ts", get(move || async move { (StatusCode::OK, ts_ok2.clone()).into_response() }))
        .route("/bad.ts", get(|| async { (StatusCode::OK, "<html><body>Not a video</body></html>") }));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    // 1. Valid segments with 429 retry-after must succeed and leave 0 .part files
    let work1 = tempfile::tempdir().unwrap();
    let segs = vec![
        HlsSegment { sequence: 0, url: format!("http://{addr}/seg0.ts"), start_us: 0, duration_us: 5_000_000 },
        HlsSegment { sequence: 1, url: format!("http://{addr}/seg1.ts"), start_us: 5_000_000, duration_us: 5_000_000 },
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
    assert!(hits_seg0.load(Ordering::SeqCst) >= 2, "must have retried after 429");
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
    }];
    let bad_res = download_segments_to_dir(
        &bad_segs,
        work2.path(),
        Arc::new(AtomicBool::new(false)),
        Arc::new(|_, _| {}),
    )
    .await;
    assert!(bad_res.is_err(), "HTML body must be rejected as non-MPEG-TS");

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
        TimeIntervalUs { start_us: 1_000_000, end_us: 6_000_000 },   // clipped to [3s, 6s) = 3s
        TimeIntervalUs { start_us: 9_000_000, end_us: 12_000_000 },  // kept as [9s, 12s) = 3s
        TimeIntervalUs { start_us: 15_000_000, end_us: 19_000_000 }, // clipped to [15s, 17s) = 2s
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
        CURRENT_SCHEMA_VERSION, ChannelBinding, CompositionDocument, ImageLayer, LayerSpec, LayerTransform,
    };
    use crate::ports::repository::StorePort;

    // 1. V1 -> V2 lossless migration preserves top-left logo anchor & exact opacity
    let v1 = VideoTemplate {
        id: "tpl-v1".into(),
        name: "Channel A".into(),
        frame: FrameStyle { scale_pct: 88.0, corner_radius_px: 27, canvas_width: 1920, canvas_height: 1080 },
        background: BackgroundSpec::SolidColor { hex: "#101018".into() },
        logos: vec![
            LogoOverlay { asset_id: "asset_a".into(), x_pct: 80.0, y_pct: 5.0, width_pct: 12.0, opacity: 0.5 },
            LogoOverlay { asset_id: "asset_b".into(), x_pct: 5.0, y_pct: 5.0, width_pct: 10.0, opacity: 0.0 },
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
            x: 0.5, y: 0.5, width: 0.1, height: None,
            anchor_x: 0.5, anchor_y: 0.5, rotation_deg: 0.0, flip_h: false, flip_v: false, fit: "contain".into(),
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
async fn render_plan_pixel_verifies_logo_opacity_0_25_50_75_100_and_transparent_png() {
    use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
    use crate::adapters::tool_locator::ToolPaths;
    use crate::domain::composition::{
        CURRENT_SCHEMA_VERSION, CanvasBackground, CanvasSpec, CompositionDocument, CropRect, ExportPolicy,
        ImageLayer, LayerSpec, LayerTransform, SourceVideoLayer, AudioPolicy,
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
    image::RgbImage::from_pixel(640, 360, image::Rgb([16, 16, 24])).save(&frame_path).unwrap();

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
                background: CanvasBackground::Solid { color: "#101018".into() },
            },
            layers: vec![
                LayerSpec::SourceVideo(SourceVideoLayer {
                    id: "main".into(),
                    visible: true,
                    locked: false,
                    crop: CropRect { left: 0.1, top: 0.0, right: 0.1, bottom: 0.0 },
                    transform: LayerTransform {
                        x: 0.5, y: 0.5, width: 1.0, height: Some(1.0),
                        anchor_x: 0.5, anchor_y: 0.5, rotation_deg: 0.0, flip_h: false, flip_v: false, fit: "contain".into(),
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
                        x: 0.5, y: 0.5, width: 0.3125, height: None, // 200px wide on 640px canvas -> centered at (320, 180)
                        anchor_x: 0.5, anchor_y: 0.5, rotation_deg: 0.0, flip_h: false, flip_v: false, fit: "contain".into(),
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

        let png_bytes = compositor.render_composition_preview(&frame_path, &doc, &assets).await.unwrap();
        let img = image::load_from_memory(&png_bytes).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (640, 360));

        // Center pixel (320, 180) is inside the opaque red box
        let center_r = img.get_pixel(320, 180)[0];
        // Border pixel (230, 180) is inside the transparent PNG margin -> must stay dark background!
        let border_r = img.get_pixel(230, 180)[0];
        assert!(border_r <= 28, "transparent PNG border leaked at op={op}: border_r={border_r}");
        measured_red.push(center_r);
    }

    // 0% -> invisible (~16), 50% -> ~135, 100% -> ~255, strictly monotonic!
    assert!(measured_red[0] <= 24, "0% logo must be invisible, got R={}", measured_red[0]);
    assert!(
        (110..=160).contains(&measured_red[2]),
        "50% logo must blend to ~135 red, got R={}",
        measured_red[2]
    );
    assert!(measured_red[4] >= 225, "100% logo must be full red, got R={}", measured_red[4]);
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
    let (Some(ffmpeg), Some(_ffprobe), Some(_ae)) = (&tools.ffmpeg, &tools.ffprobe, &tools.auto_editor) else {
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
            "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=6",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=2",
            "-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo:d=2",
            "-f", "lavfi", "-i", "sine=frequency=660:duration=2",
            "-filter_complex", "[1:a][2:a][3:a]concat=n=3:v=0:a=1[aout]",
            "-map", "0:v", "-map", "[aout]",
            "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac",
            input_mp4.to_str().unwrap(),
        ])
        .output()
        .await
        .unwrap();
    assert!(gen_out.status.success(), "ffmpeg synthetic input failed: {}", String::from_utf8_lossy(&gen_out.stderr));

    // Create synthetic PNG logo & background image.
    image::RgbaImage::from_pixel(120, 60, image::Rgba([255, 60, 80, 230])).save(&logo_png).unwrap();
    image::RgbImage::from_pixel(1280, 720, image::Rgb([18, 22, 34])).save(&bg_png).unwrap();
    image::RgbImage::from_pixel(640, 360, image::Rgb([80, 120, 180])).save(&sample_frame).unwrap();

    let tpl = VideoTemplate {
        id: "smoke".into(),
        name: "Smoke Test".into(),
        frame: FrameStyle { scale_pct: 85.0, corner_radius_px: 28, canvas_width: 1280, canvas_height: 720 },
        background: BackgroundSpec::ImageAsset { asset_id: "bg1".into() },
        logos: vec![LogoOverlay { asset_id: "logo1".into(), x_pct: 80.0, y_pct: 5.0, width_pct: 12.0, opacity: 0.9 }],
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
    assert!(kept_total < 5.2, "expected silence cut to shorten 6s clip, got {kept_total:.2}s");

    // 2. Run real FFmpeg preview screenshot.
    let compositor = FfmpegCompositor::new(tools.clone());
    let preview_bytes = compositor.render_preview_frame(&sample_frame, &tpl, &assets).await.unwrap();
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
    assert!(final_dur > 2.5 && final_dur < 5.3, "expected final duration ~4.0-4.6s, got {final_dur:.2}s");
}

#[test]
fn snapshot_isolation_preserves_original_revision_after_template_edit() {
    use crate::adapters::sqlite_store::SqliteStore;
    use crate::domain::clip::QualityPreset;
    use crate::domain::composition::{
        CompositionDocument, ImageLayer, LayerSpec, LayerTransform,
    };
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
        created_at: chrono::Utc::now().to_rfc3339(),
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
            TimeIntervalUs { start_us: 0, end_us: 2_000_000 },
            TimeIntervalUs { start_us: 4_000_000, end_us: 6_000_000 },
        ]),
    )
    .unwrap();
    let cues = vec![
        CaptionCue { start_us: 500_000, end_us: 1_500_000, text: "أهلاً بكم".into() },
        CaptionCue { start_us: 2_500_000, end_us: 3_500_000, text: "صمت محذوف".into() },
        CaptionCue { start_us: 4_500_000, end_us: 5_500_000, text: "بعد قص السكتات".into() },
    ];
    let retimed = retime_captions_for_edit_plan(&cues, &plan);
    assert_eq!(retimed.len(), 2, "cue inside removed silence must be dropped");
    assert_eq!(retimed[0].start_us, 500_000);
    assert_eq!(retimed[1].start_us, 2_500_000, "second cue must shift earlier by 2s removed silence");
    assert_eq!(retimed[1].end_us, 3_500_000);

    let srt = format_srt(&retimed);
    assert!(srt.contains("00:00:02,500 --> 00:00:03,500"));
    assert!(srt.contains("بعد قص السكتات"));

    let style = CaptionStyle { enabled: true, ..CaptionStyle::default() };
    let ass = format_ass_subtitle(&retimed, &style, 1280, 720);
    assert!(ass.contains("\u{202B}أهلاً بكم\u{202C}"), "Arabic RTL directional marks must be present");

    // 2. Real FFmpeg waveform extraction + Arabic caption burn-in preview
    let tools = ToolPaths::discover();
    let Some(ffmpeg) = &tools.ffmpeg else { return };
    let dir = tempfile::tempdir().unwrap();
    let wav_mp4 = dir.path().join("tone_silence.mp4");
    let frame_png = dir.path().join("frame.png");
    image::RgbImage::from_pixel(640, 360, image::Rgb([24, 30, 48])).save(&frame_png).unwrap();

    let gen_out = tokio::process::Command::new(ffmpeg)
        .args([
            "-y",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=1",
            "-f", "lavfi", "-i", "anullsrc=r=44100:cl=mono:d=1",
            "-filter_complex", "[0:a][1:a]concat=n=2:v=0:a=1[a]",
            "-map", "[a]",
            "-c:a", "aac",
            wav_mp4.to_str().unwrap(),
        ])
        .output()
        .await
        .unwrap();
    assert!(gen_out.status.success());

    let compositor = FfmpegCompositor::new(tools.clone());
    let peaks = compositor.extract_waveform_peaks(&wav_mp4, 40).await.unwrap();
    assert_eq!(peaks.len(), 40);
    let first_half_max = peaks[0..18].iter().copied().fold(0.0f32, f32::max);
    let second_half_max = peaks[22..40].iter().copied().fold(0.0f32, f32::max);
    assert!(first_half_max > 0.7, "first half tone should have strong peak, got {first_half_max}");
    assert!(second_half_max < 0.05, "second half silence should be near zero, got {second_half_max}");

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
    use std::sync::Arc;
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
    use crate::services::worker_pool::PipelineService;

    let tools = ToolPaths::discover();
    let (Some(ffmpeg), Some(_), Some(_)) = (&tools.ffmpeg, &tools.ffprobe, &tools.auto_editor) else {
        return;
    };

    let dir = tempfile::tempdir().unwrap();
    let local_input = dir.path().join("my_original_recording.mp4");
    let out_dir = dir.path().join("out");

    // Generate 6s synthetic local recording: 2s tone -> 2s silence -> 2s tone
    let gen_out = tokio::process::Command::new(ffmpeg)
        .args([
            "-y",
            "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=6",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=2",
            "-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo:d=2",
            "-f", "lavfi", "-i", "sine=frequency=660:duration=2",
            "-filter_complex", "[1:a][2:a][3:a]concat=n=3:v=0:a=1[aout]",
            "-map", "0:v", "-map", "[aout]",
            "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac",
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
    let pipeline = PipelineService::new(store.clone(), media.clone(), silence, compositor, publisher);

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
        silence_override: Some(SilenceConfig { enabled: true, ..SilenceConfig::default() }),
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
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    pipeline.enqueue(job).unwrap();

    // Wait for background pipeline to finish (<= 30s)
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let final_job = loop {
        let j = store.get_job("local-job-1").unwrap().unwrap();
        if matches!(j.stage, JobStage::Ready | JobStage::Failed) {
            break j;
        }
        assert!(std::time::Instant::now() < deadline, "local job timed out in stage {:?}", j.stage);
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    };

    assert_eq!(final_job.stage, JobStage::Ready, "local job failed: {:?}", final_job.error);
    let out_path = std::path::PathBuf::from(final_job.output_file_path.unwrap());
    assert!(out_path.is_file(), "rendered output must exist");

    // CRITICAL SAFETY CHECK: original local file MUST remain untouched on disk!
    assert!(local_input.is_file(), "original local video MUST NOT be deleted!");
    assert_eq!(std::fs::metadata(&local_input).unwrap().len(), orig_size);

    // Silence must have been removed (~4s instead of 6s)
    let out_dur = media.probe_duration(&out_path).await.unwrap();
    assert!(out_dur > 2.5 && out_dur < 5.3, "expected silence-cut duration ~4s, got {out_dur:.2}s");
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
        created_at: chrono::Utc::now().to_rfc3339(),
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
        created_at: chrono::Utc::now().to_rfc3339(),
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
    assert_eq!(parsed.init_map_url.as_deref(), Some("https://cdn.example.com/init.seg"));
    assert_eq!(parsed.segments.len(), 2);
    assert_eq!(parsed.segments[1].start_us, 5_138_000);
}

#[tokio::test]
async fn silence_cut_long_gop_has_zero_echo_and_tight_av_sync() {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use crate::adapters::ffmpeg_compositor::FfmpegCompositor;
    use crate::adapters::tool_locator::ToolPaths;
    use crate::ports::compositor::{RenderRequest, VideoCompositorPort};
    use crate::ports::silence::KeptSegment;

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
            "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=8",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=8",
            "-c:v", "libx264", "-preset", "ultrafast", "-g", "150", "-keyint_min", "150", "-sc_threshold", "0",
            "-c:a", "aac",
            input_mp4.to_str().unwrap(),
        ])
        .output()
        .await
        .unwrap();
    assert!(gen_out.status.success());

    // Keep 4 non-keyframe segments of 1.0s each -> exact expected output = 4.00s for BOTH video and audio!
    let kept = vec![
        KeptSegment { start_sec: 0.5, end_sec: 1.5 },
        KeptSegment { start_sec: 2.5, end_sec: 3.5 },
        KeptSegment { start_sec: 4.5, end_sec: 5.5 },
        KeptSegment { start_sec: 6.5, end_sec: 7.5 },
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
                "-v", "error", "-select_streams", sel,
                "-show_entries", "stream=duration",
                "-of", "default=noprint_wrappers=1:nokey=1",
            ])
            .arg(&output_mp4)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().unwrap()
    };
    let v_dur = probe_stream("v:0");
    let a_dur = probe_stream("a:0");

    // Must be ~4.00s (ZERO keyframe seek-back / ZERO repeated echo!) AND |v_dur - a_dur| < 50ms!
    assert!((3.85..=4.15).contains(&v_dur), "video duration drifted: {v_dur:.3}s");
    assert!((3.85..=4.15).contains(&a_dur), "audio duration had keyframe seek-back/echo: {a_dur:.3}s");
    assert!(
        (v_dur - a_dur).abs() < 0.05,
        "A/V desync exceeded 50ms: video={v_dur:.3}s audio={a_dur:.3}s"
    );
}

#[test]
fn bot_check_detector_and_hls_v6_discontinuity_tolerance() {
    use crate::adapters::hls::parse_vod_playlist;
    use crate::adapters::yt_dlp::is_bot_or_format_error;

    assert!(is_bot_or_format_error("ERROR: [youtube] xyz: Sign in to confirm you're not a bot."));
    assert!(is_bot_or_format_error("ERROR: HTTP Error 403: Forbidden"));
    assert!(is_bot_or_format_error("ERROR: Requested format is not available"));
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
    };
    let built = compile_render_plan(&doc, &probe, None, &std::collections::HashMap::new(), false, None).unwrap();
    assert!(built.audio_out_label.is_none(), "silent video must not map audio");
    assert!(!built.script.contains("[v_fg_in]"), "hidden SourceVideo must not emit dangling split output");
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
    use crate::domain::hook_intro::{build_hook_finder_prompt, parse_hook_response, suggest_hook_moments};

    let segs = vec![
        TranscriptSegment { start_sec: 2.0, end_sec: 5.0, text: "أهلاً بكم في البث".into() },
        TranscriptSegment { start_sec: 15.0, end_sec: 19.0, text: "مفاجأة خطيرة واعتراف صادم!".into() },
        TranscriptSegment { start_sec: 35.0, end_sec: 39.0, text: "مستحيل! فين الدليل على الكلام ده؟".into() },
        TranscriptSegment { start_sec: 60.0, end_sec: 64.0, text: "تحدي مفتوح ورد قاضي!".into() },
    ];
    let prompt = build_hook_finder_prompt("مناظرة قوية", 0.0, 120.0, 3, &segs);
    assert!(prompt.contains("HOOK: MM:SS - MM:SS"));
    assert!(prompt.contains("مفاجأة خطيرة"));

    let ai_reply = "\
إليك أقوى 3 هوكات:
- **HOOK: 00:15 - 00:19 | اعتراف صادم**
- HOOK: 00:35 → 00:39 | سؤال خطير
3) `01:00 إلى 01:04` - رد قاضي
";
    let parsed = parse_hook_response(ai_reply);
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[0].start_sec, 15.0);
    assert_eq!(parsed[0].end_sec, 19.0);
    assert_eq!(parsed[1].start_sec, 35.0);
    assert_eq!(parsed[2].start_sec, 60.0);

    let suggested = suggest_hook_moments(&segs, 0.0, 120.0, 3);
    assert_eq!(suggested.len(), 3);
    assert!(suggested.iter().all(|m| m.start_sec >= 10.0));
}

#[tokio::test]
async fn auto_publish_executes_after_render_and_preserves_file_on_failure() {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use async_trait::async_trait;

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
    use crate::services::worker_pool::PipelineService;

    struct MockPublisher {
        should_fail: bool,
    }
    #[async_trait]
    impl YoutubePublisherPort for MockPublisher {
        fn build_oauth_url(&self, _: &str, _: &str, _: &str) -> String { String::new() }
        async fn exchange_code(&self, _: &str, _: &str, _: &str, _: &str) -> AppResult<YoutubeAccount> {
            Err(DomainError::Youtube("unused".into()))
        }
        async fn refresh_if_needed(&self, _: &str, _: &str, acc: &YoutubeAccount) -> AppResult<YoutubeAccount> {
            Ok(acc.clone())
        }
        async fn upload_video(
            &self,
            _: &YoutubeAccount,
            _: &Path,
            _: &PublishRequest,
            _: Box<dyn Fn(f32, String) + Send + Sync>,
        ) -> AppResult<UploadedVideo> {
            if self.should_fail {
                Err(DomainError::Youtube("simulated quota error".into()))
            } else {
                Ok(UploadedVideo {
                    video_id: "VID_AUTO_123".into(),
                    url: "https://youtu.be/VID_AUTO_123".into(),
                })
            }
        }
        async fn set_thumbnail(&self, _: &YoutubeAccount, _: &str, _: Vec<u8>, _: &str) -> AppResult<()> { Ok(()) }
    }

    let tools = ToolPaths::discover();
    let Some(ffmpeg) = &tools.ffmpeg else { return };
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.mp4");
    let gen_status = std::process::Command::new(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=2", "-an", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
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
        expires_at_epoch: chrono::Utc::now().timestamp() + 3600,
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
        Arc::new(MockPublisher { should_fail: false }),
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
        silence_override: Some(SilenceConfig { enabled: false, ..SilenceConfig::default() }),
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
        created_at: chrono::Utc::now().to_rfc3339(),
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
    assert!(j1.output_file_path.is_none(), "delete_local_after_upload should clear output_file_path");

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
        Arc::new(MockPublisher { should_fail: true }),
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
        silence_override: Some(SilenceConfig { enabled: false, ..SilenceConfig::default() }),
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
        created_at: chrono::Utc::now().to_rfc3339(),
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
    let preserved = j2.output_file_path.as_deref().map(Path::new).is_some_and(Path::is_file);
    assert!(preserved, "rendered video MUST be preserved on disk if auto-publish fails");
    let _ = AtomicBool::new(false);
}
