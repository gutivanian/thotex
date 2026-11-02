//! Authentication: registration, login, and the `AuthUser` request extractor.
//!
//! Sessions are server-managed. Only the SHA-256 hash of the bearer token is
//! stored; the raw token is returned to the client exactly once at login.

use argon2::{
    password_hash::{rand_core::OsRng, SaltString},
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
};
use axum::{
    extract::{FromRequestParts, State},
    http::{header::AUTHORIZATION, request::Parts, HeaderMap, StatusCode},
    response::Json,
    routing::{get, post},
    Router,
};
use chrono::{Duration, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{error::ApiError, AppState};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me).patch(update_me))
        .route("/auth/password", axum::routing::post(change_password))
}

/// Authenticated user identity extracted from `Authorization: Bearer <token>`.
pub struct AuthUser {
    pub user_id: Uuid,
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = bearer_token(&parts.headers).ok_or_else(ApiError::unauthorized)?;

        let token_hash = sha256_hex(token);
        if let Some(user_id) = session_cache::get(&token_hash) {
            return Ok(AuthUser { user_id });
        }
        let row: Option<(Uuid, chrono::DateTime<Utc>)> = sqlx::query_as(
            "SELECT u.id, s.expires_at
             FROM sessions s
             JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = $1 AND s.expires_at > now()",
        )
        .bind(&token_hash)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;

        match row {
            Some((user_id, expires_at)) => {
                session_cache::put(&token_hash, user_id, expires_at);
                Ok(AuthUser { user_id })
            }
            None => Err(ApiError::unauthorized()),
        }
    }
}

#[derive(Deserialize)]
struct RegisterRequest {
    email: String,
    password: String,
    #[serde(default)]
    display_name: Option<String>,
}

#[derive(Serialize)]
struct RegisterResponse {
    user_id: Uuid,
}

async fn register(
    State(state): State<AppState>,
    Json(body): Json<RegisterRequest>,
) -> Result<(axum::http::StatusCode, Json<RegisterResponse>), ApiError> {
    let email = normalize_email(&body.email);
    validate_email(&email)?;
    validate_password(&body.password)?;

    let exists: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM users WHERE email = $1")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    if exists.is_some() {
        return Err(ApiError::conflict(
            "EMAIL_TAKEN",
            "email already registered",
        ));
    }

    // Argon2 is CPU-intensive; keep it off the async runtime threads.
    let password = body.password.clone();
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .map_err(|e| ApiError::internal(format!("hashing task failed: {e}")))?
        .map_err(|e| ApiError::internal(format!("hashing failed: {e}")))?;

    let row: (Uuid,) = sqlx::query_as(
        "INSERT INTO users (email, password_hash, display_name) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(&email)
    .bind(&password_hash)
    .bind(clean_display_name(body.display_name.as_deref()))
    .fetch_one(&state.pool)
    .await
    .map_err(|e| {
        if is_unique_violation(&e) {
            ApiError::conflict("EMAIL_TAKEN", "email already registered")
        } else {
            ApiError::internal(e)
        }
    })?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(RegisterResponse { user_id: row.0 }),
    ))
}

#[derive(Deserialize)]
struct LoginRequest {
    email: String,
    password: String,
}

#[derive(Serialize)]
struct LoginResponse {
    token: String,
    user_id: Uuid,
}

/// Failed sign-ins allowed per email within LOGIN_WINDOW before 429.
const MAX_FAILED_LOGINS: u32 = 10;
const LOGIN_WINDOW: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// Too many recent failures for this email?
fn login_blocked(state: &AppState, email: &str) -> bool {
    let attempts = state
        .login_attempts
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let blocked = match attempts.get(email) {
        Some((n, since)) => *n >= MAX_FAILED_LOGINS && since.elapsed() < LOGIN_WINDOW,
        None => false,
    };
    blocked
}

fn record_login_failure(state: &AppState, email: &str) {
    let mut attempts = state
        .login_attempts
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if attempts.len() > 10_000 {
        attempts.retain(|_, (_, since)| since.elapsed() < LOGIN_WINDOW);
    }
    let entry = attempts
        .entry(email.to_string())
        .or_insert((0, std::time::Instant::now()));
    if entry.1.elapsed() >= LOGIN_WINDOW {
        *entry = (0, std::time::Instant::now());
    }
    entry.0 += 1;
}

fn clear_login_failures(state: &AppState, email: &str) {
    state
        .login_attempts
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(email);
}

