//! Background jobs: overdue tasks (every minute) and cleanup of uploads that
//! were never attached (hourly). Also: >20 MB file expiry warnings and deletion (hourly).

use crate::{
    routes::{files, tasks},
    state::AppState,
};
use std::time::Duration;

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let secs = std::env::var("SCHEDULER_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(60u64);
        let mut tick = tokio::time::interval(Duration::from_secs(secs.max(1)));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut runs: u64 = 0;
        // File clean-up runs every N ticks (default: hourly with the 1-minute tick).
        let file_every = std::env::var("FILE_JOB_EVERY_TICKS").ok().and_then(|v| v.parse().ok()).unwrap_or(60u64).max(1);
        loop {
            tick.tick().await;
            match tasks::mark_overdue_tasks(&state).await {
                Ok(0) => {}
                Ok(n) => tracing::info!("marked {n} task(s) overdue"),
                Err(e) => tracing::error!("overdue job failed: {e:#}"),
            }
            if runs % file_every == 0 {
                match files::process_expiring(&state).await {
                    Ok((0, 0)) => {}
                    Ok((w, d)) => tracing::info!("large files: {w} expiry warning(s) sent, {d} expired file(s) deleted"),
                    Err(e) => tracing::error!("file expiry job failed: {e:#}"),
                }
                match files::cleanup_orphans(&state).await {
                    Ok(0) => {}
                    Ok(n) => tracing::info!("removed {n} unattached upload(s)"),
                    Err(e) => tracing::error!("upload cleanup failed: {e:#}"),
                }
            }
            runs += 1;
        }
    });
}
