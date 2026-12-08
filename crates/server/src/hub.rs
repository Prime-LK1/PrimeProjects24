//! Registry of connected WebSocket clients, used to push real-time events.
//! A user may be connected from several devices at once (desktop + phone).

use prime_shared::ServerEvent;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

struct Conn {
    id: u64,
    tx: UnboundedSender<String>,
    /// Connected from the mobile app (which is then open on screen).
    mobile: bool,
}

#[derive(Default)]
pub struct Hub {
    conns: Mutex<HashMap<String, Vec<Conn>>>,
    next_id: AtomicU64,
}

impl Hub {
    /// Adds a connection; `first` is true when the user just came online.
    pub fn register(&self, user_id: &str, mobile: bool) -> (u64, UnboundedReceiver<String>, bool) {
        let (tx, rx) = unbounded_channel();
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut map = self.conns.lock().unwrap();
        let list = map.entry(user_id.to_string()).or_default();
        let first = list.is_empty();
        list.push(Conn { id, tx, mobile });
        (id, rx, first)
    }

    /// Removes a connection; returns true when it was the user's last one (now offline).
    pub fn unregister(&self, user_id: &str, conn_id: u64) -> bool {
        let mut map = self.conns.lock().unwrap();
        if let Some(list) = map.get_mut(user_id) {
            list.retain(|c| c.id != conn_id);
            if list.is_empty() {
                map.remove(user_id);
                return true;
            }
        }
        false
    }

    /// True while the user has the desktop or mobile app open and connected.
    pub fn is_online(&self, user_id: &str) -> bool {
        self.conns.lock().unwrap().get(user_id).is_some_and(|l| !l.is_empty())
    }

    /// Closes every connection of a user (e.g. after deactivation).
    pub fn disconnect_user(&self, user_id: &str) {
        self.conns.lock().unwrap().remove(user_id);
    }

    /// True while the user has the mobile app open (no push needed then).
    pub fn has_mobile(&self, user_id: &str) -> bool {
        self.conns
            .lock()
            .unwrap()
            .get(user_id)
            .is_some_and(|l| l.iter().any(|c| c.mobile))
    }

    pub fn send_to_user(&self, user_id: &str, event: &ServerEvent) {
        self.send_raw(std::iter::once(user_id), &to_json(event));
    }

    /// Sends to every connected user (e.g. the user list changed).
    pub fn send_to_all(&self, event: &ServerEvent) {
        let json = to_json(event);
        let map = self.conns.lock().unwrap();
        for list in map.values() {
            for c in list {
                let _ = c.tx.send(json.clone());
            }
        }
    }

    pub fn send_to_users<'a>(
        &self,
        user_ids: impl IntoIterator<Item = &'a String>,
        event: &ServerEvent,
    ) {
        let json = to_json(event);
        self.send_raw(user_ids.into_iter().map(String::as_str), &json);
    }

    fn send_raw<'a>(&self, user_ids: impl Iterator<Item = &'a str>, json: &str) {
        let map = self.conns.lock().unwrap();
        for uid in user_ids {
            if let Some(list) = map.get(uid) {
                for c in list {
                    let _ = c.tx.send(json.to_string());
                }
            }
        }
    }
}

fn to_json(event: &ServerEvent) -> String {
    serde_json::to_string(event).unwrap_or_else(|_| "{}".into())
}
