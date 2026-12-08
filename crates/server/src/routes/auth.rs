use crate::{
    auth::{self, PendingUser},
    db,
    error::{AppError, AppResult},
    routes::users::{self, find_user, UserRow},
    state::AppState,
};
use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use prime_shared::Role;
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
        .route("/api/auth/register", post(register))
        .route("/api/auth/register/verify", post(register_verify))
        .route("/api/public-config", get(public_config))
        .route("/api/auth/qr", post(create_qr_login))
        .route("/api/auth/qr/redeem", post(redeem_qr_login))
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

/// The client's address: first X-Forwarded-For entry (set by the HTTPS proxy), else the TCP peer.
pub fn client_ip(headers: &axum::http::HeaderMap, peer: std::net::SocketAddr) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| peer.ip().to_string())
}

fn too_many(ms: i64) -> AppError {
    let minutes = (ms + 59_999) / 60_000;
    AppError::TooMany(format!(
        "Too many failed sign-in attempts. Please wait {minutes} minute{} and try again, or use 'Forgot password?'.",
        if minutes == 1 { "" } else { "s" }
    ))
}

async fn login(
    State(st): State<AppState>,
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    headers: axum::http::HeaderMap,
    Json(req): Json<LoginRequest>,
) -> AppResult<Json<TokenResponse>> {
    let email_key = format!("email:{}", req.email.trim().to_lowercase());
    let ip_key = format!("ip:{}", client_ip(&headers, peer));
    if let Some(ms) = st.limiter.locked_for(&email_key).or_else(|| st.limiter.locked_for(&ip_key)) {
        return Err(too_many(ms));
    }
    let fail = || {
        st.limiter.fail(&email_key, crate::limiter::EMAIL_LIMIT);
        st.limiter.fail(&ip_key, crate::limiter::IP_LIMIT);
        AppError::BadRequest("Incorrect email or password".into())
    };
    let invalid = fail;
    let row: Option<(String, String, bool, bool, Option<i64>, String)> = sqlx::query_as(
        "SELECT id, password_hash, is_active, must_change_password, otp_expires_at, approval_status FROM users WHERE email = ?",
    )
    .bind(req.email.trim())
    .fetch_optional(&st.db)
    .await?;

    let Some((id, hash, active, must_change, otp_expires, approval)) = row else {
        // Spend comparable time so response timing doesn't reveal which emails exist.
        auth::dummy_verify(&req.password);
        return Err(invalid());
    };
    if !auth::verify_password(&req.password, &hash) {
        return Err(invalid());
    }
    st.limiter.clear(&email_key);
    if approval == "pending" {
        return Err(AppError::forbidden(
            "Your account is waiting for an administrator to approve it. You'll get an email when it's approved.",
        ));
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
        tracing::info!("password reset requested for {:?}: no active account with that email", req.email.trim());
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
        tracing::info!("password reset for {}: a code was already sent less than a minute ago", user.email);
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
    } else {
        tracing::info!("password reset code emailed to {}", user.email);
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

// ---------------------------------------------------------------- self-registration

const SIGNUP_CODE_MINUTES: i64 = 30;

/// Shown on the sign-in screen (no sign-in needed): whether "Create account" is offered.
async fn public_config(State(st): State<AppState>) -> Json<prime_shared::PublicConfig> {
    Json(prime_shared::PublicConfig {
        signup_mode: st.config.signup_mode.clone(),
        allowed_email_domains: st.config.allowed_email_domains.clone(),
    })
}

fn check_signup_allowed(st: &AppState, email: &str) -> AppResult<()> {
    if st.config.signup_mode == "off" {
        return Err(AppError::forbidden(
            "Self-registration is turned off. Ask an administrator to create your account.",
        ));
    }
    let domains = &st.config.allowed_email_domains;
    let domain = email.rsplit('@').next().unwrap_or("");
    if !domains.is_empty() && !domains.iter().any(|d| d == domain) {
        let list = domains
            .iter()
            .map(|d| format!("@{d}"))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(AppError::bad(format!(
            "Only company email addresses can sign up ({list})"
        )));
    }
    Ok(())
}

/// Step 1: emails a 6-digit code. Answers the same way whether or not the email
/// already has an account, so it can't be used to find out who is registered.
async fn register(
    State(st): State<AppState>,
    Json(req): Json<prime_shared::RegisterRequest>,
) -> AppResult<Json<Value>> {
    let email = users::normalize_email(&req.email)?;
    let full_name = users::clean_name(&req.full_name)?;
    check_signup_allowed(&st, &email)?;
    let reply = Json(json!({
        "ok": true,
        "message": format!("We've emailed a 6-digit code to {email}. It expires in {SIGNUP_CODE_MINUTES} minutes."),
    }));

    let existing: Option<(String, String)> =
        sqlx::query_as("SELECT full_name, approval_status FROM users WHERE email = ?")
            .bind(&email)
            .fetch_optional(&st.db)
            .await?;
    if let Some((name, approval)) = existing {
        if approval == "approved" {
            if let Err(e) = st.mailer.send_signup_exists(&email, &name).await {
                tracing::error!("signup-exists email failed: {e:#}");
            }
        }
        return Ok(reply);
    }

    let now = db::now_ms();
    let (recent,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM signup_codes WHERE email = ? AND created_at > ?")
            .bind(&email)
            .bind(now - db::MINUTE_MS)
            .fetch_one(&st.db)
            .await?;
    if recent > 0 {
        return Ok(reply); // at most one code per minute
    }
    sqlx::query("UPDATE signup_codes SET used = 1 WHERE email = ? AND used = 0")
        .bind(&email)
        .execute(&st.db)
        .await?;
    let code = auth::generate_reset_code();
    sqlx::query("INSERT INTO signup_codes (id, email, full_name, code_hash, expires_at, created_at) VALUES (?,?,?,?,?,?)")
        .bind(db::new_id())
        .bind(&email)
        .bind(&full_name)
        .bind(auth::sha256_hex(&format!("signup:{email}:{code}")))
        .bind(now + SIGNUP_CODE_MINUTES * db::MINUTE_MS)
        .bind(now)
        .execute(&st.db)
        .await?;
    if let Err(e) = st.mailer.send_signup_code(&email, &full_name, &code).await {
        tracing::error!("signup code email failed: {e:#}");
        return Err(AppError::Internal(anyhow::anyhow!(
            "Could not send the email. Please try again later."
        )));
    }
    Ok(reply)
}

/// Step 2: checks the code, creates the account with the chosen password.
/// SIGNUP_MODE=open → signed in right away; approval → waits for an administrator.
async fn register_verify(
    State(st): State<AppState>,
    Json(req): Json<prime_shared::RegisterVerifyRequest>,
) -> AppResult<Json<prime_shared::RegisterResult>> {
    let invalid = || AppError::bad("The code is invalid or has expired. Request a new one.");
    let email = users::normalize_email(&req.email)?;
    check_signup_allowed(&st, &email)?;
    let row: Option<(String, String, String, i64, i64)> = sqlx::query_as(
        "SELECT id, full_name, code_hash, expires_at, attempts FROM signup_codes
          WHERE email = ? AND used = 0 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(&email)
    .fetch_optional(&st.db)
    .await?;
    let (code_id, full_name, code_hash, expires_at, attempts) = row.ok_or_else(invalid)?;
    if expires_at < db::now_ms() || attempts >= RESET_CODE_MAX_ATTEMPTS {
        return Err(invalid());
    }
    if auth::sha256_hex(&format!("signup:{email}:{}", req.code.trim())) != code_hash {
        sqlx::query("UPDATE signup_codes SET attempts = attempts + 1 WHERE id = ?")
            .bind(&code_id)
            .execute(&st.db)
            .await?;
        return Err(invalid());
    }
    auth::validate_new_password(&req.password)?;

    let open = st.config.signup_mode == "open";
    let (can_create, can_delete) = users::default_task_rights(&st, Role::Member);
    let id = db::new_id();
    let now = db::now_ms();
    let res = sqlx::query(
        "INSERT INTO users (id, email, full_name, role, password_hash, must_change_password, is_active, approval_status,
                            registered_via, can_create_tasks, can_delete_tasks, created_at, updated_at)
         VALUES (?,?,?,'member',?,0,?,?,'self',?,?,?,?)",
    )
    .bind(&id)
    .bind(&email)
    .bind(&full_name)
    .bind(auth::hash_password(&req.password)?)
    .bind(open)
    .bind(if open { "approved" } else { "pending" })
    .bind(can_create)
    .bind(can_delete)
    .bind(now)
    .bind(now)
    .execute(&st.db)
    .await;
    if let Err(sqlx::Error::Database(e)) = &res {
        if e.is_unique_violation() {
            return Err(AppError::Conflict(
                "This email already has an account. Sign in, or use 'Forgot password?'.".into(),
            ));
        }
    }
    res?;
    sqlx::query("UPDATE signup_codes SET used = 1 WHERE id = ?")
        .bind(&code_id)
        .execute(&st.db)
        .await?;
    db::audit(&st.db, Some(&id), "user.signup", Some(&id), Some(&email)).await?;
    // Open sign-up: everyone can pick the new user right away. Approval mode: admins see the request.
    st.hub.send_to_all(&prime_shared::ServerEvent::UsersChanged);

    if open {
        users::add_to_main_chat(&st, &id).await?;
        sqlx::query("UPDATE users SET last_login_at = ? WHERE id = ?")
            .bind(now)
            .bind(&id)
            .execute(&st.db)
            .await?;
        return Ok(Json(prime_shared::RegisterResult {
            status: "active".into(),
            message: "Your account is ready.".into(),
            tokens: Some(token_response(&st, &id).await?),
        }));
    }
    users::notify_admins_of_signup(&st, &id, &full_name, &email).await?;
    Ok(Json(prime_shared::RegisterResult {
        status: "pending_approval".into(),
        message: "Thanks! Your email is confirmed. An administrator needs to approve your account — you'll get an email when you can sign in.".into(),
        tokens: None,
    }))
}

// ---------------------------------------------------------------- sign in on a phone by QR code

const QR_LOGIN_SECONDS: i64 = 120;

#[derive(serde::Deserialize)]
struct QrRequest {
    /// Server address the phone should use (the desktop may be on `localhost`).
    server: String,
}

/// Desktop: creates a single-use sign-in code (valid 2 minutes) and its QR image.
async fn create_qr_login(
    State(st): State<AppState>,
    crate::auth::CurrentUser(me): crate::auth::CurrentUser,
    Json(req): Json<QrRequest>,
) -> AppResult<Json<Value>> {
    let server = req.server.trim().trim_end_matches('/');
    if !(server.starts_with("http://") || server.starts_with("https://")) || server.len() > 300 {
        return Err(AppError::bad(
            "Server address must start with http:// or https://",
        ));
    }
    let token = auth::random_token();
    let now = db::now_ms();
    let expires_at = now + QR_LOGIN_SECONDS * 1000;
    // Only the newest code per user works.
    sqlx::query("DELETE FROM qr_logins WHERE user_id = ? OR expires_at < ?")
        .bind(&me.id)
        .bind(now)
        .execute(&st.db)
        .await?;
    sqlx::query("INSERT INTO qr_logins (id, user_id, token_hash, expires_at, created_at) VALUES (?,?,?,?,?)")
        .bind(db::new_id())
        .bind(&me.id)
        .bind(auth::sha256_hex(&token))
        .bind(expires_at)
        .bind(now)
        .execute(&st.db)
        .await?;
    let enc = |s: &str| -> String {
        s.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    };
    let url = format!(
        "primeprojects24://login?server={}&token={token}",
        enc(server)
    );
    let svg = qrcode::QrCode::new(url.as_bytes())
        .map_err(|e| anyhow::anyhow!("QR error: {e}"))?
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(260, 260)
        .quiet_zone(true)
        .build();
    Ok(Json(
        json!({ "url": url, "svg": svg, "expires_at": expires_at }),
    ))
}

#[derive(serde::Deserialize)]
struct QrRedeem {
    token: String,
}

/// Phone: exchanges a scanned code for a normal session (single use).
async fn redeem_qr_login(
    State(st): State<AppState>,
    Json(req): Json<QrRedeem>,
) -> AppResult<Json<TokenResponse>> {
    let invalid = || {
        AppError::bad(
            "This QR code has expired or was already used. Show a new one on the desktop.",
        )
    };
    let now = db::now_ms();
    // Mark it used in the same statement that checks it, so it can only be used once.
    let row: Option<(String,)> = sqlx::query_as(
        "UPDATE qr_logins SET used_at = ? WHERE token_hash = ? AND used_at IS NULL AND expires_at >= ? RETURNING user_id",
    )
    .bind(now)
    .bind(auth::sha256_hex(req.token.trim()))
    .bind(now)
    .fetch_optional(&st.db)
    .await?;
    let (user_id,) = row.ok_or_else(invalid)?;
    let u = find_user(&st.db, &user_id).await?;
    if !u.is_active || u.approval_status != "approved" {
        return Err(AppError::forbidden("This account can't sign in"));
    }
    sqlx::query("UPDATE users SET last_login_at = ? WHERE id = ?")
        .bind(now)
        .bind(&user_id)
        .execute(&st.db)
        .await?;
    db::audit(
        &st.db,
        Some(&user_id),
        "user.qr_login",
        Some(&user_id),
        None,
    )
    .await?;
    st.hub
        .send_to_user(&user_id, &prime_shared::ServerEvent::QrLoginUsed);
    Ok(Json(token_response(&st, &user_id).await?))
}
