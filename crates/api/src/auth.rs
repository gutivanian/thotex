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
    http::{header::AUTHORIZATION, request::Parts},
    response::Json,
    routing::{get, post},
    Router,
};
use chrono::{Duration, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{error::ApiError, AppState};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/me", get(me).patch(update_me))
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
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .filter(|s| !s.is_empty())
            .ok_or_else(ApiError::unauthorized)?;

        let token_hash = sha256_hex(token);
        let row: Option<(Uuid,)> = sqlx::query_as(
            "SELECT u.id
             FROM sessions s
             JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = $1 AND s.expires_at > now()",
        )
        .bind(&token_hash)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;

        match row {
            Some((user_id,)) => Ok(AuthUser { user_id }),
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

async fn login(
    State(state): State<AppState>,
    Json(body): Json<LoginRequest>,
) -> Result<Json<LoginResponse>, ApiError> {
    let email = normalize_email(&body.email);

    let row: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, password_hash FROM users WHERE email = $1")
            .bind(&email)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;

    let (user_id, stored_hash) = match row {
        Some(r) => r,
        // Same generic message whether the account exists or not.
        None => return Err(ApiError::invalid_credentials()),
    };

    let password = body.password.clone();
    let verified =
        tokio::task::spawn_blocking(move || verify_password(&password, &stored_hash).is_ok())
            .await
            .map_err(|e| ApiError::internal(format!("verification task failed: {e}")))?;
    if !verified {
        return Err(ApiError::invalid_credentials());
    }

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

/// Trimmed display name, at most 80 characters; empty means none.
fn clean_display_name(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(80).collect())
}

fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

fn validate_email(email: &str) -> Result<(), ApiError> {
    if email.len() >= 3 && email.contains('@') && email.contains('.') {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "INVALID_EMAIL",
            "invalid email address",
        ))
    }
}

fn validate_password(password: &str) -> Result<(), ApiError> {
    if password.len() >= 8 {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "WEAK_PASSWORD",
            "password must be at least 8 characters",
        ))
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
