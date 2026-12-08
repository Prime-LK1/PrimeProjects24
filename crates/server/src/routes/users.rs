//! Users: directory, accounts created by administrators, self-registration
//! approvals, roles, activation, password resets and task authorities.

use crate::{
    auth::{self, CurrentUser},
    db,
    error::{AppError, AppResult},
    notify::{notify_users, Notification},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    routing::{get, patch, post},
    Json, Router,
};
use prime_shared::{CreateUserRequest, Role, UpdateUserRequest, UserDto};
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::FromRow;
use std::collections::BTreeMap;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/users", get(list_users).post(create_user))
        .route("/api/users/{id}", patch(update_user).get(get_user))
        .route("/api/users/{id}/reset-password", post(admin_reset_password))
        .route("/api/users/{id}/approve", post(approve_user))
        .route("/api/users/{id}/reject", post(reject_user))
}

#[derive(FromRow)]
pub struct UserRow {
    pub id: String,
    pub email: String,
    pub full_name: String,
    pub role: String,
    pub is_active: bool,
    pub must_change_password: bool,
    pub created_at: i64,
    pub last_login_at: Option<i64>,
    pub approval_status: String,
    pub registered_via: String,
    pub can_create_tasks: bool,
    pub can_delete_tasks: bool,
    pub avatar_version: Option<i64>,
    pub last_seen_at: Option<i64>,
}

impl UserRow {
    pub fn role(&self) -> Role {
        Role::parse(&self.role).unwrap_or(Role::Member)
    }
    pub fn is_pending(&self) -> bool {
        self.approval_status == "pending"
    }
    pub fn into_dto(self) -> UserDto {
        let role = self.role();
        let admin = role.can_manage_users();
        UserDto {
            role,
            pending_approval: self.is_pending(),
            can_create_tasks: admin || self.can_create_tasks,
            can_delete_tasks: admin || self.can_delete_tasks,
            id: self.id,
            email: self.email,
            full_name: self.full_name,
            is_active: self.is_active,
            must_change_password: self.must_change_password,
            created_at: self.created_at,
            last_login_at: self.last_login_at,
            registered_via: self.registered_via,
            avatar_version: self.avatar_version,
            online: false,
            last_seen_at: self.last_seen_at,
        }
    }
}

const USER_COLS: &str =
    "id, email, full_name, role, is_active, must_change_password, created_at, last_login_at, \
                         approval_status, registered_via, can_create_tasks, can_delete_tasks, avatar_version, last_seen_at";

pub async fn find_user(db: &sqlx::SqlitePool, id: &str) -> AppResult<UserRow> {
    sqlx::query_as::<_, UserRow>(&format!("SELECT {USER_COLS} FROM users WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound("User"))
}

/// Default task authorities for a role (Managers and above create and delete).
pub fn default_task_rights(st: &AppState, role: Role) -> (bool, bool) {
    if role.rank() >= Role::Manager.rank() {
        (true, true)
    } else {
        (st.config.members_can_create_tasks, false)
    }
}

/// Directory of all users — used for personal chats and assigning tasks.
/// Sign-ups waiting for approval are only listed for administrators.
async fn list_users(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<UserDto>>> {
    let rows = sqlx::query_as::<_, UserRow>(&format!(
        "SELECT {USER_COLS} FROM users WHERE (? = 1 OR approval_status = 'approved') ORDER BY full_name COLLATE NOCASE"
    ))
    .bind(me.role.can_manage_users())
    .fetch_all(&st.db)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|r| {
                let mut u = r.into_dto();
                u.online = st.hub.is_online(&u.id);
                u
            })
            .collect(),
    ))
}

async fn get_user(
    State(st): State<AppState>,
    CurrentUser(_me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<UserDto>> {
    let mut u = find_user(&st.db, &id).await?.into_dto();
    u.online = st.hub.is_online(&u.id);
    Ok(Json(u))
}

pub fn normalize_email(e: &str) -> AppResult<String> {
    let e = e.trim().to_lowercase();
    let valid = e.len() <= 254
        && e.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        })
        && !e.contains(char::is_whitespace);
    if !valid {
        return Err(AppError::bad("Please enter a valid email address"));
    }
    Ok(e)
}

