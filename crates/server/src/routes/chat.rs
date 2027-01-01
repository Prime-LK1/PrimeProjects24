//! Conversations and messages: the company-wide main chat, user-created group
//! chats, 1-to-1 direct chats with any user, and one chat per task.

use crate::{
    auth::{AuthUser, CurrentUser},
    db,
    error::{AppError, AppResult},
    routes::{files, tasks},
    state::AppState,
};
use axum::{
    extract::{Path, Query, State},
    routing::{delete, get, patch, post},
    Json, Router,
};
use prime_shared::*;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::collections::HashMap;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/conversations", get(list_conversations))
        .route("/api/conversations/group", post(create_group))
        .route("/api/conversations/direct", post(open_direct))
        .route(
            "/api/conversations/{id}",
            get(get_conversation).patch(rename_group),
        )
        .route("/api/conversations/{id}/members", post(add_members))
        .route(
            "/api/conversations/{id}/members/{user_id}",
            delete(remove_member),
        )
        .route("/api/conversations/{id}/read", post(mark_read))
        .route("/api/conversations/{id}/mute", post(set_mute))
        .route(
            "/api/conversations/{id}/messages",
            get(list_messages).post(send_message),
        )
        .route(
            "/api/messages/{id}",
            patch(edit_message).delete(delete_message),
        )
        .route("/api/messages/{id}/receipts", get(message_receipts))
        .route("/api/messages/{id}/reaction", axum::routing::put(react).delete(unreact))
        .route("/api/messages/{id}/forward", post(forward))
}

const MAX_MESSAGE_CHARS: usize = 10_000;

// ---------------------------------------------------------------- access

pub struct ConvAccess {
    pub kind: ConversationKind,
    pub is_member: bool,
    pub is_group_admin: bool,
}

/// Members can use a conversation. Task chats are also open to anyone who can
/// see the task (e.g. administrators). Everyone else gets "not found".
pub async fn conversation_access(
    st: &AppState,
    me: &AuthUser,
    conv_id: &str,
) -> AppResult<ConvAccess> {
    let row: Option<(String, Option<bool>)> = sqlx::query_as(
        "SELECT c.kind, m.is_admin FROM conversations c
           LEFT JOIN conversation_members m ON m.conversation_id = c.id AND m.user_id = ?
          WHERE c.id = ?",
    )
    .bind(&me.id)
    .bind(conv_id)
    .fetch_optional(&st.db)
    .await?;
    let (kind, member_admin) = row.ok_or(AppError::NotFound("Conversation"))?;
    let kind =
        ConversationKind::parse(&kind).ok_or_else(|| anyhow::anyhow!("bad conversation kind"))?;
    let access = ConvAccess {
        kind,
        is_member: member_admin.is_some(),
        is_group_admin: member_admin == Some(true),
    };

    if kind == ConversationKind::Task {
        // Task chats follow the task's own visibility rules (and vanish with deleted tasks).
        let task: Option<(String,)> =
            sqlx::query_as("SELECT id FROM tasks WHERE conversation_id = ? AND deleted_at IS NULL")
                .bind(conv_id)
                .fetch_optional(&st.db)
                .await?;
        match task {
            Some((task_id,)) if tasks::can_view_task(st, me, &task_id).await? => return Ok(access),
            _ => return Err(AppError::NotFound("Conversation")),
        }
    }
    if !access.is_member {
        return Err(AppError::NotFound("Conversation"));
    }
    Ok(access)
}

fn can_manage(me: &AuthUser, a: &ConvAccess) -> bool {
    a.kind == ConversationKind::Group && (a.is_group_admin || me.role.can_manage_users())
}

pub async fn member_ids(db: &SqlitePool, conv_id: &str) -> AppResult<Vec<String>> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT user_id FROM conversation_members WHERE conversation_id = ?")
            .bind(conv_id)
            .fetch_all(db)
            .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

// ---------------------------------------------------------------- messages: loading & broadcasting

#[derive(FromRow)]
struct MessageRow {
    id: String,
    conversation_id: String,
    sender_id: Option<String>,
    sender_name: Option<String>,
    kind: String,
    body: String,
    created_at: i64,
    edited_at: Option<i64>,
    deleted_at: Option<i64>,
    reply_to_id: Option<String>,
    forwarded: bool,
}

const MSG_SELECT: &str =
    "SELECT m.id, m.conversation_id, m.sender_id, u.full_name AS sender_name, m.kind, m.body,
       m.created_at, m.edited_at, m.deleted_at, m.reply_to_id, m.forwarded
  FROM messages m LEFT JOIN users u ON u.id = m.sender_id";

