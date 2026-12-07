use crate::{config::Config, hub::Hub, mailer::Mailer};
use sqlx::SqlitePool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub config: Arc<Config>,
    pub mailer: Arc<Mailer>,
    pub hub: Arc<Hub>,
    /// Firebase push (None when FCM_SERVICE_ACCOUNT_FILE isn't set).
    pub push: Option<Arc<crate::push::Push>>,
    /// Failed sign-in attempt counters.
    pub limiter: Arc<crate::limiter::Limiter>,
}
