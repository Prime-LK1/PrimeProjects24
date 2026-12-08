pub mod app_version;
pub mod auth;
pub mod avatars;
pub mod chat;
pub mod files;
pub mod notifications;
pub mod reports;
pub mod tasks;
pub mod users;
pub mod ws;

use crate::{auth::CurrentUser, state::AppState};
use axum::extract::State;
use axum::{routing::get, Json, Router};
use serde_json::json;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route(
            "/api/health",
            get(|| async { Json(json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") })) }),
        )
        .route("/api/config", get(client_config))
        .merge(auth::routes())
        .merge(users::routes())
        .merge(tasks::routes())
        .merge(notifications::routes())
        .merge(chat::routes())
        .merge(files::routes())
        .merge(ws::routes())
        .merge(reports::routes())
        .merge(app_version::routes())
        .merge(avatars::routes())
        .with_state(state)
}

/// Settings the apps need to adapt their screens.
async fn client_config(
    State(st): State<AppState>,
    CurrentUser(_me): CurrentUser,
) -> Json<serde_json::Value> {
    Json(json!({
        "members_can_create_tasks": st.config.members_can_create_tasks,
        "public_url": st.config.public_url,
        "report_min_role": st.config.report_min_role,
        "max_file_bytes": prime_shared::MAX_FILE_BYTES,
        "large_file_bytes": prime_shared::LARGE_FILE_BYTES,
        "large_file_keep_days": prime_shared::LARGE_FILE_KEEP_DAYS,
    }))
}
