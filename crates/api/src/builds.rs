//! Build endpoints: request compilation, poll status, download artifacts, cancel.
//!
//! The API only records jobs and serves results. Compilation itself runs in the
//! separate `thotex-worker` process, which claims QUEUED rows from `builds`.

use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{access::require_read, auth::AuthUser, error::ApiError, AppState};

/// Only engine the Phase 1 worker implements.
/// Engines the worker can run (`projects.engine` holds the project default).
pub const ALLOWED_ENGINES: [&str; 3] = ["xelatex", "pdflatex", "lualatex"];

/// Filesystem root under which the worker stores validated artifacts
/// (`THOTEX_ARTIFACTS_DIR`, defaulting to the dev-VM path). Served only after
/// an access check; the path prefix is re-verified here so a tampered
/// `artifact_path` value can never escape this directory.
/// Serializes build creation per project for the rest of the transaction,
/// so the active-build limit cannot be passed by concurrent requests.
pub(crate) async fn lock_project_builds(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    project_id: Uuid,
) -> Result<(), ApiError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 7262))")
        .bind(project_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::internal)?;
    Ok(())
}

pub(crate) fn artifacts_dir() -> String {
    std::env::var("THOTEX_ARTIFACTS_DIR")
        .unwrap_or_else(|_| "/home/hatch/workspace/thotex/artifacts".to_string())
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/projects/{id}/builds", post(create_build).get(list_builds))
        .route("/builds/{build_id}", get(get_build))
        .route("/builds/{build_id}/artifact", get(get_artifact))
        .route("/builds/{build_id}/cancel", post(cancel_build))
        .route("/builds/{build_id}/synctex/forward", get(synctex_forward))
        .route("/builds/{build_id}/synctex/inverse", get(synctex_inverse))
        .route("/builds/{build_id}/synctex/lines", post(synctex_lines))
}

#[derive(Deserialize)]
struct CreateBuildRequest {
    #[serde(default)]
    root_file: Option<String>,
    #[serde(default)]
    engine: Option<String>,
    /// Drop the project's compile cache first ("Recompile from scratch").
    #[serde(default)]
    clean: bool,
    /// Draft mode: images drawn as boxes, for a faster compile.
    #[serde(default)]
    draft: bool,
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
    /// False once retention removed the PDF (or the build produced none).
    artifact_available: bool,
    /// Whether the previous build's outputs were reused (incremental).
    cached: Option<bool>,
    /// Requested as "Recompile from scratch".
    clean: bool,
    /// Compiled in draft mode.
    draft: bool,
    /// pdf, diff, html, odt, arxiv or preview.
    kind: String,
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
    Option<bool>,          // cached
    bool,                  // clean
    bool,                  // draft
    String,                // kind
);

/// Fetch a build only if the caller can access its project (any role).
/// Anyone else gets the same 404 as a nonexistent build.
async fn owned_build(
    state: &AppState,
    user_id: Uuid,
    build_id: Uuid,
) -> Result<BuildRow, ApiError> {
    let row: Option<BuildRow> = sqlx::query_as(
        "SELECT b.id, b.project_id, b.status, b.engine, b.root_file, b.error_code,
                b.log, b.created_at, b.started_at, b.completed_at, b.artifact_path, b.artifact_url,
                b.cached, b.clean, b.draft, b.kind
         FROM builds b
         JOIN projects p ON p.id = b.project_id
         WHERE b.id = $1
           AND (p.owner_id = $2 OR EXISTS (
                SELECT 1 FROM project_members m WHERE m.project_id = p.id AND m.user_id = $2))",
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
        artifact_available: row.10.is_some() || row.11.is_some(),
        cached: row.12,
        clean: row.13,
        draft: row.14,
        kind: row.15.clone(),
    }
}

