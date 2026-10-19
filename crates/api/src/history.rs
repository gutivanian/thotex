//! File history: versions recorded by the `files` trigger (see migration 003).
//! List, read, label and restore. Restoring writes the old content back as a
//! new change, so history only ever grows.

use axum::{
    extract::{Path, Query, State},
    response::Json,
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

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/projects/{id}/history", get(list_versions))
        .route(
            "/projects/{id}/history/{version_id}",
            get(get_version).patch(label_version),
        )
        .route(
            "/projects/{id}/history/{version_id}/restore",
            post(restore_version),
        )
}

#[derive(Deserialize)]
struct ListQuery {
    path: Option<String>,
    limit: Option<i64>,
}

#[derive(Serialize)]
struct VersionDto {
    id: Uuid,
    path: String,
    op: String,
    binary: bool,
    size: i64,
    label: Option<String>,
    user_email: Option<String>,
    user_name: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

type VersionRow = (
    Uuid,
    String,
    String,
    bool,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    DateTime<Utc>,
    DateTime<Utc>,
);

async fn list_versions(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(q): Query<ListQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let path = q.path.as_deref().filter(|p| !p.is_empty());

    let rows: Vec<VersionRow> = sqlx::query_as(
        "SELECT v.id, v.path, v.op, v.content_bytes IS NOT NULL,
                COALESCE(octet_length(v.content_bytes), octet_length(v.content))::bigint,
                v.label, u.email, u.display_name, v.created_at, v.updated_at
         FROM file_versions v
         LEFT JOIN users u ON u.id = v.user_id
         WHERE v.project_id = $1 AND ($2::text IS NULL OR v.path = $2)
         ORDER BY v.updated_at DESC
         LIMIT $3",
    )
    .bind(project_id)
    .bind(path)
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let versions: Vec<VersionDto> = rows
        .into_iter()
        .map(|r| VersionDto {
            id: r.0,
            path: r.1,
            op: r.2,
            binary: r.3,
            size: r.4,
            label: r.5,
            user_email: r.6,
            user_name: r.7,
            created_at: r.8,
            updated_at: r.9,
        })
        .collect();
    Ok(Json(json!({ "data": { "versions": versions } })))
}

async fn get_version(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, version_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let row: Option<(String, String, bool)> = sqlx::query_as(
        "SELECT path, content, content_bytes IS NOT NULL FROM file_versions WHERE id = $1 AND project_id = $2",
    )
    .bind(version_id)
    .bind(project_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let Some((path, content, binary)) = row else {
        return Err(ApiError::not_found("version"));
    };
    Ok(Json(
        json!({ "data": { "id": version_id, "path": path, "binary": binary, "content": if binary { String::new() } else { content } } }),
    ))
}

#[derive(Deserialize)]
struct LabelRequest {
    label: Option<String>,
}

async fn label_version(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, version_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<LabelRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let label = body
        .label
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty());
    if label.is_some_and(|l| l.len() > 120) {
        return Err(ApiError::bad_request(
            "INVALID_LABEL",
            "labels are at most 120 characters",
        ));
    }
    let res = sqlx::query("UPDATE file_versions SET label = $3 WHERE id = $1 AND project_id = $2")
        .bind(version_id)
        .bind(project_id)
        .bind(label)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("version"));
    }
    Ok(Json(
        json!({ "data": { "id": version_id, "label": label } }),
    ))
}

async fn restore_version(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, version_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    set_actor(&mut tx, auth.user_id).await?;
    let restored: Option<(String,)> = sqlx::query_as(
        "INSERT INTO files (project_id, path, content, content_bytes, updated_at)
         SELECT project_id, path, content, content_bytes, now()
         FROM file_versions WHERE id = $1 AND project_id = $2
         ON CONFLICT (project_id, path)
         DO UPDATE SET content = EXCLUDED.content, content_bytes = EXCLUDED.content_bytes, updated_at = now()
         RETURNING path",
    )
    .bind(version_id)
    .bind(project_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    tx.commit().await.map_err(ApiError::internal)?;
    match restored {
        Some((path,)) => Ok(Json(
            json!({ "data": { "path": path, "restored": version_id } }),
        )),
        None => Err(ApiError::not_found("version")),
    }
}
