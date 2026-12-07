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
use prime_shared::NotificationDto;
use serde::Deserialize;
use serde_json::{json, Value};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/notifications", get(list))
        .route("/api/notifications/unread-count", get(unread_count))
        .route("/api/notifications/read-all", post(read_all))
        .route("/api/notifications/{id}/read", post(read_one))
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
