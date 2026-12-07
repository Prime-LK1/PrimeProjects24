use crate::{
    auth::{self, PendingUser},
    db,
    error::{AppError, AppResult},
    routes::users::{find_user, UserRow},
    state::AppState,
};
use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use prime_shared::{
    ChangePasswordRequest, ForgotPasswordRequest, LoginRequest, RefreshRequest,
    ResetPasswordRequest, TokenResponse, UserDto,
};
use serde_json::{json, Value};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/auth/login", post(login))
        .route("/api/auth/refresh", post(refresh))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/logout-all", post(logout_all))
        .route("/api/auth/change-password", post(change_password))
        .route("/api/auth/forgot-password", post(forgot_password))
        .route("/api/auth/reset-password", post(reset_password))
        .route("/api/me", get(me))
}

const RESET_CODE_MINUTES: i64 = 15;
const RESET_CODE_MAX_ATTEMPTS: i64 = 5;

async fn token_response(st: &AppState, user_id: &str) -> AppResult<TokenResponse> {
    Ok(TokenResponse {
        access_token: auth::issue_access_token(st, user_id)?,
        refresh_token: auth::issue_refresh_token(st, user_id).await?,
        expires_in: st.config.access_token_minutes * 60,
        user: find_user(&st.db, user_id).await?.into_dto(),
    })
}

