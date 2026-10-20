//! Review comments: threads anchored to quoted text in a file, with replies,
//! resolve / reopen, edit and delete. Editors and the owner may comment;
//! viewers can read threads.

use axum::{
    extract::{Path, Query, State},
    response::Json,
    routing::{get, patch},
    Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    access::{project_role, require_read, require_write, Role},
    auth::AuthUser,
    error::ApiError,
    AppState,
};

const MAX_BODY: usize = 5_000;
const MAX_QUOTE: usize = 2_000;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/projects/{id}/comments",
            get(list_comments).post(create_comment),
        )
        .route(
            "/projects/{id}/comments/{comment_id}",
            patch(update_comment).delete(delete_comment),
        )
}

#[derive(Deserialize)]
struct ListQuery {
    path: Option<String>,
}

#[derive(Serialize)]
struct CommentDto {
    id: Uuid,
    thread_id: Option<Uuid>,
    path: String,
    quote: String,
    anchor_from: i32,
    anchor_to: i32,
    body: String,
    resolved: bool,
    user_id: Option<Uuid>,
    user_email: Option<String>,
    user_name: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

type CommentRow = (
    Uuid,
    Option<Uuid>,
    String,
    String,
    i32,
    i32,
    String,
    bool,
    Option<Uuid>,
    Option<String>,
    Option<String>,
    DateTime<Utc>,
    DateTime<Utc>,
);

async fn list_comments(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(q): Query<ListQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let path = q.path.as_deref().filter(|p| !p.is_empty());
    let rows: Vec<CommentRow> = sqlx::query_as(
        "SELECT c.id, c.thread_id, c.path, c.quote, c.anchor_from, c.anchor_to, c.body, c.resolved,
                c.user_id, u.email, u.display_name, c.created_at, c.updated_at
         FROM comments c LEFT JOIN users u ON u.id = c.user_id
         WHERE c.project_id = $1 AND ($2::text IS NULL OR c.path = $2)
         ORDER BY c.created_at",
    )
    .bind(project_id)
    .bind(path)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let comments: Vec<CommentDto> = rows
        .into_iter()
        .map(|r| CommentDto {
            id: r.0,
            thread_id: r.1,
            path: r.2,
            quote: r.3,
            anchor_from: r.4,
            anchor_to: r.5,
            body: r.6,
            resolved: r.7,
            user_id: r.8,
            user_email: r.9,
            user_name: r.10,
            created_at: r.11,
            updated_at: r.12,
        })
        .collect();
    Ok(Json(json!({ "data": { "comments": comments } })))
}

#[derive(Deserialize)]
struct CreateRequest {
    /// Reply to this thread (root comment id); omit to start a thread.
    thread_id: Option<Uuid>,
    #[serde(default)]
    path: String,
    #[serde(default)]
    quote: String,
    #[serde(default)]
    anchor_from: i32,
    #[serde(default)]
    anchor_to: i32,
    body: String,
}

fn valid_body(raw: &str) -> Result<String, ApiError> {
    let body = raw.trim();
    if body.is_empty() || body.len() > MAX_BODY {
        return Err(ApiError::bad_request(
            "INVALID_COMMENT",
            format!("comments must be 1-{MAX_BODY} characters"),
        ));
    }
    Ok(body.to_string())
}

async fn create_comment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(req): Json<CreateRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let body = valid_body(&req.body)?;

    let (path, quote, from, to) = if let Some(thread) = req.thread_id {
        // Replies inherit the thread's anchor; the thread must be a root here.
        let root: Option<(String,)> = sqlx::query_as(
            "SELECT path FROM comments WHERE id = $1 AND project_id = $2 AND thread_id IS NULL",
        )
        .bind(thread)
        .bind(project_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
        let Some((path,)) = root else {
            return Err(ApiError::not_found("thread"));
        };
        (path, String::new(), 0, 0)
    } else {
        let path = thotex_common::validate_relative_path(&req.path)
            .map_err(|e| ApiError::bad_request("INVALID_PATH", format!("invalid path: {e}")))?;
        let file: Option<(i32,)> =
            sqlx::query_as("SELECT 1 FROM files WHERE project_id = $1 AND path = $2")
                .bind(project_id)
                .bind(&path)
                .fetch_optional(&state.pool)
                .await
                .map_err(ApiError::internal)?;
        if file.is_none() {
            return Err(ApiError::not_found("file"));
        }
        if req.quote.len() > MAX_QUOTE {
            return Err(ApiError::bad_request(
                "INVALID_COMMENT",
                "quoted text is too long",
            ));
        }
        (
            path,
            req.quote.clone(),
            req.anchor_from.max(0),
            req.anchor_to.max(req.anchor_from.max(0)),
        )
    };

    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO comments (project_id, thread_id, path, quote, anchor_from, anchor_to, body, user_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(project_id)
    .bind(req.thread_id)
    .bind(&path)
    .bind(&quote)
    .bind(from)
    .bind(to)
    .bind(&body)
    .bind(auth.user_id)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    if let Some(thread) = req.thread_id {
        // A reply reopens nothing but bumps the thread's activity time.
        sqlx::query("UPDATE comments SET updated_at = now() WHERE id = $1")
            .bind(thread)
            .execute(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    }
    Ok(Json(json!({ "data": { "id": id } })))
}

#[derive(Deserialize)]
struct UpdateRequest {
    resolved: Option<bool>,
    body: Option<String>,
}

async fn author_of(
    state: &AppState,
    project_id: Uuid,
    comment_id: Uuid,
) -> Result<Option<Uuid>, ApiError> {
    let row: Option<(Option<Uuid>,)> =
        sqlx::query_as("SELECT user_id FROM comments WHERE id = $1 AND project_id = $2")
            .bind(comment_id)
            .bind(project_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    row.map(|r| r.0)
        .ok_or_else(|| ApiError::not_found("comment"))
}

async fn update_comment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, comment_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<UpdateRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let author = author_of(&state, project_id, comment_id).await?;
    // Validate everything before writing anything: no partial updates.
    let body = match req.body.as_deref() {
        Some(raw) => {
            if author != Some(auth.user_id) {
                return Err(ApiError::forbidden(
                    "NOT_AUTHOR",
                    "you can only edit your own comments",
                ));
            }
            Some(valid_body(raw)?)
        }
        None => None,
    };

    if let Some(resolved) = req.resolved {
        sqlx::query("UPDATE comments SET resolved = $3, updated_at = now() WHERE id = $1 AND project_id = $2")
            .bind(comment_id)
            .bind(project_id)
            .bind(resolved)
            .execute(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    }
    if let Some(body) = body {
        sqlx::query(
            "UPDATE comments SET body = $3, updated_at = now() WHERE id = $1 AND project_id = $2",
        )
        .bind(comment_id)
        .bind(project_id)
        .bind(body)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    }
    Ok(Json(json!({ "data": { "id": comment_id } })))
}

/// Authors delete their own comments; the owner may delete any. Deleting a
/// thread root removes its replies.
async fn delete_comment(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, comment_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let role = project_role(&state, auth.user_id, project_id).await?;
    let author = author_of(&state, project_id, comment_id).await?;
    if role != Role::Owner && author != Some(auth.user_id) {
        return Err(ApiError::forbidden(
            "NOT_AUTHOR",
            "you can only delete your own comments",
        ));
    }
    sqlx::query("DELETE FROM comments WHERE id = $1 AND project_id = $2")
        .bind(comment_id)
        .bind(project_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(
        json!({ "data": { "id": comment_id, "deleted": true } }),
    ))
}
