//! Google OAuth 2.0 + YouTube Data API v3 Resumable Upload adapter.

use std::path::Path;

use async_trait::async_trait;
use serde_json::json;

use crate::adapters::pkce;
use crate::domain::auth::{PublishRequest, YoutubeAccount};
use crate::domain::error::{AppResult, DomainError};
use crate::ports::youtube_publisher::{UploadedVideo, YoutubePublisherPort};

#[derive(Clone)]
pub struct YoutubeApiAdapter {
    http: reqwest::Client,
    /// Random per process; never leaves it except as a PKCE verifier sent to Google.
    pkce_secret: String,
}

impl YoutubeApiAdapter {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(std::time::Duration::from_secs(15))
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .unwrap_or_default();
        Self {
            http,
            pkce_secret: uuid::Uuid::new_v4().simple().to_string(),
        }
    }
}

/// Provider response bodies can contain credentials, tokens, session URLs, or echoed
/// user metadata. Only expose fixed classifications and the HTTP status.
fn provider_http_error(
    action: &'static str,
    status: reqwest::StatusCode,
    body: &str,
) -> DomainError {
    let classification = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_owned))
        .as_deref()
        .and_then(|code| match code {
            "invalid_grant" => Some("authorization expired or revoked; reconnect the channel"),
            "invalid_client" => Some("invalid OAuth client configuration"),
            "unauthorized_client" => Some("OAuth client is not authorized"),
            "access_denied" => Some("authorization denied"),
            "invalid_scope" => Some("invalid OAuth permissions"),
            "temporarily_unavailable" => Some("Google service temporarily unavailable"),
            _ => None,
        })
        .unwrap_or("provider request rejected");
    DomainError::Youtube(format!("{action}: HTTP {status}; {classification}"))
}

/// Never interpolate reqwest errors: they can include sensitive URL query parameters.
fn provider_transport_error(action: &'static str, err: &reqwest::Error) -> DomainError {
    let category = if err.is_timeout() {
        "request timed out"
    } else if err.is_connect() {
        "connection failed"
    } else {
        "network or response error"
    };
    DomainError::Youtube(format!("{action}: {category}"))
}

#[cfg(test)]
mod redaction_tests {
    use super::*;

    #[test]
    fn provider_errors_never_reproduce_tokens_secrets_or_arbitrary_response_fields() {
        let leaked = "SECRET-ACCESS-AND-REFRESH-TOKEN";
        for (body, expected) in [
            (
                format!(
                    r#"{{"error":"invalid_grant","error_description":"{leaked}","access_token":"{leaked}","refresh_token":"{leaked}"}}"#
                ),
                "authorization expired or revoked",
            ),
            (
                format!(r#"{{"error":"{leaked}","error_description":"{leaked}"}}"#),
                "provider request rejected",
            ),
            (
                format!(
                    r#"{{"error":{{"message":"{leaked}","code":403}},"client_secret":"{leaked}"}}"#
                ),
                "provider request rejected",
            ),
            (format!("not json {leaked}"), "provider request rejected"),
        ] {
            let err = provider_http_error(
                "OAuth token refresh",
                reqwest::StatusCode::BAD_REQUEST,
                &body,
            );
            let rendered = err.to_string();
            assert!(!rendered.contains(leaked), "{rendered}");
            assert!(rendered.contains(expected), "{rendered}");
            assert!(rendered.contains("HTTP 400"), "{rendered}");
        }
    }

    #[tokio::test]
    async fn transport_error_does_not_expose_sensitive_query_strings() {
        let token = "SENSITIVE-SESSION-QUERY-STRING";
        let err = reqwest::Client::new()
            .get(format!("http://127.0.0.1:0/?access_token={token}"))
            .send()
            .await
            .unwrap_err();
        let safe = provider_transport_error("Upload initialization", &err).to_string();
        assert!(safe.contains("Upload initialization"));
        assert!(!safe.contains(token), "{safe}");
        assert!(!safe.contains("access_token"), "{safe}");
        assert!(!safe.contains("127.0.0.1"), "{safe}");
    }
}

#[async_trait]
impl YoutubePublisherPort for YoutubeApiAdapter {
    fn build_oauth_url(&self, client_id: &str, redirect_uri: &str, state: &str) -> String {
        let challenge = pkce::challenge(&pkce::verifier(&self.pkce_secret, state));
        let scopes = "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.readonly";
        format!(
            "https://accounts.google.com/o/oauth2/v2/auth?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&state={}&code_challenge_method=S256&code_challenge={challenge}",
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
        state: &str,
    ) -> AppResult<YoutubeAccount> {
        let verifier = pkce::verifier(&self.pkce_secret, state);
        let resp = self
            .http
            .post("https://oauth2.googleapis.com/token")
            .form(&[
                ("code", code),
                ("client_id", client_id.trim()),
                ("client_secret", client_secret.trim()),
                ("redirect_uri", redirect_uri),
                ("grant_type", "authorization_code"),
                ("code_verifier", &verifier),
            ])
            .send()
            .await
            .map_err(|e| provider_transport_error("OAuth token request", &e))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(provider_http_error("OAuth token request", status, &body));
        }
        let v: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| provider_transport_error("OAuth token response", &e))?;
        let access_token = v["access_token"]
            .as_str()
            .ok_or_else(|| DomainError::Youtube("OAuth response missing access token".into()))?
            .to_string();
        let refresh_token = v["refresh_token"].as_str().map(str::to_string);
        let expires_in = v["expires_in"].as_i64().unwrap_or(3600);
        let expires_at_epoch = crate::domain::time::unix_timestamp() + expires_in - 60;

