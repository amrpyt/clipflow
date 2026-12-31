//! Concurrency permits and cooperative cancellation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::domain::error::{AppResult, DomainError};

pub(super) struct ConcurrencyLimit(Mutex<(usize, usize)>);
pub(super) struct ConcurrencyPermit(Arc<ConcurrencyLimit>);
impl Drop for ConcurrencyPermit {
    fn drop(&mut self) {
        self.0
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .1 -= 1;
    }
}
impl ConcurrencyLimit {
    pub(super) fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self(Mutex::new((limit, 0))))
    }
    pub(super) fn set(&self, limit: usize) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .0 = limit;
    }
    pub(super) async fn acquire(
        self: &Arc<Self>,
        cancel: &AtomicBool,
    ) -> AppResult<ConcurrencyPermit> {
        loop {
            check_cancel(cancel)?;
            {
                let mut state = self
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if state.1 < state.0 {
                    state.1 += 1;
                    return Ok(ConcurrencyPermit(self.clone()));
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}

pub(super) fn check_cancel(cancel: &AtomicBool) -> AppResult<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(DomainError::Tool("Cancelled by user".into()));
    }
    Ok(())
}

pub(super) async fn wait_for_cancel(cancel: &AtomicBool) {
    while !cancel.load(Ordering::Relaxed) {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}
