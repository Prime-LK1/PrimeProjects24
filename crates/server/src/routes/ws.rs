//! `GET /api/ws?token=<access_token>` — real-time events for the apps.

use crate::{auth::TokenUser, state::AppState};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::Response,
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use prime_shared::{ClientEvent, ServerEvent, UserRef};
use std::time::Duration;

pub fn routes() -> Router<AppState> {
    Router::new().route("/api/ws", get(upgrade))
}

#[derive(serde::Deserialize)]
struct WsQuery {
    /// "mobile" for the phone app (no push while it's connected), otherwise desktop.
    client: Option<String>,
}

async fn upgrade(
    State(st): State<AppState>,
    TokenUser(me): TokenUser,
    axum::extract::Query(q): axum::extract::Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let mobile = q.client.as_deref() == Some("mobile");
    ws.on_upgrade(move |socket| handle(st, me.id, me.full_name, mobile, socket))
}

async fn handle(st: AppState, user_id: String, full_name: String, mobile: bool, socket: WebSocket) {
    let (conn_id, mut rx, first) = st.hub.register(&user_id, mobile);
    if first {
        presence(&st, &user_id, true).await;
    }
    let (mut sink, mut stream) = socket.split();
    tracing::debug!("ws connected: {user_id} (#{conn_id})");

    let hello = serde_json::to_string(&ServerEvent::Hello {
        user_id: user_id.clone(),
    })
    .unwrap_or_default();
    let _ = sink.send(Message::Text(hello.into())).await;

    // Writer: forwards hub events and keeps the connection alive through proxies.
    let writer = tokio::spawn(async move {
        let mut ping = tokio::time::interval(Duration::from_secs(30));
        loop {
            tokio::select! {
                msg = rx.recv() => match msg {
                    Some(json) => if sink.send(Message::Text(json.into())).await.is_err() { break },
                    None => { let _ = sink.send(Message::Close(None)).await; break } // disconnected by the hub
                },
                _ = ping.tick() => if sink.send(Message::Ping(Vec::new().into())).await.is_err() { break },
            }
        }
    });

    // Reader: handles ping and typing events from the app.
    let me = UserRef {
        id: user_id.clone(),
        full_name,
    };
    while let Some(Ok(msg)) = stream.next().await {
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => break,
            _ => continue,
        };
        match serde_json::from_str::<ClientEvent>(&text) {
            Ok(ClientEvent::Ping) => st.hub.send_to_user(&user_id, &ServerEvent::Pong),
            Ok(ClientEvent::Typing { conversation_id }) => {
                if let Ok(members) = crate::routes::chat::member_ids(&st.db, &conversation_id).await
                {
                    if members.contains(&user_id) {
                        let others: Vec<String> =
                            members.into_iter().filter(|m| *m != user_id).collect();
                        st.hub.send_to_users(
                            &others,
                            &ServerEvent::Typing {
                                conversation_id,
                                user: me.clone(),
                            },
                        );
                    }
                }
            }
            Err(_) => {}
        }
        if writer.is_finished() {
            break;
        }
    }
    writer.abort();
    if st.hub.unregister(&user_id, conn_id) {
        presence(&st, &user_id, false).await;
    }
    tracing::debug!("ws disconnected: {user_id} (#{conn_id})");
}

/// Saves "last seen" and tells everyone this user came online / went offline.
async fn presence(st: &AppState, user_id: &str, online: bool) {
    let now = crate::db::now_ms();
    let _ = sqlx::query("UPDATE users SET last_seen_at = ? WHERE id = ?")
        .bind(now)
        .bind(user_id)
        .execute(&st.db)
        .await;
    st.hub.send_to_all(&ServerEvent::Presence {
        user_id: user_id.to_string(),
        online,
        last_seen_at: Some(now),
    });
}
