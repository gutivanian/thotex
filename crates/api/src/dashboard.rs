//! Dashboard organization: personal tags, archive and trash, and project
//! copies.
//!
//! Tags, archive and trash belong to the caller (as in Overleaf): archiving or
//! trashing a shared project hides it only for that person. Deleting for good
//! stays `DELETE /projects/{id}` (owner) or leaving the project (member).

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{patch, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{
    access::{require_read, set_actor},
    auth::AuthUser,
    error::ApiError,
    files::MAX_FILES_PER_PROJECT,
    AppState,
};

const MAX_TAGS: i64 = 100;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/tags", axum::routing::get(list_tags).post(create_tag))
        .route("/tags/{tag_id}", patch(update_tag).delete(delete_tag))
        .route("/tags/{tag_id}/projects/{project_id}", put(tag_project).delete(untag_project))
        .route("/projects/{id}/archive", post(archive))
        .route("/projects/{id}/trash", post(trash))
        .route("/projects/{id}/copy", post(copy_project))
}

// ---- tags ----

fn valid_tag_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 50 {
        return Err(ApiError::bad_request("INVALID_TAG", "tag name must be 1-50 characters"));
    }
    Ok(name.to_string())
}

fn valid_color(raw: &str) -> Result<String, ApiError> {
    let c = raw.trim();
    let ok = c.is_empty() || (c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit()));
    if ok {
        Ok(c.to_ascii_lowercase())
    } else {
        Err(ApiError::bad_request("INVALID_COLOR", "color must look like #1f53aa"))
    }
}

fn unique_violation(e: &sqlx::Error) -> bool {
    e.as_database_error().and_then(|d| d.code()).is_some_and(|c| c == "23505")
}

async fn list_tags(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, ApiError> {
    let rows: Vec<(Uuid, String, String, i64)> = sqlx::query_as(
        "SELECT t.id, t.name, t.color,
                (SELECT count(*) FROM project_tags pt WHERE pt.tag_id = t.id)
         FROM tags t WHERE t.user_id = $1 ORDER BY lower(t.name)",
    )
    .bind(auth.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let tags: Vec<Value> = rows
        .into_iter()
        .map(|(id, name, color, n)| json!({ "id": id, "name": name, "color": color, "projects": n }))
        .collect();
    Ok(Json(json!({ "data": { "tags": tags } })))
}

#[derive(Deserialize)]
struct TagBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    color: Option<String>,
}

async fn create_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<TagBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let name = valid_tag_name(body.name.as_deref().unwrap_or(""))?;
    let color = valid_color(body.color.as_deref().unwrap_or(""))?;
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM tags WHERE user_id = $1")
        .bind(auth.user_id)
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    if n >= MAX_TAGS {
        return Err(ApiError::bad_request("TOO_MANY_TAGS", format!("at most {MAX_TAGS} tags")));
    }
    let row: (Uuid,) = sqlx::query_as("INSERT INTO tags (user_id, name, color) VALUES ($1, $2, $3) RETURNING id")
        .bind(auth.user_id)
        .bind(&name)
        .bind(&color)
        .fetch_one(&state.pool)
        .await
        .map_err(|e| {
            if unique_violation(&e) {
                ApiError::conflict("TAG_EXISTS", "you already have a tag with that name")
            } else {
                ApiError::internal(e)
            }
        })?;
    Ok((StatusCode::CREATED, Json(json!({ "data": { "id": row.0, "name": name, "color": color } }))))
}

async fn update_tag(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(tag_id): Path<Uuid>,
    Json(body): Json<TagBody>,
) -> Result<Json<Value>, ApiError> {
    let name = body.name.as_deref().map(valid_tag_name).transpose()?;
    let color = body.color.as_deref().map(valid_color).transpose()?;
    if name.is_none() && color.is_none() {
        return Err(ApiError::bad_request("NOTHING_TO_UPDATE", "send a name or a color"));
    }
    let row: Option<(String, String)> = sqlx::query_as(
        "UPDATE tags SET name = COALESCE($3, name), color = COALESCE($4, color)
         WHERE id = $1 AND user_id = $2 RETURNING name, color",
    )
    .bind(tag_id)
    .bind(auth.user_id)
    .bind(&name)
    .bind(&color)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| {
        if unique_violation(&e) {
            ApiError::conflict("TAG_EXISTS", "you already have a tag with that name")
        } else {
            ApiError::internal(e)
        }
    })?;
    let (name, color) = row.ok_or_else(|| ApiError::not_found("tag"))?;
    Ok(Json(json!({ "data": { "id": tag_id, "name": name, "color": color } })))
}

