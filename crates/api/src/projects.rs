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
    access::{project_role, require_owner, require_write},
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
    /// Compiled PDFs the worker keeps for this project; 0 = unlimited.
    pdf_retention: i32,
    /// Default TeX engine for builds.
    engine: String,
    /// Wall-clock limit per build, in seconds.
    compile_timeout_secs: i32,
    /// Queued/running builds allowed at once.
    max_active_builds: i32,
    /// Main document shared by all collaborators (None: client default).
    root_file: Option<String>,
    /// The caller archived it (personal).
    archived: bool,
    /// The caller moved it to the trash (personal).
    trashed: bool,
    /// The caller's tags on it.
    tags: Vec<Uuid>,
}

type ProjectRow = (
    Uuid,
    String,
    DateTime<Utc>,
    String,
    String,
    Option<String>,
    DateTime<Utc>,
    i32,
    String,
    i32,
    i32,
    Option<String>,
    bool,
    bool,
    Vec<Uuid>,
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
        pdf_retention: r.7,
        engine: r.8,
        compile_timeout_secs: r.9,
        max_active_builds: r.10,
        root_file: r.11,
        archived: r.12,
        trashed: r.13,
        tags: r.14,
    }
}

const PROJECT_SELECT: &str = "
    SELECT p.id, p.name, p.created_at,
           CASE WHEN p.owner_id = $1 THEN 'owner' ELSE m.role END AS role,
           u.email, u.display_name,
           COALESCE((SELECT max(f.updated_at) FROM files f WHERE f.project_id = p.id), p.created_at),
           -- to_jsonb: still answers (default 20) before migration 005 is applied.
           COALESCE((to_jsonb(p) ->> 'pdf_retention')::int, 20),
           COALESCE(to_jsonb(p) ->> 'engine', 'xelatex'),
           COALESCE((to_jsonb(p) ->> 'compile_timeout_secs')::int, 120),
           COALESCE((to_jsonb(p) ->> 'max_active_builds')::int, 2),
           to_jsonb(p) ->> 'root_file',
           COALESCE(s.archived, false),
           s.trashed_at IS NOT NULL,
           COALESCE((SELECT array_agg(pt.tag_id) FROM project_tags pt
                     JOIN tags t ON t.id = pt.tag_id
                     WHERE pt.project_id = p.id AND t.user_id = $1), '{}'::uuid[])
    FROM projects p
    JOIN users u ON u.id = p.owner_id
    LEFT JOIN project_members m ON m.project_id = p.id AND m.user_id = $1
    LEFT JOIN user_project_state s ON s.project_id = p.id AND s.user_id = $1";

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

#[derive(Deserialize)]
struct UpdateProjectRequest {
    #[serde(default)]
    name: Option<String>,
    /// Compiled PDFs to keep; 0 = unlimited.
    #[serde(default)]
    pdf_retention: Option<i32>,
    #[serde(default)]
    engine: Option<String>,
    #[serde(default)]
    compile_timeout_secs: Option<i32>,
    #[serde(default)]
    max_active_builds: Option<i32>,
    /// Main document; "" resets it. Editors may change it too.
    #[serde(default)]
    root_file: Option<String>,
}

/// Largest finite retention accepted (0 means unlimited).
const MAX_PDF_RETENTION: i32 = 1000;

