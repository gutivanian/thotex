//! Project endpoints (Phase 0): list / create / fetch, owner-scoped.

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

use crate::{auth::AuthUser, error::ApiError, AppState};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/projects", get(list_projects).post(create_project))
        .route("/projects/{id}", get(get_project))
}

#[derive(Serialize)]
struct ProjectDto {
    id: Uuid,
    name: String,
    created_at: DateTime<Utc>,
}

async fn list_projects(
    State(state): State<AppState>,
    auth: AuthUser,
) -> Result<Json<serde_json::Value>, ApiError> {
    let rows: Vec<(Uuid, String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, name, created_at FROM projects WHERE owner_id = $1 ORDER BY created_at DESC",
    )
    .bind(auth.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let projects: Vec<ProjectDto> = rows
        .into_iter()
        .map(|(id, name, created_at)| ProjectDto {
            id,
            name,
            created_at,
        })
        .collect();

    Ok(Json(json!({ "projects": projects })))
}

#[derive(Deserialize)]
struct CreateProjectRequest {
    name: String,
}

async fn create_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<CreateProjectRequest>,
) -> Result<(StatusCode, Json<ProjectDto>), ApiError> {
    let name = body.name.trim();
    if name.is_empty() || name.len() > 200 {
        return Err(ApiError::bad_request(
            "INVALID_NAME",
            "project name must be 1-200 characters",
        ));
    }

    let row: (Uuid, String, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO projects (owner_id, name) VALUES ($1, $2) RETURNING id, name, created_at",
    )
    .bind(auth.user_id)
    .bind(name)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    Ok((
        StatusCode::CREATED,
        Json(ProjectDto {
            id: row.0,
            name: row.1,
            created_at: row.2,
        }),
    ))
}

async fn get_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
) -> Result<Json<ProjectDto>, ApiError> {
    // Owner-only: a non-owner gets the same 404 as a nonexistent project.
    let row: Option<(Uuid, String, DateTime<Utc>)> =
        sqlx::query_as("SELECT id, name, created_at FROM projects WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(auth.user_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;

    match row {
        Some((id, name, created_at)) => Ok(Json(ProjectDto {
            id,
            name,
            created_at,
        })),
        None => Err(ApiError::not_found("project")),
    }
}