        // Fetch channel title & ID
        let ch_resp = self
            .http
            .get("https://www.googleapis.com/youtube/v3/channels?part=snippet&mine=true")
            .bearer_auth(&access_token)
            .send()
            .await
            .map_err(|e| provider_transport_error("Fetch YouTube channel", &e))?;
        let ch_json: serde_json::Value = ch_resp
            .json()
            .await
            .map_err(|e| provider_transport_error("YouTube channel response", &e))?;
        let item = ch_json["items"]
            .as_array()
            .and_then(|a| a.first())
            .ok_or_else(|| {
                DomainError::Youtube("No YouTube channel found for this Google account".into())
            })?;
        let channel_id = item["id"].as_str().unwrap_or("unknown").to_string();
        let channel_title = item["snippet"]["title"]
            .as_str()
            .unwrap_or("YouTube Channel")
            .to_string();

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
        let now = crate::domain::time::unix_timestamp();
        if account.expires_at_epoch > now + 30 {
            return Ok(account.clone());
        }
        let refresh = account.refresh_token.as_deref().ok_or_else(|| {
            DomainError::Youtube(
                "Token expired and no refresh token stored; reconnect channel.".into(),
            )
        })?;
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
            .map_err(|e| provider_transport_error("OAuth token refresh", &e))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(provider_http_error("OAuth token refresh", status, &body));
        }
        let v: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| provider_transport_error("OAuth refresh response", &e))?;
        let access_token = v["access_token"]
            .as_str()
            .ok_or_else(|| {
                DomainError::Youtube("OAuth refresh response missing access token".into())
            })?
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
            return Err(DomainError::InvalidInput(
                "عنوان الفيديو مطلوب قبل النشر".into(),
            ));
        }
        let file = tokio::fs::File::open(video_path).await?;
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
            .map_err(|e| provider_transport_error("Upload initialization", &e))?;

        if !init_resp.status().is_success() {
            let status = init_resp.status();
            let body = init_resp.text().await.unwrap_or_default();
            return Err(provider_http_error("Upload initialization", status, &body));
        }

        let upload_url = init_resp
            .headers()
            .get("location")
            .and_then(|h| h.to_str().ok())
            .ok_or_else(|| {
                DomainError::Youtube("Missing Location header in resumable upload init".into())
            })?
            .to_string();

        let parsed = reqwest::Url::parse(&upload_url)
            .map_err(|_| DomainError::Youtube("Invalid upload session URL".into()))?;
        if parsed.scheme() != "https"
            || !matches!(
                parsed.host_str(),
                Some("www.googleapis.com" | "youtube.googleapis.com")
            )
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.port_or_known_default() != Some(443)
        {
            return Err(DomainError::Youtube("Untrusted upload session URL".into()));
        }
        upload_transfer(
            &self.http,
            &upload_url,
            &account.access_token,
            file,
            file_len,
            &*on_progress,
        )
        .await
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
            .map_err(|e| provider_transport_error("Thumbnail upload", &e))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(provider_http_error("Thumbnail upload", status, &body));
        }
        Ok(())
    }
}

const UPLOAD_CHUNK: u64 = 8 * 1024 * 1024;

fn acknowledged_offset(headers: &reqwest::header::HeaderMap, total: u64) -> AppResult<u64> {
    let Some(range) = headers.get(reqwest::header::RANGE) else {
        return Ok(0);
    };
    let end = range
        .to_str()
        .ok()
        .and_then(|s| s.strip_prefix("bytes=0-"))
        .and_then(|s| s.parse::<u64>().ok())
        .and_then(|n| n.checked_add(1))
        .filter(|&n| n <= total)
        .ok_or_else(|| DomainError::UploadUncertain("Invalid resumable upload Range".into()))?;
    Ok(end)
}

