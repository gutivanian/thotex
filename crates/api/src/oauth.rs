//! OAuth 2.1 for the MCP endpoint, as the MCP authorization spec asks of a
//! remote server (Claude.ai connectors and other MCP clients that sign in
//! instead of carrying a personal token):
//!
//! - discovery: `/.well-known/oauth-protected-resource` (RFC 9728) and
//!   `/.well-known/oauth-authorization-server` (RFC 8414);
//! - dynamic client registration: `POST /oauth/register` (RFC 7591), public
//!   clients only (no secret; PKCE instead);
//! - authorization: the SPA page `/oauth/authorize` asks the signed-in user
//!   and calls `POST /api/v1/oauth/approve`, which returns the redirect with
//!   a one-time code (10 minutes, S256 PKCE);
//! - `POST /oauth/token`: authorization_code and refresh_token grants
//!   (access 1 hour, refresh 30 days, rotated on use).
//!
//! `/mcp` accepts these access tokens as well as personal tokens. Codes and
//! tokens are stored as SHA-256 hashes. Users see and revoke connected apps
//! in Settings (`/api/v1/oauth/connections`).

use axum::{
    extract::{
        rejection::{FormRejection, JsonRejection},
        Path, Query, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Form, Json, Router,
};
use base64::Engine as _;
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{auth::AuthUser, error::ApiError, AppState};

const CODE_TTL_SECS: i64 = 600;
const ACCESS_TTL_SECS: i64 = 3600;
const REFRESH_TTL_DAYS: i64 = 30;
const SCOPE: &str = "mcp";

/// Discovery, registration and token endpoints (outside /api/v1).
pub fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/.well-known/oauth-protected-resource", get(protected_resource))
        .route("/.well-known/oauth-protected-resource/mcp", get(protected_resource))
        .route("/.well-known/oauth-authorization-server", get(authorization_server))
        .route("/.well-known/openid-configuration", get(authorization_server))
        .route("/oauth/register", post(register))
        .route("/oauth/token", post(token))
}

/// For the consent page and Settings (under /api/v1, signed in).
pub fn api_routes() -> Router<AppState> {
    Router::new()
        .route("/oauth/client", get(client_info))
        .route("/oauth/approve", post(approve))
        .route("/oauth/connections", get(connections))
        .route("/oauth/connections/{client_id}", axum::routing::delete(revoke))
}

/// The server's public address: THOTEX_PUBLIC_URL, or the request's host.
pub fn base_url(headers: &HeaderMap) -> String {
    if let Ok(u) = std::env::var("THOTEX_PUBLIC_URL") {
        let u = u.trim().trim_end_matches('/');
        if !u.is_empty() {
            return u.to_string();
        }
    }
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("localhost");
    let proto = headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).unwrap_or("http");
    format!("{proto}://{host}")
}

/// The WWW-Authenticate value for a 401 from /mcp: where to find the
/// authorization server.
pub fn challenge(headers: &HeaderMap) -> String {
    format!(
        "Bearer realm=\"ThoTeX MCP\", resource_metadata=\"{}/.well-known/oauth-protected-resource\"",
        base_url(headers)
    )
}

fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

fn random_token(prefix: &str) -> String {
    let mut b = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut b);
    format!("{prefix}{}", hex::encode(b))
}

/// An OAuth error response (RFC 6749 §5.2), not the API envelope.
fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "error": error, "error_description": description })),
    )
        .into_response()
}

async fn protected_resource(headers: HeaderMap) -> Json<Value> {
    let base = base_url(&headers);
    Json(json!({
        "resource": format!("{base}/mcp"),
        "authorization_servers": [base],
        "bearer_methods_supported": ["header"],
        "scopes_supported": [SCOPE],
        "resource_name": "ThoTeX",
    }))
}

async fn authorization_server(headers: HeaderMap) -> Json<Value> {
    let base = base_url(&headers);
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/oauth/authorize"),
        "token_endpoint": format!("{base}/oauth/token"),
        "registration_endpoint": format!("{base}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": [SCOPE],
    }))
}

/// A redirect URI a public client may register: https, or http on this
/// machine (native apps); absolute, no fragment.
fn valid_redirect(uri: &str) -> bool {
    let Ok(u) = reqwest::Url::parse(uri) else { return false };
    if u.fragment().is_some() || uri.len() > 2000 {
        return false;
    }
    match u.scheme() {
        "https" => u.host_str().is_some(),
        "http" => matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")),
        _ => false,
    }
}

#[derive(Deserialize)]
struct RegisterRequest {
    #[serde(default)]
    redirect_uris: Vec<String>,
    #[serde(default)]
    client_name: Option<String>,
}

