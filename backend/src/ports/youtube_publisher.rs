use std::path::Path;

use async_trait::async_trait;

use crate::domain::auth::{PublishRequest, YoutubeAccount};
use crate::domain::error::AppResult;

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadedVideo {
    pub video_id: String,
    pub url: String,
}

#[async_trait]
pub trait YoutubePublisherPort: Send + Sync {
    fn build_oauth_url(&self, client_id: &str, redirect_uri: &str, state: &str) -> String;

    async fn exchange_code(
        &self,
        client_id: &str,
        client_secret: &str,
        redirect_uri: &str,
        code: &str,
        state: &str,
    ) -> AppResult<YoutubeAccount>;

    async fn refresh_if_needed(
        &self,
        client_id: &str,
        client_secret: &str,
        account: &YoutubeAccount,
    ) -> AppResult<YoutubeAccount>;

    async fn upload_video(
        &self,
        account: &YoutubeAccount,
        video_path: &Path,
        req: &PublishRequest,
        on_progress: Box<dyn Fn(f32, String) + Send + Sync>,
    ) -> AppResult<UploadedVideo>;

    async fn set_thumbnail(
        &self,
        account: &YoutubeAccount,
        video_id: &str,
        image_bytes: Vec<u8>,
        mime_type: &str,
    ) -> AppResult<()>;
}
