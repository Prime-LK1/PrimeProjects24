use crate::{
    auth::CurrentUser,
    db,
    error::{AppError, AppResult},
    state::AppState,
};
use axum::{
    extract::{Path, Query, State},
    routing::{get, post},
    Json, Router,
};
use prime_shared::{NotificationDto, RegisterDeviceRequest};
use serde::Deserialize;
use serde_json::{json, Value};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/notifications", get(list))
        .route("/api/notifications/unread-count", get(unread_count))
        .route("/api/notifications/read-all", post(read_all))
        .route("/api/notifications/{id}/read", post(read_one))
        .route(
            "/api/devices",
            post(register_device).delete(unregister_device),
        )
}

#[derive(Deserialize)]
struct ListQuery {
    unread_only: Option<bool>,
    limit: Option<i64>,
    /// Return notifications older than this timestamp (for paging).
    before: Option<i64>,
}

async fn list(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Vec<NotificationDto>>> {
    type Row = (String, String, String, String, String, Option<i64>, i64);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, kind, title, body, data, read_at, created_at FROM notifications
         WHERE user_id = ? AND (? = 0 OR read_at IS NULL) AND created_at < ?
         ORDER BY created_at DESC LIMIT ?",
    )
    .bind(&me.id)
    .bind(q.unread_only.unwrap_or(false))
    .bind(q.before.unwrap_or(i64::MAX))
    .bind(q.limit.unwrap_or(50).clamp(1, 200))
    .fetch_all(&st.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(id, kind, title, body, data, read_at, created_at)| NotificationDto {
                    id,
                    kind,
                    title,
                    body,
                    data: serde_json::from_str(&data).unwrap_or_default(),
                    read_at,
                    created_at,
                },
            )
            .collect(),
    ))
}

async fn unread_count(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Value>> {
    let (n,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM notifications WHERE user_id = ? AND read_at IS NULL")
            .bind(&me.id)
            .fetch_one(&st.db)
            .await?;
    Ok(Json(json!({ "unread": n })))
}

async fn read_one(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let res = sqlx::query(
        "UPDATE notifications SET read_at = COALESCE(read_at, ?) WHERE id = ? AND user_id = ?",
    )
    .bind(db::now_ms())
    .bind(&id)
    .bind(&me.id)
    .execute(&st.db)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Notification"));
    }
    Ok(Json(json!({ "ok": true })))
}

async fn read_all(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Value>> {
    sqlx::query("UPDATE notifications SET read_at = ? WHERE user_id = ? AND read_at IS NULL")
        .bind(db::now_ms())
        .bind(&me.id)
        .execute(&st.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

/// Mobile apps register their Firebase push token after sign-in.
async fn register_device(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<RegisterDeviceRequest>,
) -> AppResult<Json<Value>> {
    if req.platform != "android" && req.platform != "ios" {
        return Err(AppError::bad("platform must be 'android' or 'ios'"));
    }
    let token = req.token.trim();
    if token.is_empty() || token.len() > 4096 {
        return Err(AppError::bad("Invalid device token"));
    }
    // A token belongs to one device; if someone else signs in on it, it moves to them.
    sqlx::query(
        "INSERT INTO device_push_tokens (id, user_id, platform, token, created_at) VALUES (?,?,?,?,?)
         ON CONFLICT(token) DO UPDATE SET user_id = excluded.user_id, platform = excluded.platform, created_at = excluded.created_at",
    )
    .bind(db::new_id())
    .bind(&me.id)
    .bind(&req.platform)
    .bind(token)
    .bind(db::now_ms())
    .execute(&st.db)
    .await?;
    Ok(Json(json!({ "ok": true })))
}

/// Called on sign-out so the phone stops receiving this user's notifications.
async fn unregister_device(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<RegisterDeviceRequest>,
) -> AppResult<Json<Value>> {
    sqlx::query("DELETE FROM device_push_tokens WHERE token = ? AND user_id = ?")
        .bind(req.token.trim())
        .bind(&me.id)
        .execute(&st.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}