pub fn clean_name(n: &str) -> AppResult<String> {
    let n = n.trim();
    if n.is_empty() || n.chars().count() > 100 {
        return Err(AppError::bad("Name must be 1–100 characters"));
    }
    Ok(n.to_string())
}

#[derive(Serialize)]
pub struct CreatedUser {
    pub user: UserDto,
    /// False if the account was created but the email could not be sent;
    /// use "reset password" to send a new one-time password.
    pub email_sent: bool,
}

pub async fn add_to_main_chat(st: &AppState, user_id: &str) -> AppResult<()> {
    sqlx::query(
        "INSERT OR IGNORE INTO conversation_members (conversation_id, user_id, joined_at) SELECT id, ?, ? FROM conversations WHERE kind = 'main'",
    )
    .bind(user_id)
    .bind(db::now_ms())
    .execute(&st.db)
    .await?;
    Ok(())
}

/// Creates a user and emails them an auto-generated one-time password.
pub async fn create_user_internal(
    st: &AppState,
    actor_id: Option<&str>,
    req: CreateUserRequest,
) -> AppResult<CreatedUser> {
    let email = normalize_email(&req.email)?;
    let full_name = clean_name(&req.full_name)?;
    let otp = auth::generate_otp();
    let hash = auth::hash_password(&otp)?;
    let now = db::now_ms();
    let id = db::new_id();
    let (def_create, def_delete) = default_task_rights(st, req.role);

    let res = sqlx::query(
        "INSERT INTO users (id, email, full_name, role, password_hash, must_change_password, otp_expires_at, created_at, updated_at,
                            can_create_tasks, can_delete_tasks)
         VALUES (?,?,?,?,?,1,?,?,?,?,?)",
    )
    .bind(&id)
    .bind(&email)
    .bind(&full_name)
    .bind(req.role.as_str())
    .bind(&hash)
    .bind(now + st.config.otp_valid_hours * db::HOUR_MS)
    .bind(now)
    .bind(now)
    .bind(req.can_create_tasks.unwrap_or(def_create))
    .bind(req.can_delete_tasks.unwrap_or(def_delete))
    .execute(&st.db)
    .await;
    if let Err(sqlx::Error::Database(e)) = &res {
        if e.is_unique_violation() {
            return Err(AppError::Conflict(
                "A user with this email already exists".into(),
            ));
        }
    }
    res?;
    add_to_main_chat(st, &id).await?;
    st.hub.send_to_all(&prime_shared::ServerEvent::UsersChanged);
    db::audit(
        &st.db,
        actor_id,
        "user.create",
        Some(&id),
        Some(&format!("{email} as {}", req.role.as_str())),
    )
    .await?;

    let email_sent = match st
        .mailer
        .send_welcome(&email, &full_name, &otp, st.config.otp_valid_hours)
        .await
    {
        Ok(()) => true,
        Err(e) => {
            tracing::error!("welcome email to {email} failed: {e:#}");
            false
        }
    };
    Ok(CreatedUser {
        user: find_user(&st.db, &id).await?.into_dto(),
        email_sent,
    })
}

async fn create_user(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(req): Json<CreateUserRequest>,
) -> AppResult<Json<CreatedUser>> {
    if !me.role.can_manage_users() {
        return Err(AppError::forbidden("Only administrators can create users"));
    }
    if !me.role.can_assign_role(req.role) {
        return Err(AppError::forbidden("You cannot assign that role"));
    }
    Ok(Json(create_user_internal(&st, Some(&me.id), req).await?))
}

