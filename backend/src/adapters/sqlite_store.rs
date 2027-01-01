//! Local SQLite repository implementing [`StorePort`].

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::adapters::secrets;
use crate::domain::auth::{AppSettings, YoutubeAccount};
use crate::domain::composition::{ChannelBinding, CompositionDocument};
use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::{BulkJob, JobStage, JobWorkspaceRecord};
use crate::domain::profile::AutomationProfile;
use crate::domain::template::{MediaAsset, VideoTemplate};
use crate::ports::repository::StorePort;

pub struct SqliteStore {
    conn: Mutex<Connection>,
}

impl SqliteStore {
    pub fn open(db_path: &Path) -> AppResult<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path).map_err(|e| DomainError::Storage(e.to_string()))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             CREATE TABLE IF NOT EXISTS templates (id TEXT PRIMARY KEY, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS assets    (id TEXT PRIMARY KEY, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS jobs      (id TEXT PRIMARY KEY, created_at TEXT NOT NULL, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS job_workspaces (job_id TEXT PRIMARY KEY, attempt_id TEXT NOT NULL, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS bulk_requests (id TEXT PRIMARY KEY, fingerprint BLOB NOT NULL, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS accounts  (id TEXT PRIMARY KEY, json TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS kv        (k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS composition_revisions (
                 revision_id TEXT PRIMARY KEY,
                 template_id TEXT NOT NULL,
                 created_at  TEXT NOT NULL,
                 json        TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_comp_rev_tpl ON composition_revisions(template_id, created_at DESC);
             CREATE TABLE IF NOT EXISTS channel_bindings (
                 channel_key TEXT PRIMARY KEY,
                 template_id TEXT NOT NULL,
                 updated_at  TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS automation_profiles (
                 id          TEXT PRIMARY KEY,
                 is_default  INTEGER NOT NULL DEFAULT 0,
                 json        TEXT NOT NULL,
                 updated_at  TEXT NOT NULL
             );",
        )
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn replay_on_conn(
        c: &Connection,
        key: &str,
        fingerprint: &[u8; 32],
    ) -> AppResult<Option<Vec<BulkJob>>> {
        let row: Option<(Vec<u8>, String)> = c
            .query_row(
                "SELECT fingerprint, json FROM bulk_requests WHERE id = ?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        match row {
            Some((original, _)) if original.as_slice() != fingerprint => Err(
                DomainError::InvalidInput("requestId was reused with a different batch".into()),
            ),
            Some((_, json)) => serde_json::from_str(&json)
                .map(Some)
                .map_err(|e| DomainError::Storage(e.to_string())),
            None => Ok(None),
        }
    }

    fn insert_jobs_on_conn(c: &Connection, jobs: &[BulkJob]) -> AppResult<()> {
        for job in jobs {
            let json =
                serde_json::to_string(job).map_err(|e| DomainError::Storage(e.to_string()))?;
            c.execute(
                "INSERT INTO jobs (id, created_at, json) VALUES (?1, ?2, ?3)",
                params![job.id, job.created_at, json],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        }
        Ok(())
    }

    /// Evaluate every historical revision and in-flight snapshot under one DB lock.
    /// A damaged document fails closed: it must not permit destructive asset removal.
    fn asset_referenced_on_conn(c: &Connection, asset_id: &str) -> AppResult<bool> {
        let mut revisions = c
            .prepare("SELECT json FROM composition_revisions")
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = revisions
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        for row in rows {
            let raw = row.map_err(|e| DomainError::Storage(e.to_string()))?;
            let doc: CompositionDocument = serde_json::from_str(&raw).map_err(|e| {
                DomainError::Storage(format!("invalid saved composition revision: {e}"))
            })?;
            if doc.referenced_asset_ids().iter().any(|id| id == asset_id) {
                return Ok(true);
            }
        }
        let mut templates = c
            .prepare("SELECT json FROM templates")
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = templates
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        for row in rows {
            let raw = row.map_err(|e| DomainError::Storage(e.to_string()))?;
            let v1: VideoTemplate = serde_json::from_str(&raw)
                .map_err(|e| DomainError::Storage(format!("invalid saved legacy template: {e}")))?;
            if CompositionDocument::from_v1(&v1)
                .referenced_asset_ids()
                .iter()
                .any(|id| id == asset_id)
            {
                return Ok(true);
            }
        }
        let mut jobs = c
            .prepare("SELECT json FROM jobs")
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = jobs
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        for row in rows {
            let raw = row.map_err(|e| DomainError::Storage(e.to_string()))?;
            let job: BulkJob = serde_json::from_str(&raw)
                .map_err(|e| DomainError::Storage(format!("invalid saved job: {e}")))?;
            if matches!(
                job.stage,
                JobStage::Queued
                    | JobStage::Downloading
                    | JobStage::AnalyzingSilence
                    | JobStage::Rendering
                    | JobStage::Ready
                    | JobStage::Uploading
                    | JobStage::UploadUncertain
            ) && (job
                .composition_snapshot
                .as_ref()
                .is_some_and(|doc| doc.referenced_asset_ids().iter().any(|id| id == asset_id))
                || job
                    .auto_publish
                    .as_ref()
                    .and_then(|p| p.thumbnail_asset_id.as_deref())
                    == Some(asset_id))
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

impl SqliteStore {
    /// Give an install with no templates the ready set, once. Deleted ones stay deleted.
    pub fn seed_starter_templates(&self) -> AppResult<()> {
        const DONE: &str = "starter_templates_seeded";
        let version = crate::domain::starter_templates::LAYOUT_VERSION.to_string();
        let done: Option<String> = self
            .lock()
            .query_row("SELECT v FROM kv WHERE k = ?1", params![DONE], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        if done.as_ref() == Some(&version) {
            return Ok(());
        }
        let saved = self.list_compositions()?;
        let first_run = done.is_none() && saved.is_empty();
        let now = crate::domain::time::utc_now_rfc3339();
        for doc in crate::domain::starter_templates::starter_templates(&now) {
            // A starter the user never edited still carries its first revision.
            let untouched = saved.iter().any(|old| {
                old.template_id == doc.template_id
                    && old.revision_id == format!("{}-1", doc.template_id)
            });
            if first_run || untouched {
                self.save_composition_revision(&doc)?;
            }
        }
        self.lock()
            .execute(
                "INSERT OR REPLACE INTO kv (k, v) VALUES (?1, ?2)",
                params![DONE, version],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }
}

impl StorePort for SqliteStore {
    fn list_templates(&self) -> AppResult<Vec<VideoTemplate>> {
        let c = self.lock();
        let mut stmt = c
            .prepare("SELECT json FROM templates")
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| DomainError::Storage(e.to_string()))?;
            if let Ok(t) = serde_json::from_str(&s) {
                out.push(t);
            }
        }
        Ok(out)
    }

    fn get_template(&self, id: &str) -> AppResult<Option<VideoTemplate>> {
        let c = self.lock();
        let row: Option<String> = c
            .query_row(
                "SELECT json FROM templates WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(row.and_then(|s| serde_json::from_str(&s).ok()))
    }

    fn upsert_template(&self, tpl: &VideoTemplate) -> AppResult<()> {
        let json = serde_json::to_string(tpl).map_err(|e| DomainError::Storage(e.to_string()))?;
        self.lock()
            .execute(
                "INSERT OR REPLACE INTO templates (id, json) VALUES (?1, ?2)",
                params![tpl.id, json],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_template(&self, id: &str) -> AppResult<()> {
        self.lock()
            .execute("DELETE FROM templates WHERE id = ?1", params![id])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn save_composition_revision(&self, doc: &CompositionDocument) -> AppResult<()> {
        doc.validate()?;
        let json = serde_json::to_string(doc).map_err(|e| DomainError::Storage(e.to_string()))?;
        self.lock()
            .execute(
                "INSERT INTO composition_revisions (revision_id, template_id, created_at, json) VALUES (?1, ?2, ?3, ?4)",
                params![doc.revision_id, doc.template_id, doc.created_at, json],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn list_compositions(&self) -> AppResult<Vec<CompositionDocument>> {
        let mut latest_by_id = std::collections::HashMap::<String, CompositionDocument>::new();
        {
            let c = self.lock();
            let mut stmt = c
                .prepare(
                    "SELECT json FROM composition_revisions ORDER BY created_at ASC, rowid ASC",
                )
                .map_err(|e| DomainError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| DomainError::Storage(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| DomainError::Storage(e.to_string()))?;
                if let Ok(doc) = serde_json::from_str::<CompositionDocument>(&s) {
                    latest_by_id.insert(doc.template_id.clone(), doc);
                }
            }
        }
        // Include any v1 templates not yet saved as v2 revisions (lossless view without mutating v1 backup)
        for v1 in self.list_templates()? {
            latest_by_id
                .entry(v1.id.clone())
                .or_insert_with(|| CompositionDocument::from_v1(&v1));
        }
        let mut out: Vec<CompositionDocument> = latest_by_id.into_values().collect();
        // The ready templates share one creation time; without the second key their
        // order, and with it the template the editor opens, changed on every call.
        out.sort_by(|a, b| {
            let newest = b.created_at.cmp(&a.created_at);
            newest.then_with(|| a.template_id.cmp(&b.template_id))
        });
        Ok(out)
    }

    fn get_latest_composition(&self, template_id: &str) -> AppResult<Option<CompositionDocument>> {
        let row: Option<String> = {
            let c = self.lock();
            c.query_row(
                "SELECT json FROM composition_revisions WHERE template_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                params![template_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?
        };
        if let Some(s) = row
            && let Ok(doc) = serde_json::from_str::<CompositionDocument>(&s)
        {
            return Ok(Some(doc));
        }
        Ok(self
            .get_template(template_id)?
            .map(|v1| CompositionDocument::from_v1(&v1)))
    }

    fn list_composition_revisions(&self, template_id: &str) -> AppResult<Vec<CompositionDocument>> {
        let c = self.lock();
        let mut stmt = c
            .prepare("SELECT json FROM composition_revisions WHERE template_id = ?1 ORDER BY created_at DESC, rowid DESC")
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![template_id], |r| r.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| DomainError::Storage(e.to_string()))?;
            if let Ok(doc) = serde_json::from_str::<CompositionDocument>(&s) {
                out.push(doc);
            }
        }
        Ok(out)
    }

    fn delete_composition(&self, template_id: &str) -> AppResult<()> {
        let mut c = self.lock();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        tx.execute(
            "DELETE FROM composition_revisions WHERE template_id = ?1",
            params![template_id],
        )
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        tx.execute("DELETE FROM templates WHERE id = ?1", params![template_id])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        tx.execute(
            "DELETE FROM channel_bindings WHERE template_id = ?1",
            params![template_id],
        )
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        tx.commit()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn list_channel_bindings(&self) -> AppResult<Vec<ChannelBinding>> {
        let c = self.lock();
        let mut stmt = c
            .prepare("SELECT channel_key, template_id, updated_at FROM channel_bindings ORDER BY updated_at DESC")
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ChannelBinding {
                    channel_key: r.get(0)?,
                    template_id: r.get(1)?,
                    updated_at: r.get(2)?,
                })
            })
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| DomainError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    fn upsert_channel_binding(&self, binding: &ChannelBinding) -> AppResult<()> {
        self.lock()
            .execute(
                "INSERT OR REPLACE INTO channel_bindings (channel_key, template_id, updated_at) VALUES (?1, ?2, ?3)",
                params![binding.channel_key, binding.template_id, binding.updated_at],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_channel_binding(&self, channel_key: &str) -> AppResult<()> {
        self.lock()
            .execute(
                "DELETE FROM channel_bindings WHERE channel_key = ?1",
                params![channel_key],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn asset_is_referenced(&self, asset_id: &str) -> AppResult<bool> {
        Self::asset_referenced_on_conn(&self.lock(), asset_id)
    }

    fn list_assets(&self) -> AppResult<Vec<MediaAsset>> {
        let c = self.lock();
        let mut stmt = c
            .prepare("SELECT json FROM assets")
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| DomainError::Storage(e.to_string()))?;
            if let Ok(a) = serde_json::from_str(&s) {
                out.push(a);
            }
        }
        Ok(out)
    }

    fn get_asset(&self, id: &str) -> AppResult<Option<MediaAsset>> {
        let c = self.lock();
        let row: Option<String> = c
            .query_row("SELECT json FROM assets WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(row.and_then(|s| serde_json::from_str(&s).ok()))
    }

    fn insert_asset(&self, asset: &MediaAsset) -> AppResult<()> {
        let json = serde_json::to_string(asset).map_err(|e| DomainError::Storage(e.to_string()))?;
        self.lock()
            .execute(
                "INSERT OR REPLACE INTO assets (id, json) VALUES (?1, ?2)",
                params![asset.id, json],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_asset(&self, id: &str) -> AppResult<()> {
        let mut c = self.lock();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        if Self::asset_referenced_on_conn(&tx, id)? {
            return Err(DomainError::InvalidInput(
                "asset is referenced by a saved revision or active job".into(),
            ));
        }
        tx.execute("DELETE FROM assets WHERE id = ?1", params![id])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        tx.commit()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn list_jobs(&self) -> AppResult<Vec<BulkJob>> {
        let c = self.lock();
        let mut stmt = c
            .prepare("SELECT json FROM jobs ORDER BY created_at DESC")
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| DomainError::Storage(e.to_string()))?;
            if let Ok(j) = serde_json::from_str(&s) {
                out.push(j);
            }
        }
        Ok(out)
    }

    fn get_job(&self, id: &str) -> AppResult<Option<BulkJob>> {
        let c = self.lock();
        let row: Option<String> = c
            .query_row("SELECT json FROM jobs WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(row.and_then(|s| serde_json::from_str(&s).ok()))
    }

    fn upsert_job(&self, job: &BulkJob) -> AppResult<()> {
        let json = serde_json::to_string(job).map_err(|e| DomainError::Storage(e.to_string()))?;
        self.lock()
            .execute(
                "INSERT OR REPLACE INTO jobs (id, created_at, json) VALUES (?1, ?2, ?3)",
                params![job.id, job.created_at, json],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn insert_jobs_atomic(&self, jobs: &[BulkJob]) -> AppResult<()> {
        let mut c = self.lock();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Self::insert_jobs_on_conn(&tx, jobs)?;
        tx.commit()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn bulk_replay(&self, key: &str, fingerprint: &[u8; 32]) -> AppResult<Option<Vec<BulkJob>>> {
        Self::replay_on_conn(&self.lock(), key, fingerprint)
    }

    fn insert_bulk_request(
        &self,
        key: &str,
        fingerprint: &[u8; 32],
        jobs: &[BulkJob],
    ) -> AppResult<Option<Vec<BulkJob>>> {
        let mut c = self.lock();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        if let Some(previous) = Self::replay_on_conn(&tx, key, fingerprint)? {
            return Ok(Some(previous));
        }
        Self::insert_jobs_on_conn(&tx, jobs)?;
        let json = serde_json::to_string(jobs).map_err(|e| DomainError::Storage(e.to_string()))?;
        tx.execute(
            "INSERT INTO bulk_requests (id, fingerprint, json) VALUES (?1, ?2, ?3)",
            params![key, fingerprint.as_slice(), json],
        )
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        tx.commit()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(None)
    }

    fn transition_job(&self, job: &BulkJob, expected_stage: JobStage) -> AppResult<bool> {
        let json = serde_json::to_string(job).map_err(|e| DomainError::Storage(e.to_string()))?;
        let expected = serde_json::to_string(&expected_stage)
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let changed = self.lock().execute(
            "UPDATE jobs SET json = ?1 WHERE id = ?2 AND created_at = ?3 AND json_extract(json, '$.stage') = json_extract(?4, '$')",
            params![json, job.id, job.created_at, expected],
        ).map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(changed == 1)
    }

    fn delete_job(&self, id: &str) -> AppResult<()> {
        self.lock()
            .execute("DELETE FROM jobs WHERE id = ?1", params![id])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn upsert_job_workspace(&self, workspace: &JobWorkspaceRecord) -> AppResult<()> {
        let json =
            serde_json::to_string(workspace).map_err(|e| DomainError::Storage(e.to_string()))?;
        self.lock()
            .execute(
                "INSERT INTO job_workspaces (job_id, attempt_id, json) VALUES (?1, ?2, ?3)
                 ON CONFLICT(job_id) DO UPDATE SET attempt_id = excluded.attempt_id, json = excluded.json",
                params![workspace.job_id, workspace.attempt_id, json],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn list_job_workspaces(&self) -> AppResult<Vec<JobWorkspaceRecord>> {
        let c = self.lock();
        let mut stmt = c
            .prepare("SELECT json FROM job_workspaces")
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let mut workspaces = Vec::new();
        for row in rows {
            let json = row.map_err(|e| DomainError::Storage(e.to_string()))?;
            workspaces.push(
                serde_json::from_str(&json).map_err(|e| DomainError::Storage(e.to_string()))?,
            );
        }
        Ok(workspaces)
    }

    fn delete_job_workspace(&self, job_id: &str, attempt_id: &str) -> AppResult<()> {
        self.lock()
            .execute(
                "DELETE FROM job_workspaces WHERE job_id = ?1 AND attempt_id = ?2",
                params![job_id, attempt_id],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn list_accounts(&self) -> AppResult<Vec<YoutubeAccount>> {
        let c = self.lock();
        let mut stmt = c
            .prepare("SELECT json FROM accounts")
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| DomainError::Storage(e.to_string()))?;
            if let Some(account) = open_account(&s) {
                out.push(account);
            }
        }
        Ok(out)
    }

    fn get_account(&self, id: &str) -> AppResult<Option<YoutubeAccount>> {
        let c = self.lock();
        let row: Option<String> = c
            .query_row(
                "SELECT json FROM accounts WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(row.and_then(|s| open_account(&s)))
    }

    fn upsert_account(&self, acc: &YoutubeAccount) -> AppResult<()> {
        // Deduplicate by YouTube `channel_id` so reconnecting the same channel updates tokens cleanly.
        let existing_same_channel: Vec<String> = self
            .list_accounts()?
            .into_iter()
            .filter(|a| {
                !acc.channel_id.is_empty() && a.channel_id == acc.channel_id && a.id != acc.id
            })
            .map(|a| a.id)
            .collect();
        let json = seal_account(acc)?;
        let mut c = self.lock();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        for old_id in existing_same_channel {
            tx.execute("DELETE FROM accounts WHERE id = ?1", params![old_id])
                .map_err(|e| DomainError::Storage(e.to_string()))?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO accounts (id, json) VALUES (?1, ?2)",
            params![acc.id, json],
        )
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        // Migrate title-keyed legacy bindings to the stable YouTube channel ID.
        // An existing ID-based binding always wins over a stale title binding.
        if !acc.channel_id.trim().is_empty() && !acc.channel_title.trim().is_empty() {
            let stable_exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM channel_bindings WHERE channel_key = ?1)",
                    params![acc.channel_id],
                    |r| r.get(0),
                )
                .map_err(|e| DomainError::Storage(e.to_string()))?;
            if !stable_exists {
                tx.execute(
                    "UPDATE channel_bindings SET channel_key = ?1 WHERE channel_key = ?2 COLLATE NOCASE",
                    params![acc.channel_id, acc.channel_title],
                ).map_err(|e| DomainError::Storage(e.to_string()))?;
            }
        }
        tx.commit()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_account(&self, id: &str) -> AppResult<()> {
        self.lock()
            .execute("DELETE FROM accounts WHERE id = ?1", params![id])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn get_settings(&self) -> AppResult<AppSettings> {
        let c = self.lock();
        let row: Option<String> = c
            .query_row("SELECT v FROM kv WHERE k = 'settings'", [], |r| r.get(0))
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        if let Some(s) = row
            && let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&s)
        {
            if parsed.google_client_id.trim().is_empty()
                || parsed.google_client_id.starts_with("32102556178-")
            {
                parsed.google_client_id = DEFAULT_GOOGLE_CLIENT_ID.into();
                parsed.google_client_secret = DEFAULT_GOOGLE_CLIENT_SECRET.into();
            }
            if parsed.google_client_secret.trim().is_empty() {
                parsed.google_client_secret = DEFAULT_GOOGLE_CLIENT_SECRET.into();
            }
            return Ok(parsed);
        }
        Ok(AppSettings {
            cookies_file: String::new(),
            output_dir: default_output_dir(),
            max_concurrent_downloads: 3,
            max_concurrent_renders: 1,
            google_client_id: DEFAULT_GOOGLE_CLIENT_ID.into(),
            google_client_secret: DEFAULT_GOOGLE_CLIENT_SECRET.into(),
        })
    }

    fn save_settings(&self, settings: &AppSettings) -> AppResult<()> {
        let json =
            serde_json::to_string(settings).map_err(|e| DomainError::Storage(e.to_string()))?;
        self.lock()
            .execute(
                "INSERT OR REPLACE INTO kv (k, v) VALUES ('settings', ?1)",
                params![json],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn list_profiles(&self) -> AppResult<Vec<AutomationProfile>> {
        let c = self.lock();
        let mut stmt = c
            .prepare(
                "SELECT json FROM automation_profiles ORDER BY is_default DESC, updated_at DESC",
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| DomainError::Storage(e.to_string()))?;
            if let Ok(p) = serde_json::from_str(&s) {
                out.push(p);
            }
        }
        Ok(out)
    }

    fn upsert_profile(&self, profile: &AutomationProfile) -> AppResult<()> {
        let mut c = self.lock();
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        if profile.is_default {
            let mut prev_defaults = Vec::new();
            {
                let mut stmt = tx
                    .prepare("SELECT id, json, updated_at FROM automation_profiles WHERE is_default = 1 AND id != ?1")
                    .map_err(|e| DomainError::Storage(e.to_string()))?;
                let rows = stmt
                    .query_map(params![profile.id], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                        ))
                    })
                    .map_err(|e| DomainError::Storage(e.to_string()))?;
                for r in rows {
                    prev_defaults.push(r.map_err(|e| DomainError::Storage(e.to_string()))?);
                }
            }
            for (pid, pjson, pupdated) in prev_defaults {
                if let Ok(mut parsed) = serde_json::from_str::<AutomationProfile>(&pjson) {
                    parsed.is_default = false;
                    let updated_json = serde_json::to_string(&parsed)
                        .map_err(|e| DomainError::Storage(e.to_string()))?;
                    tx.execute(
                        "UPDATE automation_profiles SET is_default = 0, json = ?2, updated_at = ?3 WHERE id = ?1",
                        params![pid, updated_json, pupdated],
                    )
                    .map_err(|e| DomainError::Storage(e.to_string()))?;
                }
            }
        }
        let json =
            serde_json::to_string(profile).map_err(|e| DomainError::Storage(e.to_string()))?;
        tx.execute(
            "INSERT OR REPLACE INTO automation_profiles (id, is_default, json, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![
                profile.id,
                if profile.is_default { 1i64 } else { 0i64 },
                json,
                profile.updated_at
            ],
        )
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        tx.commit()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_profile(&self, id: &str) -> AppResult<()> {
        self.lock()
            .execute("DELETE FROM automation_profiles WHERE id = ?1", params![id])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }
}

/// Tokens are the only account fields that grant access, so only they are encrypted.
fn seal_account(account: &YoutubeAccount) -> AppResult<String> {
    let mut sealed = account.clone();
    sealed.access_token = secrets::protect(&sealed.access_token)?;
    sealed.refresh_token = sealed
        .refresh_token
        .as_deref()
        .map(secrets::protect)
        .transpose()?;
    serde_json::to_string(&sealed).map_err(|e| DomainError::Storage(e.to_string()))
}

/// `None` when the row is damaged or belongs to another Windows user: reconnect the channel.
fn open_account(json: &str) -> Option<YoutubeAccount> {
    let mut account: YoutubeAccount = serde_json::from_str(json).ok()?;
    let open = |value: &str| {
        secrets::reveal(value)
            .inspect_err(|error| tracing::warn!("stored YouTube token unreadable: {error}"))
            .ok()
    };
    account.access_token = open(&account.access_token)?;
    if let Some(token) = &account.refresh_token {
        account.refresh_token = Some(open(token)?);
    }
    Some(account)
}

const DEFAULT_GOOGLE_CLIENT_ID: &str = match option_env!("CLIPFLOW_GOOGLE_CLIENT_ID") {
    Some(v) => v,
    None => "",
};
const DEFAULT_GOOGLE_CLIENT_SECRET: &str = match option_env!("CLIPFLOW_GOOGLE_CLIENT_SECRET") {
    Some(v) => v,
    None => "",
};

fn default_output_dir() -> String {
    #[cfg(windows)]
    if let Ok(home) = std::env::var("USERPROFILE") {
        return std::path::PathBuf::from(home)
            .join("Downloads")
            .join("ClipFlow")
            .to_string_lossy()
            .into_owned();
    }
    #[cfg(not(windows))]
    if let Ok(home) = std::env::var("HOME") {
        return std::path::PathBuf::from(home)
            .join("Downloads")
            .join("ClipFlow")
            .to_string_lossy()
            .into_owned();
    }
    "ClipFlow-Output".into()
}

#[cfg(test)]
mod seed_tests {
    use super::*;

    #[test]
    fn ready_templates_are_added_once_and_stay_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&dir.path().join("s.db")).unwrap();
        store.seed_starter_templates().unwrap();
        assert_eq!(store.list_compositions().unwrap().len(), 6);
        store.delete_composition("starter-1").unwrap();
        store.seed_starter_templates().unwrap();
        assert_eq!(store.list_compositions().unwrap().len(), 5);
    }
}

#[cfg(test)]
mod listing_tests {
    use super::*;

    #[test]
    fn templates_made_at_the_same_moment_keep_one_order() {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&dir.path().join("t.db")).unwrap();
        store.seed_starter_templates().unwrap();
        let ids = || -> Vec<String> {
            let docs = store.list_compositions().unwrap();
            docs.into_iter().map(|d| d.template_id).collect()
        };
        let first = ids();
        for _ in 0..8 {
            assert_eq!(ids(), first);
        }
    }
}