async fn upload_transfer(
    http: &reqwest::Client,
    url: &str,
    token: &str,
    mut file: tokio::fs::File,
    total: u64,
    on_progress: &(dyn Fn(f32, String) + Send + Sync),
) -> AppResult<UploadedVideo> {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    let mut offset = 0;
    let mut stalls = 0u32;
    let mut probe = false;
    let mut final_sent = false;
    let mut sent_max = 0;
    loop {
        let response = if probe {
            http.put(url)
                .bearer_auth(token)
                .header("Content-Length", "0")
                .header("Content-Range", format!("bytes */{total}"))
                .send()
                .await
        } else {
            let end = (offset + UPLOAD_CHUNK).min(total);
            final_sent |= end == total;
            let mut bytes = vec![0u8; (end - offset) as usize];
            file.seek(std::io::SeekFrom::Start(offset)).await?;
            file.read_exact(&mut bytes).await?;
            sent_max = sent_max.max(end);
            http.put(url)
                .bearer_auth(token)
                .header("Content-Type", "video/mp4")
                .header(
                    "Content-Range",
                    format!("bytes {offset}-{}/{total}", end - 1),
                )
                .body(bytes)
                .send()
                .await
        };
        match response {
            Ok(r) if r.status().is_success() => {
                let data: serde_json::Value = r
                    .json()
                    .await
                    .map_err(|_| DomainError::UploadUncertain("Invalid final response".into()))?;
                let id = data["id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        DomainError::UploadUncertain("Upload response missing video ID".into())
                    })?;
                on_progress(1.0, "تم الرفع على يوتيوب بنجاح!".into());
                return Ok(UploadedVideo {
                    video_id: id.into(),
                    url: format!("https://youtu.be/{id}"),
                });
            }
            Ok(r) if r.status().as_u16() == 308 => {
                let next = acknowledged_offset(r.headers(), total)?;
                if next < offset || next > sent_max {
                    return Err(DomainError::UploadUncertain(
                        "Resumable server offset moved backwards".into(),
                    ));
                }
                if next > offset {
                    stalls = 0;
                } else {
                    stalls += 1;
                }
                offset = next;
                probe = offset == total;
                let pct = 0.08 + offset as f32 / total as f32 * 0.90;
                on_progress(
                    pct,
                    format!(
                        "جاري الرفع: {:.1} / {:.1} MB",
                        offset as f64 / 1048576.0,
                        total as f64 / 1048576.0
                    ),
                );
            }
            Ok(r) if r.status().is_server_error() || r.status().as_u16() == 429 => {
                stalls += 1;
                probe = true;
            }
            Err(_) => {
                stalls += 1;
                probe = true;
            }
            Ok(r) => {
                let status = r.status();
                if final_sent {
                    return Err(DomainError::UploadUncertain(format!(
                        "Upload status HTTP {status} after final bytes sent"
                    )));
                }
                return Err(DomainError::Youtube(format!(
                    "Upload failed: HTTP {status}"
                )));
            }
        }
        if stalls >= 3 {
            return Err(if final_sent {
                DomainError::UploadUncertain("No confirmed final upload result".into())
            } else {
                DomainError::Youtube("Upload stopped without progress".into())
            });
        }
        if stalls > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(500 * u64::from(stalls))).await;
        }
    }
}

/// Split `total_bytes` into inclusive `(start, end)` byte ranges for YouTube Resumable Upload.
#[cfg(test)]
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

#[cfg(test)]
#[tokio::test]
async fn regression_resumable_upload_uses_server_offset_and_probes_final_result() {
    use axum::{
        Router,
        body::Bytes,
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::put,
    };
    use std::sync::{Arc, Mutex};
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let app = Router::new().route(
        "/upload",
        put(move |headers: HeaderMap, body: Bytes| {
            let log = log.clone();
            async move {
                let range = headers["content-range"].to_str().unwrap().to_string();
                log.lock().unwrap().push((range.clone(), body.len()));
                match range.as_str() {
                    "bytes 0-8388607/9437184" => (
                        StatusCode::PERMANENT_REDIRECT,
                        [("range", "bytes=0-4194303")],
                        "",
                    )
                        .into_response(),
                    "bytes 4194304-9437183/9437184" => {
                        StatusCode::INTERNAL_SERVER_ERROR.into_response()
                    }
                    "bytes */9437184" => axum::Json(json!({"id":"abcdefghijk"})).into_response(),
                    _ => StatusCode::BAD_REQUEST.into_response(),
                }
            }
        })
        .layer(axum::extract::DefaultBodyLimit::max(10 * 1024 * 1024)),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let tmp = tempfile::NamedTempFile::new().unwrap();
    tmp.as_file().set_len(9 * 1024 * 1024).unwrap();
    let result = upload_transfer(
        &reqwest::Client::new(),
        &format!("http://{addr}/upload"),
        "fake",
        tokio::fs::File::open(tmp.path()).await.unwrap(),
        9 * 1024 * 1024,
        &|_, _| {},
    )
    .await
    .unwrap();
    assert_eq!(result.video_id, "abcdefghijk");
    let entries = seen.lock().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[1].1, 5 * 1024 * 1024);
    assert_eq!(entries[2].1, 0);
    server.abort();
}
