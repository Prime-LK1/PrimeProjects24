use crate::{
    auth::{self, CurrentUser},
    db,
    error::{AppError, AppResult},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    routing::{get, patch, post},
    Json, Router,
};
use prime_shared::{CreateUserRequest, Role, UpdateUserRequest, UserDto};
use serde::Serialize;
use sqlx::FromRow;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/users", get(list_users).post(create_user))
        .route("/api/users/{id}", patch(update_user).get(get_user))
        .route("/api/users/{id}/reset-password", post(admin_reset_password))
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
}

impl UserRow {
    pub fn role(&self) -> Role {
        Role::parse(&self.role).unwrap_or(Role::Member)
    }
    pub fn into_dto(self) -> UserDto {
        UserDto {
            role: self.role(),
            id: self.id,
            email: self.email,
            full_name: self.full_name,
            is_active: self.is_active,
            must_change_password: self.must_change_password,
            created_at: self.created_at,
            last_login_at: self.last_login_at,
        }
    }
}

const USER_COLS: &str =
    "id, email, full_name, role, is_active, must_change_password, created_at, last_login_at";

pub async fn find_user(db: &sqlx::SqlitePool, id: &str) -> AppResult<UserRow> {
    sqlx::query_as::<_, UserRow>(&format!("SELECT {USER_COLS} FROM users WHERE id = ?"))
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound("User"))
}

/// Directory of all users — used for personal chats and assigning tasks.
async fn list_users(
    State(st): State<AppState>,
    CurrentUser(_me): CurrentUser,
) -> AppResult<Json<Vec<UserDto>>> {
    let rows = sqlx::query_as::<_, UserRow>(&format!(
        "SELECT {USER_COLS} FROM users ORDER BY full_name COLLATE NOCASE"
    ))
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows.into_iter().map(UserRow::into_dto).collect()))
}

async fn get_user(
    State(st): State<AppState>,
    CurrentUser(_me): CurrentUser,
    Path(id): Path<String>,
) -> AppResult<Json<UserDto>> {
    Ok(Json(find_user(&st.db, &id).await?.into_dto()))
}

fn normalize_email(e: &str) -> AppResult<String> {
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

fn clean_name(n: &str) -> AppResult<String> {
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

    let res = sqlx::query(
        "INSERT INTO users (id, email, full_name, role, password_hash, must_change_password, otp_expires_at, created_at, updated_at)
         VALUES (?,?,?,?,?,1,?,?,?)",
    )
    .bind(&id)
    .bind(&email)
    .bind(&full_name)
    .bind(req.role.as_str())
    .bind(&hash)
    .bind(now + st.config.otp_valid_hours * db::HOUR_MS)
    .bind(now)
    .bind(now)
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

    // Everyone is a member of the company-wide main chat.
    sqlx::query("INSERT OR IGNORE INTO conversation_members (conversation_id, user_id, joined_at) SELECT id, ?, ? FROM conversations WHERE kind = 'main'")
        .bind(&id)
        .bind(now)
        .execute(&st.db)
        .await?;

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

    // Anyone may rename themselves; everything else needs user-management rights.
    let only_renaming_self = is_self && req.role.is_none() && req.is_active.is_none();
    if !only_renaming_self {
        if is_self {
            return Err(AppError::forbidden(
                "You cannot change your own role or active status",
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
        sqlx::query("UPDATE users SET role = ?, updated_at = ? WHERE id = ?")
            .bind(r.as_str())
            .bind(now)
            .bind(&id)
            .execute(&st.db)
            .await?;
        db::audit(
            &st.db,
            Some(&me.id),
            "user.role",
            Some(&id),
            Some(r.as_str()),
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