/// Short previews of the messages being replied to.
async fn reply_previews(db: &SqlitePool, ids: &[String]) -> AppResult<HashMap<String, ReplyPreview>> {
    let mut out = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let rows: Vec<(String, Option<String>, Option<String>, String, Option<i64>, Option<String>)> = sqlx::query_as(
        "SELECT m.id, m.sender_id, u.full_name, m.body, m.deleted_at,
                (SELECT a.original_name FROM attachments a WHERE a.message_id = m.id ORDER BY a.created_at LIMIT 1)
           FROM messages m LEFT JOIN users u ON u.id = m.sender_id
          WHERE m.id IN (SELECT value FROM json_each(?))",
    )
    .bind(serde_json::to_string(ids).map_err(anyhow::Error::from)?)
    .fetch_all(db)
    .await?;
    for (id, sender_id, sender_name, body, deleted_at, file) in rows {
        let deleted = deleted_at.is_some();
        let mut short: String = body.chars().take(160).collect();
        if body.chars().count() > 160 {
            // never cut a mention in half
            if let Some(cut) = short.rfind("@[").filter(|&p| !short[p..].contains(')')) {
                short.truncate(cut);
            }
            short.push('…');
        }
        out.insert(id.clone(), ReplyPreview {
            id,
            sender: sender_id.map(|id| UserRef { id, full_name: sender_name.unwrap_or_default() }),
            body: if deleted { String::new() } else { short },
            attachment: if deleted { None } else { file },
            deleted,
        });
    }
    Ok(out)
}

async fn to_dtos(db: &SqlitePool, rows: Vec<MessageRow>) -> AppResult<Vec<MessageDto>> {
    let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    let mut atts = files::for_messages(db, &ids).await?;
    let mut reacts = reactions_for(db, &ids).await?;
    let reply_ids: Vec<String> = rows.iter().filter_map(|r| r.reply_to_id.clone()).collect();
    let replies = reply_previews(db, &reply_ids).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let deleted = r.deleted_at.is_some();
            let reactions = if deleted { vec![] } else { reacts.remove(&r.id).unwrap_or_default() };
            MessageDto {
                attachments: if deleted {
                    vec![]
                } else {
                    atts.remove(&r.id).unwrap_or_default()
                },
                kind: match r.kind.as_str() {
                    "system" => MessageKind::System,
                    "file" => MessageKind::File,
                    _ => MessageKind::Text,
                },
                sender: r.sender_id.map(|id| UserRef {
                    id,
                    full_name: r.sender_name.unwrap_or_default(),
                }),
                body: if deleted { String::new() } else { r.body },
                id: r.id,
                conversation_id: r.conversation_id,
                created_at: r.created_at,
                edited_at: r.edited_at,
                reactions,
                reply_to: r.reply_to_id.as_ref().and_then(|id| replies.get(id).cloned()),
                forwarded: r.forwarded,
                deleted,
            }
        })
        .collect())
}

async fn reactions_for(db: &SqlitePool, message_ids: &[String]) -> AppResult<HashMap<String, Vec<ReactionDto>>> {
    let mut out: HashMap<String, Vec<ReactionDto>> = HashMap::new();
    if message_ids.is_empty() {
        return Ok(out);
    }
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT r.message_id, r.emoji, u.id, u.full_name FROM message_reactions r JOIN users u ON u.id = r.user_id
          WHERE r.message_id IN (SELECT value FROM json_each(?)) ORDER BY r.created_at, r.rowid",
    )
    .bind(serde_json::to_string(message_ids).map_err(anyhow::Error::from)?)
    .fetch_all(db)
    .await?;
    for (mid, emoji, id, full_name) in rows {
        out.entry(mid).or_default().push(ReactionDto { emoji, user: UserRef { id, full_name } });
    }
    Ok(out)
}

pub async fn message_by_id(db: &SqlitePool, id: &str) -> AppResult<MessageDto> {
    let rows: Vec<MessageRow> = sqlx::query_as(&format!("{MSG_SELECT} WHERE m.id = ?"))
        .bind(id)
        .fetch_all(db)
        .await?;
    to_dtos(db, rows)
        .await?
        .pop()
        .ok_or(AppError::NotFound("Message"))
}

