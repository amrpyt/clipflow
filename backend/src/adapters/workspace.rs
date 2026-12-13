//! Durable ownership and crash recovery for per-attempt media workspaces.
//!
//! The private workspace lives below the locked data root. A second, marked
//! staging directory is created inside the configured output directory so the
//! final no-clobber rename always stays on the output volume.

use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

use serde::{Deserialize, Serialize};

use crate::domain::{
    error::{AppResult, DomainError},
    job::JobWorkspaceRecord,
};

const OWNER_FILE: &str = ".clipflow-owner.json";
const PARTIAL_PREFIX: &str = "clipflow-partial-";
const STAGING_DIR: &str = ".clipflow-staging";

const PROCESS_SCRATCH_DIR: &str = "process-scratch";
const PROCESS_SCRATCH_MARKER: &str = ".clipflow-process-owner.json";
const PROCESS_SCRATCH_KIND: &str = "clipflow-process-scratch";
static ACTIVE_PROCESS_SCRATCH: OnceLock<PathBuf> = OnceLock::new();

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct ProcessScratchMarker {
    version: u8,
    kind: String,
    run_id: String,
}

/// Scratch for disk-backed subprocess capture and self-extracting tool children.
/// The caller MUST hold the application's exclusive data-root lock during
/// startup cleanup. The path is never inferred from the ambient TMP/TEMP.
pub struct ProcessScratch {
    session_dir: PathBuf,
}

impl ProcessScratch {
    pub fn start_under_locked_data_root(data_root: &Path) -> AppResult<Self> {
        let canonical_root = data_root.canonicalize()?;
        if !is_plain_directory(data_root) {
            return Err(DomainError::Storage("invalid locked data root".into()));
        }
        let base = canonical_root.join(PROCESS_SCRATCH_DIR);
        match fs::create_dir(&base) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        if !is_plain_directory(&base)
            || base.canonicalize()?.parent() != Some(canonical_root.as_path())
        {
            return Err(DomainError::Storage(
                "process scratch root is not an owned data-root child".into(),
            ));
        }

        for entry in fs::read_dir(&base)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if uuid::Uuid::parse_str(&name).is_err() {
                continue;
            }
            let dir = entry.path();
            if !is_plain_directory(&dir) || dir.canonicalize()?.parent() != Some(base.as_path()) {
                tracing::warn!("skipping untrusted process scratch path: {}", dir.display());
                continue;
            }
            if let Err(error) = Self::remove_old_owned_session(&dir, &name) {
                tracing::warn!(
                    "could not clean old process scratch {}: {error}",
                    dir.display()
                );
            }
        }

        for _ in 0..8 {
            let run_id = uuid::Uuid::new_v4().to_string();
            let path = base.join(&run_id);
            match fs::create_dir(&path) {
                Ok(()) => {
                    let marker = ProcessScratchMarker {
                        version: 1,
                        kind: PROCESS_SCRATCH_KIND.into(),
                        run_id,
                    };
                    let bytes = serde_json::to_vec(&marker)
                        .map_err(|error| DomainError::Storage(error.to_string()))?;
                    let mut file = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(path.join(PROCESS_SCRATCH_MARKER))?;
                    file.write_all(&bytes)?;
                    file.sync_all()?;
                    return Ok(Self { session_dir: path });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(DomainError::Storage(
            "could not allocate process scratch session".into(),
        ))
    }

    /// Activate once per process, only after the data-root lock has been acquired.
    pub fn activate(&self) -> AppResult<()> {
        ACTIVE_PROCESS_SCRATCH
            .set(self.session_dir.clone())
            .map_err(|_| DomainError::Storage("process scratch already activated".into()))
    }

    #[cfg(test)]
    fn dir(&self) -> &Path {
        &self.session_dir
    }

    fn remove_old_owned_session(dir: &Path, run_id: &str) -> AppResult<()> {
        let marker_path = dir.join(PROCESS_SCRATCH_MARKER);
        let meta = match fs::symlink_metadata(&marker_path) {
            Ok(meta) if is_plain_file_metadata(&meta) && meta.len() <= 4096 => meta,
            _ => return Ok(()),
        };
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        File::open(&marker_path)?
            .take(4097)
            .read_to_end(&mut bytes)?;
        let Ok(marker) = serde_json::from_slice::<ProcessScratchMarker>(&bytes) else {
            return Ok(());
        };
        if marker.version != 1 || marker.kind != PROCESS_SCRATCH_KIND || marker.run_id != run_id {
            return Ok(());
        }

        // The entire marked directory is app-private, but cleanup deliberately
        // removes only known generated names; unknown files preserve ownership.
        let mut unknown = false;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == PROCESS_SCRATCH_MARKER {
                continue;
            }
            if !(name.starts_with(".tmp") || name.starts_with("_MEI")) {
                unknown = true;
                continue;
            }
            let path = entry.path();
            if !is_safe_scratch_subtree(&path)? {
                unknown = true;
                continue;
            }
            let metadata = fs::symlink_metadata(&path)?;
            if metadata.is_dir() {
                fs::remove_dir_all(&path)?;
            } else if metadata.is_file() {
                fs::remove_file(&path)?;
            } else {
                unknown = true;
            }
        }
        if !unknown {
            fs::remove_file(marker_path)?;
            fs::remove_dir(dir)?;
        }
        Ok(())
    }
}

fn is_plain_file_metadata(meta: &fs::Metadata) -> bool {
    meta.is_file() && !is_reparse_metadata(meta)
}

fn is_plain_directory(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| meta.is_dir() && !is_reparse_metadata(&meta))
        .unwrap_or(false)
}

