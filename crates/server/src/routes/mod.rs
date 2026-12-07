pub mod auth;
pub mod notifications;
pub mod tasks;
pub mod users;

use crate::state::AppState;
use axum::{routing::get, Json, Router};
use serde_json::json;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route(
            "/api/health",
            get(|| async { Json(json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") })) }),
        )
        .merge(auth::routes())
        .merge(users::routes())
        .merge(tasks::routes())
        .merge(notifications::routes())
        .with_state(state)
}
