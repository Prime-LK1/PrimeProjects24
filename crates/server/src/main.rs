//! PrimeProjects24 server — REST API for the desktop and mobile apps.

mod auth;
mod config;
mod db;
mod envfile;
mod error;
mod hub;
mod limiter;
mod mailer;
mod notify;
mod push;
mod routes;
mod scheduler;
mod state;

use anyhow::{Context, Result};
use prime_shared::{CreateUserRequest, Role};
use state::AppState;
use std::sync::Arc;
use tower_http::{cors::CorsLayer, trace::TraceLayer};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    // Settings may also come from real environment variables (e.g. Docker); those win.
    envfile::load(std::path::Path::new(".env")).context("could not read .env")?;
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=warn,tower_http=info".into()),
        )
        .init();

    let config = config::Config::from_env()?;
    routes::tasks::UTC_OFFSET_MIN.store(
        config.utc_offset_minutes,
        std::sync::atomic::Ordering::Relaxed,
    );
    tokio::fs::create_dir_all(&config.data_dir)
        .await
        .context("cannot create DATA_DIR")?;
    let db = db::connect(&config.database_url).await?;
    let mailer = mailer::Mailer::new(&config)?;
    let push = match &config.fcm_service_account_file {
        Some(path) => {
            let p = push::Push::from_file(path)?;
            tracing::info!("mobile push notifications enabled (Firebase)");
            Some(Arc::new(p))
        }
        None => {
            tracing::info!(
                "FCM_SERVICE_ACCOUNT_FILE not set: mobile push notifications are off (in-app only)"
            );
            None
        }
    };
    let state = AppState {
        db,
        config: Arc::new(config),
        mailer: Arc::new(mailer),
        hub: Arc::new(hub::Hub::default()),
        push,
        limiter: Arc::new(limiter::Limiter::default()),
    };

    bootstrap(&state).await?;
    scheduler::spawn(state.clone());

    let app = routes::router(state.clone())
        .layer(TraceLayer::new_for_http())
        .layer(CorsLayer::permissive());

    let listener = tokio::net::TcpListener::bind(&state.config.bind_addr)
        .await
        .with_context(|| format!("cannot listen on {}", state.config.bind_addr))?;
    tracing::info!(
        "PrimeProjects24 server listening on {}",
        state.config.bind_addr
    );
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>())
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

/// First start: create the company-wide main chat and the Super Admin account.
async fn bootstrap(st: &AppState) -> Result<()> {
    let (has_main,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM conversations WHERE kind = 'main'")
            .fetch_one(&st.db)
            .await?;
    if has_main == 0 {
        sqlx::query("INSERT INTO conversations (id, kind, name, created_at) VALUES (?, 'main', 'Prime — Main chat', ?)")
            .bind(db::new_id())
            .bind(db::now_ms())
            .execute(&st.db)
            .await?;
    }

    // Names saved with Docker's literal quotes ("Prime Admin") by earlier versions: drop them.
    sqlx::query(
        "UPDATE users SET full_name = substr(full_name, 2, length(full_name) - 2) \
         WHERE length(full_name) > 2 AND full_name LIKE '\"%\"'",
    )
    .execute(&st.db)
    .await?;

    let (users,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&st.db)
        .await?;
    if users == 0 {
        match &st.config.super_admin_email {
            Some(email) => {
                let created = routes::users::create_user_internal(
                    st,
                    None,
                    CreateUserRequest {
                        email: email.clone(),
                        full_name: st.config.super_admin_name.clone(),
                        role: Role::SuperAdmin,
                        can_create_tasks: None,
                        can_delete_tasks: None,
                    },
                )
                .await
                .map_err(|e| anyhow::anyhow!("could not create super admin: {e}"))?;
                tracing::info!(
                    "Created Super Admin {} — one-time password {}",
                    created.user.email,
                    if created.email_sent { "emailed" } else { "email FAILED (check SMTP settings)" }
                );
            }
            None => tracing::warn!("No users exist yet. Set SUPER_ADMIN_EMAIL and restart to create the first Super Admin."),
        }
    }
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async { tokio::signal::ctrl_c().await.ok() };
    #[cfg(unix)]
    let term = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("signal handler")
            .recv()
            .await
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<Option<()>>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("shutting down");
}
