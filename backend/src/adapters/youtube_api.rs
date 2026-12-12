//! Google OAuth 2.0 + YouTube Data API v3 Resumable Upload adapter.

use std::path::Path;

use async_trait::async_trait;
use serde_json::json;

use crate::domain::auth::{PublishRequest, YoutubeAccount};
use crate::domain::error::{AppResult, DomainError};
use crate::ports::youtube_publisher::{UploadedVideo, YoutubePublisherPort};

#[derive(Clone, Default)]
pub struct YoutubeApiAdapter {
    http: reqwest::Client,
}

impl YoutubeApiAdapter {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(15))
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .unwrap_or_default();
        Self { http }
    }
}

#[async_trait]
impl YoutubePublisherPort for YoutubeApiAdapter {
    fn build_oauth_url(&self, client_id: &str, redirect_uri: &str, state: &str) -> String {
        let scopes = "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.readonly";
        format!(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}",
            urlencoding::encode(client_id.trim()),
            urlencoding::encode(redirect_uri),
            urlencoding::encode(scopes),
            urlencoding::encode(state),
        )
    }

    async fn exchange_code(
        &self,
        client_id: &str,
        client_secret: &str,
        redirect_uri: &str,
        code: &str,
    ) -> AppResult<YoutubeAccount> {
        let resp = self
            .http
            .post("https://oauth2.googleapis.com/token")
            .form(&[
                ("code", code),
                ("client_id", client_id.trim()),
                ("client_secret", client_secret.trim()),
                ("redirect_uri", redirect_uri),
                ("grant_type", "authorization_code"),
            ])
            .send()
            .await
            .map_err(|e| DomainError::Youtube(format!("OAuth token request failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(DomainError::Youtube(format!("OAuth token HTTP {status}: {text}")));
        }
        let v: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Youtube(format!("OAuth token JSON error: {e}")))?;
        let access_token = v["access_token"]
            .as_str()
            .ok_or_else(|| DomainError::Youtube(format!("OAuth failed: {v}")))?
            .to_string();
        let refresh_token = v["refresh_token"].as_str().map(str::to_string);
        let expires_in = v["expires_in"].as_i64().unwrap_or(3600);
        let expires_at_epoch = chrono::Utc::now().timestamp() + expires_in - 60;

        // Fetch channel title & ID
        let ch_resp = self
            .http
            .get("https://www.googleapis.com/youtube/v3/channels?part=snippet&mine=true")
            .bearer_auth(&access_token)
            .send()
            .await
            .map_err(|e| DomainError::Youtube(format!("Failed to fetch channel info: {e}")))?;
        let ch_json: serde_json::Value = ch_resp
            .json()
            .await
            .map_err(|e| DomainError::Youtube(format!("Channel JSON error: {e}")))?;
        let item = ch_json["items"]
            .as_array()
            .and_then(|a| a.first())
            .ok_or_else(|| DomainError::Youtube("No YouTube channel found for this Google account".into()))?;
        let channel_id = item["id"].as_str().unwrap_or("unknown").to_string();
        let channel_title = item["snippet"]["title"].as_str().unwrap_or("YouTube Channel").to_string();

        Ok(YoutubeAccount {
            id: uuid::Uuid::new_v4().to_string(),
            channel_id,
            channel_title,
            access_token,
            refresh_token,
            expires_at_epoch,
        })
    }

    async fn refresh_if_needed(
        &self,
        client_id: &str,
        client_secret: &str,
        account: &YoutubeAccount,
    ) -> AppResult<YoutubeAccount> {
        let now = chrono::Utc::now().timestamp();
        if account.expires_at_epoch > now + 30 {
            return Ok(account.clone());
        }
        let refresh = account
            .refresh_token
            .as_deref()
            .ok_or_else(|| DomainError::Youtube("Token expired and no refresh token stored; reconnect channel.".into()))?;
        let resp = self
            .http
            .post("https://oauth2.googleapis.com/token")
            .form(&[
                ("refresh_token", refresh),
                ("client_id", client_id.trim()),
                ("client_secret", client_secret.trim()),
                ("grant_type", "refresh_token"),
            ])
            .send()
            .await
            .map_err(|e| DomainError::Youtube(format!("Token refresh failed: {e}")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(DomainError::Youtube(format!("Token refresh HTTP {status}: {text}")));
        }
        let v: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Youtube(format!("Token refresh JSON error: {e}")))?;
        let access_token = v["access_token"]
            .as_str()
            .ok_or_else(|| DomainError::Youtube(format!("Refresh failed: {v}")))?
            .to_string();
        let expires_in = v["expires_in"].as_i64().unwrap_or(3600);
        let mut updated = account.clone();
        updated.access_token = access_token;
        if let Some(new_refresh) = v["refresh_token"].as_str().filter(|s| !s.is_empty()) {
            updated.refresh_token = Some(new_refresh.to_string());
        }
        updated.expires_at_epoch = now + expires_in - 60;
        Ok(updated)
    }

    async fn upload_video(
        &self,
        account: &YoutubeAccount,
        video_path: &Path,
        req: &PublishRequest,
        on_progress: Box<dyn Fn(f32, String) + Send + Sync>,
    ) -> AppResult<UploadedVideo> {
        use tokio::io::AsyncReadExt;

        // YouTube Data API v3 rejects titles > 100 chars or containing `<` / `>` / control chars.
        let clean_title: String = req
            .title
            .chars()
            .filter(|c| !c.is_control() && *c != '<' && *c != '>')
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(100)
            .collect();
        if clean_title.is_empty() {
            return Err(DomainError::InvalidInput("عنوان الفيديو مطلوب قبل النشر".into()));
        }
        let mut file = tokio::fs::File::open(video_path).await?;
        let file_len = file.metadata().await?.len();
        if file_len == 0 {
            return Err(DomainError::Youtube("Rendered video file is empty".into()));
        }
        on_progress(0.05, "جاري تجهيز الرفع على يوتيوب...".into());

        let mut status_obj = json!({
            "privacyStatus": if req.publish_at.as_deref().is_some_and(|s| !s.trim().is_empty()) {
                "private"
            } else {
                req.privacy_status.as_str()
            },
            "selfDeclaredMadeForKids": false
        });
        if let Some(pa) = req.publish_at.as_deref().filter(|s| !s.trim().is_empty()) {
            status_obj["publishAt"] = json!(pa.trim());
        }

        let metadata = json!({
            "snippet": {
                "title": clean_title,
                "description": req.description,
                "tags": req.tags,
                "categoryId": "22"
            },
            "status": status_obj
        });

        let init_resp = self
            .http
            .post("https://www.googleapis.com/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status")
            .bearer_auth(&account.access_token)
            .header("X-Upload-Content-Length", file_len.to_string())
            .header("X-Upload-Content-Type", "video/mp4")
            .json(&metadata)
            .send()
            .await
            .map_err(|e| DomainError::Youtube(format!("Upload init failed: {e}")))?;

        if !init_resp.status().is_success() {
            let text = init_resp.text().await.unwrap_or_default();
            return Err(DomainError::Youtube(format!("YouTube rejected upload init: {text}")));
        }

        let upload_url = init_resp
            .headers()
            .get("location")
            .and_then(|h| h.to_str().ok())
            .ok_or_else(|| DomainError::Youtube("Missing Location header in resumable upload init".into()))?
            .to_string();

        // Official YouTube Resumable Upload: 8 MB chunks (multiple of 256 KB), O(1) RAM, auto-retry.
        const CHUNK_SIZE: u64 = 8 * 1024 * 1024;
        let chunks = compute_upload_chunks(file_len, CHUNK_SIZE);
        let total_mb = file_len as f64 / (1024.0 * 1024.0);
        let mut final_json: Option<serde_json::Value> = None;

        for (start, end) in chunks {
            let chunk_len = (end - start + 1) as usize;
            let mut buf = vec![0u8; chunk_len];
            file.read_exact(&mut buf).await?;
            let content_range = format!("bytes {start}-{end}/{file_len}");

            let mut attempt = 0u8;
            loop {
                attempt += 1;
                let resp = self
                    .http
                    .put(&upload_url)
                    .bearer_auth(&account.access_token)
                    .header("Content-Type", "video/mp4")
                    .header("Content-Length", chunk_len.to_string())
                    .header("Content-Range", &content_range)
                    .body(buf.clone())
                    .send()
                    .await;

                match resp {
                    Ok(r) if r.status().as_u16() == 308 => {
                        let uploaded_mb = (end + 1) as f64 / (1024.0 * 1024.0);
                        let pct = 0.08 + ((end + 1) as f32 / file_len as f32) * 0.90;
                        on_progress(pct, format!("جاري الرفع: {uploaded_mb:.1} / {total_mb:.1} MB"));
                        break;
                    }
                    Ok(r) if r.status().is_success() => {
                        let v: serde_json::Value = r
                            .json()
                            .await
                            .map_err(|e| DomainError::Youtube(format!("Invalid YouTube upload response: {e}")))?;
                        final_json = Some(v);
                        break;
                    }
                    Ok(r) if r.status().is_server_error() && attempt < 3 => {
                        tokio::time::sleep(std::time::Duration::from_secs(2 * u64::from(attempt))).await;
                    }
                    Ok(r) => {
                        let text = r.text().await.unwrap_or_default();
                        return Err(DomainError::Youtube(format!("YouTube upload failed: {text}")));
                    }
                    Err(_) if attempt < 3 => {
                        tokio::time::sleep(std::time::Duration::from_secs(2 * u64::from(attempt))).await;
                    }
                    Err(e) => {
                        return Err(DomainError::Youtube(format!("Video upload transfer failed: {e}")));
                    }
                }
            }
        }

        let resp_json = final_json.ok_or_else(|| DomainError::Youtube("Upload ended without video ID".into()))?;
        let video_id = resp_json["id"]
            .as_str()
            .ok_or_else(|| DomainError::Youtube(format!("Upload response missing video id: {resp_json}")))?
            .to_string();

        on_progress(1.0, "تم الرفع على يوتيوب بنجاح!".into());
        Ok(UploadedVideo {
            url: format!("https://youtu.be/{video_id}"),
            video_id,
        })
    }

    async fn set_thumbnail(
        &self,
        account: &YoutubeAccount,
        video_id: &str,
        image_bytes: Vec<u8>,
        mime_type: &str,
    ) -> AppResult<()> {
        let url = format!(
            "https://www.googleapis.com/upload/youtube/v3/thumbnails/set?videoId={}&uploadType=media",
            urlencoding::encode(video_id)
        );
        let resp = self
            .http
            .post(&url)
            .bearer_auth(&account.access_token)
            .header("Content-Type", mime_type)
            .body(image_bytes)
            .send()
            .await
            .map_err(|e| DomainError::Youtube(format!("Thumbnail upload failed: {e}")))?;
        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(DomainError::Youtube(format!("YouTube rejected thumbnail: {text}")));
        }
        Ok(())
    }
}

/// Split `total_bytes` into inclusive `(start, end)` byte ranges for YouTube Resumable Upload.
pub fn compute_upload_chunks(total_bytes: u64, chunk_size: u64) -> Vec<(u64, u64)> {
    let cs = chunk_size.max(256 * 1024);
    let mut out = Vec::new();
    let mut offset = 0u64;
    while offset < total_bytes {
        let end = (offset + cs - 1).min(total_bytes - 1);
        out.push((offset, end));
        offset = end + 1;
    }
    out
}
