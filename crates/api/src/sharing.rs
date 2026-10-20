//! Sharing: project members (invite by email, change role, remove / leave)
//! and link sharing (a secret token that grants viewer or editor access).

use axum::{
    extract::{Path, State},
    response::Json,
    routing::{get, patch, post},
    Router,
};
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    access::{project_role, require_owner, Role},
    auth::AuthUser,
    error::ApiError,
    AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/projects/{id}/members", get(list_members).post(invite))
        .route(
            "/projects/{id}/members/{user_id}",
            patch(change_role).delete(remove_member),
        )
        .route("/projects/{id}/share-link", post(set_share_link))
        .route("/share/join", post(join))
}

#[derive(Serialize)]
struct MemberDto {
    user_id: Uuid,
    email: String,
    display_name: Option<String>,
    role: String,
    since: DateTime<Utc>,
}

/// user_id, email, display_name, role, since
type MemberRow = (Uuid, String, Option<String>, String, DateTime<Utc>);

async fn list_members(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let my_role = project_role(&state, auth.user_id, project_id).await?;

    let rows: Vec<MemberRow> = sqlx::query_as(
        "SELECT u.id, u.email, u.display_name, 'owner', p.created_at
         FROM projects p JOIN users u ON u.id = p.owner_id WHERE p.id = $1
         UNION ALL
         SELECT u.id, u.email, u.display_name, m.role, m.created_at
         FROM project_members m JOIN users u ON u.id = m.user_id WHERE m.project_id = $1
         ORDER BY 5",
    )
    .bind(project_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let members: Vec<MemberDto> = rows
        .into_iter()
        .map(|(user_id, email, display_name, role, since)| MemberDto {
            user_id,
            email,
            display_name,
            role,
            since,
        })
        .collect();

    // Only the owner sees the secret link token.
    let (token, link_role): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT share_token, share_role FROM projects WHERE id = $1")
            .bind(project_id)
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    let link = if my_role == Role::Owner {
        json!({ "token": token, "role": link_role })
    } else {
        json!({ "token": null, "role": link_role })
    };

    Ok(Json(
        json!({ "data": { "members": members, "link": link, "my_role": my_role.as_str() } }),
    ))
}

#[derive(Deserialize)]
struct InviteRequest {
    email: String,
    role: String,
}

fn member_role(raw: &str) -> Result<&'static str, ApiError> {
    Role::parse_member(raw)
        .map(Role::as_str)
        .ok_or_else(|| ApiError::bad_request("INVALID_ROLE", "role must be viewer or editor"))
}

async fn invite(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<InviteRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_owner(&state, auth.user_id, project_id).await?;
    let role = member_role(&body.role)?;
    let email = body.email.trim().to_lowercase();

    let user: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM users WHERE email = $1")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let Some((user_id,)) = user else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "USER_NOT_FOUND",
            "no ThoTeX account uses that email — ask them to register first, or share a link",
        ));
    };
    if user_id == auth.user_id {
        return Err(ApiError::bad_request(
            "ALREADY_OWNER",
            "you already own this project",
        ));
    }

    // Re-inviting must not silently change an existing member's role (e.g.
    // demote an editor because the form still said "Can view"); role changes
    // go through PATCH /members/{user_id}.
    let res = sqlx::query(
        "INSERT INTO project_members (project_id, user_id, role) VALUES ($1, $2, $3)
         ON CONFLICT (project_id, user_id) DO NOTHING",
    )
    .bind(project_id)
    .bind(user_id)
    .bind(role)
    .execute(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    if res.rows_affected() == 0 {
        return Err(ApiError::conflict(
            "ALREADY_MEMBER",
            "this person already has access — change their role in the list instead",
        ));
    }

    Ok(Json(
        json!({ "data": { "user_id": user_id, "role": role } }),
    ))
}

#[derive(Deserialize)]
struct RoleRequest {
    role: String,
}