/// Owner-only project settings: name, PDF retention, engine, compile
/// timeout and active-build limit. Everything is validated before anything
/// is written.
async fn rename_project(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateProjectRequest>,
) -> Result<Json<ProjectDto>, ApiError> {
    let owner_settings = body.name.is_some()
        || body.pdf_retention.is_some()
        || body.engine.is_some()
        || body.compile_timeout_secs.is_some()
        || body.max_active_builds.is_some();
    if owner_settings || body.root_file.is_none() {
        require_owner(&state, auth.user_id, id).await?;
    } else {
        require_write(&state, auth.user_id, id).await?;
    }
    let name = body.name.as_deref().map(valid_name).transpose()?;
    let root_file = match body.root_file.as_deref() {
        None => None,
        Some("") => Some(None),
        Some(raw) => {
            let path = thotex_common::validate_relative_path(raw).map_err(|e| {
                ApiError::bad_request("INVALID_PATH", format!("invalid root_file: {e}"))
            })?;
            let is_tex_file: Option<(bool,)> = sqlx::query_as(
                "SELECT content_bytes IS NULL FROM files WHERE project_id = $1 AND path = $2",
            )
            .bind(id)
            .bind(&path)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;
            if !path.to_ascii_lowercase().ends_with(".tex") || is_tex_file != Some((true,)) {
                return Err(ApiError::bad_request(
                    "INVALID_ROOT_FILE",
                    "the main document must be a .tex file in this project",
                ));
            }
            Some(Some(path))
        }
    };
    let in_range = |v: Option<i32>, lo: i32, hi: i32, code: &'static str, what: &str| {
        match v {
            Some(n) if !(lo..=hi).contains(&n) => Err(ApiError::bad_request(
                code,
                format!("{what} must be between {lo} and {hi}"),
            )),
            _ => Ok(()),
        }
    };
    in_range(body.pdf_retention, 0, MAX_PDF_RETENTION, "INVALID_RETENTION", "pdf_retention (0 = unlimited)")?;
    in_range(body.compile_timeout_secs, 10, 600, "INVALID_TIMEOUT", "compile_timeout_secs")?;
    in_range(body.max_active_builds, 1, 5, "INVALID_LIMIT", "max_active_builds")?;
    if let Some(engine) = body.engine.as_deref() {
        if !crate::builds::ALLOWED_ENGINES.contains(&engine) {
            return Err(ApiError::bad_request(
                "INVALID_ENGINE",
                format!("engine must be one of {}", crate::builds::ALLOWED_ENGINES.join(", ")),
            ));
        }
    }

    if !owner_settings && root_file.is_none() {
        return Err(ApiError::bad_request(
            "NOTHING_TO_UPDATE",
            "send at least one setting to change",
        ));
    }
    // One statement per setting (each touches only its own column, so a
    // rename keeps working before migrations 005/006), all in one transaction.
    let pending = |e: sqlx::Error| {
        // 42703 undefined_column: migrations 005/006 not applied yet.
        if e.as_database_error()
            .and_then(|d| d.code())
            .is_some_and(|c| c == "42703")
        {
            ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "MIGRATION_PENDING",
                "these settings need the latest database migrations",
            )
        } else {
            ApiError::internal(e)
        }
    };
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    if let Some(name) = name {
        sqlx::query("UPDATE projects SET name = $2 WHERE id = $1")
            .bind(id)
            .bind(name)
            .execute(&mut *tx)
            .await
            .map_err(pending)?;
    }
    if let Some(root) = &root_file {
        sqlx::query("UPDATE projects SET root_file = $2 WHERE id = $1")
            .bind(id)
            .bind(root.clone())
            .execute(&mut *tx)
            .await
            .map_err(pending)?;
    }
    if let Some(engine) = body.engine.as_deref() {
        sqlx::query("UPDATE projects SET engine = $2 WHERE id = $1")
            .bind(id)
            .bind(engine)
            .execute(&mut *tx)
            .await
            .map_err(pending)?;
    }
    for (column, value) in [
        ("pdf_retention", body.pdf_retention),
        ("compile_timeout_secs", body.compile_timeout_secs),
        ("max_active_builds", body.max_active_builds),
    ] {
        if let Some(v) = value {
            // `column` comes from the fixed list above, never from input.
            sqlx::query(&format!("UPDATE projects SET {column} = $2 WHERE id = $1"))
                .bind(id)
                .bind(v)
                .execute(&mut *tx)
                .await
                .map_err(pending)?;
        }
    }
    tx.commit().await.map_err(ApiError::internal)?;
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
