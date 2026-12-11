//! Local SQLite repository implementing [`StorePort`].

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};

use crate::domain::auth::{AppSettings, YoutubeAccount};
use crate::domain::composition::{ChannelBinding, CompositionDocument};
use crate::domain::error::{AppResult, DomainError};
use crate::domain::job::BulkJob;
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
             );",
        )
        .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl StorePort for SqliteStore {
    fn list_templates(&self) -> AppResult<Vec<VideoTemplate>> {
        let c = self.lock();
        let mut stmt = c.prepare("SELECT json FROM templates").map_err(|e| DomainError::Storage(e.to_string()))?;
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
            .query_row("SELECT json FROM templates WHERE id = ?1", params![id], |r| r.get(0))
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(row.and_then(|s| serde_json::from_str(&s).ok()))
    }

    fn upsert_template(&self, tpl: &VideoTemplate) -> AppResult<()> {
        let json = serde_json::to_string(tpl).map_err(|e| DomainError::Storage(e.to_string()))?;
        self.lock()
            .execute("INSERT OR REPLACE INTO templates (id, json) VALUES (?1, ?2)", params![tpl.id, json])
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
                .prepare("SELECT json FROM composition_revisions ORDER BY created_at ASC, rowid ASC")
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
        out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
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
        Ok(self.get_template(template_id)?.map(|v1| CompositionDocument::from_v1(&v1)))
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
        let c = self.lock();
        c.execute("DELETE FROM composition_revisions WHERE template_id = ?1", params![template_id])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        c.execute("DELETE FROM templates WHERE id = ?1", params![template_id])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        c.execute("DELETE FROM channel_bindings WHERE template_id = ?1", params![template_id])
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
            .execute("DELETE FROM channel_bindings WHERE channel_key = ?1", params![channel_key])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn asset_is_referenced(&self, asset_id: &str) -> AppResult<bool> {
        for doc in self.list_compositions()? {
            if doc.referenced_asset_ids().iter().any(|id| id == asset_id) {
                return Ok(true);
            }
        }
        // Also protect assets referenced by active queued/rendering jobs' immutable snapshots!
        for job in self.list_jobs()? {
            if matches!(
                job.stage,
                crate::domain::job::JobStage::Queued
                    | crate::domain::job::JobStage::Downloading
                    | crate::domain::job::JobStage::AnalyzingSilence
                    | crate::domain::job::JobStage::Rendering
            ) && let Some(snap) = job.composition_snapshot
                && snap.referenced_asset_ids().iter().any(|id| id == asset_id)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn list_assets(&self) -> AppResult<Vec<MediaAsset>> {
        let c = self.lock();
        let mut stmt = c.prepare("SELECT json FROM assets").map_err(|e| DomainError::Storage(e.to_string()))?;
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
            .query_row("SELECT json FROM assets WHERE id = ?1", params![id], |r| r.get(0))
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(row.and_then(|s| serde_json::from_str(&s).ok()))
    }

    fn insert_asset(&self, asset: &MediaAsset) -> AppResult<()> {
        let json = serde_json::to_string(asset).map_err(|e| DomainError::Storage(e.to_string()))?;
        self.lock()
            .execute("INSERT OR REPLACE INTO assets (id, json) VALUES (?1, ?2)", params![asset.id, json])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_asset(&self, id: &str) -> AppResult<()> {
        self.lock()
            .execute("DELETE FROM assets WHERE id = ?1", params![id])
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
            .query_row("SELECT json FROM jobs WHERE id = ?1", params![id], |r| r.get(0))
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

    fn delete_job(&self, id: &str) -> AppResult<()> {
        self.lock()
            .execute("DELETE FROM jobs WHERE id = ?1", params![id])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    fn list_accounts(&self) -> AppResult<Vec<YoutubeAccount>> {
        let c = self.lock();
        let mut stmt = c.prepare("SELECT json FROM accounts").map_err(|e| DomainError::Storage(e.to_string()))?;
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

    fn get_account(&self, id: &str) -> AppResult<Option<YoutubeAccount>> {
        let c = self.lock();
        let row: Option<String> = c
            .query_row("SELECT json FROM accounts WHERE id = ?1", params![id], |r| r.get(0))
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(row.and_then(|s| serde_json::from_str(&s).ok()))
    }

    fn upsert_account(&self, acc: &YoutubeAccount) -> AppResult<()> {
        // Deduplicate by YouTube `channel_id` so reconnecting the same channel updates tokens cleanly.
        let existing_same_channel: Vec<String> = self
            .list_accounts()?
            .into_iter()
            .filter(|a| !acc.channel_id.is_empty() && a.channel_id == acc.channel_id && a.id != acc.id)
            .map(|a| a.id)
            .collect();
        let json = serde_json::to_string(acc).map_err(|e| DomainError::Storage(e.to_string()))?;
        let c = self.lock();
        for old_id in existing_same_channel {
            let _ = c.execute("DELETE FROM accounts WHERE id = ?1", params![old_id]);
        }
        c.execute("INSERT OR REPLACE INTO accounts (id, json) VALUES (?1, ?2)", params![acc.id, json])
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
            if parsed.google_client_id.trim().is_empty() || parsed.google_client_id.starts_with("32102556178-") {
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
        let json = serde_json::to_string(settings).map_err(|e| DomainError::Storage(e.to_string()))?;
        self.lock()
            .execute("INSERT OR REPLACE INTO kv (k, v) VALUES ('settings', ?1)", params![json])
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }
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
        return std::path::PathBuf::from(home).join("Downloads").join("ClipFlow").to_string_lossy().into_owned();
    }
    #[cfg(not(windows))]
    if let Ok(home) = std::env::var("HOME") {
        return std::path::PathBuf::from(home).join("Downloads").join("ClipFlow").to_string_lossy().into_owned();
    }
    "ClipFlow-Output".into()
}