async fn register(State(state): State<AppState>, body: Result<Json<RegisterRequest>, JsonRejection>) -> Response {
    let Ok(Json(body)) = body else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_client_metadata", "expected a JSON body");
    };
    if body.redirect_uris.is_empty() || body.redirect_uris.len() > 10 || !body.redirect_uris.iter().all(|u| valid_redirect(u)) {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_redirect_uri",
            "redirect_uris: 1–10 absolute https URLs (http only for localhost), no fragment",
        );
    }
    let name: Option<String> = body
        .client_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| n.chars().filter(|c| !c.is_control()).take(100).collect());
    let client_id = random_token("thx_client_");
    let saved = sqlx::query("INSERT INTO oauth_clients (client_id, client_name, redirect_uris) VALUES ($1, $2, $3)")
        .bind(&client_id)
        .bind(&name)
        .bind(&body.redirect_uris)
        .execute(&state.pool)
        .await;
    if saved.is_err() {
        return oauth_error(StatusCode::INTERNAL_SERVER_ERROR, "server_error", "could not register the client");
    }
    (
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({
            "client_id": client_id,
            "client_id_issued_at": chrono::Utc::now().timestamp(),
            "client_name": name,
            "redirect_uris": body.redirect_uris,
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        })),
    )
        .into_response()
}

async fn load_client(state: &AppState, client_id: &str) -> Result<Option<(Option<String>, Vec<String>)>, ApiError> {
    sqlx::query_as("SELECT client_name, redirect_uris FROM oauth_clients WHERE client_id = $1")
        .bind(client_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)
}

#[derive(Deserialize)]
struct ClientQuery {
    client_id: String,
    #[serde(default)]
    redirect_uri: Option<String>,
}

/// For the consent page: the client's name and whether the redirect URI is
/// one it registered (only then may the page redirect, even to say "denied").
async fn client_info(State(state): State<AppState>, _auth: AuthUser, Query(q): Query<ClientQuery>) -> Result<Json<Value>, ApiError> {
    let (name, uris) = load_client(&state, &q.client_id)
        .await?
        .ok_or_else(|| ApiError::not_found("client"))?;
    let redirect_ok = q.redirect_uri.as_deref().is_some_and(|r| uris.iter().any(|u| u == r));
    Ok(Json(json!({ "data": { "client_name": name, "redirect_ok": redirect_ok } })))
}

#[derive(Deserialize)]
struct ApproveRequest {
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    #[serde(default)]
    code_challenge_method: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

/// The signed-in user allowed the client: a one-time code, as the redirect.
async fn approve(State(state): State<AppState>, auth: AuthUser, headers: HeaderMap, Json(body): Json<ApproveRequest>) -> Result<Json<Value>, ApiError> {
    let (_, uris) = load_client(&state, &body.client_id)
        .await?
        .ok_or_else(|| ApiError::bad_request("INVALID_CLIENT", "unknown client"))?;
    if !uris.iter().any(|u| u == &body.redirect_uri) {
        return Err(ApiError::bad_request("INVALID_REDIRECT", "the redirect URI is not registered for this client"));
    }
    if body.code_challenge_method.as_deref().unwrap_or("S256") != "S256" {
        return Err(ApiError::bad_request("INVALID_REQUEST", "PKCE with S256 is required"));
    }
    let ch = &body.code_challenge;
    if !(43..=128).contains(&ch.len()) || !ch.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(ApiError::bad_request("INVALID_REQUEST", "invalid code_challenge"));
    }
    let code = random_token("thx_code_");
    sqlx::query(
        "INSERT INTO oauth_codes (code_hash, client_id, user_id, redirect_uri, code_challenge, scope, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(secs => $7))",
    )
    .bind(sha256_hex(&code))
    .bind(&body.client_id)
    .bind(auth.user_id)
    .bind(&body.redirect_uri)
    .bind(ch)
    .bind(body.scope.as_deref().unwrap_or(SCOPE))
    .bind(CODE_TTL_SECS as f64)
    .execute(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let mut url = reqwest::Url::parse(&body.redirect_uri).map_err(|_| ApiError::bad_request("INVALID_REDIRECT", "invalid redirect URI"))?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("code", &code);
        if let Some(s) = body.state.as_deref() {
            q.append_pair("state", s);
        }
        q.append_pair("iss", &base_url(&headers));
    }
    Ok(Json(json!({ "data": { "redirect": url.to_string() } })))
}

#[derive(Deserialize)]
struct TokenRequest {
    grant_type: String,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    redirect_uri: Option<String>,
    #[serde(default)]
    client_id: Option<String>,
    #[serde(default)]
    code_verifier: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
}

async fn issue(state: &AppState, client_id: &str, user_id: Uuid, scope: &str) -> Result<Value, ApiError> {
    let access = random_token("thx_at_");
    let refresh = random_token("thx_rt_");
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    for (hash, kind, secs) in [
        (sha256_hex(&access), "access", ACCESS_TTL_SECS),
        (sha256_hex(&refresh), "refresh", REFRESH_TTL_DAYS * 86_400),
    ] {
        sqlx::query(
            "INSERT INTO oauth_tokens (token_hash, kind, client_id, user_id, scope, expires_at)
             VALUES ($1, $2, $3, $4, $5, now() + make_interval(secs => $6))",
        )
        .bind(hash)
        .bind(kind)
        .bind(client_id)
        .bind(user_id)
        .bind(scope)
        .bind(secs as f64)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    }
    // Expired rows of this user go now and then.
    sqlx::query("DELETE FROM oauth_tokens WHERE user_id = $1 AND expires_at < now()")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": ACCESS_TTL_SECS,
        "refresh_token": refresh,
        "scope": scope,
    }))
}