async fn login(
    State(st): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> AppResult<Json<TokenResponse>> {
    let invalid = || AppError::BadRequest("Incorrect email or password".into());
    let row: Option<(String, String, bool, bool, Option<i64>)> = sqlx::query_as(
        "SELECT id, password_hash, is_active, must_change_password, otp_expires_at FROM users WHERE email = ?",
    )
    .bind(req.email.trim())
    .fetch_optional(&st.db)
    .await?;

    let Some((id, hash, active, must_change, otp_expires)) = row else {
        // Spend comparable time so response timing doesn't reveal which emails exist.
        auth::dummy_verify(&req.password);
        return Err(invalid());
    };
    if !auth::verify_password(&req.password, &hash) {
        return Err(invalid());
    }
    if !active {
        return Err(AppError::forbidden("This account has been deactivated"));
    }
    if must_change && otp_expires.is_some_and(|t| t < db::now_ms()) {
        return Err(AppError::forbidden(
            "Your one-time password has expired. Ask an administrator to reset it, or use 'Forgot password'.",
        ));
    }
    sqlx::query("UPDATE users SET last_login_at = ? WHERE id = ?")
        .bind(db::now_ms())
        .bind(&id)
        .execute(&st.db)
        .await?;
    Ok(Json(token_response(&st, &id).await?))
}

async fn refresh(
    State(st): State<AppState>,
    Json(req): Json<RefreshRequest>,
) -> AppResult<Json<TokenResponse>> {
    let hash = auth::sha256_hex(&req.refresh_token);
    let row: Option<(String, String, i64, bool)> = sqlx::query_as(
        "SELECT t.id, t.user_id, t.expires_at, u.is_active FROM refresh_tokens t JOIN users u ON u.id = t.user_id
         WHERE t.token_hash = ? AND t.revoked = 0",
    )
    .bind(&hash)
    .fetch_optional(&st.db)
    .await?;
    let (token_id, user_id, expires_at, active) = row.ok_or(AppError::Unauthorized)?;
    if expires_at < db::now_ms() || !active {
        return Err(AppError::Unauthorized);
    }
    // Rotate: the old refresh token can't be used again.
    sqlx::query("UPDATE refresh_tokens SET revoked = 1 WHERE id = ?")
        .bind(&token_id)
        .execute(&st.db)
        .await?;
    Ok(Json(token_response(&st, &user_id).await?))
}

async fn logout(
    State(st): State<AppState>,
    Json(req): Json<RefreshRequest>,
) -> AppResult<Json<Value>> {
    sqlx::query("UPDATE refresh_tokens SET revoked = 1 WHERE token_hash = ?")
        .bind(auth::sha256_hex(&req.refresh_token))
        .execute(&st.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

async fn logout_all(
    State(st): State<AppState>,
    PendingUser(me): PendingUser,
) -> AppResult<Json<Value>> {
    auth::revoke_all_refresh_tokens(&st, &me.id).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn me(State(st): State<AppState>, PendingUser(me): PendingUser) -> AppResult<Json<UserDto>> {
    Ok(Json(find_user(&st.db, &me.id).await?.into_dto()))
}

/// Works for both the first-login change of the one-time password and normal changes.
async fn change_password(
    State(st): State<AppState>,
    PendingUser(me): PendingUser,
    Json(req): Json<ChangePasswordRequest>,
) -> AppResult<Json<TokenResponse>> {
    let (hash,): (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = ?")
        .bind(&me.id)
        .fetch_one(&st.db)
        .await?;
    if !auth::verify_password(&req.current_password, &hash) {
        return Err(AppError::bad("Current password is incorrect"));
    }
    auth::validate_new_password(&req.new_password)?;
    if req.new_password == req.current_password {
        return Err(AppError::bad(
            "New password must be different from the current one",
        ));
    }
    set_password(&st, &me.id, &req.new_password).await?;
    db::audit(
        &st.db,
        Some(&me.id),
        "user.change_password",
        Some(&me.id),
        None,
    )
    .await?;
    // Other devices are signed out; this one gets fresh tokens.
    Ok(Json(token_response(&st, &me.id).await?))
}

async fn set_password(st: &AppState, user_id: &str, new_password: &str) -> AppResult<()> {
    sqlx::query("UPDATE users SET password_hash = ?, must_change_password = 0, otp_expires_at = NULL, updated_at = ? WHERE id = ?")
        .bind(auth::hash_password(new_password)?)
        .bind(db::now_ms())
        .bind(user_id)
        .execute(&st.db)
        .await?;
    auth::revoke_all_refresh_tokens(st, user_id).await?;
    Ok(())
}

async fn find_active_by_email(st: &AppState, email: &str) -> AppResult<Option<UserRow>> {
    let id: Option<(String,)> =
        sqlx::query_as("SELECT id FROM users WHERE email = ? AND is_active = 1")
            .bind(email.trim())
            .fetch_optional(&st.db)
            .await?;
    Ok(match id {
        Some((id,)) => Some(find_user(&st.db, &id).await?),
        None => None,
    })
}

/// Always answers the same way, so it can't be used to discover which emails exist.
async fn forgot_password(
    State(st): State<AppState>,
    Json(req): Json<ForgotPasswordRequest>,
) -> AppResult<Json<Value>> {
    let reply = Json(
        json!({ "ok": true, "message": "If that email belongs to an active account, a reset code has been sent." }),
    );
    let Some(user) = find_active_by_email(&st, &req.email).await? else {
        return Ok(reply);
    };

    let now = db::now_ms();
    // At most one code per minute per user.
    let (recent,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM password_reset_codes WHERE user_id = ? AND created_at > ?",
    )
    .bind(&user.id)
    .bind(now - db::MINUTE_MS)
    .fetch_one(&st.db)
    .await?;
    if recent > 0 {
        return Ok(reply);
    }
    // Older unused codes stop working.
    sqlx::query("UPDATE password_reset_codes SET used = 1 WHERE user_id = ? AND used = 0")
        .bind(&user.id)
        .execute(&st.db)
        .await?;

    let code = auth::generate_reset_code();
    sqlx::query("INSERT INTO password_reset_codes (id, user_id, code_hash, expires_at, created_at) VALUES (?,?,?,?,?)")
        .bind(db::new_id())
        .bind(&user.id)
        .bind(auth::sha256_hex(&format!("{}:{code}", user.id)))
        .bind(now + RESET_CODE_MINUTES * db::MINUTE_MS)
        .bind(now)
        .execute(&st.db)
        .await?;
    if let Err(e) = st
        .mailer
        .send_reset_code(&user.email, &user.full_name, &code)
        .await
    {
        tracing::error!("reset code email failed: {e:#}");
    }
    Ok(reply)
}

async fn reset_password(
    State(st): State<AppState>,
    Json(req): Json<ResetPasswordRequest>,
) -> AppResult<Json<Value>> {
    let invalid = || AppError::bad("The code is invalid or has expired");
    let user = find_active_by_email(&st, &req.email)
        .await?
        .ok_or_else(invalid)?;
    let row: Option<(String, String, i64, i64)> = sqlx::query_as(
        "SELECT id, code_hash, expires_at, attempts FROM password_reset_codes
         WHERE user_id = ? AND used = 0 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(&user.id)
    .fetch_optional(&st.db)
    .await?;
    let (code_id, code_hash, expires_at, attempts) = row.ok_or_else(invalid)?;
    if expires_at < db::now_ms() || attempts >= RESET_CODE_MAX_ATTEMPTS {
        return Err(invalid());
    }
    if auth::sha256_hex(&format!("{}:{}", user.id, req.code.trim())) != code_hash {
        sqlx::query("UPDATE password_reset_codes SET attempts = attempts + 1 WHERE id = ?")
            .bind(&code_id)
            .execute(&st.db)
            .await?;
        return Err(invalid());
    }
    auth::validate_new_password(&req.new_password)?;
    sqlx::query("UPDATE password_reset_codes SET used = 1 WHERE id = ?")
        .bind(&code_id)
        .execute(&st.db)
        .await?;
    set_password(&st, &user.id, &req.new_password).await?;
    db::audit(
        &st.db,
        Some(&user.id),
        "user.forgot_password_reset",
        Some(&user.id),
        None,
    )
    .await?;
    Ok(Json(
        json!({ "ok": true, "message": "Password updated. You can now sign in." }),
    ))
}
