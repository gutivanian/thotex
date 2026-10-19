//! Build endpoints: request compilation, poll status, download artifacts, cancel.
//!
//! The API only records jobs and serves results. Compilation itself runs in the
//! separate `thotex-worker` process, which claims QUEUED rows from `builds`.

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{auth::AuthUser, error::ApiError, AppState};

/// Only engine the Phase 1 worker implements.
const ALLOWED_ENGINE: &str = "xelatex";
/// Max builds in a non-terminal state per project.
const MAX_ACTIVE_BUILDS: i64 = 2;

/// Filesystem root under which the worker stores validated artifacts.
/// Served only after an ownership check; the path prefix is re-verified here
/// so a tampered `artifact_path` value can never escape this directory.
const ARTIFACTS_DIR: &str = "/home/hatch/workspace/thotex/artifacts";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/projects/{id}/builds", post(create_build).get(list_builds))
        .route("/builds/{build_id}", get(get_build))
        .route("/builds/{build_id}/artifact", get(get_artifact))
        .route("/builds/{build_id}/cancel", post(cancel_build))
}

#[derive(Deserialize)]
struct CreateBuildRequest {
    #[serde(default)]
    root_file: Option<String>,
    #[serde(default)]
    engine: Option<String>,
}

#[derive(Serialize)]
struct BuildStatusDto {
    id: Uuid,
    project_id: Uuid,
    status: String,
    engine: String,
    root_file: String,
    error_code: Option<String>,
    log: String,
    created_at: DateTime<Utc>,
    started_at: Option<DateTime<Utc>>,
    completed_at: Option<DateTime<Utc>>,
}

type BuildRow = (
    Uuid,                  // id
    Uuid,                  // project_id
    String,                // status
    String,                // engine
    String,                // root_file
    Option<String>,        // error_code
    String,                // log
    DateTime<Utc>,         // created_at
    Option<DateTime<Utc>>, // started_at
    Option<DateTime<Utc>>, // completed_at
    Option<String>,        // artifact_path
    Option<String>,        // artifact_url (Cloudinary CDN; None = serve local)
);

/// Fetch a build only if the caller owns its project.
/// A non-owner gets the same 404 as a nonexistent build.
async fn owned_build(
    state: &AppState,
    user_id: Uuid,
    build_id: Uuid,
) -> Result<BuildRow, ApiError> {
    let row: Option<BuildRow> = sqlx::query_as(
        "SELECT b.id, b.project_id, b.status, b.engine, b.root_file, b.error_code,
                b.log, b.created_at, b.started_at, b.completed_at, b.artifact_path, b.artifact_url
         FROM builds b
         JOIN projects p ON p.id = b.project_id
         WHERE b.id = $1 AND p.owner_id = $2",
    )
    .bind(build_id)
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    row.ok_or_else(|| ApiError::not_found("build"))
}

fn to_dto(row: &BuildRow) -> BuildStatusDto {
    BuildStatusDto {
        id: row.0,
        project_id: row.1,
        status: row.2.clone(),
        engine: row.3.clone(),
        root_file: row.4.clone(),
        error_code: row.5.clone(),
        log: row.6.clone(),
        created_at: row.7,
        started_at: row.8,
        completed_at: row.9,
    }
}

async fn create_build(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<CreateBuildRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    // Owner-only, same 404 as a nonexistent project.
    let exists: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM projects WHERE id = $1 AND owner_id = $2")
            .bind(project_id)
            .bind(auth.user_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    if exists.is_none() {
        return Err(ApiError::not_found("project"));
    }

    let engine = body.engine.as_deref().unwrap_or(ALLOWED_ENGINE);
    if engine != ALLOWED_ENGINE {
        return Err(ApiError::bad_request(
            "INVALID_ENGINE",
            format!("engine must be exactly {ALLOWED_ENGINE}"),
        ));
    }

    let root_file_raw = body.root_file.as_deref().unwrap_or("main.tex");
    let root_file = thotex_common::validate_relative_path(root_file_raw)
        .map_err(|e| ApiError::bad_request("INVALID_PATH", format!("invalid root_file: {e}")))?;

    // Atomic insert guarded by the active-build limit: the INSERT only fires
    // when fewer than MAX_ACTIVE_BUILDS non-terminal builds exist.
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "WITH active AS (
             SELECT COUNT(*) AS n FROM builds
             WHERE project_id = $1
               AND status IN ('QUEUED', 'PREPARING', 'RUNNING')
         )
         INSERT INTO builds (project_id, engine, root_file)
         SELECT $1, $2, $3 FROM active WHERE active.n < $4
         RETURNING id, status",
    )
    .bind(project_id)
    .bind(engine)
    .bind(&root_file)
    .bind(MAX_ACTIVE_BUILDS)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    match row {
        Some((build_id, status)) => Ok((
            StatusCode::CREATED,
            Json(json!({ "data": { "build_id": build_id, "status": status } })),
        )),
        None => Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "TOO_MANY_BUILDS",
            format!("at most {MAX_ACTIVE_BUILDS} active builds per project"),
        )),
    }
}