async fn token(State(state): State<AppState>, form: Result<Form<TokenRequest>, FormRejection>) -> Response {
    let Ok(Form(req)) = form else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_request", "expected application/x-www-form-urlencoded");
    };
    let Some(client_id) = req.client_id.as_deref().filter(|c| !c.is_empty()) else {
        return oauth_error(StatusCode::UNAUTHORIZED, "invalid_client", "client_id is required");
    };
    let issued = match req.grant_type.as_str() {
        "authorization_code" => {
            let (Some(code), Some(verifier)) = (req.code.as_deref(), req.code_verifier.as_deref()) else {
                return oauth_error(StatusCode::BAD_REQUEST, "invalid_request", "code and code_verifier are required");
            };
            // One use only: the row goes whether or not the rest checks out.
            let row: Option<(String, Uuid, String, String, Option<String>, bool)> = sqlx::query_as(
                "DELETE FROM oauth_codes WHERE code_hash = $1
                 RETURNING client_id, user_id, redirect_uri, code_challenge, scope, expires_at > now()",
            )
            .bind(sha256_hex(code))
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
            let Some((c_client, user_id, c_redirect, challenge, scope, fresh)) = row else {
                return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant", "unknown or used code");
            };
            let expected = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
            if !fresh || c_client != client_id || req.redirect_uri.as_deref().is_some_and(|r| r != c_redirect) || expected != challenge {
                return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant", "the code does not match this request");
            }
            issue(&state, client_id, user_id, scope.as_deref().unwrap_or(SCOPE)).await
        }
        "refresh_token" => {
            let Some(rt) = req.refresh_token.as_deref() else {
                return oauth_error(StatusCode::BAD_REQUEST, "invalid_request", "refresh_token is required");
            };
            // Rotation: the presented refresh token is spent.
            let row: Option<(String, Uuid, Option<String>, bool)> = sqlx::query_as(
                "DELETE FROM oauth_tokens WHERE token_hash = $1 AND kind = 'refresh'
                 RETURNING client_id, user_id, scope, expires_at > now()",
            )
            .bind(sha256_hex(rt))
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
            let Some((c_client, user_id, scope, fresh)) = row else {
                return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant", "unknown or used refresh token");
            };
            if !fresh || c_client != client_id {
                return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant", "the refresh token does not match");
            }
            issue(&state, client_id, user_id, scope.as_deref().unwrap_or(SCOPE)).await
        }
        _ => return oauth_error(StatusCode::BAD_REQUEST, "unsupported_grant_type", "authorization_code or refresh_token"),
    };
    match issued {
        Ok(v) => ([(header::CACHE_CONTROL, "no-store")], Json(v)).into_response(),
        Err(_) => oauth_error(StatusCode::INTERNAL_SERVER_ERROR, "server_error", "could not issue tokens"),
    }
}

/// The user behind an OAuth access token (for /mcp).
pub async fn user_for_access_token(state: &AppState, token: &str) -> Option<Uuid> {
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT user_id FROM oauth_tokens WHERE token_hash = $1 AND kind = 'access' AND expires_at > now()",
    )
    .bind(sha256_hex(token))
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    row.map(|(u,)| u)
}

/// Apps the user connected (Settings → AI assistant).
async fn connections(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, ApiError> {
    let rows: Vec<(String, Option<String>, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "SELECT t.client_id, c.client_name, max(t.created_at)
         FROM oauth_tokens t JOIN oauth_clients c ON c.client_id = t.client_id
         WHERE t.user_id = $1 AND t.expires_at > now()
         GROUP BY t.client_id, c.client_name ORDER BY max(t.created_at) DESC",
    )
    .bind(auth.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let list: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, at)| json!({ "client_id": id, "client_name": name, "last_authorized": at }))
        .collect();
    Ok(Json(json!({ "data": { "connections": list } })))
}

/// Disconnect an app: its tokens for this user stop working at once.
async fn revoke(State(state): State<AppState>, auth: AuthUser, Path(client_id): Path<String>) -> Result<Json<Value>, ApiError> {
    let n = sqlx::query("DELETE FROM oauth_tokens WHERE user_id = $1 AND client_id = $2")
        .bind(auth.user_id)
        .bind(&client_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?
        .rows_affected();
    Ok(Json(json!({ "data": { "revoked": n } })))
}

#[cfg(test)]
mod tests {
    use super::valid_redirect;

    #[test]
    fn redirects() {
        assert!(valid_redirect("https://claude.ai/api/mcp/auth_callback"));
        assert!(valid_redirect("http://localhost:6274/oauth/callback"));
        assert!(valid_redirect("http://127.0.0.1:33418/cb"));
        assert!(!valid_redirect("http://evil.example/cb"));
        assert!(!valid_redirect("javascript:alert(1)"));
        assert!(!valid_redirect("https://claude.ai/cb#frag"));
        assert!(!valid_redirect("/relative"));
    }
}