async fn create_build(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<CreateBuildRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    // Any member may compile (viewers too, as in Overleaf).
    require_read(&state, auth.user_id, project_id).await?;

    // Project defaults; to_jsonb keeps this working before migration 006.
    let (project_engine, max_active): (String, i32) = sqlx::query_as(
        "SELECT COALESCE(to_jsonb(p) ->> 'engine', 'xelatex'),
                COALESCE((to_jsonb(p) ->> 'max_active_builds')::int, 2)
         FROM projects p WHERE p.id = $1",
    )
    .bind(project_id)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let engine = body.engine.as_deref().unwrap_or(&project_engine);
    if !ALLOWED_ENGINES.contains(&engine) {
        return Err(ApiError::bad_request(
            "INVALID_ENGINE",
            format!("engine must be one of {}", ALLOWED_ENGINES.join(", ")),
        ));
    }

    let root_file_raw = body.root_file.as_deref().unwrap_or("main.tex");
    let root_file = thotex_common::validate_relative_path(root_file_raw)
        .map_err(|e| ApiError::bad_request("INVALID_PATH", format!("invalid root_file: {e}")))?;

    // Insert guarded by the active-build limit: the INSERT only fires when
    // fewer than the project's max_active_builds are non-terminal. The
    // project lock makes concurrent requests count one after the other.
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    lock_project_builds(&mut tx, project_id).await?;
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "WITH active AS (
             SELECT COUNT(*) AS n FROM builds
             WHERE project_id = $1 AND kind <> 'preview'
               AND status IN ('QUEUED', 'PREPARING', 'RUNNING')
         )
         INSERT INTO builds (project_id, engine, root_file, clean, draft)
         SELECT $1, $2, $3, $5, $6 FROM active WHERE active.n < $4
         RETURNING id, status",
    )
    .bind(project_id)
    .bind(engine)
    .bind(&root_file)
    .bind(i64::from(max_active))
    .bind(body.clean)
    .bind(body.draft)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    tx.commit().await.map_err(ApiError::internal)?;

    match row {
        Some((build_id, status)) => Ok((
            StatusCode::CREATED,
            Json(json!({ "data": { "build_id": build_id, "status": status } })),
        )),
        None => Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "TOO_MANY_BUILDS",
            format!("at most {max_active} active builds for this project"),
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

#[derive(Deserialize)]
struct ListQuery {
    /// "tools": change-marked PDFs and exports instead of compiles.
    #[serde(default)]
    kind: Option<String>,
}

/// Build history for a project, newest first. Any member (404 otherwise).
async fn list_builds(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(q): Query<ListQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let tools = q.kind.as_deref() == Some("tools");

    let rows: Vec<BuildRow> = sqlx::query_as(
        "SELECT b.id, b.project_id, b.status, b.engine, b.root_file, b.error_code,
                ''::text AS log, b.created_at, b.started_at, b.completed_at, b.artifact_path, b.artifact_url,
                b.cached, b.clean, b.draft, b.kind
         FROM builds b
         WHERE b.project_id = $1
           AND CASE WHEN $2 THEN b.kind NOT IN ('pdf', 'preview') ELSE b.kind = 'pdf' END
         ORDER BY b.created_at DESC
         LIMIT 500",
    )
    .bind(project_id)
    .bind(tools)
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

    if row.2 != "SUCCEEDED" {
        return Err(ApiError::not_found("artifact"));
    }
    // The local copy is served first (after the access check above). The
    // private CDN copy is only a fallback, reached through a signed link that
    // expires within minutes; no artifact has a public URL.
    if let Some(bytes) = local_artifact(build_id, row.10.as_deref()).await {
        return Ok((
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "application/pdf"),
                (header::CONTENT_DISPOSITION, "inline; filename=\"output.pdf\""),
            ],
            bytes,
        )
            .into_response());
    }
    if let Some(link) = row.11.as_deref().and_then(crate::cdn::download_url) {
        return Ok((StatusCode::FOUND, [(header::LOCATION, link)]).into_response());
    }
    Err(ApiError::not_found("artifact"))
}

/// The worker's local copy of a build's PDF, if it is present and valid.
async fn local_artifact(build_id: Uuid, artifact_path: Option<&str>) -> Option<Vec<u8>> {
    let artifact_path = artifact_path?;

    // Defense in depth: the worker writes under ARTIFACTS_DIR/<build_id>/.
    // Never serve a path that escapes it, even if the DB value was tampered.
    let artifacts_dir = artifacts_dir();
    let artifacts_root = std::path::Path::new(&artifacts_dir);
    let candidate = artifacts_root.join(format!("{build_id}/output.pdf"));
    if artifact_path != candidate.to_string_lossy() {
        eprintln!("artifact path mismatch for build {build_id}: {artifact_path}");
        return None;
    }

    let bytes = tokio::fs::read(&candidate).await.ok()?;
    if !bytes.starts_with(b"%PDF") {
        eprintln!("artifact for build {build_id} is not a PDF");
        return None;
    }
    Some(bytes)
}

