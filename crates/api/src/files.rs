//! Project file endpoints: list / read / upsert / delete / rename, plus raw
//! (binary) upload and download. Access is role-checked (see `access`).
//!
//! Files are the compilation inputs. The worker snapshots them into an
//! isolated directory at build time; the API never executes them. Every
//! write runs in a transaction tagged with the acting user so the history
//! trigger can attribute the version it records.

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Json, Response},
    routing::{get, post},
    Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    access::{require_read, require_write, set_actor},
    auth::AuthUser,
    error::ApiError,
    AppState,
};

/// Max text file content accepted by PUT, in bytes.
pub(crate) const MAX_CONTENT_BYTES: usize = 1_048_576; // 1 MiB
/// Max binary upload, in bytes.
pub(crate) const MAX_BINARY_BYTES: usize = 10 * 1_048_576; // 10 MiB
/// Max files stored per project.
pub(crate) const MAX_FILES_PER_PROJECT: i64 = 200;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/projects/{id}/files",
            get(list_files).put(upsert_file).delete(delete_file),
        )
        .route("/projects/{id}/files/content", get(get_file_content))
        .route("/projects/{id}/files/rename", post(rename_file))
        .route(
            "/projects/{id}/files/raw",
            get(get_raw)
                .put(upload_raw)
                .layer(DefaultBodyLimit::max(MAX_BINARY_BYTES + 1024)),
        )
}

#[derive(Serialize)]
struct FileDto {
    path: String,
    updated_at: DateTime<Utc>,
    binary: bool,
    size: i64,
    mime: Option<String>,
}

fn valid_path(raw: &str) -> Result<String, ApiError> {
    thotex_common::validate_relative_path(raw)
        .map_err(|e| ApiError::bad_request("INVALID_PATH", format!("invalid path: {e}")))
}

/// Best-effort content type from the extension (for raw downloads/previews).
pub(crate) fn mime_for(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "eps" | "ps" => "application/postscript",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// path, updated_at, is_binary, size, mime
type FileRow = (String, DateTime<Utc>, bool, i64, Option<String>);

async fn list_files(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;

    let rows: Vec<FileRow> = sqlx::query_as(
        "SELECT path, updated_at, content_bytes IS NOT NULL,
                COALESCE(octet_length(content_bytes), octet_length(content))::bigint, mime
         FROM files WHERE project_id = $1 ORDER BY path",
    )
    .bind(project_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let files: Vec<FileDto> = rows
        .into_iter()
        .map(|(path, updated_at, binary, size, mime)| FileDto {
            path,
            updated_at,
            binary,
            size,
            mime,
        })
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
    require_read(&state, auth.user_id, project_id).await?;
    let path = valid_path(&query.path)?;

    let row: Option<(String, bool, DateTime<Utc>)> = sqlx::query_as(
        "SELECT content, content_bytes IS NOT NULL, updated_at FROM files WHERE project_id = $1 AND path = $2",
    )
    .bind(project_id)
    .bind(&path)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    match row {
        Some((_, true, _)) => Err(ApiError::bad_request(
            "BINARY_FILE",
            "this is a binary file; fetch it from /files/raw",
        )),
        Some((content, false, updated_at)) => Ok(Json(
            json!({ "data": { "path": path, "content": content, "updated_at": updated_at } }),
        )),
        None => Err(ApiError::not_found("file")),
    }
}

#[derive(Deserialize)]
struct UpsertFileRequest {
    path: String,
    #[serde(default)]
    content: String,
    /// The `updated_at` the client last saw. When present and the stored file
    /// is newer (someone else saved in between), the write is refused with
    /// 409 STALE_WRITE instead of silently overwriting their change.
    #[serde(default)]
    base_updated_at: Option<DateTime<Utc>>,
}

/// Insert or update a file inside `tx`, honouring the per-project file limit.
/// Returns None when the limit would be exceeded by a new path.
pub(crate) async fn write_file(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    project_id: Uuid,
    path: &str,
    content: &str,
    bytes: Option<&[u8]>,
    mime: Option<&str>,
) -> Result<Option<(String, DateTime<Utc>)>, ApiError> {
    // The INSERT only fires when the project has fewer than the limit, or
    // when the path already exists (a pure update, no new file).
    sqlx::query_as(
        "WITH cnt AS (
             SELECT COUNT(*) AS n FROM files WHERE project_id = $1
         )
         INSERT INTO files (project_id, path, content, content_bytes, mime, updated_at)
         SELECT $1, $2, $3, $4, $5, now() FROM cnt
         WHERE cnt.n < $6 OR EXISTS (SELECT 1 FROM files WHERE project_id = $1 AND path = $2)
         ON CONFLICT (project_id, path)
         DO UPDATE SET content = EXCLUDED.content, content_bytes = EXCLUDED.content_bytes,
                       mime = EXCLUDED.mime, updated_at = now()
         RETURNING path, updated_at",
    )
    .bind(project_id)
    .bind(path)
    .bind(content)
    .bind(bytes)
    .bind(mime)
    .bind(MAX_FILES_PER_PROJECT)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::internal)
}

