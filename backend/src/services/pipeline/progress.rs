//! Persist and broadcast stage progress without going backwards.

use std::sync::atomic::Ordering;

use crate::domain::job::JobStage;

use super::PipelineService;

impl PipelineService {
    pub(super) fn update_progress(
        &self,
        job_id: &str,
        stage: JobStage,
        progress: f32,
        msg: String,
    ) {
        let active = self.active_jobs();
        if active
            .uploads
            .get(job_id)
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
        {
            return;
        }
        if let Ok(Some(mut job)) = self.store.get_job(job_id) {
            if !matches!(
                (job.stage, stage),
                (
                    JobStage::Queued | JobStage::Downloading,
                    JobStage::Downloading
                ) | (
                    JobStage::Downloading | JobStage::AnalyzingSilence,
                    JobStage::AnalyzingSilence
                ) | (
                    JobStage::Downloading | JobStage::AnalyzingSilence | JobStage::Rendering,
                    JobStage::Rendering
                ) | (JobStage::Uploading, JobStage::Uploading)
            ) {
                return;
            }
            let expected = job.stage;
            job.progress = monotonic_stage_progress(expected, job.progress, stage, progress);
            job.stage = stage;
            job.status_message = msg;
            if self.store.transition_job(&job, expected).unwrap_or(false) {
                self.emit(&job);
            }
        }
    }
}

/// Prevent backwards progress jumps within the same active stage (e.g. during download retries
/// or HLS -> fallback handoff), while still allowing normal resets when entering a new stage.
fn monotonic_stage_progress(
    prev_stage: JobStage,
    prev_progress: f32,
    next_stage: JobStage,
    next_progress: f32,
) -> f32 {
    let clamped_next = if next_progress.is_finite() {
        next_progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if prev_stage == next_stage
        && !matches!(
            next_stage,
            JobStage::Queued | JobStage::Failed | JobStage::Cancelled
        )
    {
        let clamped_prev = if prev_progress.is_finite() {
            prev_progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        clamped_prev.max(clamped_next)
    } else {
        clamped_next
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;

    #[test]
    fn monotonic_stage_progress_prevents_backwards_jump_within_same_stage() {
        assert_eq!(
            monotonic_stage_progress(JobStage::Downloading, 0.32, JobStage::Downloading, 0.04),
            0.32
        );
        assert_eq!(
            monotonic_stage_progress(JobStage::Downloading, 0.32, JobStage::Rendering, 0.50),
            0.50
        );
        assert_eq!(
            monotonic_stage_progress(JobStage::Ready, 1.0, JobStage::Uploading, 0.05),
            0.05
        );
    }
}