async fn login(
    State(state): State<AppState>,
    Json(body): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, ApiError> {
    let email = normalize_email(&body.email);
    if login_blocked(&state, &email) {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "TOO_MANY_ATTEMPTS",
            "too many failed sign-in attempts; try again in 15 minutes",
        ));
    }
    // Never spend Argon2 time on oversized input.
    if body.password.chars().count() > MAX_PASSWORD_CHARS {
        record_login_failure(&state, &email);
        return Err(ApiError::invalid_credentials());
    }

    let row: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, password_hash FROM users WHERE email = $1")
            .bind(&email)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;

    let (user_id, stored_hash) = match row {
        Some(r) => r,
        // Same generic message whether the account exists or not.
        None => {
            record_login_failure(&state, &email);
            return Err(ApiError::invalid_credentials());
        }
    };

    let password = body.password.clone();
    let verified =
        tokio::task::spawn_blocking(move || verify_password(&password, &stored_hash).is_ok())
            .await
            .map_err(|e| ApiError::internal(format!("verification task failed: {e}")))?;
    if !verified {
        record_login_failure(&state, &email);
        return Err(ApiError::invalid_credentials());
    }
    clear_login_failures(&state, &email);

    let token = new_token();
    let token_hash = sha256_hex(&token);
    let expires_at = Utc::now() + Duration::days(7);

    sqlx::query("INSERT INTO sessions (user_id, token_hash, expires_at) VALUES ($1, $2, $3)")
        .bind(user_id)
        .bind(&token_hash)
        .bind(expires_at)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;

    Ok(Json(LoginResponse { token, user_id }))
}

/// Revoke the session behind the presented bearer token.
async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, ApiError> {
    let token = bearer_token(&headers).ok_or_else(ApiError::unauthorized)?;
    let token_hash = sha256_hex(token);
    session_cache::forget(&token_hash);
    let res = sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(&token_hash)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    if res.rows_affected() == 0 {
        return Err(ApiError::unauthorized());
    }
    Ok(Json(json!({ "data": { "logged_out": true } })))
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|s| !s.is_empty())
}

#[derive(Serialize)]
struct MeResponse {
    user_id: Uuid,
    email: String,
    display_name: Option<String>,
}

async fn me(State(state): State<AppState>, auth: AuthUser) -> Result<Json<MeResponse>, ApiError> {
    let (email, display_name): (String, Option<String>) =
        sqlx::query_as("SELECT email, display_name FROM users WHERE id = $1")
            .bind(auth.user_id)
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    Ok(Json(MeResponse {
        user_id: auth.user_id,
        email,
        display_name,
    }))
}

#[derive(Deserialize)]
struct UpdateMeRequest {
    display_name: Option<String>,
}

async fn update_me(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<UpdateMeRequest>,
) -> Result<Json<MeResponse>, ApiError> {
    sqlx::query("UPDATE users SET display_name = $2 WHERE id = $1")
        .bind(auth.user_id)
        .bind(clean_display_name(body.display_name.as_deref()))
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    me(State(state), auth).await
}

#[derive(Deserialize)]
struct ChangePasswordRequest {
    current_password: String,
    new_password: String,
}

/// Change the password. The current one is required (repeated failures are
/// throttled like sign-in); every other session of the account is signed out,
/// the one making the request stays.
async fn change_password(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Json(body): Json<ChangePasswordRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let key = format!("password:{}", auth.user_id);
    if login_blocked(&state, &key) {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "TOO_MANY_ATTEMPTS",
            "too many wrong passwords; try again in 15 minutes",
        ));
    }
    validate_password(&body.new_password)?;
    let wrong = || ApiError::forbidden("WRONG_PASSWORD", "the current password is not correct");
    if body.current_password.chars().count() > MAX_PASSWORD_CHARS {
        record_login_failure(&state, &key);
        return Err(wrong());
    }
    let (stored_hash,): (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = $1")
        .bind(auth.user_id)
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let current = body.current_password.clone();
    let verified = tokio::task::spawn_blocking(move || verify_password(&current, &stored_hash).is_ok())
        .await
        .map_err(|e| ApiError::internal(format!("verification task failed: {e}")))?;
    if !verified {
        record_login_failure(&state, &key);
        return Err(wrong());
    }
    clear_login_failures(&state, &key);
    let new = body.new_password.clone();
    let new_hash = tokio::task::spawn_blocking(move || hash_password(&new))
        .await
        .map_err(|e| ApiError::internal(format!("hashing task failed: {e}")))?
        .map_err(|e| ApiError::internal(format!("hashing failed: {e}")))?;
    let keep = bearer_token(&headers).map(sha256_hex).unwrap_or_default();
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1")
        .bind(auth.user_id)
        .bind(&new_hash)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    let others = sqlx::query("DELETE FROM sessions WHERE user_id = $1 AND token_hash <> $2")
        .bind(auth.user_id)
        .bind(&keep)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?
        .rows_affected();
    tx.commit().await.map_err(ApiError::internal)?;
    session_cache::forget_user_except(auth.user_id, &keep);
    Ok(Json(json!({ "data": { "changed": true, "signed_out_sessions": others } })))
}

