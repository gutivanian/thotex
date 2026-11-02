//! MCP server: lets an AI assistant (Claude Desktop / Code, or any Model
//! Context Protocol client) read, edit and compile the user's projects.
//!
//! Transport: MCP "Streamable HTTP" at `POST /mcp`, JSON-RPC 2.0 with plain
//! JSON responses (no SSE stream). Authentication: `Authorization: Bearer
//! <personal token>` (the tokens also used for git). Every tool runs with the
//! token owner's role on the project, and every file change is recorded in
//! the project history under that user.

use std::time::Duration;

use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    access::{project_role, set_actor},
    builds::ALLOWED_ENGINES,
    error::ApiError,
    files::{write_file, MAX_CONTENT_BYTES},
    AppState,
};

const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

pub fn routes() -> Router<AppState> {
    Router::new().route("/mcp", post(handle).get(no_stream).delete(no_stream))
}

/// This server does not open server-to-client streams.
async fn no_stream() -> Response {
    (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "POST")], "").into_response()
}

async fn user_from(state: &AppState, headers: &HeaderMap) -> Option<Uuid> {
    let token = headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")?
        .trim()
        .to_string();
    // OAuth access tokens (Claude.ai connectors and other signed-in clients).
    if token.starts_with("thx_at_") {
        return crate::oauth::user_for_access_token(state, &token).await;
    }
    let hash = hex::encode(Sha256::digest(token.as_bytes()));
    let row: Option<(Uuid,)> = sqlx::query_as("UPDATE git_tokens SET last_used_at = now() WHERE token_hash = $1 RETURNING user_id")
        .bind(hash)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    row.map(|(u,)| u)
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

async fn handle(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(user) = user_from(&state, &headers).await else {
        // The challenge points OAuth clients at the authorization server.
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, crate::oauth::challenge(&headers))],
            Json(json!({ "code": "UNAUTHORIZED", "message": "sign in (OAuth) or send a ThoTeX personal token as a Bearer token" })),
        )
            .into_response();
    };
    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        return Json(rpc_error(Value::Null, -32700, "parse error")).into_response();
    };
    if let Some(batch) = msg.as_array() {
        let mut out = Vec::new();
        for m in batch.iter().take(20) {
            if let Some(r) = dispatch(&state, user, m).await {
                out.push(r);
            }
        }
        if out.is_empty() {
            return StatusCode::ACCEPTED.into_response();
        }
        return Json(Value::Array(out)).into_response();
    }
    match dispatch(&state, user, &msg).await {
        Some(r) => Json(r).into_response(),
        // Notifications get no body.
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// One JSON-RPC message; None for notifications.
async fn dispatch(state: &AppState, user: Uuid, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let method = msg["method"].as_str().unwrap_or("");
    let id = match id {
        Some(id) if !id.is_null() => id,
        _ => return None, // notification (e.g. notifications/initialized)
    };
    let params = &msg["params"];
    let result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or("");
            let version = if PROTOCOL_VERSIONS.contains(&asked) { asked } else { PROTOCOL_VERSIONS[0] };
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "thotex", "title": "ThoTeX", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "ThoTeX is a collaborative LaTeX editor. Use list_projects to find a project, list_files/read_file to read it, edit_file (preferred) or write_file to change files, and compile to typeset and get the errors. Changes are visible to collaborators at once and kept in the project history.",
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = &params["arguments"];
            Ok(match call(state, user, name, args).await {
                Ok(text) => json!({ "content": [{ "type": "text", "text": text }], "isError": false }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            })
        }
        _ => Err((-32601, "method not found")),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err((code, m)) => rpc_error(id, code, m),
    })
}

