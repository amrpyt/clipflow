//! Connected YouTube channels and the OAuth (PKCE) sign-in.

use crate::api::AppState;
use crate::domain::auth::PublicYoutubeAccount;
use crate::domain::error::DomainError;
use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Html;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

pub(super) async fn list_accounts(
    State(st): State<AppState>,
) -> Result<Json<Vec<PublicYoutubeAccount>>, DomainError> {
    let list = st
        .pipeline
        .store
        .list_accounts()?
        .iter()
        .map(PublicYoutubeAccount::from)
        .collect();
    Ok(Json(list))
}

pub(super) async fn delete_account(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, DomainError> {
    st.pipeline.store.delete_account(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

fn escape_html(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(super) async fn youtube_auth_url(
    State(st): State<AppState>,
) -> Result<Json<Value>, DomainError> {
    let settings = st.pipeline.store.get_settings()?;
    if settings.google_client_id.trim().is_empty()
        || settings.google_client_secret.trim().is_empty()
    {
        return Err(DomainError::InvalidInput(
            "Enter your Google OAuth Client ID and Client Secret in Settings first.".into(),
        ));
    }
    let state_token = uuid::Uuid::new_v4().to_string();
    issue_oauth_state(&st.oauth_states, &state_token);
    let redirect = format!("http://127.0.0.1:{}/api/auth/youtube/callback", st.port);
    let url =
        st.pipeline
            .publisher
            .build_oauth_url(&settings.google_client_id, &redirect, &state_token);
    Ok(Json(json!({ "url": url, "redirectUri": redirect })))
}

pub(crate) fn issue_oauth_state(states: &Mutex<HashMap<String, Instant>>, token: &str) {
    let mut states = states.lock().unwrap_or_else(|e| e.into_inner());
    states.retain(|_, issued| issued.elapsed() < Duration::from_secs(600));
    if states.len() >= 32
        && let Some(oldest) = states
            .iter()
            .min_by_key(|(_, issued)| **issued)
            .map(|(s, _)| s.clone())
    {
        states.remove(&oldest);
    }
    states.insert(token.to_owned(), Instant::now());
}

pub(crate) fn consume_oauth_state(
    states: &Mutex<HashMap<String, Instant>>,
    token: Option<&str>,
) -> bool {
    token.is_some_and(|s| {
        states
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(s)
            .is_some_and(|issued| issued.elapsed() < Duration::from_secs(600))
    })
}

#[derive(Deserialize)]
pub(super) struct OAuthCallbackQuery {
    code: Option<String>,
    error: Option<String>,
    state: Option<String>,
}

pub(super) async fn youtube_auth_callback(
    State(st): State<AppState>,
    Query(q): Query<OAuthCallbackQuery>,
) -> Html<String> {
    let state = q.state.as_deref().unwrap_or_default();
    if !consume_oauth_state(&st.oauth_states, q.state.as_deref()) {
        return Html(
            "<h2>Invalid or expired OAuth state. Please start sign-in from ClipFlow again.</h2>"
                .into(),
        );
    }
    if let Some(err) = q.error {
        let safe_err = escape_html(&err);
        return Html(format!(
            "<h2>YouTube Sign-In Cancelled: {safe_err}</h2><p>You can close this tab.</p>"
        ));
    }
    let Some(code) = q.code else {
        return Html("<h2>Missing OAuth code.</h2>".into());
    };
    let Ok(settings) = st.pipeline.store.get_settings() else {
        return Html("<h2>Failed to load settings.</h2>".into());
    };
    let redirect = format!("http://127.0.0.1:{}/api/auth/youtube/callback", st.port);
    match st
        .pipeline
        .publisher
        .exchange_code(
            &settings.google_client_id,
            &settings.google_client_secret,
            &redirect,
            &code,
            state,
        )
        .await
    {
        Ok(acc) => {
            if let Err(e) = st.pipeline.store.upsert_account(&acc) {
                tracing::error!("YouTube OAuth account persistence failed: {e}");
                return Html(
                    "<h2>Failed to save connected YouTube account. Please retry.</h2>".into(),
                );
            }
            if let Some(cb) = &st.desktop_tx {
                cb(crate::desktop::DesktopCommand::Focus);
            }
            let safe_title = escape_html(&acc.channel_title);
            Html(format!(
                "<html><body style='background:#f8fafc;color:#0f172a;font-family:\"Google Sans\",\"Noto Sans Arabic\",sans-serif;text-align:center;padding:60px'>\
                <h2>Connected YouTube Channel: {safe_title}</h2>\
                <p>You can close this tab and return to ClipFlow.</p>\
                <script>setTimeout(()=>window.close(), 1500);</script></body></html>"
            ))
        }
        Err(_) => Html(
            "<h2>OAuth Error</h2><p>Sign-in failed. Check your OAuth settings and retry.</p>"
                .into(),
        ),
    }
}
