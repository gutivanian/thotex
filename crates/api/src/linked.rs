//! Linked files: a project file whose content comes from elsewhere and can
//! be refreshed — a URL, a file of another project, or another project's
//! compiled PDF (all three as in Overleaf).
//!
//! URL fetching is guarded against SSRF: http/https only, the host must
//! resolve to public addresses only (no loopback, private, link-local,
//! shared or metadata ranges), redirects are followed by hand (at most 3) and
//! re-checked, and the body is capped at the binary upload limit.

use std::net::IpAddr;
use std::time::Duration;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    access::{require_read, require_write, set_actor},
    archive::{classify, Stored},
    auth::AuthUser,
    error::ApiError,
    files::{mime_for, write_file, MAX_BINARY_BYTES},
    AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/projects/{id}/linked-files", get(list).post(create))
        .route("/projects/{id}/linked-files/refresh", post(refresh))
}

// ---- URL fetching with SSRF guards ----

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (64..=127).contains(&o[1])) // shared address space
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                // 198.18.0.0/15 is left out on purpose: fake-IP DNS of an
                // egress proxy answers from it, and the proxy (not this
                // host) makes the connection.
                || o[0] >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return public_ip(IpAddr::V4(v4));
            }
            let seg = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xfe00) == 0xfc00 // unique local
                || (seg[0] & 0xffc0) == 0xfe80) // link local
        }
    }
}

/// Parse and check a URL: scheme, no credentials, and a host that resolves
/// only to public addresses. Returns the URL and one vetted address.
async fn vet(url: &str) -> Result<(reqwest::Url, std::net::SocketAddr), ApiError> {
    let bad = |m: &str| ApiError::bad_request("INVALID_URL", m.to_string());
    let u = reqwest::Url::parse(url.trim()).map_err(|_| bad("not a valid URL"))?;
    if u.scheme() != "http" && u.scheme() != "https" {
        return Err(bad("only http and https URLs"));
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err(bad("URLs with credentials are not allowed"));
    }
    let host = u.host_str().ok_or_else(|| bad("the URL has no host"))?.to_string();
    let port = u.port_or_known_default().unwrap_or(443);
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.trim_matches(['[', ']']), port))
        .await
        .map_err(|_| bad("the host does not resolve"))?
        .collect();
    if let Some(bad) = addrs.iter().find(|a| !public_ip(a.ip())) {
        return Err(ApiError::bad_request(
            "BLOCKED_URL",
            format!("{host} resolves to {}, which is not reachable from ThoTeX", bad.ip()),
        ));
    }
    if addrs.is_empty() {
        return Err(bad("the host does not resolve"));
    }
    Ok((u, addrs[0]))
}

async fn fetch_url(url: &str) -> Result<Vec<u8>, ApiError> {
    let mut current = url.to_string();
    for _ in 0..4 {
        let (u, addr) = vet(&current).await?;
        let host = u.host_str().unwrap_or("").to_string();
        // Connect to the vetted address only (no second DNS answer).
        let client = reqwest::Client::builder()
            .user_agent("ThoTeX")
            .timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .resolve(&host, addr)
            .build()
            .map_err(ApiError::internal)?;
        let resp = client.get(u.clone()).send().await.map_err(|e| {
            eprintln!("linked: fetch failed: {}", e.without_url());
            ApiError::new(StatusCode::FAILED_DEPENDENCY, "FETCH_FAILED", "could not download the URL")
        })?;
        let status = resp.status();
        if status.is_redirection() {
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| ApiError::new(StatusCode::FAILED_DEPENDENCY, "FETCH_FAILED", "redirect without a location"))?;
            current = u.join(loc).map_err(|_| ApiError::bad_request("INVALID_URL", "bad redirect"))?.to_string();
            continue;
        }
        if !status.is_success() {
            return Err(ApiError::new(StatusCode::FAILED_DEPENDENCY, "FETCH_FAILED", format!("the URL answered HTTP {}", status.as_u16())));
        }
        if resp.content_length().is_some_and(|n| n as usize > MAX_BINARY_BYTES) {
            return Err(ApiError::bad_request("FILE_TOO_LARGE", "the file is larger than 10 MiB"));
        }
        let mut body = Vec::new();
        let mut resp = resp;
        while let Some(chunk) = resp.chunk().await.map_err(|_| ApiError::new(StatusCode::FAILED_DEPENDENCY, "FETCH_FAILED", "download interrupted"))? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_BINARY_BYTES {
                return Err(ApiError::bad_request("FILE_TOO_LARGE", "the file is larger than 10 MiB"));
            }
        }
        return Ok(body);
    }
    Err(ApiError::new(StatusCode::FAILED_DEPENDENCY, "FETCH_FAILED", "too many redirects"))
}

