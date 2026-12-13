//! YouTube OAuth 2.0 account and publish request models.

use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YoutubeAccount {
    pub id: String,
    pub channel_id: String,
    pub channel_title: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_epoch: i64,
}

impl std::fmt::Debug for YoutubeAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YoutubeAccount")
            .field("id", &self.id)
            .field("channel_id", &self.channel_id)
            .field("channel_title", &self.channel_title)
            .field("expires_at_epoch", &self.expires_at_epoch)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicYoutubeAccount {
    pub id: String,
    pub channel_id: String,
    pub channel_title: String,
}

impl From<&YoutubeAccount> for PublicYoutubeAccount {
    fn from(a: &YoutubeAccount) -> Self {
        Self {
            id: a.id.clone(),
            channel_id: a.channel_id.clone(),
            channel_title: a.channel_title.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
    pub account_id: String,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    /// `"unlisted"` | `"private"` | `"public"`
    pub privacy_status: String,
    /// Optional RFC3339 timestamp for scheduled publishing (requires `privacy_status == "private"`).
    pub publish_at: Option<String>,
    /// Delete local rendered & raw files after confirmed YouTube upload.
    pub delete_local_after_upload: bool,
    /// Optional uploaded media asset ID to set as the YouTube video thumbnail.
    #[serde(default)]
    pub thumbnail_asset_id: Option<String>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub cookies_file: String,
    pub output_dir: String,
    pub max_concurrent_downloads: usize,
    pub max_concurrent_renders: usize,
    pub google_client_id: String,
    pub google_client_secret: String,
}

impl std::fmt::Debug for AppSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppSettings")
            .field("cookies_file", &self.cookies_file)
            .field("output_dir", &self.output_dir)
            .field("max_concurrent_downloads", &self.max_concurrent_downloads)
            .field("max_concurrent_renders", &self.max_concurrent_renders)
            .field("google_client_id", &self.google_client_id)
            .finish_non_exhaustive()
    }
}

/// Settings safe to return to a browser. Empty secret means "unchanged" on PUT.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicAppSettings {
    pub cookies_file: String,
    pub output_dir: String,
    pub max_concurrent_downloads: usize,
    pub max_concurrent_renders: usize,
    pub google_client_id: String,
    pub google_client_secret: String,
    pub has_google_client_secret: bool,
}

impl From<&AppSettings> for PublicAppSettings {
    fn from(s: &AppSettings) -> Self {
        Self {
            cookies_file: s.cookies_file.clone(),
            output_dir: s.output_dir.clone(),
            max_concurrent_downloads: s.max_concurrent_downloads,
            max_concurrent_renders: s.max_concurrent_renders,
            google_client_id: s.google_client_id.clone(),
            google_client_secret: String::new(),
            has_google_client_secret: !s.google_client_secret.is_empty(),
        }
    }
}
