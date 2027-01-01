//! Tasks: creation, assignees, visibility users (watchers), status workflow
//! with mandatory overdue reason, status history and the overdue scheduler job.

use crate::{
    auth::{AuthUser, CurrentUser},
    db,
    error::{AppError, AppResult},
    notify::{notify_users, Notification},
    routes::{chat, files},
    state::AppState,
};
use axum::{
    extract::{Path, Query, State},
    routing::{delete, get, post, put},
    Json, Router,
};
use prime_shared::*;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/tasks", get(list_tasks).post(create_task))
        .route(
            "/api/tasks/{id}",
            get(get_task).patch(update_task).delete(delete_task),
        )
        .route("/api/tasks/{id}/assignees", put(set_assignees))
        .route("/api/tasks/{id}/watchers", put(set_watchers))
        .route("/api/tasks/{id}/status", post(change_status))
        .route("/api/tasks/{id}/checklist/{item_id}", post(tick_item))
        .route("/api/tasks/{id}/attachments", post(attach_files))
        .route(
            "/api/tasks/{id}/attachments/{attachment_id}",
            delete(remove_attachment),
        )
}

// ---------------------------------------------------------------- loading & access

#[derive(FromRow, Clone)]
struct TaskRow {
    id: String,
    title: String,
    description: String,
    priority: String,
    status: String,
    deadline: i64,
    created_by: String,
    conversation_id: String,
    created_at: i64,
    updated_at: i64,
    completed_at: Option<i64>,
    completed_by: Option<String>,
    overdue_reason: Option<String>,
}

impl TaskRow {
    fn status(&self) -> TaskStatus {
        TaskStatus::parse(&self.status).unwrap_or(TaskStatus::Pending)
    }
}

const TASK_COLS: &str =
    "id, title, description, priority, status, deadline, created_by, conversation_id, \
                         created_at, updated_at, completed_at, completed_by, overdue_reason";

async fn load_task(db: &SqlitePool, id: &str) -> AppResult<TaskRow> {
    sqlx::query_as::<_, TaskRow>(&format!(
        "SELECT {TASK_COLS} FROM tasks WHERE id = ? AND deleted_at IS NULL"
    ))
    .bind(id)
    .fetch_optional(db)
    .await?
    .ok_or(AppError::NotFound("Task"))
}

/// "X mentioned you in task …": people newly @mentioned in the description who are its
/// assignees or viewers (others can't open the task).
async fn notify_description_mentions(st: &AppState, me: &AuthUser, task_id: &str, title: &str, old: &str, new: &str) -> AppResult<()> {
    let before = mention_ids(old);
    let mut people = user_ids(&st.db, "task_assignees", task_id).await?;
    people.extend(user_ids(&st.db, "task_watchers", task_id).await?);
    let targets: Vec<String> = mention_ids(new)
        .into_iter()
        .filter(|id| !before.contains(id) && id != &me.id && people.contains(id))
        .collect();
    if targets.is_empty() {
        return Ok(());
    }
    notify_users(
        st,
        targets,
        Some(&me.id),
        &Notification {
            kind: "mention",
            title: format!("{} mentioned you in the task \"{title}\"", me.full_name),
            body: plain_text(new).chars().take(200).collect(),
            data: task_data(task_id),
        },
    )
    .await?;
    Ok(())
}

async fn user_ids(db: &SqlitePool, table: &str, task_id: &str) -> AppResult<Vec<String>> {
    // `table` is always one of two constants below, never user input.
    let rows: Vec<(String,)> =
        sqlx::query_as(&format!("SELECT user_id FROM {table} WHERE task_id = ?"))
            .bind(task_id)
            .fetch_all(db)
            .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

struct Access {
    task: TaskRow,
    assignees: Vec<String>,
    watchers: Vec<String>,
    can_view: bool,
    can_edit: bool,
    can_change_status: bool,
    /// Admins delete any task; others only tasks they created, if an admin gave them the right.
    can_delete: bool,
}

impl Access {
    /// Everyone involved: creator, assignees and visibility users.
    fn everyone(&self) -> Vec<String> {
        let mut v = vec![self.task.created_by.clone()];
        v.extend(self.assignees.iter().cloned());
        v.extend(self.watchers.iter().cloned());
        v
    }
}

async fn access(st: &AppState, me: &AuthUser, task_id: &str) -> AppResult<Access> {
    let task = load_task(&st.db, task_id).await?;
    let assignees = user_ids(&st.db, "task_assignees", task_id).await?;
    let watchers = user_ids(&st.db, "task_watchers", task_id).await?;
    let is_creator = task.created_by == me.id;
    let is_assignee = assignees.contains(&me.id);
    let is_watcher = watchers.contains(&me.id);
    let admin = me.role.sees_all_tasks();
    let a = Access {
        can_view: admin || is_creator || is_assignee || is_watcher,
        can_edit: admin || is_creator,
        can_change_status: admin || is_creator || is_assignee,
        can_delete: admin || (is_creator && me.can_delete_tasks),
        task,
        assignees,
        watchers,
    };
    if !a.can_view {
        // Don't reveal that the task exists.
        return Err(AppError::NotFound("Task"));
    }
    Ok(a)
}

pub(crate) async fn user_refs(db: &SqlitePool, ids: &[String]) -> AppResult<Vec<UserRef>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, full_name FROM users WHERE id IN (SELECT value FROM json_each(?)) ORDER BY full_name COLLATE NOCASE",
    )
    .bind(serde_json::to_string(ids).map_err(anyhow::Error::from)?)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, full_name)| UserRef { id, full_name })
        .collect())
}