async fn get_build(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(build_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let row = owned_build(&state, auth.user_id, build_id).await?;
    Ok(Json(json!({ "data": to_dto(&row) })))
}

/// Build history for a project, newest first. Owner-only (404 otherwise).
async fn list_builds(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let exists: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM projects WHERE id = $1 AND owner_id = $2")
            .bind(project_id)
            .bind(auth.user_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    if exists.is_none() {
        return Err(ApiError::not_found("project"));
    }

    let rows: Vec<BuildRow> = sqlx::query_as(
        "SELECT b.id, b.project_id, b.status, b.engine, b.root_file, b.error_code,
                b.log, b.created_at, b.started_at, b.completed_at, b.artifact_path, b.artifact_url
         FROM builds b
         WHERE b.project_id = $1
         ORDER BY b.created_at DESC",
    )
    .bind(project_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let builds: Vec<BuildStatusDto> = rows.iter().map(to_dto).collect();
    Ok(Json(json!({ "data": { "builds": builds } })))
}

async fn get_artifact(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(build_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let row = owned_build(&state, auth.user_id, build_id).await?;

    // CDN first: if the worker uploaded the artifact to Cloudinary, redirect
    // there. The URL is worker-generated (never user input); still, only
    // allow https URLs to avoid open-redirect abuse if the DB value was tampered.
    if let ("SUCCEEDED", Some(url)) = (&row.2[..], &row.11) {
        if url.starts_with("https://") {
            return Ok((StatusCode::FOUND, [(header::LOCATION, url.as_str())]).into_response());
        }
        eprintln!("suspicious artifact_url for build {build_id}; falling back to local");
    }

    let artifact_path = match (&row.2[..], &row.10) {
        ("SUCCEEDED", Some(p)) => p.clone(),
        _ => return Err(ApiError::not_found("artifact")),
    };

    // Defense in depth: the worker writes under ARTIFACTS_DIR/<build_id>/.
    // Never serve a path that escapes it, even if the DB value was tampered.
    let artifacts_root = std::path::Path::new(ARTIFACTS_DIR);
    let candidate = artifacts_root.join(format!("{build_id}/output.pdf"));
    if artifact_path != candidate.to_string_lossy() {
        eprintln!("artifact path mismatch for build {build_id}: {artifact_path}");
        return Err(ApiError::not_found("artifact"));
    }

    let bytes = tokio::fs::read(&candidate)
        .await
        .map_err(|_| ApiError::not_found("artifact"))?;
    if !bytes.starts_with(b"%PDF") {
        eprintln!("artifact for build {build_id} is not a PDF");
        return Err(ApiError::not_found("artifact"));
    }

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (
                header::CONTENT_DISPOSITION,
                "inline; filename=\"output.pdf\"",
            ),
        ],
        bytes,
    )
        .into_response())
}

async fn cancel_build(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(build_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Owner check first: non-owners get 404 without learning anything else.
    owned_build(&state, auth.user_id, build_id).await?;

    // Idempotent and race-free: one atomic UPDATE moves any non-terminal
    // state to its cancelled form. QUEUED flips to CANCELLED immediately
    // (the worker never picks it up); PREPARING/RUNNING become
    // CANCEL_REQUESTED so the worker kills the compiler process.
    // Terminal states are returned unchanged.
    let updated: Option<(String,)> = sqlx::query_as(
        "UPDATE builds
         SET status = CASE WHEN status = 'QUEUED' THEN 'CANCELLED' ELSE 'CANCEL_REQUESTED' END,
             completed_at = CASE WHEN status = 'QUEUED' THEN now() ELSE completed_at END
         WHERE id = $1 AND status IN ('QUEUED', 'PREPARING', 'RUNNING')
         RETURNING status",
    )
    .bind(build_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let status = match updated {
        Some((s,)) => s,
        // Already terminal (or lost a race with the worker finishing):
        // return the authoritative current state.
        None => owned_build(&state, auth.user_id, build_id).await?.2,
    };

    Ok(Json(
        json!({ "data": { "build_id": build_id, "status": status } }),
    ))
}