fn is_reparse_metadata(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Windows junctions and reparse points are rejected before any recursive
/// deletion. Incomplete trees are retained rather than traversing links.
fn is_safe_scratch_subtree(root: &Path) -> AppResult<bool> {
    let mut pending = vec![root.to_path_buf()];
    let mut checked = 0_usize;
    while let Some(path) = pending.pop() {
        checked += 1;
        if checked > 100_000 {
            return Ok(false);
        }
        let metadata = fs::symlink_metadata(&path)?;
        if is_reparse_metadata(&metadata) {
            return Ok(false);
        }
        if metadata.is_dir() {
            for entry in fs::read_dir(&path)? {
                pending.push(entry?.path());
            }
        } else if !metadata.is_file() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn command_temp_env(cmd: &mut Command, session: &Path) {
    for key in ["TMP", "TEMP", "TMPDIR"] {
        cmd.env(key, session);
    }
}

/// Applied to all ClipFlow tool commands, including PyInstaller yt-dlp.
pub fn apply_tool_process_scratch(cmd: &mut Command) {
    if let Some(session) = ACTIVE_PROCESS_SCRATCH.get() {
        command_temp_env(cmd, session);
    }
}

/// Disk-backed stdout/stderr must follow the exact same managed scratch.
pub fn capture_tempfile() -> std::io::Result<tempfile::NamedTempFile> {
    capture_tempfile_at(ACTIVE_PROCESS_SCRATCH.get().map(PathBuf::as_path))
}

fn scratch_dir_for_this_process() -> PathBuf {
    ACTIVE_PROCESS_SCRATCH
        .get()
        .cloned()
        .unwrap_or_else(std::env::temp_dir)
}

/// All new app-owned scratch directory names begin with .tmp so the next
/// root-locked startup can remove an abandoned directory by its marker.
pub fn managed_tempdir(prefix: &str) -> std::io::Result<tempfile::TempDir> {
    tempdir_at(prefix, &scratch_dir_for_this_process())
}

fn tempdir_at(prefix: &str, parent: &Path) -> std::io::Result<tempfile::TempDir> {
    validate_managed_prefix(prefix)?;
    tempfile::Builder::new().prefix(prefix).tempdir_in(parent)
}

pub fn managed_temp_path(prefix: &str, suffix: &str) -> std::io::Result<tempfile::TempPath> {
    temporary_path_at(prefix, suffix, &scratch_dir_for_this_process())
}

fn temporary_path_at(
    prefix: &str,
    suffix: &str,
    parent: &Path,
) -> std::io::Result<tempfile::TempPath> {
    validate_managed_prefix(prefix)?;
    if suffix.contains(['/', '\\']) || suffix.contains("..") {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid managed temp suffix",
        ));
    }
    tempfile::Builder::new()
        .prefix(prefix)
        .suffix(suffix)
        .tempfile_in(parent)
        .map(tempfile::NamedTempFile::into_temp_path)
}

fn validate_managed_prefix(prefix: &str) -> std::io::Result<()> {
    if !prefix.starts_with(".tmp-") || prefix.contains(['/', '\\']) || prefix.contains("..") {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "managed temp prefix must begin with .tmp-",
        ));
    }
    Ok(())
}

