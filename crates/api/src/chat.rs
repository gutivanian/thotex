//! Project chat. Every member (viewers included) can read and post.
//! Clients poll with `?after=<timestamp>` for new messages.

use axum::{
    extract::{Path, Query, State},
    response::Json,
    routing::get,
    Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{access::require_read, auth::AuthUser, error::ApiError, AppState};

const MAX_BODY: usize = 4_000;

pub fn routes() -> Router<AppState> {
    Router::new().route("/projects/{id}/chat", get(list_messages).post(post_message))
}

#[derive(Deserialize)]
struct ListQuery {
    after: Option<DateTime<Utc>>,
    limit: Option<i64>,
}

#[derive(Serialize)]
struct MessageDto {
    id: Uuid,
    body: String,
    user_id: Option<Uuid>,
    user_email: Option<String>,
    user_name: Option<String>,
    created_at: DateTime<Utc>,
}

type MessageRow = (
    Uuid,
    String,
    Option<Uuid>,
    Option<String>,
    Option<String>,
    DateTime<Utc>,
);

async fn list_messages(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(q): Query<ListQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let limit = q.limit.unwrap_or(100).clamp(1, 200);
    // Newest `limit` messages after the cursor, returned oldest first.
    let rows: Vec<MessageRow> = sqlx::query_as(
        "SELECT * FROM (
             SELECT m.id, m.body, m.user_id, u.email, u.display_name, m.created_at
             FROM chat_messages m LEFT JOIN users u ON u.id = m.user_id
             WHERE m.project_id = $1 AND ($2::timestamptz IS NULL OR m.created_at > $2)
             ORDER BY m.created_at DESC
             LIMIT $3
         ) t ORDER BY created_at",
    )
    .bind(project_id)
    .bind(q.after)
    .bind(limit)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let messages: Vec<MessageDto> = rows
        .into_iter()
        .map(|r| MessageDto {
            id: r.0,
            body: r.1,
            user_id: r.2,
            user_email: r.3,
            user_name: r.4,
            created_at: r.5,
        })
        .collect();
    Ok(Json(json!({ "data": { "messages": messages } })))
}

#[derive(Deserialize)]
struct PostRequest {
    body: String,
}

async fn post_message(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(req): Json<PostRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let body = req.body.trim();
    if body.is_empty() || body.len() > MAX_BODY {
        return Err(ApiError::bad_request(
            "INVALID_MESSAGE",
            format!("messages must be 1-{MAX_BODY} characters"),
        ));
    }
    let (id, created_at): (Uuid, DateTime<Utc>) = sqlx::query_as(
        "INSERT INTO chat_messages (project_id, user_id, body) VALUES ($1, $2, $3) RETURNING id, created_at",
    )
    .bind(project_id)
    .bind(auth.user_id)
    .bind(body)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(
        json!({ "data": { "id": id, "created_at": created_at } }),
    ))
}
