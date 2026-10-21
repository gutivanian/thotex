//! Tracked changes (suggestions), read side. They are created, accepted and
//! rejected in the live document (see services/collab/src/suggestions.ts),
//! which saves them with the file text; this lists what is stored.

use axum::{
    extract::{Path, State},
    routing::get,
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::json;
use uuid::Uuid;

use crate::{access::require_read, auth::AuthUser, error::ApiError, AppState};

pub fn routes() -> Router<AppState> {
    Router::new().route("/projects/{id}/suggestions", get(list_suggestions))
}

#[derive(Serialize)]
struct SuggestionDto {
    id: Uuid,
    path: String,
    kind: String,
    text: String,
    pos_from: i32,
    pos_to: i32,
    author_id: Option<Uuid>,
    author_name: Option<String>,
    created_at: DateTime<Utc>,
}

type Row = (Uuid, String, String, String, i32, i32, Option<Uuid>, Option<String>, DateTime<Utc>);

/// Every stored suggestion of the project (any member), by file and position.
async fn list_suggestions(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT s.id, f.path, s.kind, s.text, s.pos_from, s.pos_to, s.author_id,
                COALESCE(NULLIF(u.display_name, ''), u.email), s.created_at
         FROM suggestions s
         JOIN files f ON f.id = s.file_id
         LEFT JOIN users u ON u.id = s.author_id
         WHERE s.project_id = $1
         ORDER BY f.path, s.pos_from",
    )
    .bind(project_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let list: Vec<SuggestionDto> = rows
        .into_iter()
        .map(|(id, path, kind, text, pos_from, pos_to, author_id, author_name, created_at)| SuggestionDto {
            id,
            path,
            kind,
            text,
            pos_from,
            pos_to,
            author_id,
            author_name,
            created_at,
        })
        .collect();
    Ok(Json(json!({ "data": { "suggestions": list } })))
}