// ---- sources ----

struct Source {
    kind: String,
    url: Option<String>,
    project: Option<Uuid>,
    path: Option<String>,
}

/// Bytes of a source, checking the caller may read it.
async fn load(state: &AppState, user: Uuid, src: &Source) -> Result<Vec<u8>, ApiError> {
    match src.kind.as_str() {
        "url" => fetch_url(src.url.as_deref().unwrap_or("")).await,
        "project_file" => {
            let pid = src.project.ok_or_else(|| ApiError::bad_request("INVALID_SOURCE", "source project missing"))?;
            require_read(state, user, pid).await.map_err(|_| ApiError::not_found("source project"))?;
            let path = src.path.as_deref().unwrap_or("");
            let row: Option<(String, Option<Vec<u8>>)> =
                sqlx::query_as("SELECT content, content_bytes FROM files WHERE project_id = $1 AND path = $2")
                    .bind(pid)
                    .bind(path)
                    .fetch_optional(&state.pool)
                    .await
                    .map_err(ApiError::internal)?;
            let (content, bytes) = row.ok_or_else(|| ApiError::not_found("source file"))?;
            Ok(bytes.unwrap_or_else(|| content.into_bytes()))
        }
        "project_output" => {
            let pid = src.project.ok_or_else(|| ApiError::bad_request("INVALID_SOURCE", "source project missing"))?;
            require_read(state, user, pid).await.map_err(|_| ApiError::not_found("source project"))?;
            let row: Option<(Option<String>,)> = sqlx::query_as(
                "SELECT artifact_path FROM builds WHERE project_id = $1 AND status = 'SUCCEEDED' AND kind = 'pdf'
                   AND artifact_path IS NOT NULL ORDER BY created_at DESC LIMIT 1",
            )
            .bind(pid)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;
            let path = row
                .and_then(|(p,)| p)
                .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "NO_PDF", "the source project has no compiled PDF yet"))?;
            let root = std::env::var("THOTEX_ARTIFACTS_DIR").unwrap_or_else(|_| "/home/hatch/workspace/thotex/artifacts".to_string());
            if !path.starts_with(&root) || path.contains("..") {
                return Err(ApiError::internal("artifact outside the artifacts directory"));
            }
            let bytes = tokio::fs::read(&path)
                .await
                .map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "NO_PDF", "the compiled PDF is no longer stored"))?;
            Ok(bytes)
        }
        _ => Err(ApiError::bad_request("INVALID_SOURCE", "unknown source")),
    }
}

/// Write the bytes as the project file (text or binary like an upload).
async fn store(state: &AppState, user: Uuid, project_id: Uuid, path: &str, data: Vec<u8>) -> Result<(), ApiError> {
    let stored = classify(path, data).map_err(|r| ApiError::bad_request("FILE_TOO_LARGE", r))?;
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    set_actor(&mut tx, user).await?;
    let blocked: Option<(i32,)> = sqlx::query_as(
        "SELECT 1::int4 FROM files WHERE project_id = $1
           AND (starts_with(path, $2 || '/') OR starts_with($2, path || '/')) LIMIT 1",
    )
    .bind(project_id)
    .bind(path)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    if blocked.is_some() {
        return Err(ApiError::bad_request("PATH_CONFLICT", "a file and a folder cannot share a path"));
    }
    let (content, bytes, mime) = match &stored {
        Stored::Text(t) => (t.as_str(), None, None),
        Stored::Binary(b) => ("", Some(b.as_slice()), Some(mime_for(path))),
    };
    write_file(&mut tx, project_id, path, content, bytes, mime)
        .await?
        .ok_or_else(|| ApiError::bad_request("TOO_MANY_FILES", "project file limit reached"))?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(())
}

// ---- handlers ----

