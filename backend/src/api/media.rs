use std::path::PathBuf;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::adapters::speech_detector::{LOOK_AHEAD_SEC, LOOK_BEHIND_SEC, snap_range};
use crate::api::AppState;
use crate::domain::captions::{CaptionCue, format_srt};
use crate::domain::clip::{
    ClipPromptOptions, QualityPreset, TranscriptSegment, build_clip_finder_prompt,
    build_seo_ab_prompt, parse_bulk_timestamps,
};
use crate::domain::error::DomainError;
use crate::domain::hook_intro::{
    build_hook_finder_prompt, parse_hook_response_in_range, suggest_hook_moments,
};
/// The preview fetcher invokes external tools; only accept supported HTTPS video hosts.
pub(crate) fn validate_preview_url(raw: &str) -> Result<(), DomainError> {
    let url = reqwest::Url::parse(raw).map_err(|_| {
        DomainError::InvalidInput("preview requires a valid HTTPS YouTube URL".into())
    })?;
    let host = url.host_str().unwrap_or_default();
    let allowed = matches!(
        host,
        "youtube.com"
            | "www.youtube.com"
            | "m.youtube.com"
            | "music.youtube.com"
            | "youtu.be"
            | "www.youtube-nocookie.com"
    );
    // Reject YouTube redirect endpoints, not just direct localhost URLs.
    let video_path = if host == "youtu.be" {
        url.path().trim_start_matches('/').split('/').count() == 1 && url.path().len() > 1
    } else if host == "www.youtube-nocookie.com" {
        url.path().starts_with("/embed/") && url.path().len() > "/embed/".len()
    } else {
        (url.path() == "/watch"
            && url
                .query_pairs()
                .any(|(key, value)| key == "v" && !value.is_empty()))
            || ["/live/", "/shorts/", "/embed/"]
                .iter()
                .any(|prefix| url.path().starts_with(prefix) && url.path().len() > prefix.len())
    };
    if url.scheme() != "https"
        || !allowed
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !video_path
    {
        return Err(DomainError::InvalidInput(
            "preview URL must use HTTPS on a supported YouTube host".into(),
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
pub(super) struct UrlBody {
    url: String,
}

pub(super) async fn video_waveform(
    State(st): State<AppState>,
    Json(body): Json<UrlBody>,
) -> Result<Json<Value>, DomainError> {
    validate_preview_url(&body.url)?;
    static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _permit = LIMIT.acquire().await.unwrap();
    let cookies = st.pipeline.store.get_settings()?.cookies_file;
    let (duration, peaks) = crate::adapters::yt_dlp::extract_youtube_waveform(
        body.url,
        cookies,
        st.pipeline.compositor.clone(),
        st.pipeline.media.clone(),
    )
    .await?;
    Ok(Json(json!({"durationSec":duration,"peaks":peaks})))
}

pub(super) async fn analyze_video(
    State(st): State<AppState>,
    Json(body): Json<UrlBody>,
) -> Result<Json<Value>, DomainError> {
    let settings = st.pipeline.store.get_settings()?;
    let cookies =
        (!settings.cookies_file.trim().is_empty()).then_some(settings.cookies_file.as_str());
    validate_preview_url(&body.url)?;
    let meta = st.pipeline.media.fetch_metadata(&body.url, cookies).await?;
    // Avoid repeated subtitle requests when only partial metadata is available.
    let (transcript, transcript_error) = if meta.is_live {
        (
            Vec::new(),
            Some(
                "الفيديو لايف شغّال حالياً — يوتيوب يتيح الترانسكريبت بعد انتهاء البث ومعالجته."
                    .into(),
            ),
        )
    } else if meta.duration_sec > 0.0 {
        match st.pipeline.media.fetch_transcript(&body.url, cookies).await {
            Ok(segs) if !segs.is_empty() => (segs, None),
            Ok(_) => (
                Vec::new(),
                Some("لا يوجد ترانسكريبت متاح لهذا الفيديو على يوتيوب بعد.".into()),
            ),
            Err(err) => {
                tracing::warn!("Transcript fetch failed during analyze_video: {err}");
                (Vec::new(), Some(err.to_string()))
            }
        }
    } else {
        (
            Vec::new(),
            Some("تعذر قراءة مدة الفيديو الكاملة — جرب إعادة محاولة جلب الترانسكريبت.".into()),
        )
    };
    Ok(Json(json!({
        "metadata": meta,
        "transcript": transcript,
        "transcriptError": transcript_error
    })))
}

pub(super) async fn fetch_transcript(
    State(st): State<AppState>,
    Json(body): Json<UrlBody>,
) -> Result<Json<Value>, DomainError> {
    validate_preview_url(&body.url)?;
    let settings = st.pipeline.store.get_settings()?;
    let cookies =
        (!settings.cookies_file.trim().is_empty()).then_some(settings.cookies_file.as_str());
    let segments = st
        .pipeline
        .media
        .fetch_transcript(&body.url, cookies)
        .await?;
    let text = crate::domain::clip::format_transcript_text(&segments);
    Ok(Json(json!({ "segments": segments, "text": text })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ClipPromptBody {
    video_title: String,
    goal: String,
    segments: Vec<TranscriptSegment>,
    #[serde(default)]
    options: ClipPromptOptions,
}

pub(super) async fn build_clip_prompt(Json(body): Json<ClipPromptBody>) -> Json<Value> {
    let prompt =
        build_clip_finder_prompt(&body.video_title, &body.goal, &body.segments, &body.options);
    Json(json!({ "prompt": prompt }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SeoPromptBody {
    clip_title: String,
    clip_transcript: String,
}

pub(super) async fn build_seo_prompt(Json(body): Json<SeoPromptBody>) -> Json<Value> {
    let prompt = build_seo_ab_prompt(&body.clip_title, &body.clip_transcript);
    Json(json!({ "prompt": prompt }))
}

#[derive(Deserialize)]
pub(super) struct ParseBulkBody {
    text: String,
}

pub(super) async fn parse_bulk(Json(body): Json<ParseBulkBody>) -> Json<Value> {
    let clips = parse_bulk_timestamps(&body.text);
    Json(json!({ "clips": clips }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HookPromptBody {
    video_title: String,
    #[serde(default)]
    clip_start_sec: f64,
    #[serde(default)]
    clip_end_sec: f64,
    #[serde(default = "default_hook_count")]
    hook_count: usize,
    segments: Vec<TranscriptSegment>,
}

fn default_hook_count() -> usize {
    3
}

pub(super) async fn build_hook_prompt(Json(body): Json<HookPromptBody>) -> Json<Value> {
    let prompt = build_hook_finder_prompt(
        &body.video_title,
        body.clip_start_sec,
        body.clip_end_sec,
        body.hook_count,
        &body.segments,
    );
    Json(json!({ "prompt": prompt }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ParseHooksBody {
    text: String,
    /// Needed when the reply names sentence numbers.
    #[serde(default)]
    segments: Vec<TranscriptSegment>,
    #[serde(default)]
    clip_start_sec: Option<f64>,
    #[serde(default)]
    clip_end_sec: Option<f64>,
}

pub(super) async fn parse_hooks(Json(body): Json<ParseHooksBody>) -> Json<Value> {
    let moments = parse_hook_response_in_range(
        &body.text,
        &body.segments,
        body.clip_start_sec,
        body.clip_end_sec,
    );
    Json(json!({ "moments": moments }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SuggestHooksBody {
    segments: Vec<TranscriptSegment>,
    #[serde(default)]
    clip_start_sec: f64,
    #[serde(default)]
    clip_end_sec: f64,
    #[serde(default = "default_hook_count")]
    count: usize,
}

pub(super) async fn suggest_hooks(Json(body): Json<SuggestHooksBody>) -> Json<Value> {
    let moments = suggest_hook_moments(
        &body.segments,
        body.clip_start_sec,
        body.clip_end_sec,
        body.count,
    );
    Json(json!({ "moments": moments }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HookPreviewQuery {
    effects: Option<String>,
    main_start: Option<f64>,
    url: String,
    start_sec: f64,
    end_sec: f64,
}

/// Preview an isolated moment or a complete hook with a short main-video lead-in.
pub(super) async fn preview_hook_clip(
    State(st): State<AppState>,
    Query(q): Query<HookPreviewQuery>,
) -> Result<Response, DomainError> {
    let local = q.url.strip_prefix("local:").map(PathBuf::from);
    if let Some(path) = &local {
        if !st.preview_files.lock().unwrap().contains(path) {
            return Err(DomainError::InvalidInput(
                "select the local video first".into(),
            ));
        }
    } else {
        validate_preview_url(&q.url)?;
    }
    if !q.start_sec.is_finite()
        || !q.end_sec.is_finite()
        || q.start_sec < 0.0
        || q.end_sec <= q.start_sec
    {
        return Err(DomainError::InvalidInput(
            "invalid hook preview range".into(),
        ));
    }
    let effects = q
        .effects
        .as_deref()
        .map(serde_json::from_str::<crate::domain::hook_intro::HookIntroConfig>)
        .transpose()
        .map_err(|_| DomainError::InvalidInput("invalid hook effects".into()))?;
    let main_start = q.main_start.unwrap_or(q.start_sec);
    if !main_start.is_finite() || main_start < 0.0 {
        return Err(DomainError::InvalidInput("invalid clip start".into()));
    }
    let mut ranges: Vec<_> = effects
        .iter()
        .flat_map(|cfg| &cfg.moments)
        .map(|m| (m.start_sec, m.end_sec))
        .collect();
    if ranges.len() > 32
        || ranges
            .iter()
            .any(|&(s, e)| !s.is_finite() || !e.is_finite() || s < 0.0 || e - s <= 0.4)
        || ranges.iter().map(|(s, e)| e - s).sum::<f64>() > 300.0
    {
        return Err(DomainError::InvalidInput(
            "invalid hook preview moments".into(),
        ));
    }
    if ranges.is_empty() {
        ranges.push((q.start_sec, q.end_sec.min(q.start_sec + 30.0)));
    }
    ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let cookies_file = st
        .pipeline
        .store
        .get_settings()
        .ok()
        .and_then(|s| (!s.cookies_file.trim().is_empty()).then_some(s.cookies_file));

    let work = crate::adapters::workspace::managed_tempdir(".tmp-hook-prev-")?;
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let out_mp4 = work.path().join("preview.mp4");
    let ffmpeg = crate::adapters::tool_locator::find_tool("ffmpeg")
        .ok_or_else(|| DomainError::Tool("ffmpeg not found".into()))?;
    let snap = effects.as_ref().is_some_and(|cfg| cfg.snap_to_speech);
    let section =
        async |start: f64, end: f64, dir: PathBuf| -> Result<(PathBuf, f64), DomainError> {
            if let Some(path) = &local {
                return Ok((path.clone(), start));
            }
            std::fs::create_dir_all(&dir)?;
            let media = st
                .pipeline
                .media
                .download_section(
                    crate::ports::media_source::SectionDownloadRequest {
                        url: q.url.trim().to_string(),
                        start_sec: start,
                        end_sec: end,
                        quality: QualityPreset::Mp4480,
                        output_dir: dir,
                        cookies_file: cookies_file.clone(),
                    },
                    cancel.clone(),
                    Box::new(|_, _| {}),
                )
                .await?;
            Ok((
                media.file_path,
                (media.requested_start_us - media.media_origin_us).max(0) as f64 / 1e6,
            ))
        };
    let mut sections = Vec::new();
    for (i, range) in ranges.iter_mut().enumerate() {
        let (s, e) = *range;
        // Fetch some room around the moment, then cut where the render would.
        let (ahead, behind) = if snap {
            (LOOK_BEHIND_SEC.min(s), LOOK_AHEAD_SEC)
        } else {
            (0.0, 0.0)
        };
        let dir = work.path().join(format!("moment-{i}"));
        let (path, fetched) = section(s - ahead, e + behind, dir).await?;
        let (mut start, mut end) = (fetched + ahead, fetched + ahead + (e - s));
        if snap {
            let (ffmpeg, source, cancel) = (ffmpeg.clone(), path.clone(), cancel.clone());
            let requested = (start, end);
            (start, end) = tokio::task::spawn_blocking(move || {
                snap_range(&ffmpeg, &source, requested.0, requested.1, &cancel)
            })
            .await
            .map_err(|e| DomainError::Tool(format!("task join error: {e}")))?;
            *range = (s + start - requested.0, e + end - requested.1);
        }
        sections.push((path, start, end));
    }
    // The render fuses moments that grew into each other; don't play those words twice here.
    for i in 1..sections.len() {
        let overlap = (ranges[i - 1].1 - ranges[i].0)
            .min(ranges[i].1 - ranges[i].0 - 0.5)
            .max(0.0);
        ranges[i].0 += overlap;
        sections[i].1 += overlap;
    }
    let (main_path, seek, length) = if effects.is_none() {
        (
            sections[0].0.clone(),
            sections[0].1,
            ranges[0].1 - ranges[0].0,
        )
    } else if let Some(i) = ranges
        .iter()
        .position(|&(s, e)| s <= main_start && e >= main_start + 2.0)
    {
        (
            sections[i].0.clone(),
            sections[i].1 + (main_start - ranges[i].0),
            2.0,
        )
    } else {
        let (path, start) = section(main_start, main_start + 2.0, work.path().join("main")).await?;
        (path, start, 2.0)
    };
    let out_clone = out_mp4.clone();
    tokio::task::spawn_blocking(move || {
        use crate::adapters::process::BoundedCommand;
        let out = crate::adapters::tool_locator::bg_command(&ffmpeg)
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-ss",
                &format!("{seek:.3}"),
                "-i",
            ])
            .arg(&main_path)
            .args([
                "-t",
                &format!("{length:.3}"),
                "-vf",
                "scale=-2:min(480\\,ih)",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-crf",
                "28",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "96k",
                "-movflags",
                "+faststart",
            ])
            .arg(&out_clone)
            .bounded_output(45)
            .map_err(|e| DomainError::Tool(format!("hook preview trim failed: {e}")))?;
        if !out.status.success() || !out_clone.is_file() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(DomainError::Tool(format!(
                "hook preview encode failed: {err}"
            )));
        }
        if let Some(mut cfg) = effects {
            let ffprobe = crate::adapters::tool_locator::find_tool("ffprobe")
                .ok_or_else(|| DomainError::Tool("ffprobe not found".into()))?;
            cfg.enabled = true;
            let custom_audio = cfg.background_audio.asset_id.as_deref().and_then(|id| {
                st.pipeline
                    .store
                    .list_assets()
                    .ok()
                    .and_then(|list| list.into_iter().find(|a| a.id == id))
                    .map(|a| std::path::PathBuf::from(a.file_path))
            });
            let inputs: Vec<_> = sections
                .iter()
                .map(|(path, s, e)| (path.as_path(), *s, *e))
                .collect();
            crate::adapters::hook_compiler::render_hook_sections_with_audio(
                &ffmpeg,
                &ffprobe,
                &inputs,
                &out_clone,
                &cfg,
                custom_audio.as_deref(),
                &cancel,
                true,
            )?;
        }
        Ok::<(), DomainError>(())
    })
    .await
    .map_err(|e| DomainError::Tool(format!("task join error: {e}")))??;

    let bytes = std::fs::read(&out_mp4)?;
    Ok((
        [
            (header::CONTENT_TYPE, "video/mp4"),
            (header::CACHE_CONTROL, "private, max-age=300"),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExportSrtBody {
    segments: Vec<TranscriptSegment>,
    start_sec: Option<f64>,
    end_sec: Option<f64>,
}

pub(super) async fn export_srt(Json(body): Json<ExportSrtBody>) -> Json<Value> {
    let start_s = body.start_sec.unwrap_or(0.0).max(0.0);
    let end_s = body.end_sec.unwrap_or(f64::INFINITY);
    let cues: Vec<CaptionCue> = body
        .segments
        .into_iter()
        .filter(|s| s.end_sec > start_s && s.start_sec < end_s)
        .map(|s| CaptionCue {
            start_us: (((s.start_sec - start_s).max(0.0)) * 1_000_000.0).round() as i64,
            end_us: (((s.end_sec.min(end_s) - start_s).max(0.05)) * 1_000_000.0).round() as i64,
            text: s.text,
        })
        .collect();
    Json(json!({ "srt": format_srt(&cues), "cueCount": cues.len() }))
}

pub(super) async fn job_waveform(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, DomainError> {
    let job = st
        .pipeline
        .store
        .get_job(&id)?
        .ok_or_else(|| DomainError::NotFound("job not found".into()))?;
    let path_str = job
        .output_file_path
        .as_deref()
        .or(job.raw_file_path.as_deref())
        .ok_or_else(|| DomainError::NotFound("no local media file for this job".into()))?;
    let media_path = PathBuf::from(path_str);
    if !media_path.exists() {
        return Err(DomainError::NotFound(
            "media file no longer exists on disk".into(),
        ));
    }
    let peaks = st
        .pipeline
        .compositor
        .extract_waveform_peaks(&media_path, 180)
        .await?;
    let duration_sec = st
        .pipeline
        .media
        .probe_duration(&media_path)
        .await
        .unwrap_or(0.0);
    Ok(Json(json!({ "durationSec": duration_sec, "peaks": peaks })))
}