/// Pushes new messages to every member's connected apps (with their mute flag).
pub async fn broadcast_new(st: &AppState, message_ids: &[String]) -> AppResult<()> {
    for id in message_ids {
        let message = message_by_id(&st.db, id).await?;
        let members: Vec<(String, bool)> = sqlx::query_as(
            "SELECT user_id, muted FROM conversation_members WHERE conversation_id = ?",
        )
        .bind(&message.conversation_id)
        .fetch_all(&st.db)
        .await?;
        let mut push_to = Vec::new();
        for (user_id, muted) in members {
            let sender = message.sender.as_ref().map(|s| s.id.as_str());
            if !muted && message.kind != MessageKind::System && sender != Some(user_id.as_str()) {
                push_to.push(user_id.clone());
            }
            st.hub.send_to_user(
                &user_id,
                &ServerEvent::MessageNew {
                    message: message.clone(),
                    muted,
                },
            );
        }
        // Phones without the app open get a push (one stacked notification per chat).
        if !push_to.is_empty() && st.push.is_some() {
            let (kind, name): (String, Option<String>) =
                sqlx::query_as("SELECT kind, name FROM conversations WHERE id = ?")
                    .bind(&message.conversation_id)
                    .fetch_one(&st.db)
                    .await?;
            let sender = message
                .sender
                .as_ref()
                .map(|s| s.full_name.clone())
                .unwrap_or_default();
            let title = match (kind.as_str(), name) {
                ("direct", _) | (_, None) => sender,
                (_, Some(n)) => format!("{sender} · {n}"),
            };
            let body = if message.body.is_empty() {
                format!(
                    "📎 {}",
                    message
                        .attachments
                        .iter()
                        .map(|a| a.file_name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            } else {
                plain_text(&message.body).chars().take(240).collect()
            };
            let data = std::collections::BTreeMap::from([
                ("kind".to_string(), "message".to_string()),
                (
                    "conversation_id".to_string(),
                    message.conversation_id.clone(),
                ),
            ]);
            crate::push::push_to_users(
                st,
                push_to,
                crate::push::PushMessage {
                    title,
                    body,
                    data,
                    tag: Some(message.conversation_id.clone()),
                },
            );
        }
    }
    Ok(())
}

pub(crate) async fn broadcast_updated(st: &AppState, message_id: &str) -> AppResult<()> {
    let message = message_by_id(&st.db, message_id).await?;
    let members = member_ids(&st.db, &message.conversation_id).await?;
    st.hub
        .send_to_users(&members, &ServerEvent::MessageUpdated { message });
    Ok(())
}

fn conversation_updated(st: &AppState, user_ids: &[String], conv_id: &str) {
    st.hub.send_to_users(
        user_ids,
        &ServerEvent::ConversationUpdated {
            conversation_id: conv_id.to_string(),
        },
    );
}

/// Inserts a system message (e.g. "Anu added Kasun") inside a transaction; returns its id.
pub async fn insert_system_message(
    conn: &mut SqliteConnection,
    conv_id: &str,
    body: &str,
) -> AppResult<String> {
    insert_message(conn, conv_id, None, "system", body).await
}

async fn insert_message(
    conn: &mut SqliteConnection,
    conv_id: &str,
    sender: Option<&str>,
    kind: &str,
    body: &str,
) -> AppResult<String> {
    insert_message_reply(conn, conv_id, sender, kind, body, None, false).await
}

async fn insert_message_reply(
    conn: &mut SqliteConnection,
    conv_id: &str,
    sender: Option<&str>,
    kind: &str,
    body: &str,
    reply_to: Option<&str>,
    forwarded: bool,
) -> AppResult<String> {
    let id = db::new_id();
    sqlx::query("INSERT INTO messages (id, conversation_id, sender_id, kind, body, created_at, reply_to_id, forwarded) VALUES (?,?,?,?,?,?,?,?)")
        .bind(&id)
        .bind(conv_id)
        .bind(sender)
        .bind(kind)
        .bind(body)
        .bind(db::now_ms())
        .bind(reply_to)
        .bind(forwarded)
        .execute(conn)
        .await?;
    Ok(id)
}

/// Posts uploaded files as a message from `me`, inside the caller's transaction
/// (files chosen while creating a task). Returns the message id.
pub async fn insert_files_message(
    conn: &mut SqliteConnection,
    me: &AuthUser,
    conv_id: &str,
    attachment_ids: &[String],
    task_id: &str,
) -> AppResult<String> {
    let id = insert_message(conn, conv_id, Some(&me.id), "file", "").await?;
    files::claim(conn, me, attachment_ids, &id, Some(task_id)).await?;
    Ok(id)
}

/// Creates a message from `me` with optional attachments (used by chats and task attachments).
pub async fn create_user_message(
    st: &AppState,
    me: &AuthUser,
    conv_id: &str,
    body: &str,
    attachment_ids: &[String],
    task_id: Option<&str>,
    reply_to: Option<&str>,
) -> AppResult<MessageDto> {
    create_message_full(st, me, conv_id, body, attachment_ids, task_id, reply_to, false).await
}

#[allow(clippy::too_many_arguments)]
async fn create_message_full(
    st: &AppState,
    me: &AuthUser,
    conv_id: &str,
    body: &str,
    attachment_ids: &[String],
    task_id: Option<&str>,
    reply_to: Option<&str>,
    forwarded: bool,
) -> AppResult<MessageDto> {
    let body = body.trim();
    if let Some(r) = reply_to {
        let ok: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM messages WHERE id = ? AND conversation_id = ? AND kind != 'system'")
            .bind(r)
            .bind(conv_id)
            .fetch_optional(&st.db)
            .await?;
        if ok.is_none() {
            return Err(AppError::bad("The message you're replying to isn't in this chat"));
        }
    }
    if body.chars().count() > MAX_MESSAGE_CHARS {
        return Err(AppError::bad("Message is too long (max 10,000 characters)"));
    }
    if body.is_empty() && attachment_ids.is_empty() {
        return Err(AppError::bad("Message is empty"));
    }
    let kind = if body.is_empty() { "file" } else { "text" };
    let mut tx = st.db.begin().await?;
    let id = insert_message_reply(&mut tx, conv_id, Some(&me.id), kind, body, reply_to, forwarded).await?;
    files::claim(&mut tx, me, attachment_ids, &id, task_id).await?;
    // Your own message marks the conversation as read for you.
    record_read(&mut tx, conv_id, &me.id, db::now_ms()).await?;
    tx.commit().await?;
    broadcast_new(st, std::slice::from_ref(&id)).await?;
    notify_mentions(st, me, conv_id, body, &[]).await?;
    message_by_id(&st.db, &id).await
}

/// "X mentioned you": for people newly mentioned in `body` who are in the chat (not the sender).
async fn notify_mentions(st: &AppState, me: &AuthUser, conv_id: &str, body: &str, already: &[String]) -> AppResult<()> {
    let ids: Vec<String> = mention_ids(body).into_iter().filter(|id| !already.contains(id) && id != &me.id).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let members = member_ids(&st.db, conv_id).await?;
    let targets: Vec<String> = ids.into_iter().filter(|id| members.contains(id)).collect();
    if targets.is_empty() {
        return Ok(());
    }
    let (kind, name, task_id): (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT c.kind, c.name, (SELECT t.id FROM tasks t WHERE t.conversation_id = c.id) FROM conversations c WHERE c.id = ?",
    )
    .bind(conv_id)
    .fetch_one(&st.db)
    .await?;
    let place = match (kind.as_str(), name) {
        ("direct", _) | (_, None) => "a chat".to_string(),
        ("task", Some(n)) => format!("the task \"{n}\""),
        (_, Some(n)) => n,
    };
    let mut data = std::collections::BTreeMap::from([("conversation_id".to_string(), conv_id.to_string())]);
    if let Some(t) = task_id {
        data.insert("task_id".into(), t);
    }
    crate::notify::notify_users(
        st,
        targets,
        Some(&me.id),
        &crate::notify::Notification {
            kind: "mention",
            title: format!("{} mentioned you in {place}", me.full_name),
            body: plain_text(body).chars().take(200).collect(),
            data,
        },
    )
    .await?;
    Ok(())
}

// ---------------------------------------------------------------- conversations: list & detail

#[derive(FromRow)]
struct ConvRow {
    id: String,
    kind: String,
    name: Option<String>,
    created_at: i64,
    is_member: bool,
    muted: bool,
    member_count: i64,
    unread_count: i64,
    last_message_id: Option<String>,
    last_at: Option<i64>,
    task_id: Option<String>,
}

/// Summaries of the conversations `me` belongs to, or of one conversation (`only`).
async fn summaries(
    st: &AppState,
    me: &AuthUser,
    only: Option<&str>,
) -> AppResult<Vec<ConversationSummary>> {
    let rows: Vec<ConvRow> = sqlx::query_as(
        "SELECT c.id, c.kind, c.name, c.created_at,
                m.user_id IS NOT NULL AS is_member,
                COALESCE(m.muted, 0) AS muted,
                (SELECT COUNT(*) FROM conversation_members x WHERE x.conversation_id = c.id) AS member_count,
                CASE WHEN m.user_id IS NULL THEN 0 ELSE
                  (SELECT COUNT(*) FROM messages x WHERE x.conversation_id = c.id AND x.created_at > m.last_read_at
                      AND x.deleted_at IS NULL AND x.sender_id IS NOT NULL AND x.sender_id != ?1) END AS unread_count,
                (SELECT x.id FROM messages x WHERE x.conversation_id = c.id ORDER BY x.created_at DESC, x.rowid DESC LIMIT 1) AS last_message_id,
                (SELECT MAX(x.created_at) FROM messages x WHERE x.conversation_id = c.id) AS last_at,
                t.id AS task_id
           FROM conversations c
           LEFT JOIN conversation_members m ON m.conversation_id = c.id AND m.user_id = ?1
           LEFT JOIN tasks t ON t.conversation_id = c.id
          WHERE ((?2 IS NULL AND m.user_id IS NOT NULL) OR c.id = ?2)
            AND (c.kind != 'task' OR t.deleted_at IS NULL)
          ORDER BY COALESCE(last_at, c.created_at) DESC",
    )
    .bind(&me.id)
    .bind(only)
    .fetch_all(&st.db)
    .await?;

    // Last messages and the "other person" of direct chats, in two queries.
    let last_ids: Vec<String> = rows
        .iter()
        .filter_map(|r| r.last_message_id.clone())
        .collect();
    let mut last: HashMap<String, MessageDto> = if last_ids.is_empty() {
        HashMap::new()
    } else {
        let msgs: Vec<MessageRow> = sqlx::query_as(&format!(
            "{MSG_SELECT} WHERE m.id IN (SELECT value FROM json_each(?))"
        ))
        .bind(serde_json::to_string(&last_ids).map_err(anyhow::Error::from)?)
        .fetch_all(&st.db)
        .await?;
        to_dtos(&st.db, msgs)
            .await?
            .into_iter()
            .map(|m| (m.id.clone(), m))
            .collect()
    };
    let direct_ids: Vec<&String> = rows
        .iter()
        .filter(|r| r.kind == "direct")
        .map(|r| &r.id)
        .collect();
    let others: HashMap<String, UserRef> = if direct_ids.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_as::<_, (String, String, String)>(
            "SELECT cm.conversation_id, u.id, u.full_name FROM conversation_members cm JOIN users u ON u.id = cm.user_id
              WHERE cm.conversation_id IN (SELECT value FROM json_each(?)) AND cm.user_id != ?",
        )
        .bind(serde_json::to_string(&direct_ids).map_err(anyhow::Error::from)?)
        .bind(&me.id)
        .fetch_all(&st.db)
        .await?
        .into_iter()
        .map(|(c, id, full_name)| (c, UserRef { id, full_name }))
        .collect()
    };

    Ok(rows
        .into_iter()
        .map(|r| {
            let kind = ConversationKind::parse(&r.kind).unwrap_or(ConversationKind::Group);
            let other_user = others.get(&r.id).cloned();
            ConversationSummary {
                name: match kind {
                    ConversationKind::Direct => other_user
                        .as_ref()
                        .map(|u| u.full_name.clone())
                        .unwrap_or_else(|| "Direct chat".into()),
                    _ => r.name.clone().unwrap_or_default(),
                },
                last_message: r.last_message_id.as_ref().and_then(|id| last.remove(id)),
                last_activity_at: r.last_at.unwrap_or(r.created_at),
                id: r.id,
                kind,
                other_user,
                task_id: r.task_id,
                unread_count: r.unread_count,
                muted: r.muted,
                is_member: r.is_member,
                member_count: r.member_count,
            }
        })
        .collect())
}

async fn list_conversations(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<ConversationSummary>>> {
    Ok(Json(summaries(&st, &me, None).await?))
}

async fn detail(st: &AppState, me: &AuthUser, conv_id: &str) -> AppResult<ConversationDetail> {
    let a = conversation_access(st, me, conv_id).await?;
    let summary = summaries(st, me, Some(conv_id))
        .await?
        .pop()
        .ok_or(AppError::NotFound("Conversation"))?;
    let members: Vec<(String, String, bool, i64, i64)> = sqlx::query_as(
        "SELECT u.id, u.full_name, m.is_admin, m.last_read_at, m.joined_at FROM conversation_members m JOIN users u ON u.id = m.user_id
          WHERE m.conversation_id = ? ORDER BY m.is_admin DESC, u.full_name COLLATE NOCASE",
    )
    .bind(conv_id)
    .fetch_all(&st.db)
    .await?;
    Ok(ConversationDetail {
        summary,
        members: members
            .into_iter()
            .map(
                |(id, full_name, is_admin, last_read_at, joined_at)| MemberDto {
                    user: UserRef { id, full_name },
                    is_admin,
                    last_read_at,
                    joined_at,
                },
            )
            .collect(),
        can_manage: can_manage(me, &a),
    })
}

async fn get_conversation(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<ConversationDetail>> {
    Ok(Json(detail(&st, &me, &id).await?))
}

// ---------------------------------------------------------------- groups & direct chats

fn clean_group_name(n: &str) -> AppResult<String> {
    let n = n.trim();
    if n.is_empty() || n.chars().count() > 100 {
        return Err(AppError::bad("Group name must be 1–100 characters"));
    }
    Ok(n.to_string())
}

async fn names(db: &SqlitePool, ids: &[String]) -> AppResult<String> {
    Ok(tasks::user_refs(db, ids)
        .await?
        .into_iter()
        .map(|u| u.full_name)
        .collect::<Vec<_>>()
        .join(", "))
}

async fn create_group(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<CreateGroupRequest>,
) -> AppResult<Json<ConversationDetail>> {
    let name = clean_group_name(&req.name)?;
    let mut members = tasks::validate_users(&st.db, &req.member_ids, "members").await?;
    members.retain(|m| *m != me.id);
    if members.is_empty() {
        return Err(AppError::bad("Add at least one other member"));
    }
    let id = db::new_id();
    let now = db::now_ms();
    let mut tx = st.db.begin().await?;
    sqlx::query("INSERT INTO conversations (id, kind, name, created_by, created_at) VALUES (?, 'group', ?, ?, ?)")
        .bind(&id).bind(&name).bind(&me.id).bind(now)
        .execute(&mut *tx).await?;
    sqlx::query("INSERT INTO conversation_members (conversation_id, user_id, is_admin, joined_at, last_read_at) VALUES (?,?,1,?,?)")
        .bind(&id).bind(&me.id).bind(now).bind(now)
        .execute(&mut *tx).await?;
    for m in &members {
        sqlx::query(
            "INSERT INTO conversation_members (conversation_id, user_id, joined_at) VALUES (?,?,?)",
        )
        .bind(&id)
        .bind(m)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    let msg = insert_system_message(
        &mut tx,
        &id,
        &format!("{} created the group \"{name}\"", me.full_name),
    )
    .await?;
    tx.commit().await?;

    let mut everyone = members.clone();
    everyone.push(me.id.clone());
    conversation_updated(&st, &everyone, &id);
    broadcast_new(&st, &[msg]).await?;
    Ok(Json(detail(&st, &me, &id).await?))
}

/// Opens (or creates) the 1-to-1 chat with another user.
async fn open_direct(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<OpenDirectRequest>,
) -> AppResult<Json<ConversationDetail>> {
    if req.user_id == me.id {
        return Err(AppError::bad("You cannot start a chat with yourself"));
    }
    let key = if me.id < req.user_id {
        format!("{}:{}", me.id, req.user_id)
    } else {
        format!("{}:{}", req.user_id, me.id)
    };
    let existing: Option<(String,)> =
        sqlx::query_as("SELECT id FROM conversations WHERE direct_key = ?")
            .bind(&key)
            .fetch_optional(&st.db)
            .await?;
    if let Some((id,)) = existing {
        return Ok(Json(detail(&st, &me, &id).await?));
    }
    tasks::validate_users(&st.db, std::slice::from_ref(&req.user_id), "users").await?;
    let id = db::new_id();
    let now = db::now_ms();
    let mut tx = st.db.begin().await?;
    let res = sqlx::query("INSERT OR IGNORE INTO conversations (id, kind, direct_key, created_by, created_at) VALUES (?, 'direct', ?, ?, ?)")
        .bind(&id).bind(&key).bind(&me.id).bind(now)
        .execute(&mut *tx).await?;
    if res.rows_affected() == 1 {
        for u in [&me.id, &req.user_id] {
            sqlx::query("INSERT INTO conversation_members (conversation_id, user_id, joined_at) VALUES (?,?,?)")
                .bind(&id).bind(u).bind(now)
                .execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    // Another request may have created it at the same moment.
    let (id,): (String,) = sqlx::query_as("SELECT id FROM conversations WHERE direct_key = ?")
        .bind(&key)
        .fetch_one(&st.db)
        .await?;
    Ok(Json(detail(&st, &me, &id).await?))
}

async fn rename_group(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<RenameRequest>,
) -> AppResult<Json<ConversationDetail>> {
    let a = conversation_access(&st, &me, &id).await?;
    if !can_manage(&me, &a) {
        return Err(AppError::forbidden(
            "Only group admins can rename the group",
        ));
    }
    let name = clean_group_name(&req.name)?;
    let mut tx = st.db.begin().await?;
    sqlx::query("UPDATE conversations SET name = ? WHERE id = ?")
        .bind(&name)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    let msg = insert_system_message(
        &mut tx,
        &id,
        &format!("{} renamed the group to \"{name}\"", me.full_name),
    )
    .await?;
    tx.commit().await?;
    conversation_updated(&st, &member_ids(&st.db, &id).await?, &id);
    broadcast_new(&st, &[msg]).await?;
    Ok(Json(detail(&st, &me, &id).await?))
}

async fn add_members(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<SetUsersRequest>,
) -> AppResult<Json<ConversationDetail>> {
    let a = conversation_access(&st, &me, &id).await?;
    if !can_manage(&me, &a) {
        return Err(AppError::forbidden("Only group admins can add members"));
    }
    let current = member_ids(&st.db, &id).await?;
    let added: Vec<String> = tasks::validate_users(&st.db, &req.user_ids, "members")
        .await?
        .into_iter()
        .filter(|u| !current.contains(u))
        .collect();
    if added.is_empty() {
        return Ok(Json(detail(&st, &me, &id).await?));
    }
    let now = db::now_ms();
    let mut tx = st.db.begin().await?;
    for u in &added {
        sqlx::query(
            "INSERT INTO conversation_members (conversation_id, user_id, joined_at) VALUES (?,?,?)",
        )
        .bind(&id)
        .bind(u)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    let msg = insert_system_message(
        &mut tx,
        &id,
        &format!("{} added {}", me.full_name, names(&st.db, &added).await?),
    )
    .await?;
    tx.commit().await?;
    conversation_updated(&st, &member_ids(&st.db, &id).await?, &id);
    broadcast_new(&st, &[msg]).await?;
    Ok(Json(detail(&st, &me, &id).await?))
}

/// Group admins remove members; anyone can remove themselves (leave).
async fn remove_member(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, user_id)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let a = conversation_access(&st, &me, &id).await?;
    if a.kind != ConversationKind::Group {
        return Err(AppError::bad(
            "Members can only be removed from group chats",
        ));
    }
    let leaving = user_id == me.id;
    if !leaving && !can_manage(&me, &a) {
        return Err(AppError::forbidden("Only group admins can remove members"));
    }
    let mut tx = st.db.begin().await?;
    let res =
        sqlx::query("DELETE FROM conversation_members WHERE conversation_id = ? AND user_id = ?")
            .bind(&id)
            .bind(&user_id)
            .execute(&mut *tx)
            .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Member"));
    }
    // A group always keeps at least one admin: promote the longest-standing member.
    sqlx::query(
        "UPDATE conversation_members SET is_admin = 1 WHERE conversation_id = ?1
            AND NOT EXISTS (SELECT 1 FROM conversation_members WHERE conversation_id = ?1 AND is_admin = 1)
            AND user_id = (SELECT user_id FROM conversation_members WHERE conversation_id = ?1 ORDER BY joined_at, rowid LIMIT 1)",
    )
    .bind(&id)
    .execute(&mut *tx)
    .await?;
    let text = if leaving {
        format!("{} left the group", me.full_name)
    } else {
        format!(
            "{} removed {}",
            me.full_name,
            names(&st.db, std::slice::from_ref(&user_id)).await?
        )
    };
    let msg = insert_system_message(&mut tx, &id, &text).await?;
    tx.commit().await?;
    st.hub.send_to_user(
        &user_id,
        &ServerEvent::ConversationRemoved {
            conversation_id: id.clone(),
        },
    );
    conversation_updated(&st, &member_ids(&st.db, &id).await?, &id);
    broadcast_new(&st, &[msg]).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn mark_read(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let a = conversation_access(&st, &me, &id).await?;
    if !a.is_member {
        return Ok(Json(json!({ "ok": true })));
    }
    let now = db::now_ms();
    let mut conn = st.db.acquire().await?;
    record_read(&mut conn, &id, &me.id, now).await?;
    drop(conn);
    st.hub.send_to_users(
        &member_ids(&st.db, &id).await?,
        &ServerEvent::Read {
            conversation_id: id.clone(),
            user_id: me.id.clone(),
            last_read_at: now,
        },
    );
    Ok(Json(json!({ "ok": true })))
}

async fn set_mute(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<MuteRequest>,
) -> AppResult<Json<Value>> {
    let res = sqlx::query(
        "UPDATE conversation_members SET muted = ? WHERE conversation_id = ? AND user_id = ?",
    )
    .bind(req.muted)
    .bind(&id)
    .bind(&me.id)
    .execute(&st.db)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Conversation"));
    }
    Ok(Json(json!({ "ok": true, "muted": req.muted })))
}

// ---------------------------------------------------------------- messages: endpoints

#[derive(Deserialize)]
struct MessagesQuery {
    /// Load messages older than this timestamp (scrolling up).
    before: Option<i64>,
    limit: Option<i64>,
}

/// Returns a page of messages, oldest first.
async fn list_messages(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Query(q): Query<MessagesQuery>,
) -> AppResult<Json<Vec<MessageDto>>> {
    conversation_access(&st, &me, &id).await?;
    let mut rows: Vec<MessageRow> = sqlx::query_as(&format!(
        "{MSG_SELECT} WHERE m.conversation_id = ? AND m.created_at < ? ORDER BY m.created_at DESC, m.rowid DESC LIMIT ?"
    ))
    .bind(&id)
    .bind(q.before.unwrap_or(i64::MAX))
    .bind(q.limit.unwrap_or(50).clamp(1, 200))
    .fetch_all(&st.db)
    .await?;
    rows.reverse();
    Ok(Json(to_dtos(&st.db, rows).await?))
}

async fn send_message(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<SendMessageRequest>,
) -> AppResult<Json<MessageDto>> {
    conversation_access(&st, &me, &id).await?;
    Ok(Json(
        create_user_message(&st, &me, &id, &req.body, &req.attachment_ids, None, req.reply_to_id.as_deref()).await?,
    ))
}

async fn own_message(st: &AppState, me: &AuthUser, id: &str) -> AppResult<MessageDto> {
    let m = message_by_id(&st.db, id).await?;
    conversation_access(st, me, &m.conversation_id).await?;
    Ok(m)
}

async fn edit_message(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<EditMessageRequest>,
) -> AppResult<Json<MessageDto>> {
    let m = own_message(&st, &me, &id).await?;
    if m.sender.as_ref().map(|s| &s.id) != Some(&me.id) || m.deleted {
        return Err(AppError::forbidden("You can only edit your own messages"));
    }
    let body = req.body.trim();
    if body.chars().count() > MAX_MESSAGE_CHARS {
        return Err(AppError::bad("Message is too long (max 10,000 characters)"));
    }
    if body.is_empty() && m.attachments.is_empty() {
        return Err(AppError::bad("Message is empty — delete it instead"));
    }
    sqlx::query("UPDATE messages SET body = ?, kind = ?, edited_at = ? WHERE id = ?")
        .bind(body)
        .bind(if body.is_empty() { "file" } else { "text" })
        .bind(db::now_ms())
        .bind(&id)
        .execute(&st.db)
        .await?;
    broadcast_updated(&st, &id).await?;
    // people added as mentions by the edit are told too
    notify_mentions(&st, &me, &m.conversation_id, body, &mention_ids(&m.body)).await?;
    Ok(Json(message_by_id(&st.db, &id).await?))
}

/// Sender or an administrator can delete; its files are removed from the server too.
async fn delete_message(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let m = own_message(&st, &me, &id).await?;
    let is_sender = m.sender.as_ref().map(|s| &s.id) == Some(&me.id);
    if m.kind == MessageKind::System || !(is_sender || me.role.can_manage_users()) {
        return Err(AppError::forbidden("You can only delete your own messages"));
    }
    sqlx::query("UPDATE messages SET deleted_at = ?, body = '' WHERE id = ?")
        .bind(db::now_ms())
        .bind(&id)
        .execute(&st.db)
        .await?;
    for a in &m.attachments {
        let row = files::find_attachment(&st.db, &a.id).await?;
        files::remove_file(&st, &row).await?;
    }
    db::audit(&st.db, Some(&me.id), "message.delete", Some(&id), None).await?;
    broadcast_updated(&st, &id).await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- read receipts

/// Marks a conversation read for `user_id` at `now`. When there were unseen messages
/// from others, a receipt row is stored so we know when each message was first seen.
async fn record_read(
    conn: &mut SqliteConnection,
    conv_id: &str,
    user_id: &str,
    now: i64,
) -> AppResult<()> {
    let (unseen,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM messages x JOIN conversation_members m ON m.conversation_id = x.conversation_id AND m.user_id = ?2
          WHERE x.conversation_id = ?1 AND x.created_at > m.last_read_at AND x.sender_id IS NOT NULL AND x.sender_id != ?2",
    )
    .bind(conv_id)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?;
    if unseen > 0 {
        sqlx::query("INSERT INTO read_receipts (conversation_id, user_id, read_at) VALUES (?,?,?)")
            .bind(conv_id)
            .bind(user_id)
            .bind(now)
            .execute(&mut *conn)
            .await?;
    }
    sqlx::query("UPDATE conversation_members SET last_read_at = MAX(last_read_at, ?) WHERE conversation_id = ? AND user_id = ?")
        .bind(now)
        .bind(conv_id)
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Who has seen a message (and when), and who hasn't yet. For the sender and administrators.
/// Forwards a message (text + copies of its files) to other chats I can write in. Mentions become
/// plain "@Name" so nobody is notified again; the copies are labelled "Forwarded".
async fn forward(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<ForwardRequest>,
) -> AppResult<Json<serde_json::Value>> {
    let m = own_message(&st, &me, &id).await?;
    if m.kind == MessageKind::System || m.deleted {
        return Err(AppError::bad("This message can't be forwarded"));
    }
    let mut targets: Vec<String> = Vec::new();
    for c in req.conversation_ids {
        if !targets.contains(&c) {
            targets.push(c);
        }
    }
    if targets.is_empty() || targets.len() > 20 {
        return Err(AppError::bad("Choose 1–20 chats"));
    }
    // check every destination first, so nothing is sent if one is not allowed
    for c in &targets {
        conversation_access(&st, &me, c).await?;
    }
    let body = plain_text(&m.body);
    let mut sent = Vec::new();
    for c in &targets {
        let mut files = Vec::new();
        for a in m.attachments.iter().filter(|a| !a.expired) {
            files.push(files::duplicate(&st, &me, &a.id).await?);
        }
        if body.trim().is_empty() && files.is_empty() {
            return Err(AppError::Gone("The files in this message have expired".into()));
        }
        sent.push(create_message_full(&st, &me, c, &body, &files, None, None, true).await?.id);
    }
    Ok(Json(serde_json::json!({ "forwarded": sent.len(), "message_ids": sent })))
}

/// Sets (or replaces) my reaction on a message.
async fn react(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<ReactRequest>,
) -> AppResult<Json<MessageDto>> {
    let m = own_message(&st, &me, &id).await?;
    if m.kind == MessageKind::System || m.deleted {
        return Err(AppError::bad("You can't react to this message"));
    }
    let emoji = req.emoji.trim();
    if !REACTION_EMOJIS.contains(&emoji) {
        return Err(AppError::bad("Unknown reaction"));
    }
    sqlx::query(
        "INSERT INTO message_reactions (message_id, user_id, emoji, created_at) VALUES (?,?,?,?)
         ON CONFLICT(message_id, user_id) DO UPDATE SET emoji = excluded.emoji, created_at = excluded.created_at",
    )
    .bind(&id)
    .bind(&me.id)
    .bind(emoji)
    .bind(db::now_ms())
    .execute(&st.db)
    .await?;
    broadcast_updated(&st, &id).await?;
    Ok(Json(message_by_id(&st.db, &id).await?))
}

/// Removes my reaction (only mine).
async fn unreact(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<MessageDto>> {
    own_message(&st, &me, &id).await?;
    sqlx::query("DELETE FROM message_reactions WHERE message_id = ? AND user_id = ?")
        .bind(&id)
        .bind(&me.id)
        .execute(&st.db)
        .await?;
    broadcast_updated(&st, &id).await?;
    Ok(Json(message_by_id(&st.db, &id).await?))
}

async fn message_receipts(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<MessageReceipts>> {
    let m = own_message(&st, &me, &id).await?;
    let sender = m.sender.as_ref().map(|s| s.id.clone());
    if sender.as_deref() != Some(me.id.as_str()) && !me.role.can_manage_users() {
        return Err(AppError::forbidden(
            "Only the sender can see who has read this message",
        ));
    }
    // Members who were in the chat when the message was sent (excluding the sender).
    let rows: Vec<(String, String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT u.id, u.full_name, m.last_read_at,
                (SELECT MIN(r.read_at) FROM read_receipts r
                  WHERE r.conversation_id = m.conversation_id AND r.user_id = m.user_id AND r.read_at >= ?2) AS first_seen
           FROM conversation_members m JOIN users u ON u.id = m.user_id
          WHERE m.conversation_id = ?1 AND m.joined_at <= ?2 AND (?3 IS NULL OR m.user_id != ?3)
          ORDER BY u.full_name COLLATE NOCASE",
    )
    .bind(&m.conversation_id)
    .bind(m.created_at)
    .bind(&sender)
    .fetch_all(&st.db)
    .await?;
    let mut seen = Vec::new();
    let mut not_seen = Vec::new();
    for (uid, full_name, last_read_at, first_seen) in rows {
        let user = UserRef { id: uid, full_name };
        if last_read_at >= m.created_at {
            seen.push(SeenBy {
                user,
                seen_at: first_seen.unwrap_or(last_read_at),
            });
        } else {
            not_seen.push(user);
        }
    }
    seen.sort_by_key(|s| s.seen_at);
    Ok(Json(MessageReceipts {
        message_id: id,
        seen,
        not_seen,
    }))
}