async fn update_user(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
    Json(req): Json<UpdateUserRequest>,
) -> AppResult<Json<UserDto>> {
    let target = find_user(&st.db, &id).await?;
    let is_self = target.id == me.id;
    let admin_fields = req.role.is_some()
        || req.is_active.is_some()
        || req.can_create_tasks.is_some()
        || req.can_delete_tasks.is_some();

    // Anyone may rename themselves; everything else needs user-management rights.
    if admin_fields {
        if is_self {
            return Err(AppError::forbidden(
                "You cannot change your own role, status or permissions",
            ));
        }
        if !me.role.can_modify_user(target.role()) {
            return Err(AppError::forbidden("You cannot modify this user"));
        }
        if let Some(r) = req.role {
            if !me.role.can_assign_role(r) {
                return Err(AppError::forbidden("You cannot assign that role"));
            }
        }
        if target.is_pending() && req.is_active == Some(true) {
            return Err(AppError::bad(
                "Use 'Approve' for sign-ups waiting for approval",
            ));
        }
    } else if !is_self && req.full_name.is_some() && !me.role.can_modify_user(target.role()) {
        return Err(AppError::forbidden("You cannot modify this user"));
    }

    let now = db::now_ms();
    if let Some(name) = &req.full_name {
        sqlx::query("UPDATE users SET full_name = ?, updated_at = ? WHERE id = ?")
            .bind(clean_name(name)?)
            .bind(now)
            .bind(&id)
            .execute(&st.db)
            .await?;
    }
    if let Some(r) = req.role {
        // A role change resets task authorities to that role's defaults,
        // unless the same request sets them explicitly (below).
        let (c, d) = default_task_rights(&st, r);
        sqlx::query("UPDATE users SET role = ?, can_create_tasks = ?, can_delete_tasks = ?, updated_at = ? WHERE id = ?")
            .bind(r.as_str()).bind(c).bind(d).bind(now).bind(&id)
            .execute(&st.db).await?;
        db::audit(
            &st.db,
            Some(&me.id),
            "user.role",
            Some(&id),
            Some(r.as_str()),
        )
        .await?;
    }
    if let Some(v) = req.can_create_tasks {
        sqlx::query("UPDATE users SET can_create_tasks = ?, updated_at = ? WHERE id = ?")
            .bind(v)
            .bind(now)
            .bind(&id)
            .execute(&st.db)
            .await?;
        db::audit(
            &st.db,
            Some(&me.id),
            "user.can_create_tasks",
            Some(&id),
            Some(&v.to_string()),
        )
        .await?;
    }
    if let Some(v) = req.can_delete_tasks {
        sqlx::query("UPDATE users SET can_delete_tasks = ?, updated_at = ? WHERE id = ?")
            .bind(v)
            .bind(now)
            .bind(&id)
            .execute(&st.db)
            .await?;
        db::audit(
            &st.db,
            Some(&me.id),
            "user.can_delete_tasks",
            Some(&id),
            Some(&v.to_string()),
        )
        .await?;
    }
    if let Some(active) = req.is_active {
        sqlx::query("UPDATE users SET is_active = ?, updated_at = ? WHERE id = ?")
            .bind(active)
            .bind(now)
            .bind(&id)
            .execute(&st.db)
            .await?;
        if !active {
            auth::revoke_all_refresh_tokens(&st, &id).await?;
            st.hub.disconnect_user(&id);
        }
        db::audit(
            &st.db,
            Some(&me.id),
            if active {
                "user.activate"
            } else {
                "user.deactivate"
            },
            Some(&id),
            None,
        )
        .await?;
    }
    st.hub
        .send_to_user(&id, &prime_shared::ServerEvent::AccountUpdated);
    st.hub.send_to_all(&prime_shared::ServerEvent::UsersChanged);
    Ok(Json(find_user(&st.db, &id).await?.into_dto()))
}

#[derive(Serialize)]
struct ResetResult {
    email_sent: bool,
}

