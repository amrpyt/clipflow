use crate::domain::auth::{AppSettings, YoutubeAccount};
use crate::domain::composition::{ChannelBinding, CompositionDocument};
use crate::domain::error::AppResult;
use crate::domain::job::BulkJob;
use crate::domain::template::{MediaAsset, VideoTemplate};

pub trait StorePort: Send + Sync {
    fn list_templates(&self) -> AppResult<Vec<VideoTemplate>>;
    fn get_template(&self, id: &str) -> AppResult<Option<VideoTemplate>>;
    fn upsert_template(&self, tpl: &VideoTemplate) -> AppResult<()>;
    fn delete_template(&self, id: &str) -> AppResult<()>;

    /// Save an immutable revision of a v2 [`CompositionDocument`].
    fn save_composition_revision(&self, doc: &CompositionDocument) -> AppResult<()>;
    /// List latest revision of each v2 composition (including auto-migrated v1 templates).
    fn list_compositions(&self) -> AppResult<Vec<CompositionDocument>>;
    /// Get latest revision of a v2 composition by `template_id` (falling back to v1 migration).
    fn get_latest_composition(&self, template_id: &str) -> AppResult<Option<CompositionDocument>>;
    /// List all immutable revisions for a given `template_id` (newest first).
    fn list_composition_revisions(&self, template_id: &str) -> AppResult<Vec<CompositionDocument>>;
    /// Delete a v2 composition and its revisions.
    fn delete_composition(&self, template_id: &str) -> AppResult<()>;

    fn list_channel_bindings(&self) -> AppResult<Vec<ChannelBinding>>;
    fn upsert_channel_binding(&self, binding: &ChannelBinding) -> AppResult<()>;
    fn delete_channel_binding(&self, channel_key: &str) -> AppResult<()>;

    /// Return true if any saved composition revision or active job references `asset_id`.
    fn asset_is_referenced(&self, asset_id: &str) -> AppResult<bool>;

    fn list_assets(&self) -> AppResult<Vec<MediaAsset>>;
    fn get_asset(&self, id: &str) -> AppResult<Option<MediaAsset>>;
    fn insert_asset(&self, asset: &MediaAsset) -> AppResult<()>;
    fn delete_asset(&self, id: &str) -> AppResult<()>;

    fn list_jobs(&self) -> AppResult<Vec<BulkJob>>;
    fn get_job(&self, id: &str) -> AppResult<Option<BulkJob>>;
    fn upsert_job(&self, job: &BulkJob) -> AppResult<()>;
    fn delete_job(&self, id: &str) -> AppResult<()>;

    fn list_accounts(&self) -> AppResult<Vec<YoutubeAccount>>;
    fn get_account(&self, id: &str) -> AppResult<Option<YoutubeAccount>>;
    fn upsert_account(&self, acc: &YoutubeAccount) -> AppResult<()>;
    fn delete_account(&self, id: &str) -> AppResult<()>;

    fn get_settings(&self) -> AppResult<AppSettings>;
    fn save_settings(&self, settings: &AppSettings) -> AppResult<()>;
}
