//! Sign-in attempt limits (in memory): after too many failed attempts for one
//! email address, or from one network address, further attempts are refused for
//! a while. Protects passwords against guessing.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::db;

/// Failures allowed per email address within the window.
pub const EMAIL_LIMIT: u32 = 5;
/// Failures allowed per network address within the window (shared offices: higher).
pub const IP_LIMIT: u32 = 30;
pub const WINDOW_MS: i64 = 15 * db::MINUTE_MS;
pub const LOCK_MS: i64 = 15 * db::MINUTE_MS;

#[derive(Default)]
struct Entry {
    failures: u32,
    window_start: i64,
    locked_until: i64,
}

#[derive(Default)]
pub struct Limiter {
    entries: Mutex<HashMap<String, Entry>>,
}

impl Limiter {
    /// Milliseconds until the key may try again (None = allowed now).
    pub fn locked_for(&self, key: &str) -> Option<i64> {
        let now = db::now_ms();
        let map = self.entries.lock().unwrap();
        map.get(key).filter(|e| e.locked_until > now).map(|e| e.locked_until - now)
    }

    /// Records a failure; locks the key when it reaches `limit` within the window.
    pub fn fail(&self, key: &str, limit: u32) {
        let now = db::now_ms();
        let mut map = self.entries.lock().unwrap();
        // Keep memory bounded: drop stale entries now and then.
        if map.len() > 10_000 {
            map.retain(|_, e| e.locked_until > now || now - e.window_start < WINDOW_MS);
        }
        let e = map.entry(key.to_string()).or_default();
        if now - e.window_start > WINDOW_MS {
            e.failures = 0;
            e.window_start = now;
        }
        e.failures += 1;
        if e.failures >= limit {
            e.locked_until = now + LOCK_MS;
            e.failures = 0;
            e.window_start = now;
        }
    }

    pub fn clear(&self, key: &str) {
        self.entries.lock().unwrap().remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locks_after_limit() {
        let l = Limiter::default();
        for _ in 0..4 {
            l.fail("a", 5);
        }
        assert!(l.locked_for("a").is_none());
        l.fail("a", 5);
        assert!(l.locked_for("a").unwrap() > 14 * 60_000);
        l.clear("a");
        assert!(l.locked_for("a").is_none());
    }
}
