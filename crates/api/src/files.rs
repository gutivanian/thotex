//! Project file endpoints: list / read / upsert / delete, owner-scoped.
//!
//! Files are the compilation inputs. The worker snapshots them into an
//! isolated directory at build time; the API never executes them.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
    routing::get,
    Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{auth::AuthUser, error::ApiError, AppState};

/// Max file content accepted by PUT, in bytes.
const MAX_CONTENT_BYTES: usize = 1_048_576; // 1 MiB
/// Max files stored per project.
const MAX_FILES_PER_PROJECT: i64 = 50;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/projects/{id}/files",
            get(list_files).put(upsert_file).delete(delete_file),
        )
        .route("/projects/{id}/files/content", get(get_file_content))
}

#[derive(Serialize)]
struct FileDto {
    path: String,
    updated_at: DateTime<Utc>,
}

/// Owner check shared by every handler: non-owners get the same 404 as a
/// nonexistent project, so project existence is never leaked.
async fn require_owner(state: &AppState, user_id: Uuid, project_id: Uuid) -> Result<(), ApiError> {
    let exists: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM projects WHERE id = $1 AND owner_id = $2")
            .bind(project_id)
            .bind(user_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    match exists {
        Some(_) => Ok(()),
        None => Err(ApiError::not_found("project")),
    }
}

fn valid_path(raw: &str) -> Result<String, ApiError> {
    thotex_common::validate_relative_path(raw)
        .map_err(|e| ApiError::bad_request("INVALID_PATH", format!("invalid path: {e}")))
}

async fn list_files(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_owner(&state, auth.user_id, project_id).await?;

    let rows: Vec<(String, DateTime<Utc>)> =
        sqlx::query_as("SELECT path, updated_at FROM files WHERE project_id = $1 ORDER BY path")
            .bind(project_id)
            .fetch_all(&state.pool)
            .await
            .map_err(ApiError::internal)?;

    let files: Vec<FileDto> = rows
        .into_iter()
        .map(|(path, updated_at)| FileDto { path, updated_at })
        .collect();

    Ok(Json(json!({ "data": { "files": files } })))
}

#[derive(Deserialize)]
struct PathQuery {
    path: String,
}

async fn get_file_content(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(query): Query<PathQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_owner(&state, auth.user_id, project_id).await?;
    let path = valid_path(&query.path)?;

    let row: Option<(String,)> =
        sqlx::query_as("SELECT content FROM files WHERE project_id = $1 AND path = $2")
            .bind(project_id)
            .bind(&path)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;

    match row {
        Some((content,)) => Ok(Json(
            json!({ "data": { "path": path, "content": content } }),
        )),
        None => Err(ApiError::not_found("file")),
    }
}

#[derive(Deserialize)]
struct UpsertFileRequest {
    path: String,
    #[serde(default)]
    content: String,
}

async fn upsert_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<UpsertFileRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    require_owner(&state, auth.user_id, project_id).await?;
    let path = valid_path(&body.path)?;

    if body.content.len() > MAX_CONTENT_BYTES {
        return Err(ApiError::bad_request(
            "FILE_TOO_LARGE",
            format!("file content exceeds {MAX_CONTENT_BYTES} bytes"),
        ));
    }

    // Atomic upsert guarded by the per-project file limit: the INSERT only
    // fires when the project has fewer than MAX_FILES_PER_PROJECT files, or
    // when the path already exists (a pure update, no new file).
    let row: Option<(String, DateTime<Utc>)> = sqlx::query_as(
        "WITH cnt AS (
             SELECT COUNT(*) AS n FROM files WHERE project_id = $1
         )
         INSERT INTO files (project_id, path, content, updated_at)
         SELECT $1, $2, $3, now() FROM cnt
         WHERE cnt.n < $4 OR EXISTS (SELECT 1 FROM files WHERE project_id = $1 AND path = $2)
         ON CONFLICT (project_id, path)
         DO UPDATE SET content = EXCLUDED.content, updated_at = now()
         RETURNING path, updated_at",
    )
    .bind(project_id)
    .bind(&path)
    .bind(&body.content)
    .bind(MAX_FILES_PER_PROJECT)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    match row {
        Some((path, updated_at)) => Ok((
            StatusCode::OK,
            Json(json!({ "data": { "path": path, "updated_at": updated_at } })),
        )),
        None => Err(ApiError::bad_request(
            "TOO_MANY_FILES",
            format!("at most {MAX_FILES_PER_PROJECT} files per project"),
        )),
    }
}

async fn delete_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(query): Query<PathQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_owner(&state, auth.user_id, project_id).await?;
    let path = valid_path(&query.path)?;

    sqlx::query("DELETE FROM files WHERE project_id = $1 AND path = $2")
        .bind(project_id)
        .bind(&path)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;

    Ok(Json(json!({ "data": { "path": path, "deleted": true } })))
}
