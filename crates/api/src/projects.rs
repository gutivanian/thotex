//! Project endpoints: list (owned + shared) / create / fetch / rename / delete.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    routing::get,
    Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    access::{project_role, require_owner},
    auth::AuthUser,
    error::ApiError,
    AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/projects", get(list_projects).post(create_project))
        .route(
            "/projects/{id}",
            get(get_project)
                .patch(rename_project)
                .delete(delete_project),
        )
}

#[derive(Serialize)]
struct ProjectDto {
    id: Uuid,
    name: String,
    created_at: DateTime<Utc>,
    /// Caller's role: owner / editor / viewer.
    role: String,
    owner_email: String,
    owner_name: Option<String>,
    /// Last file change (falls back to creation time).
    updated_at: DateTime<Utc>,
}

type ProjectRow = (
    Uuid,
    String,
    DateTime<Utc>,
    String,
    String,
    Option<String>,
    DateTime<Utc>,
);

fn to_dto(r: ProjectRow) -> ProjectDto {
    ProjectDto {
        id: r.0,
        name: r.1,
        created_at: r.2,
        role: r.3,
        owner_email: r.4,
        owner_name: r.5,
        updated_at: r.6,
    }
}

const PROJECT_SELECT: &str = "
    SELECT p.id, p.name, p.created_at,
           CASE WHEN p.owner_id = $1 THEN 'owner' ELSE m.role END AS role,
           u.email, u.display_name,
           COALESCE((SELECT max(f.updated_at) FROM files f WHERE f.project_id = p.id), p.created_at)
    FROM projects p
    JOIN users u ON u.id = p.owner_id
    LEFT JOIN project_members m ON m.project_id = p.id AND m.user_id = $1";

async fn list_projects(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<serde_json::Value>, ApiError> {
    let rows: Vec<ProjectRow> = sqlx::query_as(&format!(
        "{PROJECT_SELECT}
         WHERE p.owner_id = $1 OR m.user_id IS NOT NULL
         ORDER BY 7 DESC"
    ))
    .bind(auth.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let projects: Vec<ProjectDto> = rows.into_iter().map(to_dto).collect();
    Ok(Json(json!({ "projects": projects })))
}

#[derive(Deserialize)]
struct NameRequest {
    name: String,
}

fn valid_name(raw: &str) -> Result<&str, ApiError> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(ApiError::bad_request(
            "INVALID_NAME",
            "project name must be 1-200 characters",
        ));
    }
    Ok(name)
}

async fn create_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<NameRequest>,
) -> Result<(StatusCode, Json<ProjectDto>), ApiError> {
    let name = valid_name(&body.name)?;
    let (id,): (Uuid,) =
        sqlx::query_as("INSERT INTO projects (owner_id, name) VALUES ($1, $2) RETURNING id")
            .bind(auth.user_id)
            .bind(name)
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    let dto = fetch(&state, auth.user_id, id).await?;
    Ok((StatusCode::CREATED, Json(dto)))
}

async fn fetch(state: &AppState, user_id: Uuid, id: Uuid) -> Result<ProjectDto, ApiError> {
    let row: Option<ProjectRow> = sqlx::query_as(&format!(
        "{PROJECT_SELECT}
         WHERE p.id = $2 AND (p.owner_id = $1 OR m.user_id IS NOT NULL)"
    ))
    .bind(user_id)
    .bind(id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    // A caller without access gets the same 404 as a nonexistent project.
    row.map(to_dto)
        .ok_or_else(|| ApiError::not_found("project"))
}

async fn get_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<ProjectDto>, ApiError> {
    project_role(&state, auth.user_id, id).await?;
    Ok(Json(fetch(&state, auth.user_id, id).await?))
}

async fn rename_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NameRequest>,
) -> Result<Json<ProjectDto>, ApiError> {
    require_owner(&state, auth.user_id, id).await?;
    let name = valid_name(&body.name)?;
    sqlx::query("UPDATE projects SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(name)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(fetch(&state, auth.user_id, id).await?))
}

async fn delete_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_owner(&state, auth.user_id, id).await?;
    // Files, builds, members, history, comments and chat cascade.
    sqlx::query("DELETE FROM projects WHERE id = $1")
        .bind(id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": { "id": id, "deleted": true } })))
}
