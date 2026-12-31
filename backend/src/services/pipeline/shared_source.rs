//! Jobs that cut the same moment of the same video (one per template) download it once.
//! The first job downloads; the others get a hard link to the same file.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::domain::job::{BulkJob, JobStage};
use crate::ports::media_source::AcquisitionResult;

use super::limits::ConcurrencyLimit;

struct Entry {
    /// `file_path` points into `SharedSources::dir`.
    source: AcquisitionResult,
    /// Jobs that still have to take their copy.
    waiting: HashSet<String>,
}

#[derive(Default)]
pub(super) struct SharedSources {
    gates: Mutex<HashMap<String, Arc<ConcurrencyLimit>>>,
    entries: Mutex<HashMap<String, Entry>>,
    dir: Mutex<Option<tempfile::TempDir>>,
}

/// Jobs with equal keys download the same bytes. `None` for local files.
pub(super) fn source_key(job: &BulkJob) -> Option<String> {
    if job
        .local_source_path
        .as_deref()
        .is_some_and(|p| !p.trim().is_empty())
    {
        return None;
    }
    Some(format!(
        "{}|{:.3}|{:.3}|{:?}",
        job.url, job.start_sec, job.end_sec, job.quality
    ))
}

/// Other jobs that are about to download what `job` downloads.
pub(super) fn twins(job: &BulkJob, all: &[BulkJob]) -> HashSet<String> {
    let key = source_key(job);
    all.iter()
        .filter(|other| other.id != job.id && source_key(other) == key)
        .filter(|other| matches!(other.stage, JobStage::Queued | JobStage::Downloading))
        .map(|other| other.id.clone())
        .collect()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn link_or_copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to).or_else(|_| std::fs::copy(from, to).map(|_| ()))
}

impl SharedSources {
    /// One download at a time per source; identical jobs queue here.
    pub(super) fn gate(&self, key: &str) -> Arc<ConcurrencyLimit> {
        let mut gates = lock(&self.gates);
        gates.retain(|_, gate| Arc::strong_count(gate) > 1);
        gates
            .entry(key.to_owned())
            .or_insert_with(|| ConcurrencyLimit::new(1))
            .clone()
    }

    /// Keeps a downloaded file for the jobs in `waiting`. Sharing is only a shortcut:
    /// if it fails, each of them downloads for itself.
    pub(super) fn offer(&self, key: &str, done: &AcquisitionResult, waiting: HashSet<String>) {
        if waiting.is_empty() {
            return;
        }
        let mut dir = lock(&self.dir);
        if dir.is_none() {
            *dir = tempfile::Builder::new()
                .prefix("clipflow-shared-")
                .tempdir()
                .ok();
        }
        let Some(dir) = dir.as_ref() else { return };
        let extension = done.file_path.extension().unwrap_or_default();
        let kept = dir
            .path()
            .join(uuid::Uuid::new_v4().to_string())
            .with_extension(extension);
        if link_or_copy(&done.file_path, &kept).is_err() {
            return;
        }
        let source = AcquisitionResult {
            file_path: kept,
            ..done.clone()
        };
        lock(&self.entries).insert(key.to_owned(), Entry { source, waiting });
    }

    /// This job's own copy of an already downloaded source, if there is one.
    pub(super) fn take(&self, key: &str, job_id: &str, into: &Path) -> Option<AcquisitionResult> {
        let mut entries = lock(&self.entries);
        let entry = entries.get_mut(key)?;
        let kept = entry.source.file_path.clone();
        let mine = into.join(kept.file_name()?);
        let linked = link_or_copy(&kept, &mine).is_ok();
        let source = AcquisitionResult {
            file_path: mine,
            ..entry.source.clone()
        };
        entry.waiting.remove(job_id);
        if entry.waiting.is_empty() || !linked {
            entries.remove(key);
            let _ = std::fs::remove_file(kept);
        }
        linked.then_some(source)
    }

    /// Drops files nobody is waiting for any more (cancelled or deleted jobs).
    pub(super) fn prune(&self, all: &[BulkJob]) {
        let pending: HashSet<&str> = all
            .iter()
            .filter(|job| matches!(job.stage, JobStage::Queued | JobStage::Downloading))
            .map(|job| job.id.as_str())
            .collect();
        lock(&self.entries).retain(|_, entry| {
            let wanted = entry.waiting.iter().any(|id| pending.contains(id.as_str()));
            if !wanted {
                let _ = std::fs::remove_file::<&PathBuf>(&entry.source.file_path);
            }
            wanted
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_waiting_job_gets_the_file_then_it_is_dropped() {
        let root = tempfile::tempdir().unwrap();
        let download = root.path().join("raw.mp4");
        std::fs::write(&download, b"video").unwrap();
        let done = AcquisitionResult {
            file_path: download.clone(),
            media_origin_us: 7,
            requested_start_us: 1,
            requested_end_us: 2,
            fallback_reason: None,
        };
        let shared = SharedSources::default();
        shared.offer("k", &done, ["b".to_owned(), "c".to_owned()].into());
        std::fs::remove_file(&download).unwrap();

        for job in ["b", "c"] {
            let dir = root.path().join(job);
            std::fs::create_dir(&dir).unwrap();
            let got = shared.take("k", job, &dir).unwrap();
            assert_eq!(got.media_origin_us, 7);
            assert_eq!(std::fs::read(got.file_path).unwrap(), b"video");
        }
        assert!(shared.take("k", "d", root.path()).is_none());
    }
}