/// Higher roles reset a lower role's password: a new OTP is emailed and all sessions end.
async fn admin_reset_password(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<ResetResult>> {
    let target = find_user(&st.db, &id).await?;
    if target.id == me.id {
        return Err(AppError::bad("Use 'change password' for your own account"));
    }
    if target.is_pending() {
        return Err(AppError::bad("This sign-up hasn't been approved yet"));
    }
    if !me.role.can_reset_password_of(target.role()) {
        return Err(AppError::forbidden("You cannot reset this user's password"));
    }
    let otp = auth::generate_otp();
    let now = db::now_ms();
    sqlx::query("UPDATE users SET password_hash = ?, must_change_password = 1, otp_expires_at = ?, updated_at = ? WHERE id = ?")
        .bind(auth::hash_password(&otp)?)
        .bind(now + st.config.otp_valid_hours * db::HOUR_MS)
        .bind(now)
        .bind(&id)
        .execute(&st.db)
        .await?;
    auth::revoke_all_refresh_tokens(&st, &id).await?;
    db::audit(&st.db, Some(&me.id), "user.reset_password", Some(&id), None).await?;

    let email_sent = st
        .mailer
        .send_admin_reset(
            &target.email,
            &target.full_name,
            &otp,
            &me.full_name,
            st.config.otp_valid_hours,
        )
        .await
        .map_err(|e| tracing::error!("reset email failed: {e:#}"))
        .is_ok();
    Ok(Json(ResetResult { email_sent }))
}

async fn pending_target(st: &AppState, me: &auth::AuthUser, id: &str) -> AppResult<UserRow> {
    if !me.role.can_manage_users() {
        return Err(AppError::forbidden(
            "Only administrators can approve sign-ups",
        ));
    }
    let u = find_user(&st.db, id).await?;
    if !u.is_pending() {
        return Err(AppError::bad("This account is not waiting for approval"));
    }
    Ok(u)
}

/// Approves a self-registered account: it can sign in from now on.
async fn approve_user(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<UserDto>> {
    let u = pending_target(&st, &me, &id).await?;
    sqlx::query(
        "UPDATE users SET approval_status = 'approved', is_active = 1, updated_at = ? WHERE id = ?",
    )
    .bind(db::now_ms())
    .bind(&id)
    .execute(&st.db)
    .await?;
    add_to_main_chat(&st, &id).await?;
    st.hub.send_to_all(&prime_shared::ServerEvent::UsersChanged);
    db::audit(
        &st.db,
        Some(&me.id),
        "user.approve",
        Some(&id),
        Some(&u.email),
    )
    .await?;
    if let Err(e) = st.mailer.send_signup_approved(&u.email, &u.full_name).await {
        tracing::error!("approval email failed: {e:#}");
    }
    Ok(Json(find_user(&st.db, &id).await?.into_dto()))
}

/// Rejects a sign-up: the account is removed (it was never used).
async fn reject_user(
    State(st): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let u = pending_target(&st, &me, &id).await?;
    let mut tx = st.db.begin().await?;
    // The audit trail keeps the record (by email) but no longer points at the removed account.
    sqlx::query("UPDATE audit_log SET actor_id = NULL WHERE actor_id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM users WHERE id = ? AND approval_status = 'pending'")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    st.hub.send_to_all(&prime_shared::ServerEvent::UsersChanged);
    db::audit(&st.db, Some(&me.id), "user.reject", None, Some(&u.email)).await?;
    if let Err(e) = st.mailer.send_signup_rejected(&u.email, &u.full_name).await {
        tracing::error!("rejection email failed: {e:#}");
    }
    Ok(Json(json!({ "ok": true })))
}

/// Tells every active administrator about a new sign-up waiting for approval.
pub async fn notify_admins_of_signup(
    st: &AppState,
    user_id: &str,
    name: &str,
    email: &str,
) -> AppResult<()> {
    let admins: Vec<(String,)> =
        sqlx::query_as("SELECT id FROM users WHERE role IN ('super_admin','admin') AND is_active = 1 AND approval_status = 'approved'")
            .fetch_all(&st.db)
            .await?;
    notify_users(
        st,
        admins.into_iter().map(|a| a.0),
        None,
        &Notification {
            kind: "user_signup",
            title: format!("New sign-up: {name}"),
            body: format!("{email} registered and is waiting for your approval (Users page)."),
            data: BTreeMap::from([("user_id".to_string(), user_id.to_string())]),
        },
    )
    .await?;
    Ok(())
}
