//! "A new version is available": the GitHub build workflow reports each published app build
//! here (POST, protected by APP_RELEASE_TOKEN); the apps read it (GET, public) and compare it
//! with their own build number. Connected apps are told live (`app_update`).

use crate::{
    db,
    error::{AppError, AppResult},
    state::AppState,
};
use axum::{extract::State, http::HeaderMap, routing::get, Json, Router};
use prime_shared::ServerEvent;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/app-version", get(latest).post(publish))
}

#[derive(Serialize, Default)]
struct Latest {
    /// Build number (the GitHub run number); 0 = nothing published yet.
    build: i64,
    version: String,
    download_url: String,
    released_at: i64,
}

async fn latest(State(st): State<AppState>) -> AppResult<Json<Latest>> {
    let row: Option<(i64, String, String, i64)> =
        sqlx::query_as("SELECT build, version, download_url, released_at FROM app_release WHERE id = 1")
            .fetch_optional(&st.db)
            .await?;
    Ok(Json(match row {
        Some((build, version, download_url, released_at)) => Latest { build, version, download_url, released_at },
        None => Latest::default(),
    }))
}

#[derive(Deserialize)]
struct Publish {
    build: i64,
    version: String,
    download_url: String,
}

async fn publish(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<Publish>,
) -> AppResult<Json<Latest>> {
    let Some(expected) = st.config.app_release_token.as_deref() else {
        return Err(AppError::forbidden("Publishing app versions is not enabled: set APP_RELEASE_TOKEN on the server"));
    };
    let given = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    // Compare hashes so the check takes the same time whatever was sent.
    if Sha256::digest(given.as_bytes()) != Sha256::digest(expected.as_bytes()) {
        return Err(AppError::Unauthorized);
    }
    let version = req.version.trim();
    let url = req.download_url.trim();
    if req.build <= 0 || version.is_empty() || version.len() > 40 {
        return Err(AppError::bad("build must be > 0 and version 1–40 characters"));
    }
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.len() > 500 {
        return Err(AppError::bad("download_url must be an http(s) address"));
    }
    // Never go backwards (e.g. an older workflow run finishing late).
    sqlx::query(
        "INSERT INTO app_release (id, build, version, download_url, released_at) VALUES (1, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET build = excluded.build, version = excluded.version,
             download_url = excluded.download_url, released_at = excluded.released_at
         WHERE excluded.build > app_release.build",
    )
    .bind(req.build)
    .bind(version)
    .bind(url)
    .bind(db::now_ms())
    .execute(&st.db)
    .await?;
    let current = latest(State(st.clone())).await?.0;
    if current.build == req.build {
        tracing::info!("app version {} (build {}) published", current.version, current.build);
        st.hub.send_to_all(&ServerEvent::AppUpdate {
            build: current.build,
            version: current.version.clone(),
            download_url: current.download_url.clone(),
        });
    }
    Ok(Json(current))
}
