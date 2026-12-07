use anyhow::{Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;
use std::str::FromStr;
use std::time::Duration;

pub async fn connect(database_url: &str) -> Result<SqlitePool> {
    let opts = SqliteConnectOptions::from_str(database_url)
        .context("invalid DATABASE_URL")?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(10));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(opts)
        .await
        .context("could not open database")?;
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("migration failed")?;
    Ok(pool)
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock before 1970")
        .as_millis() as i64
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub const MINUTE_MS: i64 = 60_000;
pub const HOUR_MS: i64 = 60 * MINUTE_MS;
pub const DAY_MS: i64 = 24 * HOUR_MS;

pub async fn audit(
    db: &SqlitePool,
    actor_id: Option<&str>,
    action: &str,
    target: Option<&str>,
    details: Option<&str>,
) -> Result<()> {
    sqlx::query("INSERT INTO audit_log (id, actor_id, action, target, details, created_at) VALUES (?,?,?,?,?,?)")
        .bind(new_id())
        .bind(actor_id)
        .bind(action)
        .bind(target)
        .bind(details)
        .bind(now_ms())
        .execute(db)
        .await?;
    Ok(())
}