fn tools() -> Value {
    let pid = json!({ "type": "string", "description": "Project id (from list_projects)" });
    let path = json!({ "type": "string", "description": "File path inside the project, e.g. chapters/intro.tex" });
    json!([
        { "name": "list_projects", "description": "Projects you can open, with your role and main document.",
          "inputSchema": { "type": "object", "properties": {} }, "annotations": { "readOnlyHint": true } },
        { "name": "list_files", "description": "Files of a project.",
          "inputSchema": { "type": "object", "properties": { "project_id": pid }, "required": ["project_id"] }, "annotations": { "readOnlyHint": true } },
        { "name": "read_file", "description": "Text of a project file, with line numbers.",
          "inputSchema": { "type": "object", "properties": { "project_id": pid, "path": path }, "required": ["project_id", "path"] }, "annotations": { "readOnlyHint": true } },
        { "name": "edit_file", "description": "Replace one exact occurrence of `find` with `replace` in a text file. Preferred for small changes.",
          "inputSchema": { "type": "object", "properties": { "project_id": pid, "path": path, "find": { "type": "string" }, "replace": { "type": "string" } }, "required": ["project_id", "path", "find", "replace"] } },
        { "name": "write_file", "description": "Create a text file or replace its whole content.",
          "inputSchema": { "type": "object", "properties": { "project_id": pid, "path": path, "content": { "type": "string" } }, "required": ["project_id", "path", "content"] } },
        { "name": "delete_file", "description": "Delete a file (it stays in the project history).",
          "inputSchema": { "type": "object", "properties": { "project_id": pid, "path": path }, "required": ["project_id", "path"] }, "annotations": { "destructiveHint": true } },
        { "name": "compile", "description": "Typeset the project and wait for the result (errors with line numbers when it fails).",
          "inputSchema": { "type": "object", "properties": { "project_id": pid, "root_file": { "type": "string", "description": "Main document (default: the project's)" } }, "required": ["project_id"] } },
        { "name": "get_build_log", "description": "End of the log of a build.",
          "inputSchema": { "type": "object", "properties": { "build_id": { "type": "string" } }, "required": ["build_id"] }, "annotations": { "readOnlyHint": true } }
    ])
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args[key].as_str().ok_or_else(|| format!("missing argument `{key}`"))
}

fn arg_uuid(args: &Value, key: &str) -> Result<Uuid, String> {
    arg_str(args, key)?.parse::<Uuid>().map_err(|_| format!("`{key}` is not a valid id"))
}

fn arg_path(args: &Value) -> Result<String, String> {
    thotex_common::validate_relative_path(arg_str(args, "path")?).map_err(|e| format!("invalid path: {e}"))
}

async fn role(state: &AppState, user: Uuid, project: Uuid, write: bool) -> Result<(), String> {
    let r = project_role(state, user, project).await.map_err(|_| "project not found".to_string())?;
    if write && !r.can_write() {
        return Err("you have view-only access to this project".into());
    }
    Ok(())
}

fn api(e: ApiError) -> String {
    let resp = e.into_response();
    format!("request failed (HTTP {})", resp.status().as_u16())
}

