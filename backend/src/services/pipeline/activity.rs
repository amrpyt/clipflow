//! Which jobs are running right now, and the shutdown / self-update gates.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::JobStage;

use super::PipelineService;

#[derive(Default)]
pub(super) struct JobActivity {
    pub(super) renders: HashMap<String, Arc<AtomicBool>>,
    pub(super) uploads: HashMap<String, Arc<AtomicBool>>,
    pub(super) shutting_down: bool,
    pub(super) updating: bool,
}

pub struct UpdateLease {
    service: PipelineService,
    committed: bool,
}

impl UpdateLease {
    pub fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for UpdateLease {
    fn drop(&mut self) {
        if !self.committed {
            self.service.active_jobs().updating = false;
        }
    }
}

impl JobActivity {
    pub(super) fn contains(&self, id: &str) -> bool {
        self.renders.contains_key(id) || self.uploads.contains_key(id)
    }
}

impl PipelineService {
    pub(super) fn active_jobs(&self) -> std::sync::MutexGuard<'_, JobActivity> {
        self.activity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn check_accepting(active: &JobActivity) -> AppResult<()> {
        if active.shutting_down || active.updating {
            return Err(DomainError::InvalidInput("البرنامج قيد الإغلاق".into()));
        }
        Ok(())
    }

    pub fn has_active_work(&self) -> bool {
        let active = self.active_jobs();
        if !active.renders.is_empty() || !active.uploads.is_empty() || active.updating {
            return true;
        }
        self.store
            .list_jobs()
            .map(|jobs| {
                jobs.iter().any(|job| {
                    matches!(
                        job.stage,
                        JobStage::Queued
                            | JobStage::Downloading
                            | JobStage::AnalyzingSilence
                            | JobStage::Rendering
                            | JobStage::Uploading
                    )
                })
            })
            .unwrap_or(false)
    }

    pub fn begin_update(&self) -> AppResult<UpdateLease> {
        let mut active = self.active_jobs();
        Self::check_accepting(&active)?;
        if !active.renders.is_empty() || !active.uploads.is_empty() {
            return Err(DomainError::InvalidInput(
                "انتظر انتهاء المهام قبل التحديث".into(),
            ));
        }
        active.updating = true;
        Ok(UpdateLease {
            service: self.clone(),
            committed: false,
        })
    }

    /// Block new attempts and cancel all active work.
    pub fn begin_shutdown(&self) -> AppResult<()> {
        let mut active = self.active_jobs();
        if active.updating {
            return Err(DomainError::InvalidInput("التحديث قيد التنفيذ".into()));
        }
        active.shutting_down = true;
        for flag in active.renders.values().chain(active.uploads.values()) {
            flag.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    /// Wait for cleanup and upload outcome persistence.
    pub async fn await_shutdown(&self) {
        loop {
            {
                let active = self.active_jobs();
                if active.renders.is_empty() && active.uploads.is_empty() {
                    return;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}
