//! Mobile push notifications through Firebase Cloud Messaging (HTTP v1 API).
//!
//! Enabled when `FCM_SERVICE_ACCOUNT_FILE` points to the service-account JSON
//! downloaded from the Firebase console (Project settings → Service accounts).
//! Phones whose app is open receive events over the WebSocket instead, so a push
//! is only sent when the user has no mobile app connected right now.

use crate::{db, state::AppState};
use anyhow::{anyhow, Context, Result};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use tokio::sync::Mutex;

#[derive(Deserialize)]
struct ServiceAccount {
    project_id: String,
    client_email: String,
    private_key: String,
    #[serde(default = "default_token_uri")]
    token_uri: String,
}

fn default_token_uri() -> String {
    "https://oauth2.googleapis.com/token".into()
}

pub struct Push {
    account: ServiceAccount,
    key: EncodingKey,
    http: reqwest::Client,
    /// https://fcm.googleapis.com (overridable with FCM_API_BASE for tests).
    api_base: String,
    token: Mutex<Option<(String, i64)>>, // (access token, expires at ms)
}

/// One push message.
pub struct PushMessage {
    pub title: String,
    pub body: String,
    /// Read by the app to open the right screen (task_id / conversation_id / kind).
    pub data: BTreeMap<String, String>,
    /// Notifications with the same tag replace each other (e.g. one per chat).
    pub tag: Option<String>,
}

impl Push {
    pub fn from_file(path: &str) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read FCM_SERVICE_ACCOUNT_FILE {path}"))?;
        let account: ServiceAccount = serde_json::from_str(&text)
            .context("FCM_SERVICE_ACCOUNT_FILE is not a Firebase service-account JSON")?;
        let key = EncodingKey::from_rsa_pem(account.private_key.as_bytes())
            .context("invalid private key in service-account JSON")?;
        let api_base =
            std::env::var("FCM_API_BASE").unwrap_or_else(|_| "https://fcm.googleapis.com".into());
        Ok(Push {
            account,
            key,
            http: reqwest::Client::new(),
            api_base,
            token: Mutex::new(None),
        })
    }

    async fn access_token(&self) -> Result<String> {
        let mut cached = self.token.lock().await;
        if let Some((tok, exp)) = cached.as_ref() {
            if *exp - db::now_ms() > 60_000 {
                return Ok(tok.clone());
            }
        }
        #[derive(Serialize)]
        struct Claims<'a> {
            iss: &'a str,
            scope: &'a str,
            aud: &'a str,
            iat: i64,
            exp: i64,
        }
        let now = db::now_ms() / 1000;
        let jwt = encode(
            &Header::new(Algorithm::RS256),
            &Claims {
                iss: &self.account.client_email,
                scope: "https://www.googleapis.com/auth/firebase.messaging",
                aud: &self.account.token_uri,
                iat: now,
                exp: now + 3600,
            },
            &self.key,
        )?;
        #[derive(Deserialize)]
        struct TokenResp {
            access_token: String,
            expires_in: i64,
        }
        let resp = self
            .http
            .post(&self.account.token_uri)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", jwt.as_str()),
            ])
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!(
                "Google token request failed: {} {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            ));
        }
        let t: TokenResp = resp.json().await?;
        *cached = Some((t.access_token.clone(), db::now_ms() + t.expires_in * 1000));
        Ok(t.access_token)
    }

    /// Sends to one device. `Ok(false)` means the token is no longer valid.
    async fn send_one(&self, device_token: &str, m: &PushMessage) -> Result<bool> {
        let access = self.access_token().await?;
        let url = format!(
            "{}/v1/projects/{}/messages:send",
            self.api_base, self.account.project_id
        );
        let mut android_notification = json!({ "channel_id": "prime_default", "sound": "default" });
        if let Some(tag) = &m.tag {
            android_notification["tag"] = json!(tag);
        }
        let body = json!({
            "message": {
                "token": device_token,
                "notification": { "title": m.title, "body": m.body },
                "data": m.data,
                "android": { "priority": "high", "notification": android_notification },
                "apns": { "payload": { "aps": { "sound": "default", "thread-id": m.tag.clone().unwrap_or_default() } } }
            }
        });
        let resp = self
            .http
            .post(url)
            .bearer_auth(access)
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        if status.is_success() {
            return Ok(true);
        }
        let text = resp.text().await.unwrap_or_default();
        if status.as_u16() == 404
            || text.contains("UNREGISTERED")
            || (status.as_u16() == 400 && text.contains("registration token"))
        {
            return Ok(false);
        }
        Err(anyhow!("FCM send failed: {status} {text}"))
    }
}

/// Pushes to every phone of these users that doesn't have the app open right now.
/// Runs in the background; never slows down or fails the request that caused it.
pub fn push_to_users(st: &AppState, user_ids: Vec<String>, msg: PushMessage) {
    let Some(push) = st.push.clone() else { return };
    let user_ids: Vec<String> = user_ids
        .into_iter()
        .filter(|u| !st.hub.has_mobile(u))
        .collect();
    if user_ids.is_empty() {
        return;
    }
    let db_pool = st.db.clone();
    tokio::spawn(async move {
        let tokens: Vec<(String,)> = match sqlx::query_as(
            "SELECT token FROM device_push_tokens WHERE user_id IN (SELECT value FROM json_each(?))",
        )
        .bind(serde_json::to_string(&user_ids).unwrap_or_default())
        .fetch_all(&db_pool)
        .await
        {
            Ok(t) => t,
            Err(e) => return tracing::error!("push: loading tokens failed: {e}"),
        };
        for (token,) in tokens {
            match push.send_one(&token, &msg).await {
                Ok(true) => {}
                Ok(false) => {
                    let _ = sqlx::query("DELETE FROM device_push_tokens WHERE token = ?")
                        .bind(&token)
                        .execute(&db_pool)
                        .await;
                }
                Err(e) => tracing::warn!("push failed: {e:#}"),
            }
        }
    });
}
