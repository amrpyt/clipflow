//! The stage order for one job. Each stage lives in its own file.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::adapters::ffmpeg_compositor::source_sized_layout;
use crate::adapters::workspace::JobWorkspace;
use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::{JobStage, JobWorkspaceRecord};
use crate::ports::compositor::RenderRequest;

use super::PipelineService;
use super::files::TempFile;
use super::hook_step::{self, HookStep};
use super::limits::check_cancel;

impl PipelineService {
    pub(super) async fn execute_pipeline(
        &self,
        job_id: &str,
        cancel: Arc<AtomicBool>,
        workspace: &JobWorkspace,
        workspace_record: &mut JobWorkspaceRecord,
    ) -> AppResult<()> {
        check_cancel(&cancel)?;
        let mut job = self
            .store
            .get_job(job_id)?
            .ok_or_else(|| DomainError::NotFound(format!("job {job_id}")))?;
        let settings = self.store.get_settings()?;
        let out_dir = PathBuf::from(&settings.output_dir);
        let temp_dir = workspace.download_dir.clone();
        std::fs::create_dir_all(&temp_dir)?;

        // 1. Source: the user's own file, or a bounded parallel YouTube download.
        let is_local_source = job
            .local_source_path
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        let acq = self
            .acquire_source(&job, &settings, &temp_dir, &cancel)
            .await?;
        let raw_path = acq.file_path.clone();

        // Intermediate YouTube downloads never outlive the attempt, even on cancel or error.
        let _raw_cleanup = TempFile((!is_local_source).then(|| raw_path.clone()));
        check_cancel(&cancel)?;
        if !is_local_source {
            job = self.record_download(job_id, &raw_path)?;
        }

        let template = if let Some(snap) = job.composition_snapshot.clone() {
            Some(snap)
        } else if let Some(tid) = &job.template_id {
            self.store.get_latest_composition(tid)?
        } else {
            None
        };
        // Without a template the clip keeps its own size. A file whose size cannot be
        // read falls back to the compositor's neutral layout.
        let composition = template.or_else(|| source_sized_layout(&raw_path).ok());

        // Independent silence policy: per-job override > template silence > default.
        let silence_cfg = job
            .silence_override
            .clone()
            .or_else(|| composition.as_ref().map(|c| c.silence.clone()))
            .unwrap_or_default();

        let media_dur_sec =
            self.media.probe_duration(&raw_path).await.map_err(|e| {
                DomainError::Tool(format!("could not determine source duration: {e}"))
            })?;
        if !media_dur_sec.is_finite() || media_dur_sec <= 0.0 {
            return Err(DomainError::Tool(
                "could not determine source duration: invalid duration".into(),
            ));
        }
        let media_dur_us = (media_dur_sec * 1_000_000.0).round() as i64;
        check_cancel(&cancel)?;

        // 2. Silence. Anything the user asked for that could not be done blocks auto-publish.
        let mut warnings = Vec::new();
        let speech_intervals = self
            .speech_intervals(job_id, &raw_path, &silence_cfg, &cancel, &mut warnings)
            .await?;

        if let Some(reason) = &acq.fallback_reason {
            tracing::info!("job {job_id} acquisition fallback: {reason}");
        }

        let edit_plan = crate::domain::edit_plan::EditPlan::build(
            acq.media_origin_us,
            acq.requested_start_us,
            acq.requested_end_us,
            media_dur_us,
            speech_intervals.as_deref(),
        )?;
        let kept_segments = Some(edit_plan.to_kept_segments());

        let render_out = workspace.render_dir.join("final.mp4");
        let _output_cleanup = TempFile(Some(render_out.clone()));
        let asset_paths: HashMap<String, PathBuf> = self
            .store
            .list_assets()?
            .into_iter()
            .map(|a| (a.id, PathBuf::from(a.file_path)))
            .collect();

        let hook_composition = composition.clone();
        let hook_asset_paths = asset_paths.clone();
        // 3. Single-pass render; the permit is held through the hook step.
        let render_permit = self.render_sem.acquire(&cancel).await?;
        let request = RenderRequest {
            input_video: raw_path.clone(),
            output_video: render_out,
            template: None,
            composition,
            asset_paths,
            kept_segments,
            edit_plan: Some(edit_plan),
        };
        let rendered_path = self.render_main(job_id, request, &cancel).await?;
        check_cancel(&cancel)?;

        // 4. Optional hook intro, styled with the same template.
        if let Some(config) = job.hook_intro.clone()
            && config.enabled
            && !config.moments.is_empty()
        {
            self.update_progress(
                job_id,
                JobStage::Rendering,
                0.96,
                "جاري تجهيز انترو الهوك والمؤثرات...".into(),
            );
            let step = HookStep {
                config,
                composition: hook_composition,
                asset_paths: hook_asset_paths,
                raw_path: raw_path.clone(),
                rendered_path: rendered_path.clone(),
                render_dir: workspace.render_dir.clone(),
                media_origin_us: acq.media_origin_us,
                media_dur_us,
            };
            warnings.extend(hook_step::apply(&self.compositor, step, cancel.clone()).await?);
        }

        drop(render_permit);
        // Remove intermediate YouTube temp file immediately — NEVER delete user's original local source!
        if !is_local_source {
            let _ = std::fs::remove_file(&raw_path);
        }

        // 5. Commit the file and mark the job Ready.
        let auto_pub_req = self
            .finish_output(
                &job,
                workspace_record,
                &rendered_path,
                &out_dir,
                warnings,
                &cancel,
            )
            .await?;

        // 6. Optional Auto-Publish: immediately upload to YouTube using pre-configured settings.
        // Resilience guarantee: if upload fails, `publish_job` keeps stage=Ready and NEVER deletes the rendered file!
        if let Some(pub_req) = auto_pub_req
            && !cancel.load(Ordering::Relaxed)
            && let Err(e) = self.publish_job(job_id, pub_req).await
        {
            tracing::warn!(
                "auto-publish failed for job {job_id} ({e}); rendered file preserved in Ready stage"
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::tool_locator::{ToolPaths, bg_command, find_tool};
    use crate::domain::clip::QualityPreset;
    use crate::domain::job::BulkJob;
    use crate::ports::repository::StorePort;

    /// The neutral layout would scale this to 1920x1080.
    #[tokio::test]
    async fn a_job_without_a_template_keeps_the_source_size() {
        let dir = tempfile::tempdir().unwrap();
        let ffmpeg = find_tool("ffmpeg").expect("ffmpeg");
        let ffprobe = find_tool("ffprobe").expect("ffprobe");
        let source = dir.path().join("wide.mp4");
        let made = bg_command(&ffmpeg)
            .args(["-y", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg("testsrc=size=640x360:rate=30:duration=2")
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&source)
            .status()
            .unwrap();
        assert!(made.success());

        let store = Arc::new(
            crate::adapters::sqlite_store::SqliteStore::open(&dir.path().join("t.db")).unwrap(),
        );
        let mut settings = store.get_settings().unwrap();
        settings.output_dir = dir.path().join("out").to_string_lossy().into_owned();
        store.save_settings(&settings).unwrap();
        let tools = ToolPaths::discover();
        let pipeline = PipelineService::new(
            store.clone(),
            Arc::new(crate::adapters::yt_dlp::YtDlpAdapter::new(tools.clone())),
            Arc::new(crate::adapters::auto_editor::AutoEditorAdapter::new(
                tools.clone(),
            )),
            Arc::new(crate::adapters::ffmpeg_compositor::FfmpegCompositor::new(
                tools,
            )),
            Arc::new(crate::adapters::youtube_api::YoutubeApiAdapter::new()),
        );
        let job: BulkJob = serde_json::from_value(serde_json::json!({
            "id": "no-template", "url": "", "title": "wide", "startSec": 0, "endSec": 0,
            "quality": QualityPreset::Mp4720, "templateId": null,
            "localSourcePath": source, "silenceOverride": null,
            "stage": "queued", "progress": 0, "statusMessage": "", "rawFilePath": null,
            "outputFilePath": null, "youtubeVideoId": null, "youtubeUrl": null,
            "error": null, "createdAt": crate::domain::time::utc_now_rfc3339(),
        }))
        .unwrap();
        let mut job = job;
        job.silence_override = Some(crate::domain::template::SilenceConfig {
            enabled: false,
            ..Default::default()
        });
        pipeline.enqueue(job).unwrap();

        let done = tokio::time::timeout(std::time::Duration::from_secs(120), async {
            loop {
                let job = store.get_job("no-template").unwrap().unwrap();
                if matches!(job.stage, JobStage::Failed | JobStage::Ready) {
                    break job;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(done.stage, JobStage::Ready, "{:?}", done.error);
        let size = bg_command(&ffprobe)
            .args(["-v", "error", "-select_streams", "v:0"])
            .args(["-show_entries", "stream=width,height", "-of", "csv=p=0"])
            .arg(done.output_file_path.expect("output"))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&size.stdout).trim(), "640,360");
    }
}