async fn change_role(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, user_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<RoleRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_owner(&state, auth.user_id, project_id).await?;
    let role = member_role(&body.role)?;
    let res =
        sqlx::query("UPDATE project_members SET role = $3 WHERE project_id = $1 AND user_id = $2")
            .bind(project_id)
            .bind(user_id)
            .bind(role)
            .execute(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("member"));
    }
    Ok(Json(
        json!({ "data": { "user_id": user_id, "role": role } }),
    ))
}

/// The owner removes anyone; a member may remove themself (leave).
async fn remove_member(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, user_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let role = project_role(&state, auth.user_id, project_id).await?;
    if role != Role::Owner && user_id != auth.user_id {
        return Err(ApiError::forbidden(
            "OWNER_ONLY",
            "only the project owner can remove members",
        ));
    }
    if role == Role::Owner && user_id == auth.user_id {
        return Err(ApiError::bad_request(
            "OWNER_CANNOT_LEAVE",
            "the owner cannot leave their own project; delete it instead",
        ));
    }
    let removed = sqlx::query("DELETE FROM project_members WHERE project_id = $1 AND user_id = $2")
        .bind(project_id)
        .bind(user_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    if removed.rows_affected() == 0 {
        return Err(ApiError::not_found("member"));
    }
    Ok(Json(
        json!({ "data": { "user_id": user_id, "removed": true } }),
    ))
}

#[derive(Deserialize)]
struct LinkRequest {
    /// "viewer" / "editor" turns link sharing on; null turns it off.
    role: Option<String>,
    /// Issue a fresh token, invalidating the old link.
    #[serde(default)]
    regenerate: bool,
}

async fn set_share_link(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<LinkRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_owner(&state, auth.user_id, project_id).await?;

    let (token, role): (Option<String>, Option<String>) = match body.role.as_deref() {
        None => sqlx::query_as(
            "UPDATE projects SET share_token = NULL, share_role = NULL WHERE id = $1
             RETURNING share_token, share_role",
        )
        .bind(project_id)
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::internal)?,
        Some(r) => {
            let role = member_role(r)?;
            let mut bytes = [0u8; 24];
            rand::rngs::OsRng.fill_bytes(&mut bytes);
            let fresh = hex::encode(bytes);
            sqlx::query_as(
                "UPDATE projects
                 SET share_role = $2,
                     share_token = CASE WHEN share_token IS NULL OR $4 THEN $3 ELSE share_token END
                 WHERE id = $1
                 RETURNING share_token, share_role",
            )
            .bind(project_id)
            .bind(role)
            .bind(&fresh)
            .bind(body.regenerate)
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::internal)?
        }
    };
    Ok(Json(json!({ "data": { "token": token, "role": role } })))
}

#[derive(Deserialize)]
struct JoinRequest {
    token: String,
}

/// Accept a share link: become a member with the link's role. An existing
/// editor is never downgraded by a viewer link; the owner just gets the id.
async fn join(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<JoinRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let token = body.token.trim();
    let row: Option<(Uuid, Uuid, Option<String>, String)> = sqlx::query_as(
        "SELECT id, owner_id, share_role, name FROM projects WHERE share_token = $1 AND share_role IS NOT NULL",
    )
    .bind(token)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let Some((project_id, owner_id, Some(link_role), name)) = row else {
        return Err(ApiError::new(
            axum::http::StatusCode::NOT_FOUND,
            "LINK_INVALID",
            "this share link is invalid or has been turned off",
        ));
    };

    if owner_id != auth.user_id {
        sqlx::query(
            "INSERT INTO project_members (project_id, user_id, role) VALUES ($1, $2, $3)
             ON CONFLICT (project_id, user_id) DO UPDATE
             SET role = CASE WHEN project_members.role = 'editor' THEN 'editor' ELSE EXCLUDED.role END",
        )
        .bind(project_id)
        .bind(auth.user_id)
        .bind(&link_role)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    }
    let role = project_role(&state, auth.user_id, project_id).await?;
    Ok(Json(
        json!({ "data": { "project_id": project_id, "name": name, "role": role.as_str() } }),
    ))
}