/// A file and a folder can never share a path: refuse `path` when one of its
/// parent folders is an existing file, or when files already live under
/// `path/`. `exclude` is ignored (the file being renamed).
async fn check_path_free(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    project_id: Uuid,
    path: &str,
    exclude: Option<&str>,
) -> Result<(), ApiError> {
    let mut parents: Vec<String> = Vec::new();
    let mut prefix = String::new();
    let segments: Vec<&str> = path.split('/').collect();
    for seg in &segments[..segments.len().saturating_sub(1)] {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(seg);
        parents.push(prefix.clone());
    }
    let clash: Option<(String,)> = sqlx::query_as(
        "SELECT path FROM files
         WHERE project_id = $1
           AND (path = ANY($2) OR starts_with(path, $3))
           AND ($4::text IS NULL OR path <> $4)
         LIMIT 1",
    )
    .bind(project_id)
    .bind(&parents)
    .bind(format!("{path}/"))
    .bind(exclude)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::internal)?;
    match clash {
        Some((other,)) => Err(ApiError::bad_request(
            "PATH_CONFLICT",
            format!("{path} conflicts with {other}: a file and a folder cannot share a name"),
        )),
        None => Ok(()),
    }
}

fn too_many_files() -> ApiError {
    ApiError::bad_request(
        "TOO_MANY_FILES",
        format!("at most {MAX_FILES_PER_PROJECT} files per project"),
    )
}

