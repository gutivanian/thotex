//! Project access control: owner / editor / viewer.
//!
//! Every project-scoped handler resolves the caller's role first. A caller
//! with no role gets the same 404 as a nonexistent project, so project
//! existence is never leaked. Writes need editor or owner; sharing settings,
//! renaming and deleting a project need the owner.

use serde::Serialize;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{error::ApiError, AppState};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Editor,
    Viewer,
}

impl Role {
    pub fn can_write(self) -> bool {
        matches!(self, Role::Owner | Role::Editor)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Editor => "editor",
            Role::Viewer => "viewer",
        }
    }

    pub fn parse_member(s: &str) -> Option<Role> {
        match s {
            "editor" => Some(Role::Editor),
            "viewer" => Some(Role::Viewer),
            _ => None,
        }
    }
}

/// The caller's role on a project, or 404 when they have none.
pub async fn project_role(
    state: &AppState,
    user_id: Uuid,
    project_id: Uuid,
) -> Result<Role, ApiError> {
    let row: Option<(Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT p.owner_id, m.role
         FROM projects p
         LEFT JOIN project_members m ON m.project_id = p.id AND m.user_id = $2
         WHERE p.id = $1",
    )
    .bind(project_id)
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    match row {
        Some((Some(owner), _)) if owner == user_id => Ok(Role::Owner),
        Some((_, Some(role))) => {
            Role::parse_member(&role).ok_or_else(|| ApiError::not_found("project"))
        }
        _ => Err(ApiError::not_found("project")),
    }
}

pub async fn require_read(
    state: &AppState,
    user_id: Uuid,
    project_id: Uuid,
) -> Result<Role, ApiError> {
    project_role(state, user_id, project_id).await
}

pub async fn require_write(
    state: &AppState,
    user_id: Uuid,
    project_id: Uuid,
) -> Result<Role, ApiError> {
    let role = project_role(state, user_id, project_id).await?;
    if role.can_write() {
        Ok(role)
    } else {
        Err(ApiError::forbidden(
            "READ_ONLY",
            "you have view-only access to this project",
        ))
    }
}

pub async fn require_owner(
    state: &AppState,
    user_id: Uuid,
    project_id: Uuid,
) -> Result<(), ApiError> {
    match project_role(state, user_id, project_id).await? {
        Role::Owner => Ok(()),
        _ => Err(ApiError::forbidden(
            "OWNER_ONLY",
            "only the project owner can do this",
        )),
    }
}

/// Tag the transaction with the acting user so the history trigger can
/// attribute the version it records.
pub async fn set_actor(tx: &mut Transaction<'_, Postgres>, user_id: Uuid) -> Result<(), ApiError> {
    sqlx::query("SELECT set_config('thotex.user_id', $1, true)")
        .bind(user_id.to_string())
        .execute(&mut **tx)
        .await
        .map_err(ApiError::internal)?;
    Ok(())
}