async fn list(State(state): State<AppState>, auth: AuthUser, Path(project_id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let rows: Vec<(String, String, Option<String>, Option<Uuid>, Option<String>, Option<chrono::DateTime<chrono::Utc>>)> =
        sqlx::query_as(
            "SELECT l.path, l.source_kind, l.source_url, l.source_project, l.source_path, l.refreshed_at
             FROM linked_files l WHERE l.project_id = $1
               AND EXISTS (SELECT 1 FROM files f WHERE f.project_id = l.project_id AND f.path = l.path)
             ORDER BY l.path",
        )
        .bind(project_id)
        .fetch_all(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let list: Vec<Value> = rows
        .into_iter()
        .map(|(path, kind, url, project, source_path, at)| {
            json!({ "path": path, "source_kind": kind, "source_url": url, "source_project": project, "source_path": source_path, "refreshed_at": at })
        })
        .collect();
    Ok(Json(json!({ "data": { "linked": list } })))
}

#[derive(Deserialize)]
struct CreateBody {
    path: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    source_project: Option<Uuid>,
    #[serde(default)]
    source_path: Option<String>,
    /// Link the source project's compiled PDF instead of one of its files.
    #[serde(default)]
    output: bool,
}

async fn create(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<CreateBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let path = thotex_common::validate_relative_path(&body.path)
        .map_err(|e| ApiError::bad_request("INVALID_PATH", format!("invalid path: {e}")))?;
    let src = match (&body.url, body.source_project) {
        (Some(url), None) => Source { kind: "url".into(), url: Some(url.trim().to_string()), project: None, path: None },
        (None, Some(pid)) if body.output => Source { kind: "project_output".into(), url: None, project: Some(pid), path: None },
        (None, Some(pid)) => {
            let sp = body.source_path.as_deref().ok_or_else(|| ApiError::bad_request("INVALID_SOURCE", "source_path is required"))?;
            let sp = thotex_common::validate_relative_path(sp)
                .map_err(|e| ApiError::bad_request("INVALID_PATH", format!("invalid source path: {e}")))?;
            Source { kind: "project_file".into(), url: None, project: Some(pid), path: Some(sp) }
        }
        _ => return Err(ApiError::bad_request("INVALID_SOURCE", "send either url, or source_project (with source_path or output)")),
    };
    if src.project == Some(project_id) {
        return Err(ApiError::bad_request("INVALID_SOURCE", "link from another project"));
    }
    let data = load(&state, auth.user_id, &src).await?;
    store(&state, auth.user_id, project_id, &path, data).await?;
    sqlx::query(
        "INSERT INTO linked_files (project_id, path, source_kind, source_url, source_project, source_path, created_by, refreshed_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())
         ON CONFLICT (project_id, path) DO UPDATE SET source_kind = EXCLUDED.source_kind, source_url = EXCLUDED.source_url,
             source_project = EXCLUDED.source_project, source_path = EXCLUDED.source_path, refreshed_at = now()",
    )
    .bind(project_id)
    .bind(&path)
    .bind(&src.kind)
    .bind(&src.url)
    .bind(src.project)
    .bind(&src.path)
    .bind(auth.user_id)
    .execute(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    Ok((StatusCode::CREATED, Json(json!({ "data": { "path": path, "source_kind": src.kind } }))))
}

#[derive(Deserialize)]
struct RefreshBody {
    path: String,
}

async fn refresh(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<RefreshBody>,
) -> Result<Json<Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let row: Option<(String, Option<String>, Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT source_kind, source_url, source_project, source_path FROM linked_files WHERE project_id = $1 AND path = $2",
    )
    .bind(project_id)
    .bind(&body.path)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let (kind, url, project, path) = row.ok_or_else(|| ApiError::not_found("linked file"))?;
    let src = Source { kind, url, project, path };
    if src.project.is_none() && src.kind != "url" {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "SOURCE_GONE", "the source project no longer exists"));
    }
    let data = load(&state, auth.user_id, &src).await?;
    store(&state, auth.user_id, project_id, &body.path, data).await?;
    sqlx::query("UPDATE linked_files SET refreshed_at = now() WHERE project_id = $1 AND path = $2")
        .bind(project_id)
        .bind(&body.path)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": { "path": body.path, "refreshed": true } })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses_are_blocked() {
        for ip in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "::1", "fd00::1", "fe80::1", "::ffff:127.0.0.1"] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111"] {
            assert!(public_ip(ip.parse().unwrap()), "{ip}");
        }
    }
}