/// Trimmed display name, at most 80 characters; empty means none.
fn clean_display_name(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(80).collect())
}

fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// local@domain with a non-empty local part and a dotted domain whose labels
/// are all non-empty; no whitespace; at most 254 bytes.
fn validate_email(email: &str) -> Result<(), ApiError> {
    let shape_ok = match email.split_once('@') {
        Some((local, domain)) => {
            !local.is_empty()
                && !domain.contains('@')
                && domain.contains('.')
                && domain.split('.').all(|label| !label.is_empty())
        }
        None => false,
    };
    if shape_ok && email.len() <= 254 && !email.chars().any(char::is_whitespace) {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "INVALID_EMAIL",
            "invalid email address",
        ))
    }
}

/// Upper bound so a request can never buy unbounded Argon2 work.
const MAX_PASSWORD_CHARS: usize = 1024;

fn validate_password(password: &str) -> Result<(), ApiError> {
    let n = password.chars().count();
    if n < 8 {
        Err(ApiError::bad_request(
            "WEAK_PASSWORD",
            "password must be at least 8 characters",
        ))
    } else if n > MAX_PASSWORD_CHARS {
        Err(ApiError::bad_request(
            "PASSWORD_TOO_LONG",
            format!("password must be at most {MAX_PASSWORD_CHARS} characters"),
        ))
    } else {
        Ok(())
    }
}

fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &salt)?
        .to_string())
}

fn verify_password(password: &str, hash: &str) -> Result<(), argon2::password_hash::Error> {
    let parsed = PasswordHash::new(hash)?;
    Argon2::default().verify_password(password.as_bytes(), &parsed)
}

/// 32 cryptographically random bytes, hex-encoded for transport.
fn new_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn sha256_hex(input: &str) -> String {
    hex::encode(Sha256::digest(input.as_bytes()))
}

fn is_unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error()
        .and_then(|db| db.code())
        .is_some_and(|code| code == "23505")
}

/// Validated sessions, remembered briefly so a request does not wait for a
/// database round trip just to identify its user. An entry never outlives
/// the session's own expiry; logout removes it at once. A session revoked
/// directly in the database stops working within TTL.
mod session_cache {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use chrono::{DateTime, Utc};
    use uuid::Uuid;

    const TTL: Duration = Duration::from_secs(15);
    const MAX_ENTRIES: usize = 10_000;

    struct Entry {
        user_id: Uuid,
        until: Instant,
        expires_at: DateTime<Utc>,
    }

    fn map() -> &'static Mutex<HashMap<String, Entry>> {
        static MAP: OnceLock<Mutex<HashMap<String, Entry>>> = OnceLock::new();
        MAP.get_or_init(|| Mutex::new(HashMap::new()))
    }

    pub fn get(token_hash: &str) -> Option<Uuid> {
        let map = map().lock().unwrap_or_else(|e| e.into_inner());
        let e = map.get(token_hash)?;
        (e.until > Instant::now() && e.expires_at > Utc::now()).then_some(e.user_id)
    }

    pub fn put(token_hash: &str, user_id: Uuid, expires_at: DateTime<Utc>) {
        let mut map = map().lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= MAX_ENTRIES {
            let now = Instant::now();
            map.retain(|_, e| e.until > now);
            if map.len() >= MAX_ENTRIES {
                map.clear();
            }
        }
        map.insert(token_hash.to_string(), Entry { user_id, until: Instant::now() + TTL, expires_at });
    }

    pub fn forget(token_hash: &str) {
        map().lock().unwrap_or_else(|e| e.into_inner()).remove(token_hash);
    }

    /// Drop every cached session of a user except one (password change).
    pub fn forget_user_except(user_id: Uuid, keep: &str) {
        map()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|hash, e| e.user_id != user_id || hash == keep);
    }
}
