//! YouTube OAuth 2.0 account and publish request models.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YoutubeAccount {
    pub id: String,
    pub channel_id: String,
    pub channel_title: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_epoch: i64,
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub cookies_file: String,
    pub output_dir: String,
    pub max_concurrent_downloads: usize,
    pub max_concurrent_renders: usize,
    pub google_client_id: String,
    pub google_client_secret: String,
}