/// True if `me` may see the task (creator, assignee, visibility user or admin).
pub async fn can_view_task(st: &AppState, me: &AuthUser, task_id: &str) -> AppResult<bool> {
    match access(st, me, task_id).await {
        Ok(_) => Ok(true),
        Err(AppError::NotFound(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

async fn user_ref(db: &SqlitePool, id: &str) -> AppResult<UserRef> {
    user_refs(db, &[id.to_string()])
        .await?
        .into_iter()
        .next()
        .ok_or(AppError::NotFound("User"))
}

async fn checklist(db: &SqlitePool, task_id: &str) -> AppResult<Vec<ChecklistItem>> {
    let rows: Vec<(String, String, Option<i64>, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT c.id, c.text, c.done_at, c.done_by, u.full_name FROM task_checklist c
           LEFT JOIN users u ON u.id = c.done_by WHERE c.task_id = ? ORDER BY c.position, c.rowid",
    )
    .bind(task_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, text, done_at, by, name)| ChecklistItem {
            id,
            text,
            done: done_at.is_some(),
            done_by: by.zip(name).map(|(id, full_name)| UserRef { id, full_name }),
            done_at,
        })
        .collect())
}

async fn build_detail(st: &AppState, me: &AuthUser, task_id: &str) -> AppResult<TaskDetail> {
    let a = access(st, me, task_id).await?;
    let t = &a.task;

    #[derive(FromRow)]
    struct H {
        id: String,
        from_status: Option<String>,
        to_status: String,
        changed_by: Option<String>,
        reason: Option<String>,
        created_at: i64,
    }
    let hist: Vec<H> = sqlx::query_as(
        "SELECT id, from_status, to_status, changed_by, reason, created_at FROM task_status_history WHERE task_id = ? ORDER BY created_at, rowid",
    )
    .bind(task_id)
    .fetch_all(&st.db)
    .await?;
    let actor_ids: Vec<String> = hist
        .iter()
        .filter_map(|h| h.changed_by.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let actors: HashMap<String, UserRef> = user_refs(&st.db, &actor_ids)
        .await?
        .into_iter()
        .map(|u| (u.id.clone(), u))
        .collect();
    let checklist = checklist(&st.db, task_id).await?;

    Ok(TaskDetail {
        summary: TaskSummary {
            id: t.id.clone(),
            title: t.title.clone(),
            priority: Priority::parse(&t.priority).unwrap_or(Priority::Normal),
            status: t.status(),
            deadline: t.deadline,
            created_by: user_ref(&st.db, &t.created_by).await?,
            created_at: t.created_at,
            updated_at: t.updated_at,
            completed_at: t.completed_at,
            assignees: user_refs(&st.db, &a.assignees).await?,
            watcher_count: a.watchers.len() as i64,
            checklist_done: checklist.iter().filter(|c| c.done).count() as i64,
            checklist_total: checklist.len() as i64,
        },
        description: t.description.clone(),
        watchers: user_refs(&st.db, &a.watchers).await?,
        completed_by: match &t.completed_by {
            Some(id) => Some(user_ref(&st.db, id).await?),
            None => None,
        },
        overdue_reason: t.overdue_reason.clone(),
        conversation_id: t.conversation_id.clone(),
        checklist,
        attachments: files::for_task(&st.db, task_id).await?,
        history: hist
            .into_iter()
            .map(|h| StatusChange {
                id: h.id,
                from_status: h.from_status.as_deref().and_then(TaskStatus::parse),
                to_status: TaskStatus::parse(&h.to_status).unwrap_or(TaskStatus::Pending),
                changed_by: h.changed_by.and_then(|id| actors.get(&id).cloned()),
                reason: h.reason,
                created_at: h.created_at,
            })
            .collect(),
        can_edit: a.can_edit,
        can_change_status: a.can_change_status,
        can_delete: a.can_delete,
    })
}

// ---------------------------------------------------------------- helpers

fn clean_title(t: &str) -> AppResult<String> {
    let t = t.trim();
    if t.is_empty() || t.chars().count() > 200 {
        return Err(AppError::bad("Title must be 1–200 characters"));
    }
    Ok(t.to_string())
}

fn clean_description(d: &str) -> AppResult<String> {
    if d.chars().count() > 20_000 {
        return Err(AppError::bad(
            "Description is too long (max 20,000 characters)",
        ));
    }
    Ok(d.trim().to_string())
}

/// Trims checklist lines, drops blank ones and checks the limits.
fn clean_checklist(items: Vec<ChecklistItemInput>) -> AppResult<Vec<ChecklistItemInput>> {
    let items: Vec<ChecklistItemInput> = items
        .into_iter()
        .map(|i| ChecklistItemInput { id: i.id, text: i.text.trim().to_string() })
        .filter(|i| !i.text.is_empty())
        .collect();
    if items.len() > MAX_CHECKLIST_ITEMS {
        return Err(AppError::bad(format!("A checklist can have at most {MAX_CHECKLIST_ITEMS} items")));
    }
    if items.iter().any(|i| i.text.chars().count() > MAX_CHECKLIST_TEXT) {
        return Err(AppError::bad(format!("Checklist items can be at most {MAX_CHECKLIST_TEXT} characters")));
    }
    Ok(items)
}

/// Makes the stored checklist match `items` (order included). Items with a known id keep
/// their tick; items no longer listed are deleted.
async fn save_checklist(conn: &mut SqliteConnection, task_id: &str, items: &[ChecklistItemInput]) -> AppResult<()> {
    let keep: Vec<&String> = items.iter().filter_map(|i| i.id.as_ref()).collect();
    sqlx::query("DELETE FROM task_checklist WHERE task_id = ? AND id NOT IN (SELECT value FROM json_each(?))")
        .bind(task_id)
        .bind(serde_json::to_string(&keep).map_err(anyhow::Error::from)?)
        .execute(&mut *conn)
        .await?;
    for (pos, item) in items.iter().enumerate() {
        if let Some(id) = &item.id {
            let res = sqlx::query("UPDATE task_checklist SET text = ?, position = ? WHERE id = ? AND task_id = ?")
                .bind(&item.text)
                .bind(pos as i64)
                .bind(id)
                .bind(task_id)
                .execute(&mut *conn)
                .await?;
            if res.rows_affected() > 0 {
                continue;
            }
            // Someone else removed it meanwhile: add it back as a new item.
        }
        sqlx::query("INSERT INTO task_checklist (id, task_id, text, position, created_at) VALUES (?,?,?,?,?)")
            .bind(db::new_id())
            .bind(task_id)
            .bind(&item.text)
            .bind(pos as i64)
            .bind(db::now_ms())
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Removes duplicates and checks every id is an active user.
pub(crate) async fn validate_users(
    db: &SqlitePool,
    ids: &[String],
    what: &str,
) -> AppResult<Vec<String>> {
    let unique: Vec<String> = ids
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if unique.is_empty() {
        return Ok(unique);
    }
    let (n,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM users WHERE is_active = 1 AND id IN (SELECT value FROM json_each(?))",
    )
    .bind(serde_json::to_string(&unique).map_err(anyhow::Error::from)?)
    .fetch_one(db)
    .await?;
    if n as usize != unique.len() {
        return Err(AppError::bad(format!(
            "One or more selected {what} are not active users"
        )));
    }
    Ok(unique)
}

async fn system_message(
    conn: &mut SqliteConnection,
    conversation_id: &str,
    body: &str,
) -> AppResult<String> {
    chat::insert_system_message(conn, conversation_id, body).await
}

/// After a commit: push the new task-chat messages and a "task changed" event to everyone involved.
async fn publish(st: &AppState, task_id: &str, message_ids: &[String]) -> AppResult<()> {
    chat::broadcast_new(st, message_ids).await?;
    let people: Vec<String> = sqlx::query_as::<_, (String,)>(
        "SELECT created_by FROM tasks WHERE id = ?1
         UNION SELECT user_id FROM task_assignees WHERE task_id = ?1
         UNION SELECT user_id FROM task_watchers WHERE task_id = ?1",
    )
    .bind(task_id)
    .fetch_all(&st.db)
    .await?
    .into_iter()
    .map(|r| r.0)
    .collect();
    st.hub.send_to_users(
        &people,
        &ServerEvent::TaskUpdated {
            task_id: task_id.to_string(),
        },
    );
    Ok(())
}

async fn add_history(
    conn: &mut SqliteConnection,
    task_id: &str,
    from: Option<TaskStatus>,
    to: TaskStatus,
    by: Option<&str>,
    reason: Option<&str>,
) -> AppResult<()> {
    sqlx::query("INSERT INTO task_status_history (id, task_id, from_status, to_status, changed_by, reason, created_at) VALUES (?,?,?,?,?,?,?)")
        .bind(db::new_id())
        .bind(task_id)
        .bind(from.map(|s| s.as_str()))
        .bind(to.as_str())
        .bind(by)
        .bind(reason)
        .bind(db::now_ms())
        .execute(conn)
        .await?;
    Ok(())
}

/// Task chat members = creator + assignees + visibility users.
async fn sync_chat_members(
    conn: &mut SqliteConnection,
    task_id: &str,
    conversation_id: &str,
) -> AppResult<()> {
    sqlx::query(
        "DELETE FROM conversation_members WHERE conversation_id = ?1 AND user_id NOT IN (
            SELECT created_by FROM tasks WHERE id = ?2
            UNION SELECT user_id FROM task_assignees WHERE task_id = ?2
            UNION SELECT user_id FROM task_watchers WHERE task_id = ?2)",
    )
    .bind(conversation_id)
    .bind(task_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO conversation_members (conversation_id, user_id, joined_at)
         SELECT ?1, u, ?3 FROM (
            SELECT created_by AS u FROM tasks WHERE id = ?2
            UNION SELECT user_id FROM task_assignees WHERE task_id = ?2
            UNION SELECT user_id FROM task_watchers WHERE task_id = ?2)",
    )
    .bind(conversation_id)
    .bind(task_id)
    .bind(db::now_ms())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

fn task_data(task_id: &str) -> BTreeMap<String, String> {
    BTreeMap::from([("task_id".to_string(), task_id.to_string())])
}

/// Offset (minutes) for times written into messages; set from UTC_OFFSET at startup.
pub static UTC_OFFSET_MIN: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(330);

pub(crate) fn fmt_deadline(ms: i64) -> String {
    let off = UTC_OFFSET_MIN.load(std::sync::atomic::Ordering::Relaxed);
    let secs = ms / 1000 + off * 60;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let label = if off == 0 {
        "UTC".to_string()
    } else {
        format!(
            "UTC{}{:02}:{:02}",
            if off < 0 { "-" } else { "+" },
            off.abs() / 60,
            off.abs() % 60
        )
    };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} {label}",
        rem / 3600,
        (rem % 3600) / 60
    )
}

/// Howard Hinnant's days-to-civil algorithm (avoids a date-library dependency).
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

// ---------------------------------------------------------------- create

async fn create_task(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<CreateTaskRequest>,
) -> AppResult<Json<TaskDetail>> {
    if !me.can_create_tasks {
        return Err(AppError::forbidden(
            "You don't have permission to create tasks. Ask an administrator.",
        ));
    }
    let title = clean_title(&req.title)?;
    let description = clean_description(&req.description)?;
    let now = db::now_ms();
    if req.deadline <= now {
        return Err(AppError::bad("Deadline must be in the future"));
    }
    let assignees = validate_users(&st.db, &req.assignee_ids, "assignees").await?;
    if assignees.is_empty() {
        return Err(AppError::bad("Assign the task to at least one user"));
    }
    let watchers: Vec<String> = validate_users(&st.db, &req.watcher_ids, "visibility users")
        .await?
        .into_iter()
        .filter(|w| !assignees.contains(w))
        .collect();

    let items = clean_checklist(
        req.checklist
            .into_iter()
            .map(|text| ChecklistItemInput { id: None, text })
            .collect(),
    )?;

    let task_id = db::new_id();
    let conv_id = db::new_id();
    let mut msgs: Vec<String> = Vec::new();
    let mut tx = st.db.begin().await?;
    sqlx::query("INSERT INTO conversations (id, kind, name, created_by, created_at) VALUES (?, 'task', ?, ?, ?)")
        .bind(&conv_id).bind(&title).bind(&me.id).bind(now)
        .execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO tasks (id, title, description, priority, status, deadline, created_by, conversation_id, created_at, updated_at)
         VALUES (?,?,?,?,'pending',?,?,?,?,?)",
    )
    .bind(&task_id).bind(&title).bind(&description)
    .bind(req.priority.unwrap_or(Priority::Normal).as_str())
    .bind(req.deadline).bind(&me.id).bind(&conv_id).bind(now).bind(now)
    .execute(&mut *tx).await?;
    for u in &assignees {
        sqlx::query("INSERT INTO task_assignees (task_id, user_id, assigned_at) VALUES (?,?,?)")
            .bind(&task_id)
            .bind(u)
            .bind(now)
            .execute(&mut *tx)
            .await?;
    }
    for u in &watchers {
        sqlx::query("INSERT INTO task_watchers (task_id, user_id, added_at) VALUES (?,?,?)")
            .bind(&task_id)
            .bind(u)
            .bind(now)
            .execute(&mut *tx)
            .await?;
    }
    sync_chat_members(&mut tx, &task_id, &conv_id).await?;
    add_history(
        &mut tx,
        &task_id,
        None,
        TaskStatus::Pending,
        Some(&me.id),
        None,
    )
    .await?;
    msgs.push(
        system_message(
            &mut tx,
            &conv_id,
            &format!(
                "{} created this task (deadline {})",
                me.full_name,
                fmt_deadline(req.deadline)
            ),
        )
        .await?,
    );
    save_checklist(&mut tx, &task_id, &items).await?;
    if !req.attachment_ids.is_empty() {
        msgs.push(chat::insert_files_message(&mut tx, &me, &conv_id, &req.attachment_ids, &task_id).await?);
    }
    tx.commit().await?;
    publish(&st, &task_id, &msgs).await?;

    notify_users(
        &st,
        assignees.clone(),
        Some(&me.id),
        &Notification {
            kind: "task_assigned",
            title: format!("New task: {title}"),
            body: format!(
                "{} assigned you a task. Deadline: {}",
                me.full_name,
                fmt_deadline(req.deadline)
            ),
            data: task_data(&task_id),
        },
    )
    .await?;
    notify_users(
        &st,
        watchers,
        Some(&me.id),
        &Notification {
            kind: "task_visibility",
            title: format!("You can now follow: {title}"),
            body: format!("{} added you as a viewer of this task.", me.full_name),
            data: task_data(&task_id),
        },
    )
    .await?;
    notify_description_mentions(&st, &me, &task_id, &title, "", &description).await?;

    Ok(Json(build_detail(&st, &me, &task_id).await?))
}

// ---------------------------------------------------------------- read

#[derive(Deserialize)]
struct ListQuery {
    /// mine (default) | assigned | watching | created | all (admins)
    scope: Option<String>,
    status: Option<TaskStatus>,
    /// Search in title.
    q: Option<String>,
}

async fn list_tasks(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<Vec<TaskSummary>>> {
    let scope = q.scope.as_deref().unwrap_or("mine");
    let scope_sql = match scope {
        "assigned" => "t.id IN (SELECT task_id FROM task_assignees WHERE user_id = ?1)",
        "watching" => "t.id IN (SELECT task_id FROM task_watchers WHERE user_id = ?1)",
        "created" => "t.created_by = ?1",
        "mine" => {
            "(t.created_by = ?1 OR t.id IN (SELECT task_id FROM task_assignees WHERE user_id = ?1)
                     OR t.id IN (SELECT task_id FROM task_watchers WHERE user_id = ?1))"
        }
        "all" if me.role.sees_all_tasks() => "(1 = 1 OR ?1 IS NULL)",
        "all" => {
            return Err(AppError::forbidden(
                "Only administrators can list all tasks",
            ))
        }
        _ => return Err(AppError::bad("Unknown scope")),
    };
    let sql = format!(
        "SELECT {cols} FROM tasks t WHERE t.deleted_at IS NULL AND {scope_sql}
           AND (?2 IS NULL OR t.status = ?2)
           AND (?3 IS NULL OR t.title LIKE '%' || ?3 || '%')
         ORDER BY CASE t.status WHEN 'completed' THEN 1 ELSE 0 END, t.deadline",
        cols = TASK_COLS
            .split(", ")
            .map(|c| format!("t.{}", c.trim()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let rows: Vec<TaskRow> = sqlx::query_as(&sql)
        .bind(&me.id)
        .bind(q.status.map(|s| s.as_str()))
        .bind(q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()))
        .fetch_all(&st.db)
        .await?;
    Ok(Json(summaries(&st.db, rows).await?))
}

async fn summaries(db: &SqlitePool, rows: Vec<TaskRow>) -> AppResult<Vec<TaskSummary>> {
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let ids_json = serde_json::to_string(&rows.iter().map(|r| &r.id).collect::<Vec<_>>())
        .map_err(anyhow::Error::from)?;

    let assignee_rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT a.task_id, u.id, u.full_name FROM task_assignees a JOIN users u ON u.id = a.user_id
         WHERE a.task_id IN (SELECT value FROM json_each(?)) ORDER BY u.full_name COLLATE NOCASE",
    )
    .bind(&ids_json)
    .fetch_all(db)
    .await?;
    let mut assignees: HashMap<String, Vec<UserRef>> = HashMap::new();
    for (task_id, id, full_name) in assignee_rows {
        assignees
            .entry(task_id)
            .or_default()
            .push(UserRef { id, full_name });
    }
    let watcher_counts: HashMap<String, i64> = sqlx::query_as::<_, (String, i64)>(
        "SELECT task_id, COUNT(*) FROM task_watchers WHERE task_id IN (SELECT value FROM json_each(?)) GROUP BY task_id",
    )
    .bind(&ids_json)
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();
    let checks: HashMap<String, (i64, i64)> = sqlx::query_as::<_, (String, i64, i64)>(
        "SELECT task_id, COUNT(done_at), COUNT(*) FROM task_checklist WHERE task_id IN (SELECT value FROM json_each(?)) GROUP BY task_id",
    )
    .bind(&ids_json)
    .fetch_all(db)
    .await?
    .into_iter()
    .map(|(id, done, total)| (id, (done, total)))
    .collect();
    let creator_ids: Vec<String> = rows
        .iter()
        .map(|r| r.created_by.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let creators: HashMap<String, UserRef> = user_refs(db, &creator_ids)
        .await?
        .into_iter()
        .map(|u| (u.id.clone(), u))
        .collect();

    Ok(rows
        .into_iter()
        .map(|t| TaskSummary {
            status: t.status(),
            priority: Priority::parse(&t.priority).unwrap_or(Priority::Normal),
            created_by: creators.get(&t.created_by).cloned().unwrap_or(UserRef {
                id: t.created_by.clone(),
                full_name: "Unknown".into(),
            }),
            assignees: assignees.remove(&t.id).unwrap_or_default(),
            watcher_count: watcher_counts.get(&t.id).copied().unwrap_or(0),
            checklist_done: checks.get(&t.id).map_or(0, |c| c.0),
            checklist_total: checks.get(&t.id).map_or(0, |c| c.1),
            title: t.title,
            deadline: t.deadline,
            created_at: t.created_at,
            updated_at: t.updated_at,
            completed_at: t.completed_at,
            id: t.id,
        })
        .collect())
}

async fn get_task(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<TaskDetail>> {
    Ok(Json(build_detail(&st, &me, &id).await?))
}

// ---------------------------------------------------------------- update

async fn update_task(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateTaskRequest>,
) -> AppResult<Json<TaskDetail>> {
    let a = access(&st, &me, &id).await?;
    if !a.can_edit {
        return Err(AppError::forbidden(
            "Only the task creator or an administrator can edit this task",
        ));
    }
    let t = &a.task;
    let now = db::now_ms();
    let title = match &req.title {
        Some(x) => clean_title(x)?,
        None => t.title.clone(),
    };
    let description = match &req.description {
        Some(x) => clean_description(x)?,
        None => t.description.clone(),
    };
    let priority = req
        .priority
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| t.priority.clone());
    let deadline = req.deadline.unwrap_or(t.deadline);
    let deadline_changed = deadline != t.deadline;
    if deadline_changed && deadline <= now && t.status() != TaskStatus::Completed {
        return Err(AppError::bad("New deadline must be in the future"));
    }
    let items = req.checklist.map(clean_checklist).transpose()?;

    let mut msgs: Vec<String> = Vec::new();
    let mut tx = st.db.begin().await?;
    sqlx::query("UPDATE tasks SET title = ?, description = ?, priority = ?, deadline = ?, updated_at = ? WHERE id = ?")
        .bind(&title).bind(&description).bind(&priority).bind(deadline).bind(now).bind(&id)
        .execute(&mut *tx).await?;
    if let Some(items) = &items {
        save_checklist(&mut tx, &id, items).await?;
    }
    if title != t.title {
        sqlx::query("UPDATE conversations SET name = ? WHERE id = ?")
            .bind(&title)
            .bind(&t.conversation_id)
            .execute(&mut *tx)
            .await?;
    }
    let mut reverted_to = None;
    if deadline_changed {
        msgs.push(
            system_message(
                &mut tx,
                &t.conversation_id,
                &format!(
                    "{} changed the deadline to {}",
                    me.full_name,
                    fmt_deadline(deadline)
                ),
            )
            .await?,
        );
        // Extending the deadline of an overdue task takes it out of Overdue.
        if t.status() == TaskStatus::Overdue {
            let (was_started,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM task_status_history WHERE task_id = ? AND to_status = 'ongoing'")
                .bind(&id).fetch_one(&mut *tx).await?;
            let back = if was_started > 0 {
                TaskStatus::Ongoing
            } else {
                TaskStatus::Pending
            };
            sqlx::query("UPDATE tasks SET status = ? WHERE id = ?")
                .bind(back.as_str())
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            add_history(
                &mut tx,
                &id,
                Some(TaskStatus::Overdue),
                back,
                Some(&me.id),
                Some("Deadline extended"),
            )
            .await?;
            msgs.push(
                system_message(
                    &mut tx,
                    &t.conversation_id,
                    &format!(
                        "Status changed: Overdue → {} (deadline extended)",
                        back.label()
                    ),
                )
                .await?,
            );
            reverted_to = Some(back);
        }
    }
    tx.commit().await?;
    publish(&st, &id, &msgs).await?;

    if deadline_changed {
        let body = match reverted_to {
            Some(s) => format!(
                "{} extended the deadline to {}. Status is now {}.",
                me.full_name,
                fmt_deadline(deadline),
                s.label()
            ),
            None => format!(
                "{} changed the deadline to {}.",
                me.full_name,
                fmt_deadline(deadline)
            ),
        };
        notify_users(
            &st,
            a.everyone(),
            Some(&me.id),
            &Notification {
                kind: if reverted_to.is_some() {
                    "task_status"
                } else {
                    "task_updated"
                },
                title: format!("Deadline changed: {title}"),
                body,
                data: task_data(&id),
            },
        )
        .await?;
    }
    if description != t.description {
        notify_description_mentions(&st, &me, &id, &title, &t.description, &description).await?;
    }
    Ok(Json(build_detail(&st, &me, &id).await?))
}

async fn set_assignees(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<SetUsersRequest>,
) -> AppResult<Json<TaskDetail>> {
    set_people(&st, &me, &id, req.user_ids, true).await
}

async fn set_watchers(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<SetUsersRequest>,
) -> AppResult<Json<TaskDetail>> {
    set_people(&st, &me, &id, req.user_ids, false).await
}

/// Replaces the assignee list (`assignees = true`) or the visibility-user list.
async fn set_people(
    st: &AppState,
    me: &AuthUser,
    id: &str,
    ids: Vec<String>,
    assignees: bool,
) -> AppResult<Json<TaskDetail>> {
    let a = access(st, me, id).await?;
    if !a.can_edit {
        return Err(AppError::forbidden(
            "Only the task creator or an administrator can change this",
        ));
    }
    let what = if assignees {
        "assignees"
    } else {
        "visibility users"
    };
    let mut wanted = validate_users(&st.db, &ids, what).await?;
    if assignees && wanted.is_empty() {
        return Err(AppError::bad("A task needs at least one assignee"));
    }
    if !assignees {
        // Assignees already see everything; don't list them twice.
        wanted.retain(|u| !a.assignees.contains(u));
    }
    let current = if assignees { &a.assignees } else { &a.watchers };
    let added: Vec<String> = wanted
        .iter()
        .filter(|u| !current.contains(u))
        .cloned()
        .collect();
    let (table, col) = if assignees {
        ("task_assignees", "assigned_at")
    } else {
        ("task_watchers", "added_at")
    };

    let now = db::now_ms();
    let mut msgs: Vec<String> = Vec::new();
    let mut tx = st.db.begin().await?;
    sqlx::query(&format!(
        "DELETE FROM {table} WHERE task_id = ? AND user_id NOT IN (SELECT value FROM json_each(?))"
    ))
    .bind(id)
    .bind(serde_json::to_string(&wanted).map_err(anyhow::Error::from)?)
    .execute(&mut *tx)
    .await?;
    for u in &added {
        sqlx::query(&format!(
            "INSERT OR IGNORE INTO {table} (task_id, user_id, {col}) VALUES (?,?,?)"
        ))
        .bind(id)
        .bind(u)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    }
    if assignees {
        // Someone promoted to assignee is no longer a separate visibility user.
        sqlx::query("DELETE FROM task_watchers WHERE task_id = ? AND user_id IN (SELECT user_id FROM task_assignees WHERE task_id = ?)")
            .bind(id).bind(id).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE tasks SET updated_at = ? WHERE id = ?")
        .bind(now)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sync_chat_members(&mut tx, id, &a.task.conversation_id).await?;
    if !added.is_empty() {
        let names: Vec<String> = user_refs(&st.db, &added)
            .await?
            .into_iter()
            .map(|u| u.full_name)
            .collect();
        let label = if assignees {
            "assigned"
        } else {
            "added as viewer(s)"
        };
        msgs.push(
            system_message(
                &mut tx,
                &a.task.conversation_id,
                &format!("{} {label}: {}", me.full_name, names.join(", ")),
            )
            .await?,
        );
    }
    tx.commit().await?;
    publish(st, id, &msgs).await?;

    let n = if assignees {
        Notification {
            kind: "task_assigned",
            title: format!("New task: {}", a.task.title),
            body: format!(
                "{} assigned you a task. Deadline: {}",
                me.full_name,
                fmt_deadline(a.task.deadline)
            ),
            data: task_data(id),
        }
    } else {
        Notification {
            kind: "task_visibility",
            title: format!("You can now follow: {}", a.task.title),
            body: format!("{} added you as a viewer of this task.", me.full_name),
            data: task_data(id),
        }
    };
    notify_users(&st, added, Some(&me.id), &n).await?;
    Ok(Json(build_detail(st, me, id).await?))
}

// ---------------------------------------------------------------- status

async fn change_status(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<ChangeStatusRequest>,
) -> AppResult<Json<TaskDetail>> {
    let a = access(&st, &me, &id).await?;
    if !a.can_change_status {
        return Err(AppError::forbidden(
            "Only assignees, the creator or an administrator can change the status",
        ));
    }
    let t = &a.task;
    let current = t.status();
    let now = db::now_ms();
    let deadline_passed = t.deadline < now;
    let mut target = req.status;
    let reason = req
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_string);

    if target == TaskStatus::Overdue {
        return Err(AppError::bad(
            "Overdue is set automatically when the deadline passes",
        ));
    }
    if target == current {
        return Err(AppError::bad(format!(
            "The task is already {}",
            current.label()
        )));
    }

    match target {
        TaskStatus::Completed => {
            // Overdue (or past deadline but not yet flagged by the scheduler) needs a reason.
            if current == TaskStatus::Overdue || deadline_passed {
                let ok = reason
                    .as_ref()
                    .is_some_and(|r| r.chars().count() >= MIN_OVERDUE_REASON_LEN);
                if !ok {
                    return Err(AppError::bad(format!(
                        "This task is overdue. Please give a reason for the delay (at least {MIN_OVERDUE_REASON_LEN} characters)."
                    )));
                }
            }
        }
        TaskStatus::Pending | TaskStatus::Ongoing => {
            if current == TaskStatus::Completed {
                if !a.can_edit {
                    return Err(AppError::forbidden(
                        "Only the task creator or an administrator can reopen a completed task",
                    ));
                }
                if deadline_passed {
                    // Reopening a task whose deadline is gone makes it overdue right away.
                    target = TaskStatus::Overdue;
                }
            } else if current == TaskStatus::Overdue || deadline_passed {
                return Err(AppError::bad(
                    "The deadline has passed. Complete the task with a reason, or ask the creator to extend the deadline.",
                ));
            }
        }
        TaskStatus::Overdue => unreachable!(),
    }

    let mut msgs: Vec<String> = Vec::new();
    let mut tx = st.db.begin().await?;
    if target == TaskStatus::Completed {
        let overdue_reason = if current == TaskStatus::Overdue || deadline_passed {
            reason.clone()
        } else {
            None
        };
        sqlx::query("UPDATE tasks SET status = 'completed', completed_at = ?, completed_by = ?, overdue_reason = ?, updated_at = ? WHERE id = ?")
            .bind(now).bind(&me.id).bind(&overdue_reason).bind(now).bind(&id)
            .execute(&mut *tx).await?;
    } else {
        sqlx::query("UPDATE tasks SET status = ?, completed_at = NULL, completed_by = NULL, overdue_reason = NULL, updated_at = ? WHERE id = ?")
            .bind(target.as_str()).bind(now).bind(&id)
            .execute(&mut *tx).await?;
    }
    add_history(
        &mut tx,
        &id,
        Some(current),
        target,
        Some(&me.id),
        reason.as_deref(),
    )
    .await?;
    let mut msg = format!(
        "{} changed the status: {} → {}",
        me.full_name,
        current.label(),
        target.label()
    );
    if let Some(r) = &reason {
        msg.push_str(&format!("\nReason: {r}"));
    }
    msgs.push(system_message(&mut tx, &t.conversation_id, &msg).await?);
    tx.commit().await?;
    publish(&st, &id, &msgs).await?;

    notify_users(
        &st,
        a.everyone(),
        Some(&me.id),
        &Notification {
            kind: "task_status",
            title: format!("{}: {}", target.label(), t.title),
            body: match &reason {
                Some(r) => format!(
                    "{} changed the status from {} to {}. Reason: {r}",
                    me.full_name,
                    current.label(),
                    target.label()
                ),
                None => format!(
                    "{} changed the status from {} to {}.",
                    me.full_name,
                    current.label(),
                    target.label()
                ),
            },
            data: task_data(&id),
        },
    )
    .await?;

    Ok(Json(build_detail(&st, &me, &id).await?))
}

async fn delete_task(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let a = access(&st, &me, &id).await?;
    if !a.can_delete {
        return Err(AppError::forbidden(if a.can_edit {
            "You don't have permission to delete tasks. Ask an administrator."
        } else {
            "Only the task creator or an administrator can delete this task"
        }));
    }
    sqlx::query("UPDATE tasks SET deleted_at = ?, updated_at = ? WHERE id = ?")
        .bind(db::now_ms())
        .bind(db::now_ms())
        .bind(&id)
        .execute(&st.db)
        .await?;
    db::audit(
        &st.db,
        Some(&me.id),
        "task.delete",
        Some(&id),
        Some(&a.task.title),
    )
    .await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- checklist

/// Ticks or unticks a checklist item. Everyone on the task may: assignees, viewers,
/// the creator and administrators.
async fn tick_item(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, item_id)): Path<(String, String)>,
    Json(req): Json<TickRequest>,
) -> AppResult<Json<TaskDetail>> {
    access(&st, &me, &id).await?; // 404 unless they can see the task
    // Ticking an item that is already ticked keeps the first person's name on it.
    let res = sqlx::query(
        "UPDATE task_checklist SET done_by = CASE WHEN ?1 THEN COALESCE(done_by, ?2) END,
                done_at = CASE WHEN ?1 THEN COALESCE(done_at, ?3) END
          WHERE id = ?4 AND task_id = ?5",
    )
    .bind(req.done)
    .bind(&me.id)
    .bind(db::now_ms())
    .bind(&item_id)
    .bind(&id)
    .execute(&st.db)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Checklist item"));
    }
    publish(&st, &id, &[]).await?;
    Ok(Json(build_detail(&st, &me, &id).await?))
}

// ---------------------------------------------------------------- attachments

/// Attaches uploaded files to the task. They are posted in the task chat as well.
async fn attach_files(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<AttachFilesRequest>,
) -> AppResult<Json<TaskDetail>> {
    let a = access(&st, &me, &id).await?;
    if !(a.can_change_status || a.can_edit) {
        return Err(AppError::forbidden(
            "Only assignees, the creator or an administrator can attach files to the task",
        ));
    }
    if req.attachment_ids.is_empty() {
        return Err(AppError::bad("No files given"));
    }
    chat::create_user_message(
        &st,
        &me,
        &a.task.conversation_id,
        "",
        &req.attachment_ids,
        Some(&id),
        None,
    )
    .await?;
    sqlx::query("UPDATE tasks SET updated_at = ? WHERE id = ?")
        .bind(db::now_ms())
        .bind(&id)
        .execute(&st.db)
        .await?;
    publish(&st, &id, &[]).await?;
    Ok(Json(build_detail(&st, &me, &id).await?))
}

/// The uploader, the creator or an administrator can remove a task file (deleted from the server).
async fn remove_attachment(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, attachment_id)): Path<(String, String)>,
) -> AppResult<Json<TaskDetail>> {
    let a = access(&st, &me, &id).await?;
    let att = files::find_attachment(&st.db, &attachment_id).await?;
    if att.task_id.as_deref() != Some(id.as_str()) {
        return Err(AppError::NotFound("File"));
    }
    if !(a.can_edit || att.uploader_id == me.id) {
        return Err(AppError::forbidden(
            "Only the uploader, the creator or an administrator can remove this file",
        ));
    }
    files::remove_file(&st, &att).await?;
    let mut tx = st.db.begin().await?;
    let msg = system_message(
        &mut tx,
        &a.task.conversation_id,
        &format!(
            "{} removed the file \"{}\"",
            me.full_name, att.original_name
        ),
    )
    .await?;
    tx.commit().await?;
    publish(&st, &id, &[msg]).await?;
    Ok(Json(build_detail(&st, &me, &id).await?))
}

// ---------------------------------------------------------------- scheduler job

/// Marks every Pending/Ongoing task whose deadline has passed as Overdue,
/// records it in the history and task chat, and notifies everyone involved.
pub async fn mark_overdue_tasks(st: &AppState) -> anyhow::Result<usize> {
    let now = db::now_ms();
    let due: Vec<TaskRow> = sqlx::query_as(&format!(
        "SELECT {TASK_COLS} FROM tasks WHERE deleted_at IS NULL AND status IN ('pending','ongoing') AND deadline < ?"
    ))
    .bind(now)
    .fetch_all(&st.db)
    .await?;

    for t in &due {
        let mut msgs: Vec<String> = Vec::new();
        let mut tx = st.db.begin().await?;
        // Guard against a concurrent status change between the SELECT and now.
        let res = sqlx::query("UPDATE tasks SET status = 'overdue', updated_at = ? WHERE id = ? AND status IN ('pending','ongoing')")
            .bind(now).bind(&t.id).execute(&mut *tx).await?;
        if res.rows_affected() == 0 {
            continue;
        }
        add_history(
            &mut tx,
            &t.id,
            Some(t.status()),
            TaskStatus::Overdue,
            None,
            None,
        )
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        msgs.push(
            system_message(
                &mut tx,
                &t.conversation_id,
                &format!(
                    "Deadline passed — status changed: {} → Overdue",
                    t.status().label()
                ),
            )
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?,
        );
        tx.commit().await?;
        publish(st, &t.id, &msgs)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;

        let mut people = vec![t.created_by.clone()];
        people.extend(
            user_ids(&st.db, "task_assignees", &t.id)
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?,
        );
        people.extend(
            user_ids(&st.db, "task_watchers", &t.id)
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?,
        );
        notify_users(
            &st,
            people,
            None,
            &Notification {
                kind: "task_status",
                title: format!("Overdue: {}", t.title),
                body: format!(
                    "The deadline ({}) has passed and the task is now Overdue.",
                    fmt_deadline(t.deadline)
                ),
                data: task_data(&t.id),
            },
        )
        .await?;
    }
    Ok(due.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deadline_format() {
        UTC_OFFSET_MIN.store(0, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(fmt_deadline(0), "1970-01-01 00:00 UTC");
        UTC_OFFSET_MIN.store(330, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            fmt_deadline(1_796_256_000_000),
            "2026-12-03 05:30 UTC+05:30"
        );
    }
}
