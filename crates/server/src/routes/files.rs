//! File upload/download. Files live on the server disk under
//! `<DATA_DIR>/files/YYYY/MM/<uuid>`; the database keeps name, type and size.
//!
//! Flow for apps: `POST /api/files` (multipart, field `file`) → attachment id,
//! then send it with a chat message or attach it to a task.
//! Files nobody attaches within 24 hours are cleaned up automatically.

use crate::{
    auth::{AuthUser, CurrentUser, TokenUser},
    db,
    error::{AppError, AppResult},
    routes::{chat, tasks},
    state::AppState,
};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    http::header,
    response::Response,
    routing::{get, post},
    Json, Router,
};
use prime_shared::{
    AttachmentDto, UserRef, LARGE_FILE_BYTES, LARGE_FILE_KEEP_DAYS, MAX_FILE_BYTES,
};
use serde::Deserialize;
use sqlx::{FromRow, SqliteConnection, SqlitePool};
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::io::AsyncWriteExt;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/files",
            // Allow the 100 MB file plus multipart overhead; the handler enforces the exact limit.
            post(upload).layer(DefaultBodyLimit::max(MAX_FILE_BYTES as usize + 1024 * 1024)),
        )
        .route("/api/files/{id}", get(download))
        .route("/api/files/{id}/info", get(info))
}

// ---------------------------------------------------------------- loading

#[derive(FromRow)]
pub struct AttachmentRow {
    pub id: String,
    pub message_id: Option<String>,
    pub task_id: Option<String>,
    pub uploader_id: String,
    pub uploader_name: String,
    pub original_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub storage_path: String,
    pub created_at: i64,
    pub expires_at: Option<i64>,
    pub deleted_at: Option<i64>,
}

impl AttachmentRow {
    pub fn to_dto(&self) -> AttachmentDto {
        AttachmentDto {
            id: self.id.clone(),
            file_name: self.original_name.clone(),
            mime_type: self.mime_type.clone(),
            size_bytes: self.size_bytes,
            uploader: UserRef {
                id: self.uploader_id.clone(),
                full_name: self.uploader_name.clone(),
            },
            created_at: self.created_at,
            expires_at: self.expires_at,
            expired: self.deleted_at.is_some(),
        }
    }
}

const ATT_SELECT: &str = "SELECT a.id, a.message_id, a.task_id, a.uploader_id, u.full_name AS uploader_name, a.original_name,
       a.mime_type, a.size_bytes, a.storage_path, a.created_at, a.expires_at, a.deleted_at
  FROM attachments a JOIN users u ON u.id = a.uploader_id";