fn capture_tempfile_at(dir: Option<&Path>) -> std::io::Result<tempfile::NamedTempFile> {
    match dir {
        Some(session) => tempfile::NamedTempFile::new_in(session),
        None => tempfile::NamedTempFile::new(),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct OwnerMarker {
    version: u8,
    kind: String,
    job_id: String,
    attempt_id: String,
    final_name: Option<String>,
}

#[derive(Clone)]
pub struct JobWorkspaceManager {
    root: PathBuf,
}

#[derive(Clone, Debug)]
pub struct JobWorkspace {
    pub record: JobWorkspaceRecord,
    pub download_dir: PathBuf,
    pub render_dir: PathBuf,
}

impl JobWorkspaceManager {
    pub fn new(root: impl AsRef<Path>) -> AppResult<Self> {
        fs::create_dir_all(root.as_ref())?;
        let root = root.as_ref().canonicalize()?;
        if !root.is_dir() {
            return Err(DomainError::Storage(
                "managed workspace root is not a directory".into(),
            ));
        }
        Ok(Self { root })
    }

    pub fn create(&self, job_id: &str) -> AppResult<JobWorkspace> {
        for _ in 0..8 {
            let attempt_id = uuid::Uuid::new_v4().to_string();
            let root = self.root.join(&attempt_id);
            match fs::create_dir(&root) {
                Ok(()) => {
                    let record = JobWorkspaceRecord {
                        job_id: job_id.to_owned(),
                        attempt_id: attempt_id.clone(),
                        output_dir: None,
                        final_name: None,
                    };
                    let marker = Self::workspace_marker(&record);
                    if let Err(error) = write_marker(&root, &marker) {
                        let _ = fs::remove_dir(&root);
                        return Err(error);
                    }
                    let download_dir = root.join("download");
                    let render_dir = root.join("render");
                    fs::create_dir(&download_dir)?;
                    fs::create_dir(&render_dir)?;
                    return Ok(JobWorkspace {
                        record,
                        download_dir,
                        render_dir,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(DomainError::Storage(
            "could not allocate a unique managed workspace".into(),
        ))
    }

    /// Record the configured output volume and a generated file name before
    /// creating any output staging artifacts.
    pub fn configure_output(
        &self,
        record: &mut JobWorkspaceRecord,
        output_dir: &Path,
        final_name: &str,
    ) -> AppResult<()> {
        if !is_safe_final_name(final_name) {
            return Err(DomainError::InvalidInput(
                "invalid generated output filename".into(),
            ));
        }
        fs::create_dir_all(output_dir)?;
        let canonical = output_dir.canonicalize()?;
        if !canonical.is_dir() {
            return Err(DomainError::Storage(
                "configured output path is not a directory".into(),
            ));
        }
        record.output_dir = Some(canonical.to_string_lossy().into_owned());
        record.final_name = Some(final_name.to_owned());
        Ok(())
    }

    /// Create a uniquely named staging directory and ownership marker. The
    /// caller persists the updated record before invoking this method.
    pub fn create_output_staging(&self, record: &JobWorkspaceRecord) -> AppResult<()> {
        let (output_dir, base, stage) = self.output_paths(record)?;
        ensure_direct_child_directory(&output_dir, &base)?;
        match fs::create_dir(&stage) {
            Ok(()) => {}
            Err(error) => return Err(error.into()),
        }
        let marker = Self::output_marker(record)?;
        if let Err(error) = write_marker(&stage, &marker) {
            let _ = fs::remove_dir(&stage);
            return Err(error);
        }
        Ok(())
    }

    /// Copy across volumes into a marked staging directory, then atomically
    /// publish on the destination volume without replacing an existing file.
    pub fn publish_output(
        &self,
        record: &JobWorkspaceRecord,
        completed_render: &Path,
    ) -> AppResult<PathBuf> {
        self.publish_output_with(record, completed_render, |source, partial| {
            std::io::copy(source, partial)?;
            Ok(())
        })
    }

    fn publish_output_with(
        &self,
        record: &JobWorkspaceRecord,
        completed_render: &Path,
        copy: impl FnOnce(&mut File, &mut File) -> std::io::Result<()>,
    ) -> AppResult<PathBuf> {
        let (output_dir, _, stage) = self.output_paths(record)?;
        self.require_output_marker(record, &stage)?;
        let final_path = output_dir.join(
            record
                .final_name
                .as_deref()
                .ok_or_else(|| DomainError::Storage("workspace final name missing".into()))?,
        );
        if final_path.exists() {
            return Err(DomainError::InvalidInput(
                "generated output filename already exists; refusing to overwrite".into(),
            ));
        }

        let mut source = File::open(completed_render)?;
        let mut partial = tempfile::Builder::new()
            .prefix(PARTIAL_PREFIX)
            .suffix(".mp4")
            .tempfile_in(&stage)?;
        copy(&mut source, partial.as_file_mut())?;
        partial.as_file().sync_all()?;
        partial
            .persist_noclobber(&final_path)
            .map_err(|error| DomainError::Storage(error.error.to_string()))?;
        Ok(final_path)
    }

    /// Returns a final output only when the output staging marker proves the
    /// path belongs to this exact job attempt.
    pub fn committed_output(&self, record: &JobWorkspaceRecord) -> Option<PathBuf> {
        let (output_dir, _, stage) = self.output_paths(record).ok()?;
        self.require_output_marker(record, &stage).ok()?;
        let final_path = output_dir.join(record.final_name.as_deref()?);
        let metadata = fs::symlink_metadata(&final_path).ok()?;
        if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() == 0 {
            return None;
        }
        let canonical_parent = final_path.parent()?.canonicalize().ok()?;
        (canonical_parent == output_dir).then_some(final_path)
    }

    /// Delete only the app-owned workspace and marked partial output files.
    /// The completed final output is deliberately never removed here.
    pub fn cleanup(&self, record: &JobWorkspaceRecord) -> AppResult<bool> {
        let workspace_clean = self.cleanup_workspace(record)?;
        let output_clean = self.cleanup_output_staging(record)?;
        Ok(workspace_clean && output_clean)
    }

    /// Remove marker-validated orphan workspaces left between directory
    /// creation and the SQLite ownership-record commit.
    pub fn cleanup_orphans(&self, known_attempts: &[String]) -> AppResult<()> {
        let known: std::collections::HashSet<&str> =
            known_attempts.iter().map(String::as_str).collect();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if known.contains(name.as_str()) || uuid::Uuid::parse_str(&name).is_err() {
                continue;
            }
            let path = entry.path();
            if !is_real_directory(&path)
                || path.canonicalize()?.parent() != Some(self.root.as_path())
            {
                continue;
            }
            let Ok(marker) = read_marker(&path) else {
                continue;
            };
            if marker.version == 1 && marker.kind == "workspace" && marker.attempt_id == name {
                fs::remove_dir_all(path)?;
            }
        }
        Ok(())
    }

    fn cleanup_workspace(&self, record: &JobWorkspaceRecord) -> AppResult<bool> {
        let Some(path) = self.workspace_path(record) else {
            return Ok(false);
        };
        if !path.exists() {
            return Ok(true);
        }
        if !is_real_directory(&path) || path.canonicalize()?.parent() != Some(self.root.as_path()) {
            return Ok(false);
        }
        match read_marker(&path) {
            Ok(marker) if marker == Self::workspace_marker(record) => {
                fs::remove_dir_all(path)?;
                Ok(true)
            }
            _ => {
                // A crash between mkdir and marker creation leaves at most an
                // empty directory. Remove only that empty directory.
                match fs::remove_dir(&path) {
                    Ok(()) => Ok(true),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
                    Err(error) if error.kind() == std::io::ErrorKind::DirectoryNotEmpty => {
                        Ok(false)
                    }
                    Err(error) => Err(error.into()),
                }
            }
        }
    }

    fn cleanup_output_staging(&self, record: &JobWorkspaceRecord) -> AppResult<bool> {
        if record.output_dir.is_none() || record.final_name.is_none() {
            return Ok(true);
        }
        let (output_dir, base, stage) = match self.output_paths(record) {
            Ok(paths) => paths,
            Err(DomainError::NotFound(_)) => return Ok(false),
            Err(_) => return Ok(false),
        };
        if !base.exists() || !stage.exists() {
            return Ok(true);
        }
        if !is_real_directory(&base)
            || base.canonicalize()?.parent() != Some(output_dir.as_path())
            || !is_real_directory(&stage)
            || stage.canonicalize()?.parent() != Some(base.as_path())
        {
            return Ok(false);
        }
        match read_marker(&stage) {
            Ok(marker) if marker == Self::output_marker(record)? => {}
            _ => {
                // A crash between mkdir and marker creation leaves an empty
                // directory. Remove only if it is still empty.
                return match fs::remove_dir(&stage) {
                    Ok(()) => Ok(true),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
                    Err(error) if error.kind() == std::io::ErrorKind::DirectoryNotEmpty => {
                        Ok(false)
                    }
                    Err(error) => Err(error.into()),
                };
            }
        }
        let mut has_unknown_entries = false;
        for entry in fs::read_dir(&stage)? {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == OWNER_FILE {
                continue;
            }
            if name.starts_with(PARTIAL_PREFIX) {
                let metadata = fs::symlink_metadata(&path)?;
                if metadata.file_type().is_symlink() || !metadata.is_file() {
                    has_unknown_entries = true;
                    continue;
                }
                fs::remove_file(path)?;
            } else {
                has_unknown_entries = true;
            }
        }
        // Keep the marker until all known partials are gone and no unknown
        // user entries remain, so a later startup can retry safely.
        if has_unknown_entries {
            return Ok(false);
        }
        let marker_path = stage.join(OWNER_FILE);
        let marker_metadata = fs::symlink_metadata(&marker_path)?;
        if marker_metadata.file_type().is_symlink() || !marker_metadata.is_file() {
            return Ok(false);
        }
        fs::remove_file(marker_path)?;
        match fs::remove_dir(&stage) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::DirectoryNotEmpty => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    fn workspace_path(&self, record: &JobWorkspaceRecord) -> Option<PathBuf> {
        uuid::Uuid::parse_str(&record.attempt_id).ok()?;
        Some(self.root.join(&record.attempt_id))
    }

    fn output_paths(&self, record: &JobWorkspaceRecord) -> AppResult<(PathBuf, PathBuf, PathBuf)> {
        uuid::Uuid::parse_str(&record.attempt_id)
            .map_err(|_| DomainError::Storage("invalid workspace attempt id".into()))?;
        let output_dir =
            PathBuf::from(record.output_dir.as_deref().ok_or_else(|| {
                DomainError::Storage("workspace output directory missing".into())
            })?);
        if !output_dir.is_absolute()
            || !is_safe_final_name(record.final_name.as_deref().unwrap_or(""))
        {
            return Err(DomainError::Storage(
                "invalid workspace output destination".into(),
            ));
        }
        let canonical = output_dir.canonicalize().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                DomainError::NotFound("configured output directory is unavailable".into())
            } else {
                DomainError::Storage(error.to_string())
            }
        })?;
        if canonical != output_dir {
            return Err(DomainError::Storage(
                "configured output directory changed identity".into(),
            ));
        }
        let base = output_dir.join(STAGING_DIR);
        let stage = base.join(&record.attempt_id);
        Ok((output_dir, base, stage))
    }

    fn require_output_marker(&self, record: &JobWorkspaceRecord, stage: &Path) -> AppResult<()> {
        if !is_real_directory(stage) {
            return Err(DomainError::Storage(
                "owned output staging directory missing".into(),
            ));
        }
        let (_, base, _) = self.output_paths(record)?;
        if stage.canonicalize()?.parent() != Some(base.canonicalize()?.as_path()) {
            return Err(DomainError::Storage(
                "output staging path escaped its owner".into(),
            ));
        }
        let marker = read_marker(stage)?;
        if marker != Self::output_marker(record)? {
            return Err(DomainError::Storage(
                "output staging ownership marker mismatch".into(),
            ));
        }
        Ok(())
    }

    fn workspace_marker(record: &JobWorkspaceRecord) -> OwnerMarker {
        OwnerMarker {
            version: 1,
            kind: "workspace".into(),
            job_id: record.job_id.clone(),
            attempt_id: record.attempt_id.clone(),
            final_name: None,
        }
    }

    fn output_marker(record: &JobWorkspaceRecord) -> AppResult<OwnerMarker> {
        Ok(OwnerMarker {
            version: 1,
            kind: "output".into(),
            job_id: record.job_id.clone(),
            attempt_id: record.attempt_id.clone(),
            final_name: Some(
                record
                    .final_name
                    .clone()
                    .ok_or_else(|| DomainError::Storage("workspace final name missing".into()))?,
            ),
        })
    }
}

fn write_marker(dir: &Path, marker: &OwnerMarker) -> AppResult<()> {
    let path = dir.join(OWNER_FILE);
    let bytes =
        serde_json::to_vec(marker).map_err(|error| DomainError::Storage(error.to_string()))?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(())
}

fn read_marker(dir: &Path) -> AppResult<OwnerMarker> {
    let path = dir.join(OWNER_FILE);
    let metadata = fs::symlink_metadata(&path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > 4096 {
        return Err(DomainError::Storage(
            "invalid workspace ownership marker".into(),
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)?.take(4097).read_to_end(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(|error| DomainError::Storage(error.to_string()))
}

fn ensure_direct_child_directory(parent: &Path, child: &Path) -> AppResult<()> {
    if !child.exists() {
        fs::create_dir(child)?;
    }
    if !is_real_directory(child) || child.canonicalize()?.parent() != Some(parent) {
        return Err(DomainError::Storage(
            "managed staging root is not a direct output child".into(),
        ));
    }
    Ok(())
}

fn is_real_directory(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
        .unwrap_or(false)
}

fn is_safe_final_name(name: &str) -> bool {
    !name.is_empty()
        && name.ends_with(".mp4")
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && Path::new(name).file_name().is_some_and(|part| part == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_preview_and_analyzer_temps_are_scoped_and_reclaimed_after_restart() {
        let data = tempfile::tempdir().unwrap();
        let first = ProcessScratch::start_under_locked_data_root(data.path()).unwrap();

        let analyzer = tempdir_at(".tmp-ae-", first.dir()).unwrap();
        let analyzer_path = analyzer.path().to_path_buf();
        fs::write(analyzer.path().join("export.v3"), b"partial analyzer data").unwrap();
        std::mem::forget(analyzer);

        let preview = temporary_path_at(".tmp-preview-", ".png", first.dir()).unwrap();
        let preview_path = preview.to_path_buf();
        fs::write(&preview_path, b"partial preview").unwrap();
        std::mem::forget(preview);

        assert!(analyzer_path.starts_with(first.dir()));
        assert!(preview_path.starts_with(first.dir()));
        assert!(tempdir_at("unowned-prefix-", first.dir()).is_err());
        assert!(temporary_path_at("../escape", ".png", first.dir()).is_err());

        ProcessScratch::start_under_locked_data_root(data.path()).unwrap();
        assert!(!analyzer_path.exists());
        assert!(!preview_path.exists());
        assert!(!first.dir().exists());
    }

    #[test]
    fn restart_reclaims_only_marker_owned_capture_and_pyinstaller_scratch() {
        let parent = tempfile::tempdir().unwrap();
        let data = parent.path().join("app-data");
        fs::create_dir(&data).unwrap();
        let scratch = ProcessScratch::start_under_locked_data_root(&data).unwrap();
        let first = scratch.dir().to_path_buf();

        // Simulate an abrupt exit after an OS tempfile and a PyInstaller child
        // have written into the exclusively owned scratch directory.
        let captured = capture_tempfile_at(Some(&first)).unwrap();
        assert_eq!(captured.path().parent(), Some(first.as_path()));
        let (_closed, captured_path) = captured.keep().unwrap();
        assert!(captured_path.exists());
        let pyinstaller = first.join("_MEI87654321");
        fs::create_dir(&pyinstaller).unwrap();
        fs::write(pyinstaller.join("python311.dll"), b"unpacked child data").unwrap();

        let user_output = parent.path().join("ready.mp4");
        fs::write(&user_output, b"user output").unwrap();
        let scratch_base = data.join(PROCESS_SCRATCH_DIR);
        let foreign = scratch_base.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&foreign).unwrap();
        fs::write(foreign.join(".tmpuser"), b"unmarked user file").unwrap();

        let mismatched = scratch_base.join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&mismatched).unwrap();
        fs::write(
            mismatched.join(PROCESS_SCRATCH_MARKER),
            serde_json::to_vec(&ProcessScratchMarker {
                version: 1,
                kind: PROCESS_SCRATCH_KIND.into(),
                run_id: "incorrect-attempt".into(),
            })
            .unwrap(),
        )
        .unwrap();
        fs::write(mismatched.join(".tmpnotours"), b"keep").unwrap();

        let restarted = ProcessScratch::start_under_locked_data_root(&data).unwrap();
        assert!(
            !first.exists(),
            "only the properly marked old session is deleted"
        );
        assert!(!captured_path.exists());
        assert!(!pyinstaller.exists());
        assert!(restarted.dir().is_dir());
        assert!(foreign.join(".tmpuser").is_file());
        assert!(mismatched.join(".tmpnotours").is_file());
        assert_eq!(fs::read(user_output).unwrap(), b"user output");
    }

    #[test]
    fn unknown_scratch_entries_and_child_temp_environment_fail_closed() {
        let data = tempfile::tempdir().unwrap();
        let first = ProcessScratch::start_under_locked_data_root(data.path()).unwrap();
        fs::write(first.dir().join(".tmpcapture"), b"owned").unwrap();
        fs::write(first.dir().join("manual-user-file.txt"), b"unknown").unwrap();

        let mut cmd = Command::new("program-not-executed");
        command_temp_env(&mut cmd, first.dir());
        let vars: std::collections::HashMap<String, std::ffi::OsString> = cmd
            .get_envs()
            .filter_map(|(key, value)| Some((key.to_string_lossy().to_string(), value?.to_owned())))
            .collect();
        for key in ["TMP", "TEMP", "TMPDIR"] {
            assert_eq!(vars[key], first.dir().as_os_str());
        }

        #[cfg(windows)]
        {
            // Prove the child sees the overridden environment rather than
            // just inspecting Command's pending configuration.
            let mut child = Command::new("powershell.exe");
            child.args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::Write($env:TEMP)",
            ]);
            command_temp_env(&mut child, first.dir());
            let output = child.output().unwrap();
            assert!(output.status.success());
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                first.dir().to_string_lossy()
            );
        }

        ProcessScratch::start_under_locked_data_root(data.path()).unwrap();
        assert!(!first.dir().join(".tmpcapture").exists());
        assert!(first.dir().join("manual-user-file.txt").exists());
        assert!(first.dir().join(PROCESS_SCRATCH_MARKER).is_file());
    }

    #[cfg(windows)]
    #[test]
    fn old_scratch_cannot_follow_ntfs_reparse_or_symlink_into_user_output() {
        let data = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let user_output = outside.path().join("dont-delete.mp4");
        fs::write(&user_output, b"user data").unwrap();
        let first = ProcessScratch::start_under_locked_data_root(data.path()).unwrap();
        let escaped = first.dir().join("_MEIescape");
        // Developer Mode/admin may be required to create Windows symlinks.
        if std::os::windows::fs::symlink_dir(outside.path(), &escaped).is_ok() {
            ProcessScratch::start_under_locked_data_root(data.path()).unwrap();
            assert_eq!(fs::read(&user_output).unwrap(), b"user data");
            assert!(escaped.exists());
            assert!(first.dir().join(PROCESS_SCRATCH_MARKER).is_file());
        }
    }

    #[test]
    fn workspace_paths_are_uuid_scoped_and_marker_owned() {
        let root = tempfile::tempdir().unwrap();
        let manager = JobWorkspaceManager::new(root.path().join("jobs")).unwrap();
        let workspace = manager.create("job-1").unwrap();
        fs::write(workspace.download_dir.join("partial.bin"), b"partial").unwrap();
        assert!(manager.cleanup(&workspace.record).unwrap());
        assert!(!manager.root.join(&workspace.record.attempt_id).exists());
    }

    #[test]
    fn output_staging_uses_same_volume_and_never_overwrites_existing_output() {
        let root = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let manager = JobWorkspaceManager::new(root.path().join("jobs")).unwrap();
        let workspace = manager.create("job-2").unwrap();
        let final_name = "clip-job-attempt.mp4";
        let mut record = workspace.record.clone();
        manager
            .configure_output(&mut record, output.path(), final_name)
            .unwrap();
        manager.create_output_staging(&record).unwrap();
        let render = workspace.render_dir.join("final.mp4");
        fs::write(&render, b"completed video").unwrap();
        let final_path = manager.publish_output(&record, &render).unwrap();
        assert_eq!(fs::read(&final_path).unwrap(), b"completed video");
        fs::write(&render, b"second video").unwrap();
        assert!(manager.publish_output(&record, &render).is_err());
        assert_eq!(fs::read(&final_path).unwrap(), b"completed video");
        assert_eq!(manager.committed_output(&record), Some(final_path));
        assert!(manager.cleanup(&record).unwrap());
        assert_eq!(
            fs::read(output.path().join(final_name)).unwrap(),
            b"completed video"
        );
    }

    #[test]
    fn unavailable_output_volume_keeps_owned_stage_for_later_safe_cleanup() {
        let root = tempfile::tempdir().unwrap();
        let output_parent = tempfile::tempdir().unwrap();
        let output = output_parent.path().join("configured-output");
        fs::create_dir(&output).unwrap();
        let manager = JobWorkspaceManager::new(root.path().join("jobs")).unwrap();
        let workspace = manager.create("job-volume").unwrap();
        let mut record = workspace.record.clone();
        manager
            .configure_output(&mut record, &output, "volume-job.mp4")
            .unwrap();
        manager.create_output_staging(&record).unwrap();
        let stage = output.join(STAGING_DIR).join(&record.attempt_id);
        fs::write(stage.join("clipflow-partial-volume.mp4"), b"partial").unwrap();

        let moved = output_parent.path().join("temporarily-unmounted");
        fs::rename(&output, &moved).unwrap();
        assert!(!manager.cleanup(&record).unwrap());
        assert!(
            moved
                .join(STAGING_DIR)
                .join(&record.attempt_id)
                .join("clipflow-partial-volume.mp4")
                .exists()
        );
        assert!(!manager.root.join(&workspace.record.attempt_id).exists());

        fs::rename(&moved, &output).unwrap();
        assert!(manager.cleanup(&record).unwrap());
        assert!(!stage.exists());
    }

    #[test]
    fn simulated_storage_full_removes_partial_and_keeps_retry_ownership() {
        use crate::adapters::sqlite_store::SqliteStore;
        use crate::ports::repository::StorePort;

        let temp = tempfile::tempdir().unwrap();
        let output = temp.path().join("output");
        fs::create_dir_all(&output).unwrap();
        let manager = JobWorkspaceManager::new(temp.path().join("data/job-workspaces")).unwrap();
        let workspace = manager.create("job-enospc").unwrap();
        let mut record = workspace.record.clone();
        manager
            .configure_output(&mut record, &output, "enospc-job.mp4")
            .unwrap();
        manager.create_output_staging(&record).unwrap();
        let render = workspace.render_dir.join("final.mp4");
        fs::write(&render, b"complete render bytes").unwrap();

        let ready = output.join("ready.mp4");
        let uncertain = output.join("uncertain.mp4");
        let unrelated = output.join("notes.txt");
        fs::write(&ready, b"ready user output").unwrap();
        fs::write(&uncertain, b"uncertain user output").unwrap();
        fs::write(&unrelated, b"unrelated user file").unwrap();

        let store = SqliteStore::open(&temp.path().join("jobs.sqlite")).unwrap();
        store.upsert_job_workspace(&record).unwrap();
        let stage = output.join(STAGING_DIR).join(&record.attempt_id);
        let marker = stage.join(OWNER_FILE);
        assert!(marker.is_file());

        let error = manager
            .publish_output_with(&record, &render, |source, partial| {
                let mut bytes = [0_u8; 8];
                let count = source.read(&mut bytes)?;
                partial.write_all(&bytes[..count])?;
                Err(std::io::Error::from(std::io::ErrorKind::StorageFull))
            })
            .unwrap_err();
        assert!(matches!(
            error,
            DomainError::Io(ref io_error)
                if io_error.kind() == std::io::ErrorKind::StorageFull
        ));

        let remaining_files: Vec<String> = fs::read_dir(&stage)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(remaining_files, vec![OWNER_FILE]);
        assert!(marker.is_file(), "ownership marker must remain for retry");
        assert_eq!(store.list_job_workspaces().unwrap(), vec![record.clone()]);
        assert_eq!(fs::read(&ready).unwrap(), b"ready user output");
        assert_eq!(fs::read(&uncertain).unwrap(), b"uncertain user output");
        assert_eq!(fs::read(&unrelated).unwrap(), b"unrelated user file");
        assert!(!output.join("enospc-job.mp4").exists());

        // A later retry can reuse the same durable ownership record and marker.
        let final_path = manager.publish_output(&record, &render).unwrap();
        assert_eq!(fs::read(&final_path).unwrap(), b"complete render bytes");
        assert!(manager.cleanup(&record).unwrap());
        assert!(final_path.is_file());
        assert_eq!(fs::read(&ready).unwrap(), b"ready user output");
        assert_eq!(fs::read(&uncertain).unwrap(), b"uncertain user output");
        assert_eq!(fs::read(&unrelated).unwrap(), b"unrelated user file");
        assert_eq!(store.list_job_workspaces().unwrap(), vec![record]);
    }

    #[test]
    fn cleanup_ignores_unmarked_or_path_escaping_directories() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let manager = JobWorkspaceManager::new(root.path().join("jobs")).unwrap();
        let mut record = manager.create("job-3").unwrap().record;
        let foreign = outside.path().join("keep.txt");
        fs::write(&foreign, b"user data").unwrap();
        record.attempt_id = "../outside".into();
        assert!(!manager.cleanup(&record).unwrap());
        assert_eq!(fs::read(foreign).unwrap(), b"user data");
    }
}
