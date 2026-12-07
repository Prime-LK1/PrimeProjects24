//! PrimeProjects24 server — REST API for the desktop and mobile apps.

mod auth;
mod config;
mod db;
mod error;
mod mailer;
mod notify;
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
    // A missing .env is fine (settings may come from the environment); a broken one is not.
    match dotenvy::dotenv() {
        Ok(_) => {}
        Err(e) if e.not_found() => {}
        Err(e) => anyhow::bail!("could not read .env: {e}. Values containing spaces must be in double quotes."),
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=warn,tower_http=info".into()),
        )
        .init();

    let config = config::Config::from_env()?;
    tokio::fs::create_dir_all(&config.data_dir)
        .await
        .context("cannot create DATA_DIR")?;
    let db = db::connect(&config.database_url).await?;
    let mailer = mailer::Mailer::new(&config)?;
    let state = AppState {
        db,
        config: Arc::new(config),
        mailer: Arc::new(mailer),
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
    axum::serve(listener, app)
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

    let (users,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(&st.db)
        .await?;
    if users == 0 {
        match &st.config.super_admin_email {
            Some(email) => {
                let created = routes::users::create_user_internal(
                    st,
                    None,
                    CreateUserRequest { email: email.clone(), full_name: st.config.super_admin_name.clone(), role: Role::SuperAdmin },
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