pub async fn find_attachment(db: &SqlitePool, id: &str) -> AppResult<AttachmentRow> {
    sqlx::query_as::<_, AttachmentRow>(&format!("{ATT_SELECT} WHERE a.id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound("File"))
}

/// Attachments grouped by message id.
pub async fn for_messages(
    db: &SqlitePool,
    message_ids: &[String],
) -> AppResult<HashMap<String, Vec<AttachmentDto>>> {
    let mut out: HashMap<String, Vec<AttachmentDto>> = HashMap::new();
    if message_ids.is_empty() {
        return Ok(out);
    }
    let rows: Vec<AttachmentRow> =
        sqlx::query_as(&format!("{ATT_SELECT} WHERE a.message_id IN (SELECT value FROM json_each(?)) ORDER BY a.created_at, a.rowid"))
            .bind(serde_json::to_string(message_ids).map_err(anyhow::Error::from)?)
            .fetch_all(db)
            .await?;
    for r in rows {
        if let Some(m) = &r.message_id {
            out.entry(m.clone()).or_default().push(r.to_dto());
        }
    }
    Ok(out)
}

pub async fn for_task(db: &SqlitePool, task_id: &str) -> AppResult<Vec<AttachmentDto>> {
    let rows: Vec<AttachmentRow> = sqlx::query_as(&format!(
        "{ATT_SELECT} WHERE a.task_id = ? ORDER BY a.created_at, a.rowid"
    ))
    .bind(task_id)
    .fetch_all(db)
    .await?;
    Ok(rows.iter().map(AttachmentRow::to_dto).collect())
}

/// Links freshly uploaded files (uploaded by `me`, not yet used) to a message
/// and optionally a task. Fails if any id is not such a file.
pub async fn claim(
    conn: &mut SqliteConnection,
    me: &AuthUser,
    ids: &[String],
    message_id: &str,
    task_id: Option<&str>,
) -> AppResult<()> {
    if ids.len() > 20 {
        return Err(AppError::bad("At most 20 files per message"));
    }
    for id in ids {
        let res = sqlx::query(
            "UPDATE attachments SET message_id = ?, task_id = ? WHERE id = ? AND uploader_id = ?
               AND message_id IS NULL AND task_id IS NULL AND deleted_at IS NULL",
        )
        .bind(message_id)
        .bind(task_id)
        .bind(id)
        .bind(&me.id)
        .execute(&mut *conn)
        .await?;
        if res.rows_affected() == 0 {
            return Err(AppError::bad(
                "One of the files is unknown, already used, or not uploaded by you",
            ));
        }
    }
    Ok(())
}

/// A copy of an attachment for `me` to send elsewhere (forwarding): a new, unclaimed attachment
/// with its own expiry clock. The bytes are hard-linked when possible, otherwise copied, so the
/// two never affect each other when one is deleted or expires.
pub async fn duplicate(st: &AppState, me: &AuthUser, att_id: &str) -> AppResult<String> {
    let a = find_attachment(&st.db, att_id).await?;
    if a.deleted_at.is_some() {
        return Err(AppError::Gone(format!("“{}” has expired and can't be forwarded", a.original_name)));
    }
    let id = db::new_id();
    let now = db::now_ms();
    let (year, month) = year_month(now);
    let rel = format!("{year:04}/{month:02}/{id}");
    let (from, to) = (files_root(st).join(&a.storage_path), files_root(st).join(&rel));
    tokio::fs::create_dir_all(to.parent().expect("has parent")).await.map_err(anyhow::Error::from)?;
    if tokio::fs::hard_link(&from, &to).await.is_err() {
        tokio::fs::copy(&from, &to).await.map_err(|_| AppError::Gone(format!("“{}” is no longer available", a.original_name)))?;
    }
    let expires_at = (a.size_bytes > LARGE_FILE_BYTES as i64).then(|| now + LARGE_FILE_KEEP_DAYS * db::DAY_MS);
    sqlx::query(
        "INSERT INTO attachments (id, uploader_id, original_name, mime_type, size_bytes, storage_path, created_at, expires_at)
         VALUES (?,?,?,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(&me.id)
    .bind(&a.original_name)
    .bind(&a.mime_type)
    .bind(a.size_bytes)
    .bind(&rel)
    .bind(now)
    .bind(expires_at)
    .execute(&st.db)
    .await?;
    Ok(id)
}

fn files_root(st: &AppState) -> PathBuf {
    st.config.data_dir.join("files")
}

/// Deletes the file from disk and marks it expired (name and size are kept).
pub async fn remove_file(st: &AppState, a: &AttachmentRow) -> anyhow::Result<()> {
    let path = files_root(st).join(&a.storage_path);
    match tokio::fs::remove_file(&path).await {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    sqlx::query("UPDATE attachments SET deleted_at = COALESCE(deleted_at, ?) WHERE id = ?")
        .bind(db::now_ms())
        .bind(&a.id)
        .execute(&st.db)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------- upload

fn clean_file_name(name: &str) -> String {
    // Keep only the base name; drop path parts and control characters.
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let cleaned: String = base.chars().filter(|c| !c.is_control()).take(200).collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "file".to_string()
    } else {
        cleaned
    }
}

async fn upload(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    mut multipart: Multipart,
) -> AppResult<Json<AttachmentDto>> {
    let too_large = || AppError::TooLarge("Files must be smaller than 100 MB".into());
    let multipart_err = |e: axum::extract::multipart::MultipartError| {
        if e.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE {
            AppError::TooLarge("Files must be smaller than 100 MB".into())
        } else {
            AppError::bad(format!("Upload failed: {}", e.body_text()))
        }
    };

    while let Some(mut field) = multipart.next_field().await.map_err(multipart_err)? {
        if field.name() != Some("file") {
            continue;
        }
        let file_name = clean_file_name(field.file_name().unwrap_or("file"));
        let mime = mime_guess::from_path(&file_name)
            .first_raw()
            .map(str::to_string)
            .or_else(|| field.content_type().map(str::to_string))
            .unwrap_or_else(|| "application/octet-stream".into());

        let id = db::new_id();
        let now = db::now_ms();
        let (year, month) = year_month(now);
        let rel = format!("{year:04}/{month:02}/{id}");
        let path = files_root(&st).join(&rel);
        tokio::fs::create_dir_all(path.parent().expect("has parent"))
            .await
            .map_err(anyhow::Error::from)?;
        let mut out = tokio::fs::File::create(&path)
            .await
            .map_err(anyhow::Error::from)?;

        // Stream to disk chunk by chunk so large files never sit in memory.
        let mut size: u64 = 0;
        let result: AppResult<()> = async {
            while let Some(chunk) = field.chunk().await.map_err(multipart_err)? {
                size += chunk.len() as u64;
                if size > MAX_FILE_BYTES {
                    return Err(too_large());
                }
                out.write_all(&chunk).await.map_err(anyhow::Error::from)?;
            }
            out.flush().await.map_err(anyhow::Error::from)?;
            Ok(())
        }
        .await;
        drop(out);
        if let Err(e) = result {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(e);
        }
        if size == 0 {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(AppError::bad("The file is empty"));
        }

        let expires_at = (size > LARGE_FILE_BYTES).then(|| now + LARGE_FILE_KEEP_DAYS * db::DAY_MS);
        sqlx::query(
            "INSERT INTO attachments (id, uploader_id, original_name, mime_type, size_bytes, storage_path, created_at, expires_at)
             VALUES (?,?,?,?,?,?,?,?)",
        )
        .bind(&id)
        .bind(&me.id)
        .bind(&file_name)
        .bind(&mime)
        .bind(size as i64)
        .bind(&rel)
        .bind(now)
        .bind(expires_at)
        .execute(&st.db)
        .await?;
        return Ok(Json(find_attachment(&st.db, &id).await?.to_dto()));
    }
    Err(AppError::bad(
        "No file in the upload (expected a form field named 'file')",
    ))
}

fn year_month(ms: i64) -> (i64, u32) {
    let (y, m, _) = tasks::civil_from_days((ms / 1000).div_euclid(86_400));
    (y, m)
}

// ---------------------------------------------------------------- access & download

async fn check_access(st: &AppState, me: &AuthUser, a: &AttachmentRow) -> AppResult<()> {
    if a.uploader_id == me.id {
        return Ok(());
    }
    if let Some(task_id) = &a.task_id {
        if tasks::can_view_task(st, me, task_id).await? {
            return Ok(());
        }
    }
    if let Some(message_id) = &a.message_id {
        let conv: Option<(String,)> = sqlx::query_as(
            "SELECT conversation_id FROM messages WHERE id = ? AND deleted_at IS NULL",
        )
        .bind(message_id)
        .fetch_optional(&st.db)
        .await?;
        if let Some((conv_id,)) = conv {
            if chat::conversation_access(st, me, &conv_id).await.is_ok() {
                return Ok(());
            }
        }
    }
    Err(AppError::NotFound("File"))
}

async fn info(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<AttachmentDto>> {
    let a = find_attachment(&st.db, &id).await?;
    check_access(&st, &me, &a).await?;
    Ok(Json(a.to_dto()))
}

#[derive(Deserialize)]
struct DownloadQuery {
    /// `download=1` forces "save as"; otherwise images/PDFs may open inline.
    download: Option<String>,
}

async fn download(
    State(st): State<AppState>,
    TokenUser(me): TokenUser,
    Path(id): Path<String>,
    Query(q): Query<DownloadQuery>,
) -> AppResult<Response> {
    let a = find_attachment(&st.db, &id).await?;
    check_access(&st, &me, &a).await?;
    if a.deleted_at.is_some() {
        return Err(AppError::Gone(format!(
            "'{}' has expired and was deleted from the server",
            a.original_name
        )));
    }
    let file = tokio::fs::File::open(files_root(&st).join(&a.storage_path))
        .await
        .map_err(|e| {
            tracing::error!("file {} missing on disk: {e}", a.id);
            AppError::Gone("The file is no longer available on the server".into())
        })?;
    let disposition = if q.download.is_some() {
        "attachment"
    } else {
        "inline"
    };
    let body = Body::from_stream(tokio_util::io::ReaderStream::with_capacity(file, 64 * 1024));
    Response::builder()
        .header(header::CONTENT_TYPE, &a.mime_type)
        .header(header::CONTENT_LENGTH, a.size_bytes)
        .header(
            header::CONTENT_DISPOSITION,
            content_disposition(disposition, &a.original_name),
        )
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .header("X-Content-Type-Options", "nosniff")
        .body(body)
        .map_err(|e| AppError::Internal(e.into()))
}

/// `attachment; filename="report.pdf"; filename*=UTF-8''r%C3%A9port.pdf`
fn content_disposition(kind: &str, name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("{kind}; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

// ---------------------------------------------------------------- housekeeping

/// Removes uploads that were never attached to a message or task within 24 hours.
pub async fn cleanup_orphans(st: &AppState) -> anyhow::Result<usize> {
    let rows: Vec<AttachmentRow> = sqlx::query_as(&format!(
        "{ATT_SELECT} WHERE a.message_id IS NULL AND a.task_id IS NULL AND a.created_at < ?"
    ))
    .bind(db::now_ms() - db::DAY_MS)
    .fetch_all(&st.db)
    .await?;
    for a in &rows {
        remove_file(st, a).await?;
        sqlx::query("DELETE FROM attachments WHERE id = ?")
            .bind(&a.id)
            .execute(&st.db)
            .await?;
    }
    Ok(rows.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_names() {
        assert_eq!(clean_file_name("C:\\Users\\a\\report.pdf"), "report.pdf");
        assert_eq!(clean_file_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_file_name(".."), "file");
        assert_eq!(
            content_disposition("inline", "a b.pdf"),
            "inline; filename=\"a b.pdf\"; filename*=UTF-8''a%20b.pdf"
        );
    }
}

// ---------------------------------------------------------------- large-file expiry

/// Files over 20 MB: warn the uploader and everyone who can see the file
/// 7 days before deletion (notification + email to the uploader), then delete it
/// from the server when it expires. Name and size stay visible as "Expired".
pub async fn process_expiring(st: &AppState) -> anyhow::Result<(usize, usize)> {
    let now = db::now_ms();
    let warn_from = now + prime_shared::LARGE_FILE_WARN_DAYS_BEFORE * db::DAY_MS;

    let to_warn: Vec<AttachmentRow> = sqlx::query_as(&format!(
        "{ATT_SELECT} WHERE a.expires_at IS NOT NULL AND a.deleted_at IS NULL AND a.warned_at IS NULL
           AND a.expires_at > ? AND a.expires_at <= ? AND (a.message_id IS NOT NULL OR a.task_id IS NOT NULL)"
    ))
    .bind(now)
    .bind(warn_from)
    .fetch_all(&st.db)
    .await?;
    for a in &to_warn {
        let expires = a.expires_at.unwrap_or(now);
        let when = tasks::fmt_deadline(expires);
        let days = ((expires - now) as f64 / db::DAY_MS as f64).ceil() as i64;
        let (people, data) = file_audience(st, a).await?;
        crate::notify::notify_users(st, people, None, &crate::notify::Notification {
            kind: "file_expiry",
            title: format!("File will be deleted in {days} day{}: {}", if days == 1 { "" } else { "s" }, a.original_name),
            body: format!("Files over 20 MB are kept for 30 days. Download it before {when} if you need it."),
            data,
        })
        .await?;
        let (email, name): (String, String) = sqlx::query_as("SELECT email, full_name FROM users WHERE id = ?")
            .bind(&a.uploader_id)
            .fetch_one(&st.db)
            .await?;
        if let Err(e) = st.mailer.send_file_expiry_warning(&email, &name, &a.original_name, &prime_shared_fmt_size(a.size_bytes), &when).await {
            tracing::error!("file expiry email failed: {e:#}");
        }
        sqlx::query("UPDATE attachments SET warned_at = ? WHERE id = ?").bind(now).bind(&a.id).execute(&st.db).await?;
    }

    let expired: Vec<AttachmentRow> = sqlx::query_as(&format!(
        "{ATT_SELECT} WHERE a.expires_at IS NOT NULL AND a.deleted_at IS NULL AND a.expires_at <= ?"
    ))
    .bind(now)
    .fetch_all(&st.db)
    .await?;
    for a in &expired {
        remove_file(st, a).await?;
        // Apps update the message / task to show the file as expired.
        if let Some(m) = &a.message_id {
            let _ = chat::broadcast_updated(st, m).await;
        }
        if let Some(t) = &a.task_id {
            let (people, _) = file_audience(st, a).await?;
            st.hub.send_to_users(&people, &prime_shared::ServerEvent::TaskUpdated { task_id: t.clone() });
        }
    }
    Ok((to_warn.len(), expired.len()))
}

/// Who can see a file (uploader, chat members, task people) and where it lives.
async fn file_audience(st: &AppState, a: &AttachmentRow) -> anyhow::Result<(Vec<String>, std::collections::BTreeMap<String, String>)> {
    let mut people = vec![a.uploader_id.clone()];
    let mut data = std::collections::BTreeMap::from([("attachment_id".to_string(), a.id.clone())]);
    if let Some(t) = &a.task_id {
        data.insert("task_id".into(), t.clone());
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT created_by FROM tasks WHERE id = ?1 UNION SELECT user_id FROM task_assignees WHERE task_id = ?1
             UNION SELECT user_id FROM task_watchers WHERE task_id = ?1",
        )
        .bind(t)
        .fetch_all(&st.db)
        .await?;
        people.extend(rows.into_iter().map(|r| r.0));
    } else if let Some(m) = &a.message_id {
        let conv: Option<(String,)> = sqlx::query_as("SELECT conversation_id FROM messages WHERE id = ?").bind(m).fetch_optional(&st.db).await?;
        if let Some((c,)) = conv {
            data.insert("conversation_id".into(), c.clone());
            people.extend(chat::member_ids(&st.db, &c).await.map_err(|e| anyhow::anyhow!("{e}"))?);
        }
    }
    people.sort();
    people.dedup();
    Ok((people, data))
}

fn prime_shared_fmt_size(b: i64) -> String {
    format!("{:.0} MB", b as f64 / 1_048_576.0)
}
