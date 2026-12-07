//! Creates in-app notifications. Phase 3 adds real-time delivery over
//! WebSocket (desktop) and Firebase Cloud Messaging push (mobile) here, so
//! every caller automatically gets desktop + mobile notifications.

use crate::db;
use sqlx::SqlitePool;
use std::collections::{BTreeMap, BTreeSet};

pub struct Notification<'a> {
    pub kind: &'a str,
    pub title: String,
    pub body: String,
    pub data: BTreeMap<String, String>,
}

/// Notify each user once (duplicates removed), skipping `exclude` (usually the actor).
pub async fn notify_users(
    db_pool: &SqlitePool,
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
    let mut tx = db_pool.begin().await?;
    for user_id in &recipients {
        sqlx::query("INSERT INTO notifications (id, user_id, kind, title, body, data, created_at) VALUES (?,?,?,?,?,?,?)")
            .bind(db::new_id())
            .bind(user_id)
            .bind(n.kind)
            .bind(&n.title)
            .bind(&n.body)
            .bind(&data)
            .bind(now)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    // TODO(phase 3): push to connected WebSocket clients and FCM device tokens.
    Ok(())
}