async fn delete_tag(State(state): State<AppState>, auth: AuthUser, Path(tag_id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let r = sqlx::query("DELETE FROM tags WHERE id = $1 AND user_id = $2")
        .bind(tag_id)
        .bind(auth.user_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    if r.rows_affected() == 0 {
        return Err(ApiError::not_found("tag"));
    }
    Ok(Json(json!({ "data": { "deleted": true } })))
}

async fn own_tag(state: &AppState, user: Uuid, tag_id: Uuid) -> Result<(), ApiError> {
    let row: Option<(i32,)> = sqlx::query_as("SELECT 1::int4 FROM tags WHERE id = $1 AND user_id = $2")
        .bind(tag_id)
        .bind(user)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    row.map(|_| ()).ok_or_else(|| ApiError::not_found("tag"))
}

async fn tag_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((tag_id, project_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    own_tag(&state, auth.user_id, tag_id).await?;
    require_read(&state, auth.user_id, project_id).await?;
    sqlx::query("INSERT INTO project_tags (tag_id, project_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(tag_id)
        .bind(project_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": { "tag_id": tag_id, "project_id": project_id, "tagged": true } })))
}

async fn untag_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((tag_id, project_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, ApiError> {
    own_tag(&state, auth.user_id, tag_id).await?;
    sqlx::query("DELETE FROM project_tags WHERE tag_id = $1 AND project_id = $2")
        .bind(tag_id)
        .bind(project_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": { "tag_id": tag_id, "project_id": project_id, "tagged": false } })))
}

// ---- archive / trash ----

#[derive(Deserialize)]
struct ArchiveBody {
    archived: bool,
}

#[derive(Deserialize)]
struct TrashBody {
    trashed: bool,
}

async fn archive(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<ArchiveBody>,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    // Archiving takes a project out of the trash, as in Overleaf.
    sqlx::query(
        "INSERT INTO user_project_state (user_id, project_id, archived, trashed_at) VALUES ($1, $2, $3, NULL)
         ON CONFLICT (user_id, project_id) DO UPDATE SET archived = EXCLUDED.archived,
             trashed_at = CASE WHEN EXCLUDED.archived THEN NULL ELSE user_project_state.trashed_at END",
    )
    .bind(auth.user_id)
    .bind(project_id)
    .bind(body.archived)
    .execute(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": { "id": project_id, "archived": body.archived } })))
}

async fn trash(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<TrashBody>,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    sqlx::query(
        "INSERT INTO user_project_state (user_id, project_id, archived, trashed_at)
         VALUES ($1, $2, false, CASE WHEN $3 THEN now() ELSE NULL END)
         ON CONFLICT (user_id, project_id) DO UPDATE SET
             trashed_at = CASE WHEN $3 THEN now() ELSE NULL END,
             archived = CASE WHEN $3 THEN false ELSE user_project_state.archived END",
    )
    .bind(auth.user_id)
    .bind(project_id)
    .bind(body.trashed)
    .execute(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": { "id": project_id, "trashed": body.trashed } })))
}

// ---- copy ----

#[derive(Deserialize)]
struct CopyBody {
    #[serde(default)]
    name: Option<String>,
}

/// A new project owned by the caller with the same files and settings
/// (no members, history, comments, chat or builds). Any member may copy.
async fn copy_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<CopyBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let (source_name,): (String,) = sqlx::query_as("SELECT name FROM projects WHERE id = $1")
        .bind(project_id)
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{source_name} (Copy)"));
    if name.chars().count() > 200 {
        return Err(ApiError::bad_request("INVALID_NAME", "project name must be 1-200 characters"));
    }
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    set_actor(&mut tx, auth.user_id).await?;
    let (new_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO projects (owner_id, name, root_file, engine, compile_timeout_secs, max_active_builds, pdf_retention)
         SELECT $1, $2, root_file, engine, compile_timeout_secs, max_active_builds, pdf_retention
         FROM projects WHERE id = $3
         RETURNING id",
    )
    .bind(auth.user_id)
    .bind(&name)
    .bind(project_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    let copied = sqlx::query(
        "INSERT INTO files (project_id, path, content, content_bytes, mime, updated_at)
         SELECT $1, path, content, content_bytes, mime, now() FROM files WHERE project_id = $2
         ORDER BY path LIMIT $3",
    )
    .bind(new_id)
    .bind(project_id)
    .bind(MAX_FILES_PER_PROJECT)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    // The history trigger recorded the copied files; a copy starts without
    // history (as in Overleaf).
    sqlx::query("DELETE FROM file_versions WHERE project_id = $1")
        .bind(new_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "data": { "id": new_id, "name": name, "files": copied.rows_affected() } })),
    ))
}