async fn cancel_build(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(build_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Access check first: outsiders get 404 without learning anything else.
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

// ---- SyncTeX ----

#[derive(Deserialize)]
struct ForwardQuery {
    file: String,
    line: u32,
}

#[derive(Deserialize)]
struct InverseQuery {
    page: u32,
    x: f64,
    y: f64,
}

/// The build's SyncTeX data, parsed (any member; 404 for outsiders, for
/// builds that are not SUCCEEDED and when retention removed the data).
async fn load_synctex(
    state: &AppState,
    user_id: Uuid,
    build_id: Uuid,
) -> Result<crate::synctex::Synctex, ApiError> {
    let row = owned_build(state, user_id, build_id).await?;
    let unavailable = || {
        ApiError::new(
            StatusCode::NOT_FOUND,
            "SYNCTEX_UNAVAILABLE",
            "this build has no SyncTeX data; recompile to create it",
        )
    };
    if row.2 != "SUCCEEDED" {
        return Err(unavailable());
    }
    let dir = std::path::Path::new(&artifacts_dir()).join(build_id.to_string());
    let gz = tokio::fs::read(dir.join("output.synctex.gz"))
        .await
        .map_err(|_| unavailable())?;
    let base = tokio::fs::read_to_string(dir.join("synctex.base"))
        .await
        .map_err(|_| unavailable())?;
    tokio::task::spawn_blocking(move || crate::synctex::Synctex::from_gz(&gz, base.trim()))
        .await
        .map_err(ApiError::internal)?
        .map_err(ApiError::internal)
}

/// Source line -> PDF rectangles (PDF points, top-left origin).
async fn synctex_forward(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(build_id): Path<Uuid>,
    Query(q): Query<ForwardQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let file = thotex_common::validate_relative_path(&q.file)
        .map_err(|e| ApiError::bad_request("INVALID_PATH", format!("invalid file: {e}")))?;
    if q.line == 0 {
        return Err(ApiError::bad_request("INVALID_LINE", "line starts at 1"));
    }
    let sync = load_synctex(&state, auth.user_id, build_id).await?;
    let boxes = sync.forward(&file, q.line);
    if boxes.is_empty() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "NO_MATCH",
            "nothing in the PDF comes from that line",
        ));
    }
    Ok(Json(json!({ "data": { "page": boxes[0].page, "boxes": boxes } })))
}

/// PDF point -> source file and line.
async fn synctex_inverse(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(build_id): Path<Uuid>,
    Query(q): Query<InverseQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if q.page == 0 || !q.x.is_finite() || !q.y.is_finite() {
        return Err(ApiError::bad_request("INVALID_POSITION", "page starts at 1; x and y must be numbers"));
    }
    let sync = load_synctex(&state, auth.user_id, build_id).await?;
    let pos = sync.inverse(q.page, q.x, q.y).ok_or_else(|| {
        ApiError::new(StatusCode::NOT_FOUND, "NO_MATCH", "no source text at that point")
    })?;
    Ok(Json(json!({ "data": { "file": pos.file, "line": pos.line } })))
}

#[derive(Deserialize)]
struct LinesBody {
    lines: Vec<LineRef>,
}

#[derive(Deserialize)]
struct LineRef {
    file: String,
    line: u32,
}

/// Several source lines -> PDF rectangles at once (bad boxes in the PDF).
/// Lines without a match are left out; at most 300 per request.
async fn synctex_lines(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(build_id): Path<Uuid>,
    Json(body): Json<LinesBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if body.lines.len() > 300 {
        return Err(ApiError::bad_request("TOO_MANY_LINES", "at most 300 lines per request"));
    }
    let sync = load_synctex(&state, auth.user_id, build_id).await?;
    let mut out = Vec::new();
    for l in &body.lines {
        let Ok(file) = thotex_common::validate_relative_path(&l.file) else { continue };
        if l.line == 0 {
            continue;
        }
        let boxes = sync.forward(&file, l.line);
        if !boxes.is_empty() {
            out.push(json!({ "file": file, "line": l.line, "boxes": boxes }));
        }
    }
    Ok(Json(json!({ "data": { "lines": out } })))
}
