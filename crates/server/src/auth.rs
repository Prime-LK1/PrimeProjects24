//! Password hashing, one-time passwords, JWT access tokens, refresh tokens and
//! the request extractors that identify the signed-in user.

use crate::{db, error::AppError, state::AppState};
use anyhow::anyhow;
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{extract::FromRequestParts, http::request::Parts};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use prime_shared::Role;
use rand::{distributions::Uniform, Rng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

// ---------------------------------------------------------------- passwords

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow!("hash error: {e}"))
}

/// Runs a full password check against a throwaway hash, so a login for an
/// unknown email takes as long as one for a real account.
pub fn dummy_verify(password: &str) {
    static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let hash = DUMMY.get_or_init(|| hash_password("dummy-password-1").unwrap_or_default());
    let _ = verify_password(password, hash);
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        })
        .unwrap_or(false)
}

/// Basic policy: at least 8 characters, containing a letter and a digit.
pub fn validate_new_password(p: &str) -> Result<(), AppError> {
    if p.chars().count() < 8 {
        return Err(AppError::bad("Password must be at least 8 characters"));
    }
    if !p.chars().any(|c| c.is_alphabetic()) || !p.chars().any(|c| c.is_ascii_digit()) {
        return Err(AppError::bad(
            "Password must contain at least one letter and one number",
        ));
    }
    Ok(())
}

/// Auto-generated one-time password (no look-alike characters such as 0/O, 1/l/I).
pub fn generate_otp() -> String {
    const CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
    let mut rng = rand::thread_rng();
    let mut s: String = (0..10)
        .map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char)
        .collect();
    // guarantee the generated password satisfies the policy
    s.push(rng.gen_range(b'2'..=b'9') as char);
    s
}

/// 6-digit numeric code for "forgot password".
pub fn generate_reset_code() -> String {
    let mut rng = rand::thread_rng();
    (0..6)
        .map(|_| rng.sample(Uniform::new_inclusive(0, 9)).to_string())
        .collect()
}

pub fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

pub fn random_token() -> String {
    let bytes: [u8; 32] = rand::thread_rng().gen();
    hex::encode(bytes)
}

// ---------------------------------------------------------------- JWT

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub exp: i64,
    pub iat: i64,
}

pub fn issue_access_token(state: &AppState, user_id: &str) -> anyhow::Result<String> {
    let now = db::now_ms() / 1000;
    let claims = Claims {
        sub: user_id.to_string(),
        iat: now,
        exp: now + state.config.access_token_minutes * 60,
    };
    Ok(encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(state.config.jwt_secret.as_bytes()),
    )?)
}

fn decode_access_token(state: &AppState, token: &str) -> Option<Claims> {
    decode::<Claims>(
        token,
        &DecodingKey::from_secret(state.config.jwt_secret.as_bytes()),
        &Validation::default(),
    )
    .ok()
    .map(|d| d.claims)
}

/// Creates a refresh token, stores its hash and returns the plain token.
pub async fn issue_refresh_token(state: &AppState, user_id: &str) -> anyhow::Result<String> {
    let token = random_token();
    let now = db::now_ms();
    sqlx::query("INSERT INTO refresh_tokens (id, user_id, token_hash, expires_at, created_at) VALUES (?,?,?,?,?)")
        .bind(db::new_id())
        .bind(user_id)
        .bind(sha256_hex(&token))
        .bind(now + state.config.refresh_token_days * db::DAY_MS)
        .bind(now)
        .execute(&state.db)
        .await?;
    Ok(token)
}

pub async fn revoke_all_refresh_tokens(state: &AppState, user_id: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE refresh_tokens SET revoked = 1 WHERE user_id = ?")
        .bind(user_id)
        .execute(&state.db)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------- extractors

/// The signed-in user, loaded fresh from the database on every request, so
/// deactivation and role changes take effect immediately.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: String,
    pub full_name: String,
    pub role: Role,
    pub must_change_password: bool,
    /// Effective task authorities (admins always have both).
    pub can_create_tasks: bool,
    pub can_delete_tasks: bool,
}

/// Signed-in user who may still have to change their one-time password.
/// Only used by the few endpoints allowed before the first password change.
pub struct PendingUser(pub AuthUser);

/// Signed-in user with a permanent password (the normal case).
pub struct CurrentUser(pub AuthUser);

fn bearer(parts: &Parts) -> Option<&str> {
    parts
        .headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
}

async fn load_user(parts: &Parts, state: &AppState) -> Result<AuthUser, AppError> {
    let token = bearer(parts).ok_or(AppError::Unauthorized)?;
    user_from_token(state, token).await
}

/// Validates an access token and loads the (active) user it belongs to.
pub async fn user_from_token(state: &AppState, token: &str) -> Result<AuthUser, AppError> {
    let claims = decode_access_token(state, token).ok_or(AppError::Unauthorized)?;
    type Row = (String, String, String, bool, bool, bool, bool);
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, full_name, role, must_change_password, is_active, can_create_tasks, can_delete_tasks FROM users WHERE id = ?",
    )
    .bind(&claims.sub)
    .fetch_optional(&state.db)
    .await?;
    let (id, full_name, role, must_change_password, is_active, can_create, can_delete) =
        row.ok_or(AppError::Unauthorized)?;
    if !is_active {
        return Err(AppError::Unauthorized);
    }
    let role = Role::parse(&role).ok_or_else(|| anyhow!("bad role in db"))?;
    Ok(AuthUser {
        id,
        full_name,
        must_change_password,
        can_create_tasks: role.can_manage_users() || can_create,
        can_delete_tasks: role.can_manage_users() || can_delete,
        role,
    })
}

/// Like `CurrentUser`, but also accepts the token as `?token=…` in the URL.
/// Used for the WebSocket and file downloads (e.g. `<img src>`), where
/// setting an Authorization header is not always possible.
pub struct TokenUser(pub AuthUser);

impl FromRequestParts<AppState> for TokenUser {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let from_query = parts.uri.query().and_then(|q| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix("token="))
                .map(str::to_string)
        });
        let token = match bearer(parts) {
            Some(t) => t.to_string(),
            None => from_query.ok_or(AppError::Unauthorized)?,
        };
        let user = user_from_token(state, &token).await?;
        if user.must_change_password {
            return Err(AppError::forbidden(
                "You must change your one-time password before continuing",
            ));
        }
        Ok(TokenUser(user))
    }
}

impl FromRequestParts<AppState> for PendingUser {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(PendingUser(load_user(parts, state).await?))
    }
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let user = load_user(parts, state).await?;
        if user.must_change_password {
            return Err(AppError::forbidden(
                "You must change your one-time password before continuing",
            ));
        }
        Ok(CurrentUser(user))
    }
}
