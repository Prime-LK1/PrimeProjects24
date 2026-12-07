//! Background jobs. Phase 6 adds the >20 MB file expiry warnings and purge here.

use crate::{routes::tasks, state::AppState};
use std::time::Duration;

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let secs = std::env::var("SCHEDULER_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(60u64);
        let mut tick = tokio::time::interval(Duration::from_secs(secs.max(1)));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match tasks::mark_overdue_tasks(&state).await {
                Ok(0) => {}
                Ok(n) => tracing::info!("marked {n} task(s) overdue"),
                Err(e) => tracing::error!("overdue job failed: {e:#}"),
            }
        }
    });
}
