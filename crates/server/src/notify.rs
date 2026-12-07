//! Stored notifications (task assigned, status changes, file expiry…).
//! Each one is saved for the in-app list and pushed live over WebSocket, where
//! the desktop app shows it as a native notification. Phase 5 adds Firebase
//! push for mobile devices here, so every caller gets it automatically.

use crate::{db, state::AppState};
use prime_shared::{NotificationDto, ServerEvent};
use std::collections::{BTreeMap, BTreeSet};

pub struct Notification<'a> {
    pub kind: &'a str,
    pub title: String,
    pub body: String,
    pub data: BTreeMap<String, String>,
}

/// Notify each user once (duplicates removed), skipping `exclude` (usually the actor).
pub async fn notify_users(
    st: &AppState,
    user_ids: impl IntoIterator<Item = String>,
    exclude: Option<&str>,
    n: &Notification<'_>,
) -> anyhow::Result<()> {
    let recipients: BTreeSet<String> = user_ids
        .into_iter()
        .filter(|u| Some(u.as_str()) != exclude)
        .collect();
    if recipients.is_empty() {
        return Ok(());
    }
    let data = serde_json::to_string(&n.data)?;
    let now = db::now_ms();
    let mut sent = Vec::with_capacity(recipients.len());
    let mut tx = st.db.begin().await?;
    for user_id in &recipients {
        let id = db::new_id();
        sqlx::query("INSERT INTO notifications (id, user_id, kind, title, body, data, created_at) VALUES (?,?,?,?,?,?,?)")
            .bind(&id)
            .bind(user_id)
            .bind(n.kind)
            .bind(&n.title)
            .bind(&n.body)
            .bind(&data)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        sent.push((user_id, id));
    }
    tx.commit().await?;

    for (user_id, id) in sent {
        let notification = NotificationDto {
            id,
            kind: n.kind.to_string(),
            title: n.title.clone(),
            body: n.body.clone(),
            data: n.data.clone(),
            read_at: None,
            created_at: now,
        };
        st.hub
            .send_to_user(user_id, &ServerEvent::NotificationNew { notification });
    }
    // Phones without the app open get a push notification.
    let mut data = n.data.clone();
    data.insert("kind".into(), n.kind.to_string());
    crate::push::push_to_users(
        st,
        recipients.into_iter().collect(),
        crate::push::PushMessage {
            title: n.title.clone(),
            body: n.body.clone(),
            data,
            tag: None,
        },
    );
    Ok(())
}