async fn upsert_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<UpsertFileRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let path = valid_path(&body.path)?;

    if body.content.len() > MAX_CONTENT_BYTES {
        return Err(ApiError::bad_request(
            "FILE_TOO_LARGE",
            format!("file content exceeds {MAX_CONTENT_BYTES} bytes"),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    set_actor(&mut tx, auth.user_id).await?;
    let current: Option<(DateTime<Utc>, bool)> = sqlx::query_as(
        "SELECT updated_at, content_bytes IS NOT NULL FROM files
         WHERE project_id = $1 AND path = $2 FOR UPDATE",
    )
    .bind(project_id)
    .bind(&path)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    if let Some((_, true)) = current {
        return Err(ApiError::conflict(
            "BINARY_FILE",
            "a binary file already uses this path; delete or rename it first",
        ));
    }
    if let Some(base) = body.base_updated_at {
        match current {
            // Timestamps round-trip through JSON at microsecond precision.
            Some((now, _)) if (now - base).num_microseconds().unwrap_or(i64::MAX) > 1 => {
                return Err(ApiError::conflict(
                    "STALE_WRITE",
                    "this file was changed by someone else since you opened it",
                ));
            }
            Some(_) => {}
            None => {
                return Err(ApiError::conflict(
                    "STALE_WRITE",
                    "this file was deleted by someone else since you opened it",
                ));
            }
        }
    }
    if current.is_none() {
        check_path_free(&mut tx, project_id, &path, None).await?;
    }
    let row = write_file(&mut tx, project_id, &path, &body.content, None, None).await?;
    tx.commit().await.map_err(ApiError::internal)?;

    match row {
        Some((path, updated_at)) => Ok((
            StatusCode::OK,
            Json(json!({ "data": { "path": path, "updated_at": updated_at } })),
        )),
        None => Err(too_many_files()),
    }
}

async fn delete_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(query): Query<PathQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let path = valid_path(&query.path)?;

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    set_actor(&mut tx, auth.user_id).await?;
    let deleted = sqlx::query("DELETE FROM files WHERE project_id = $1 AND path = $2")
        .bind(project_id)
        .bind(&path)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    if deleted.rows_affected() == 0 {
        return Err(ApiError::not_found("file"));
    }
    tx.commit().await.map_err(ApiError::internal)?;

    Ok(Json(json!({ "data": { "path": path, "deleted": true } })))
}

#[derive(Deserialize)]
struct RenameRequest {
    from: String,
    to: String,
}

/// Rename (move) a file. History and comments follow the file.
async fn rename_file(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<RenameRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let from = valid_path(&body.from)?;
    let to = valid_path(&body.to)?;
    if from == to {
        return Ok(Json(json!({ "data": { "path": to } })));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    set_actor(&mut tx, auth.user_id).await?;
    check_path_free(&mut tx, project_id, &to, Some(from.as_str())).await?;
    let moved = sqlx::query(
        "UPDATE files SET path = $3, updated_at = now() WHERE project_id = $1 AND path = $2",
    )
    .bind(project_id)
    .bind(&from)
    .bind(&to)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        if e.as_database_error()
            .and_then(|d| d.code())
            .is_some_and(|c| c == "23505")
        {
            ApiError::conflict("PATH_EXISTS", "a file with that path already exists")
        } else {
            ApiError::internal(e)
        }
    })?;
    if moved.rows_affected() == 0 {
        return Err(ApiError::not_found("file"));
    }
    for table in ["file_versions", "comments"] {
        sqlx::query(&format!(
            "UPDATE {table} SET path = $3 WHERE project_id = $1 AND path = $2"
        ))
        .bind(project_id)
        .bind(&from)
        .bind(&to)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    }
    // The shared main document follows a rename.
    sqlx::query("UPDATE projects SET root_file = $3 WHERE id = $1 AND root_file = $2")
        .bind(project_id)
        .bind(&from)
        .bind(&to)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    tx.commit().await.map_err(ApiError::internal)?;

    Ok(Json(json!({ "data": { "path": to } })))
}

/// Download a file's bytes (binary files as stored, text files as UTF-8).
async fn get_raw(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(query): Query<PathQuery>,
) -> Result<Response, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let path = valid_path(&query.path)?;

    let row: Option<(String, Option<Vec<u8>>, Option<String>)> = sqlx::query_as(
        "SELECT content, content_bytes, mime FROM files WHERE project_id = $1 AND path = $2",
    )
    .bind(project_id)
    .bind(&path)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let Some((content, bytes, mime)) = row else {
        return Err(ApiError::not_found("file"));
    };
    let (body, ctype) = match bytes {
        Some(b) => (b, mime.unwrap_or_else(|| mime_for(&path).to_string())),
        None => (
            content.into_bytes(),
            "text/plain; charset=utf-8".to_string(),
        ),
    };
    Ok((
        [
            (header::CONTENT_TYPE, ctype),
            (header::CACHE_CONTROL, "private, no-store".to_string()),
            // Never let an uploaded SVG/HTML run as a page on this origin.
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'; sandbox"
                    .to_string(),
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        body,
    )
        .into_response())
}

/// Upload raw bytes as a binary file (`PUT /files/raw?path=…`).
async fn upload_raw(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(query): Query<PathQuery>,
    body: Bytes,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let path = valid_path(&query.path)?;
    if body.len() > MAX_BINARY_BYTES {
        return Err(ApiError::bad_request(
            "FILE_TOO_LARGE",
            format!("upload exceeds {MAX_BINARY_BYTES} bytes"),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    set_actor(&mut tx, auth.user_id).await?;
    check_path_free(&mut tx, project_id, &path, None).await?;
    let row = write_file(
        &mut tx,
        project_id,
        &path,
        "",
        Some(&body),
        Some(mime_for(&path)),
    )
    .await?;
    tx.commit().await.map_err(ApiError::internal)?;

    match row {
        Some((path, updated_at)) => Ok(Json(
            json!({ "data": { "path": path, "updated_at": updated_at, "size": body.len() } }),
        )),
        None => Err(too_many_files()),
    }
}