async fn call(state: &AppState, user: Uuid, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "list_projects" => {
            let rows: Vec<(Uuid, String, String, Option<String>)> = sqlx::query_as(
                "SELECT p.id, p.name, CASE WHEN p.owner_id = $1 THEN 'owner' ELSE m.role END, to_jsonb(p) ->> 'root_file'
                 FROM projects p LEFT JOIN project_members m ON m.project_id = p.id AND m.user_id = $1
                 WHERE p.owner_id = $1 OR m.user_id IS NOT NULL ORDER BY p.created_at DESC LIMIT 200",
            )
            .bind(user)
            .fetch_all(&state.pool)
            .await
            .map_err(|e| e.to_string())?;
            let list: Vec<Value> = rows
                .into_iter()
                .map(|(id, name, role, root)| json!({ "id": id, "name": name, "role": role, "root_file": root }))
                .collect();
            Ok(serde_json::to_string_pretty(&list).unwrap_or_default())
        }
        "list_files" => {
            let pid = arg_uuid(args, "project_id")?;
            role(state, user, pid, false).await?;
            let rows: Vec<(String, bool, i64)> = sqlx::query_as(
                "SELECT path, content_bytes IS NOT NULL, COALESCE(octet_length(content_bytes), octet_length(content))::bigint
                 FROM files WHERE project_id = $1 ORDER BY path",
            )
            .bind(pid)
            .fetch_all(&state.pool)
            .await
            .map_err(|e| e.to_string())?;
            Ok(rows
                .into_iter()
                .map(|(p, bin, size)| format!("{p}{} ({size} bytes)", if bin { " [binary]" } else { "" }))
                .collect::<Vec<_>>()
                .join("\n"))
        }
        "read_file" => {
            let pid = arg_uuid(args, "project_id")?;
            let path = arg_path(args)?;
            role(state, user, pid, false).await?;
            let row: Option<(String, bool)> =
                sqlx::query_as("SELECT content, content_bytes IS NOT NULL FROM files WHERE project_id = $1 AND path = $2")
                    .bind(pid)
                    .bind(&path)
                    .fetch_optional(&state.pool)
                    .await
                    .map_err(|e| e.to_string())?;
            let (content, binary) = row.ok_or_else(|| format!("no file {path}"))?;
            if binary {
                return Err(format!("{path} is a binary file"));
            }
            Ok(content.lines().enumerate().map(|(i, l)| format!("{:>5}  {l}", i + 1)).collect::<Vec<_>>().join("\n"))
        }
        "edit_file" | "write_file" => {
            let pid = arg_uuid(args, "project_id")?;
            let path = arg_path(args)?;
            role(state, user, pid, true).await?;
            let current: Option<(String, bool)> =
                sqlx::query_as("SELECT content, content_bytes IS NOT NULL FROM files WHERE project_id = $1 AND path = $2")
                    .bind(pid)
                    .bind(&path)
                    .fetch_optional(&state.pool)
                    .await
                    .map_err(|e| e.to_string())?;
            if current.as_ref().is_some_and(|(_, bin)| *bin) {
                return Err(format!("{path} is a binary file"));
            }
            let new_text = if name == "edit_file" {
                let (text, _) = current.ok_or_else(|| format!("no file {path}"))?;
                let find = arg_str(args, "find")?;
                let replace = arg_str(args, "replace")?;
                if find.is_empty() {
                    return Err("`find` must not be empty".into());
                }
                match text.matches(find).count() {
                    0 => return Err("`find` does not occur in the file".into()),
                    1 => text.replacen(find, replace, 1),
                    n => return Err(format!("`find` occurs {n} times; include more context so it is unique")),
                }
            } else {
                arg_str(args, "content")?.to_string()
            };
            if new_text.len() > MAX_CONTENT_BYTES {
                return Err("the file would be larger than 1 MiB".into());
            }
            let mut tx = state.pool.begin().await.map_err(|e| e.to_string())?;
            set_actor(&mut tx, user).await.map_err(api)?;
            let written = write_file(&mut tx, pid, &path, &new_text, None, None).await.map_err(api)?;
            if written.is_none() {
                return Err("project file limit reached".into());
            }
            tx.commit().await.map_err(|e| e.to_string())?;
            Ok(format!("{path} saved ({} lines)", new_text.lines().count()))
        }
        "delete_file" => {
            let pid = arg_uuid(args, "project_id")?;
            let path = arg_path(args)?;
            role(state, user, pid, true).await?;
            let mut tx = state.pool.begin().await.map_err(|e| e.to_string())?;
            set_actor(&mut tx, user).await.map_err(api)?;
            let r = sqlx::query("DELETE FROM files WHERE project_id = $1 AND path = $2")
                .bind(pid)
                .bind(&path)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            tx.commit().await.map_err(|e| e.to_string())?;
            if r.rows_affected() == 0 {
                return Err(format!("no file {path}"));
            }
            Ok(format!("{path} deleted"))
        }
        "compile" => {
            let pid = arg_uuid(args, "project_id")?;
            role(state, user, pid, false).await?;
            let (engine, root_default, max_active): (String, Option<String>, i32) = sqlx::query_as(
                "SELECT COALESCE(to_jsonb(p) ->> 'engine', 'xelatex'), to_jsonb(p) ->> 'root_file',
                        COALESCE((to_jsonb(p) ->> 'max_active_builds')::int, 2)
                 FROM projects p WHERE p.id = $1",
            )
            .bind(pid)
            .fetch_one(&state.pool)
            .await
            .map_err(|e| e.to_string())?;
            if !ALLOWED_ENGINES.contains(&engine.as_str()) {
                return Err("unsupported engine".into());
            }
            let root = match args["root_file"].as_str() {
                Some(r) => thotex_common::validate_relative_path(r).map_err(|e| format!("invalid root_file: {e}"))?,
                None => root_default.unwrap_or_else(|| "main.tex".to_string()),
            };
            let mut tx = state.pool.begin().await.map_err(|e| e.to_string())?;
            crate::builds::lock_project_builds(&mut tx, pid).await.map_err(api)?;
            let row: Option<(Uuid,)> = sqlx::query_as(
                "WITH active AS (SELECT COUNT(*) AS n FROM builds WHERE project_id = $1 AND kind <> 'preview'
                                 AND status IN ('QUEUED', 'PREPARING', 'RUNNING'))
                 INSERT INTO builds (project_id, engine, root_file) SELECT $1, $2, $3 FROM active WHERE active.n < $4 RETURNING id",
            )
            .bind(pid)
            .bind(&engine)
            .bind(&root)
            .bind(i64::from(max_active))
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            tx.commit().await.map_err(|e| e.to_string())?;
            let (build_id,) = row.ok_or_else(|| "too many builds are running for this project; try again shortly".to_string())?;
            // Wait for the worker (at most two minutes).
            for _ in 0..240 {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let st: Option<(String, Option<String>, String)> =
                    sqlx::query_as("SELECT status, error_code, log FROM builds WHERE id = $1")
                        .bind(build_id)
                        .fetch_optional(&state.pool)
                        .await
                        .map_err(|e| e.to_string())?;
                let Some((status, code, log)) = st else { break };
                if matches!(status.as_str(), "SUCCEEDED" | "FAILED" | "TIMED_OUT" | "CANCELLED") {
                    let errors = log_errors(&log);
                    let mut out = format!("build {build_id}: {status}{}\n", code.map(|c| format!(" ({c})")).unwrap_or_default());
                    if status == "SUCCEEDED" {
                        out.push_str("The PDF is in the project's preview.\n");
                    }
                    if !errors.is_empty() {
                        out.push_str("Errors:\n");
                        out.push_str(&errors);
                    }
                    return Ok(out);
                }
            }
            Ok(format!("build {build_id} is still running; call get_build_log later"))
        }
        "get_build_log" => {
            let build_id = arg_uuid(args, "build_id")?;
            let row: Option<(Uuid, String, String)> = sqlx::query_as("SELECT project_id, status, log FROM builds WHERE id = $1")
                .bind(build_id)
                .fetch_optional(&state.pool)
                .await
                .map_err(|e| e.to_string())?;
            let (pid, status, log) = row.ok_or_else(|| "build not found".to_string())?;
            role(state, user, pid, false).await.map_err(|_| "build not found".to_string())?;
            let start = log.len().saturating_sub(6000);
            let mut start = start;
            while start < log.len() && !log.is_char_boundary(start) {
                start += 1;
            }
            Ok(format!("status: {status}\n{}", &log[start..]))
        }
        _ => Err(format!("unknown tool {name}")),
    }
}

/// `! message` lines with the following `l.N` line number.
fn log_errors(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        if let Some(msg) = l.strip_prefix("! ") {
            let at = lines.iter().skip(i + 1).take(12).find_map(|x| x.trim_start().strip_prefix("l."));
            out.push_str(&format!("- {msg}{}\n", at.map(|a| format!(" (line {})", a.split(' ').next().unwrap_or(""))).unwrap_or_default()));
            if out.len() > 3000 {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_from_log() {
        let log = "(./main.tex\n! Undefined control sequence.\nl.4 \\foo\n";
        assert_eq!(log_errors(log), "- Undefined control sequence. (line 4)\n");
    }
}
