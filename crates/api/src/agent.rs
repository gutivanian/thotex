//! Claude panel in the editor: an agent that works on the open project.
//!
//! Each user brings their own Anthropic API key (stored encrypted, see
//! `crate::secret`). A message to `POST /projects/{id}/agent` runs the tool
//! loop here, against the Claude Messages API, with the same tools as the MCP
//! server (`crate::mcp`), fixed to this project: read, edit (shown in the
//! editor as a diff to accept or reject), compile, open a file. The reply
//! streams back as server-sent events; closing the stream stops the run.
//!
//! The conversation (one per user per project) is the Messages API history,
//! kept append-only and replayed as is, so thinking blocks stay valid and the
//! prompt cache keeps hitting.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use axum::{
    extract::{Path, State},
    http::{header, HeaderValue},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::{access::require_read, auth::AuthUser, error::ApiError, AppState};

/// THOTEX_ANTHROPIC_BASE_URL overrides it (the QA stack points it at a mock).
fn api_base() -> String {
    std::env::var("THOTEX_ANTHROPIC_BASE_URL")
        .ok()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "https://api.anthropic.com/v1".to_string())
}
const API_VERSION: &str = "2026-10-21";
pub const MODELS: [&str; 3] = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];
const MAX_TOKENS: u32 = 32_000;
/// Model calls per message (each tool round is one).
const MAX_STEPS: usize = 60;
/// What a tool result may give the model.
const MAX_RESULT_CHARS: usize = 100_000;
const MAX_SELECTION_CHARS: usize = 50_000;
const MAX_MESSAGE_CHARS: usize = 20_000;
/// Silence on the model stream (it sends pings) that counts as a dead connection.
const STREAM_IDLE: Duration = Duration::from_secs(180);

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/me/anthropic-key", get(key_status).put(set_key).delete(delete_key))
        .route("/projects/{id}/agent", get(load).post(send).delete(clear))
}

fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("ThoTeX")
            .connect_timeout(Duration::from_secs(15))
            // IPv4 only: hosts without a working IPv6 route hang on the AAAA address.
            .local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
            .build()
            .expect("http client")
    })
}

/// Why a request to the API failed, for the user (no request data in it).
fn net_error(e: &reqwest::Error) -> String {
    let mut causes = Vec::new();
    let mut src: Option<&dyn std::error::Error> = std::error::Error::source(e);
    while let Some(c) = src {
        causes.push(c.to_string());
        src = c.source();
    }
    let kind = if e.is_timeout() { "timed out" } else if e.is_connect() { "connection failed" } else { "request failed" };
    match causes.last() {
        Some(root) => format!("{kind}: {root}"),
        None => kind.to_string(),
    }
}

// ---- API key ----

fn hint(key: &str) -> String {
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("sk-ant-…{tail}")
}

async fn user_key(state: &AppState, user: Uuid) -> Result<Option<String>, ApiError> {
    let row: Option<(Vec<u8>,)> = sqlx::query_as("SELECT key_enc FROM user_ai_keys WHERE user_id = $1")
        .bind(user)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(row.and_then(|(enc,)| crate::secret::open(&enc, user.as_bytes())).and_then(|k| String::from_utf8(k).ok()))
}

async fn key_status(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, ApiError> {
    let row: Option<(String, chrono::DateTime<chrono::Utc>)> = sqlx::query_as("SELECT key_hint, updated_at FROM user_ai_keys WHERE user_id = $1")
        .bind(auth.user_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    // A key that no longer decrypts (server key replaced) counts as missing.
    let usable = row.is_some() && user_key(&state, auth.user_id).await?.is_some();
    Ok(Json(json!({ "data": {
        "configured": usable,
        "hint": row.as_ref().filter(|_| usable).map(|(h, _)| h.clone()),
        "updated_at": row.filter(|_| usable).map(|(_, t)| t),
        "models": MODELS,
    } })))
}

#[derive(Deserialize)]
struct KeyBody {
    key: String,
}

async fn set_key(State(state): State<AppState>, auth: AuthUser, Json(body): Json<KeyBody>) -> Result<Json<Value>, ApiError> {
    let key = body.key.trim().to_string();
    if !key.starts_with("sk-ant-") || key.len() > 300 || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ApiError::bad_request("INVALID_KEY", "not an Anthropic API key (sk-ant-…)"));
    }
    // A free call that only checks the key.
    let resp = http()
        .get(format!("{}/models?limit=1", api_base()))
        .header("x-api-key", &key)
        .header("anthropic-version", API_VERSION)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| ApiError::new(axum::http::StatusCode::SERVICE_UNAVAILABLE, "ANTHROPIC_UNREACHABLE", format!("could not reach the Anthropic API ({})", net_error(&e))))?;
    match resp.status().as_u16() {
        200..=299 => {}
        401 | 403 => return Err(ApiError::bad_request("INVALID_KEY", "Anthropic rejected this key")),
        s => {
            // Not 502: Cloudflare replaces 502 bodies with its own page.
            return Err(ApiError::new(
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                "ANTHROPIC_ERROR",
                format!("the Anthropic API answered HTTP {s}"),
            ))
        }
    }
    let enc = crate::secret::seal(key.as_bytes(), auth.user_id.as_bytes()).map_err(ApiError::internal)?;
    sqlx::query(
        "INSERT INTO user_ai_keys (user_id, key_enc, key_hint) VALUES ($1, $2, $3)
         ON CONFLICT (user_id) DO UPDATE SET key_enc = $2, key_hint = $3, updated_at = now()",
    )
    .bind(auth.user_id)
    .bind(enc)
    .bind(hint(&key))
    .execute(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": { "configured": true, "hint": hint(&key) } })))
}

async fn delete_key(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, ApiError> {
    sqlx::query("DELETE FROM user_ai_keys WHERE user_id = $1")
        .bind(auth.user_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": { "configured": false } })))
}

// ---- conversation ----

/// Runs in progress, one per user per project.
fn running() -> std::sync::MutexGuard<'static, HashMap<(Uuid, Uuid), u64>> {
    static RUNS: OnceLock<Mutex<HashMap<(Uuid, Uuid), u64>>> = OnceLock::new();
    RUNS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner())
}

fn is_running(user: Uuid, project: Uuid) -> bool {
    running().contains_key(&(user, project))
}

async fn history(state: &AppState, user: Uuid, project: Uuid) -> Result<(Option<String>, Vec<Value>), ApiError> {
    let row: Option<(String, String)> = sqlx::query_as("SELECT model, messages FROM agent_chats WHERE project_id = $1 AND user_id = $2")
        .bind(project)
        .bind(user)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(match row {
        Some((model, msgs)) => (Some(model), serde_json::from_str::<Vec<Value>>(&msgs).unwrap_or_default()),
        None => (None, Vec::new()),
    })
}

async fn save(state: &AppState, user: Uuid, project: Uuid, model: &str, messages: &[Value]) -> Result<(), String> {
    sqlx::query(
        "INSERT INTO agent_chats (project_id, user_id, model, messages) VALUES ($1, $2, $3, $4)
         ON CONFLICT (project_id, user_id) DO UPDATE SET model = $3, messages = $4, updated_at = now()",
    )
    .bind(project)
    .bind(user)
    .bind(model)
    .bind(Value::Array(messages.to_vec()).to_string())
    .execute(&state.pool)
    .await
    .map(|_| ())
    .map_err(|e| e.to_string())
}

async fn load(State(state): State<AppState>, auth: AuthUser, Path(project): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project).await?;
    let (model, messages) = history(&state, auth.user_id, project).await?;
    Ok(Json(json!({ "data": {
        "model": model,
        "messages": messages,
        "running": is_running(auth.user_id, project),
    } })))
}

async fn clear(State(state): State<AppState>, auth: AuthUser, Path(project): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project).await?;
    if is_running(auth.user_id, project) {
        return Err(ApiError::conflict("AGENT_BUSY", "Claude is still working; stop it first"));
    }
    sqlx::query("DELETE FROM agent_chats WHERE project_id = $1 AND user_id = $2")
        .bind(project)
        .bind(auth.user_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": { "ok": true } })))
}

#[derive(Deserialize)]
struct SendBody {
    text: String,
    model: Option<String>,
    /// What the editor shows: open file, selection, main document.
    #[serde(default)]
    context: Value,
}

const SYSTEM: &str = "You are Claude, working inside ThoTeX, a collaborative LaTeX editor in the browser. The user has the project open in the editor next to this chat. Each user message starts with an <editor_context> block: the project, the main document, the open file and the cursor or selected text. When the user says \"this\", \"here\", \"the selection\" or \"this file\", they mean that context.

Use the tools to work on the project: list_files and read_file to look, edit_file (preferred; `find` must occur exactly once) or write_file to change a file, delete_file, compile to typeset and get the errors with line numbers, open_file to show the user a place. Read a file before you change it. Each edit may be shown to the user as a diff to accept or reject; a rejection comes back as a tool error with their feedback, so follow it and do not repeat the same change. Keep changes to what was asked, in the style of the surrounding text. When a change could break the build, compile and fix what you broke. Work only on the project's files: never try to read files on the server (no \\input of absolute paths, no shell escape).

Reply in the user's language, briefly. Refer to places as file:line.";

/// The MCP tools, fixed to one project (no project_id, no list_projects).
fn agent_tools() -> Value {
    let tools = crate::mcp::tools();
    Value::Array(
        tools
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["name"] != "list_projects")
            .map(|t| {
                let mut schema = t["inputSchema"].clone();
                if let Some(props) = schema["properties"].as_object_mut() {
                    props.remove("project_id");
                }
                if let Some(req) = schema["required"].as_array_mut() {
                    req.retain(|r| r != "project_id");
                }
                json!({
                    "name": t["name"],
                    "description": t["description"],
                    "input_schema": schema,
                    // Tool inputs (whole files) stream as they are written; they are parsed strictly below.
                    "eager_input_streaming": true,
                })
            })
            .collect(),
    )
}

fn truncate(s: &str, max: usize) -> (String, bool) {
    if s.chars().count() <= max {
        return (s.to_string(), false);
    }
    (s.chars().take(max).collect(), true)
}

/// The editor context block that opens each user message.
fn context_text(ctx: &Value, project_name: &str, root_file: &str) -> String {
    let mut out = format!("<editor_context>\nProject: {project_name}\nMain document: {root_file}\n");
    if let Some(path) = ctx["path"].as_str() {
        out.push_str(&format!("Open file: {path}\n"));
        let sel = &ctx["selection"];
        let (sl, el) = (sel["start"]["line"].as_u64().unwrap_or(0), sel["end"]["line"].as_u64().unwrap_or(0));
        let text = sel["text"].as_str().unwrap_or("");
        if text.is_empty() {
            out.push_str(&format!("Cursor: line {sl}\n"));
        } else {
            let (text, cut) = truncate(text, MAX_SELECTION_CHARS);
            out.push_str(&format!("Selection: lines {sl}-{el}\n<selection>\n{text}\n</selection>\n"));
            if cut {
                out.push_str("(selection truncated; read_file has the full text)\n");
            }
        }
    } else {
        out.push_str("Open file: none\n");
    }
    out.push_str("</editor_context>");
    out
}

/// Answers every unanswered tool call of a stopped run, so the history stays valid.
fn close_dangling(messages: &mut Vec<Value>) {
    let Some(last) = messages.last() else { return };
    if last["role"] != "assistant" {
        return;
    }
    let results: Vec<Value> = last["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "tool_use")
        .map(|b| json!({ "type": "tool_result", "tool_use_id": b["id"], "content": "Not run: the user stopped this turn.", "is_error": true }))
        .collect();
    if !results.is_empty() {
        messages.push(json!({ "role": "user", "content": results }));
    }
}

async fn send(State(state): State<AppState>, auth: AuthUser, Path(project): Path<Uuid>, Json(body): Json<SendBody>) -> Result<Response, ApiError> {
    let user = auth.user_id;
    require_read(&state, user, project).await?;
    let text = body.text.trim().to_string();
    if text.is_empty() {
        return Err(ApiError::bad_request("EMPTY_MESSAGE", "message is empty"));
    }
    if text.chars().count() > MAX_MESSAGE_CHARS {
        return Err(ApiError::bad_request("MESSAGE_TOO_LONG", "message is too long"));
    }
    let Some(key) = user_key(&state, user).await? else {
        return Err(ApiError::bad_request("NO_API_KEY", "add your Anthropic API key first"));
    };
    let (prev_model, mut messages) = history(&state, user, project).await?;
    let model = body
        .model
        .filter(|m| MODELS.contains(&m.as_str()))
        .or(prev_model.filter(|m| MODELS.contains(&m.as_str())))
        .unwrap_or_else(|| MODELS[0].to_string());
    let (name, root): (String, Option<String>) = sqlx::query_as("SELECT name, to_jsonb(p) ->> 'root_file' FROM projects p WHERE id = $1")
        .bind(project)
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::internal)?;

    let run_id = {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut runs = running();
        if runs.contains_key(&(user, project)) {
            return Err(ApiError::conflict("AGENT_BUSY", "Claude is still working on the previous message"));
        }
        runs.insert((user, project), id);
        id
    };
    let guard = RunGuard { user, project, id: run_id };

    close_dangling(&mut messages);
    messages.push(json!({ "role": "user", "content": [
        { "type": "text", "text": context_text(&body.context, &name, root.as_deref().unwrap_or("main.tex")) },
        { "type": "text", "text": text },
    ] }));

    let (tx, rx) = mpsc::unbounded_channel::<Value>();
    let task = tokio::spawn(async move {
        let _guard = guard;
        let out = run(&state, user, project, &key, &model, &mut messages, &tx).await;
        match out {
            Ok(stop) => {
                let _ = tx.send(json!({ "type": "done", "stop_reason": stop }));
            }
            Err(e) => {
                let _ = tx.send(json!({ "type": "error", "message": e }));
            }
        }
    });
    // The client closing the stream stops the run.
    let abort = AbortOnDrop(task.abort_handle());
    let first = json!({ "type": "start" });
    let body: std::pin::Pin<Box<dyn futures_util::Stream<Item = Result<Event, Infallible>> + Send>> = Box::pin(futures_util::stream::unfold(
        (Some(first), rx, abort),
        |(first, mut rx, abort)| async move {
            let v = match first {
                Some(f) => f,
                None => rx.recv().await?,
            };
            Some((Ok(Event::default().data(v.to_string())), (None, rx, abort)))
        },
    ));
    let mut resp = Sse::new(body).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))).into_response();
    resp.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    Ok(resp)
}

struct RunGuard {
    user: Uuid,
    project: Uuid,
    id: u64,
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        let mut runs = running();
        if runs.get(&(self.user, self.project)) == Some(&self.id) {
            runs.remove(&(self.user, self.project));
        }
    }
}

struct AbortOnDrop(tokio::task::AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The tool loop. Ok(stop reason) when Claude finished.
async fn run(state: &AppState, user: Uuid, project: Uuid, key: &str, model: &str, messages: &mut Vec<Value>, tx: &mpsc::UnboundedSender<Value>) -> Result<String, String> {
    save(state, user, project, model, messages).await?;
    let _ = tx.send(json!({ "type": "append", "messages": [messages.last()] }));
    let tools = agent_tools();
    for _ in 0..MAX_STEPS {
        let body = json!({
            "model": model,
            "max_tokens": MAX_TOKENS,
            "stream": true,
            "system": SYSTEM,
            "tools": tools,
            "thinking": { "type": "adaptive", "display": "summarized" },
            // Caches the whole conversation so far, turn after turn.
            "cache_control": { "type": "ephemeral" },
            "messages": messages,
        });
        let turn = stream_turn(key, &body, tx).await?;
        let tool_calls: Vec<(String, String, Option<Value>, String)> = turn
            .content
            .iter()
            .filter(|b| b["type"] == "tool_use")
            .map(|b| {
                let id = b["id"].as_str().unwrap_or("").to_string();
                let bad = turn.invalid.get(&id).cloned();
                (id, b["name"].as_str().unwrap_or("").to_string(), if bad.is_some() { None } else { Some(b["input"].clone()) }, bad.unwrap_or_default())
            })
            .collect();
        if !turn.content.is_empty() {
            messages.push(json!({ "role": "assistant", "content": turn.content }));
            save(state, user, project, model, messages).await?;
            let _ = tx.send(json!({ "type": "append", "messages": [messages.last()] }));
        }
        let stop = turn.stop_reason.unwrap_or_else(|| "end_turn".into());
        if tool_calls.is_empty() {
            return match stop.as_str() {
                "refusal" => Err("Claude declined this request.".into()),
                _ => Ok(stop),
            };
        }
        let mut results = Vec::new();
        for (id, name, input, raw) in tool_calls {
            let (text, is_error) = if stop == "refusal" {
                ("Not run: the turn ended in a refusal.".to_string(), true)
            } else if stop == "max_tokens" {
                ("Not run: the input was cut off at the output limit. Make the change in smaller edits.".to_string(), true)
            } else if let Some(mut args) = input {
                if let Some(o) = args.as_object_mut() {
                    o.insert("project_id".into(), json!(project.to_string()));
                }
                let _ = tx.send(json!({ "type": "tool_start", "id": id }));
                match crate::mcp::call(state, user, &name, &args).await {
                    Ok(t) => (t, false),
                    Err(e) => (e, true),
                }
            } else {
                (json!({ "INVALID_JSON": raw }).to_string(), true)
            };
            let (text, cut) = truncate(&text, MAX_RESULT_CHARS);
            let text = if cut { format!("{text}\n[truncated]") } else { text };
            let _ = tx.send(json!({ "type": "tool_result", "id": id, "is_error": is_error }));
            results.push(json!({ "type": "tool_result", "tool_use_id": id, "content": text, "is_error": is_error }));
        }
        messages.push(json!({ "role": "user", "content": results }));
        save(state, user, project, model, messages).await?;
        let _ = tx.send(json!({ "type": "append", "messages": [messages.last()] }));
        if stop == "refusal" {
            return Err("Claude declined this request.".into());
        }
    }
    Err(format!("stopped after {MAX_STEPS} steps; send a message to continue"))
}

struct Turn {
    content: Vec<Value>,
    stop_reason: Option<String>,
    /// tool_use id → its input as received, when it is not a JSON object.
    invalid: HashMap<String, String>,
}

fn api_error(status: u16, body: &str) -> String {
    let msg = serde_json::from_str::<Value>(body).ok().and_then(|v| v["error"]["message"].as_str().map(str::to_string));
    match status {
        401 | 403 => "Anthropic rejected the API key; set a new one in the Claude panel".into(),
        _ => format!("Anthropic API error (HTTP {status}){}", msg.map(|m| format!(": {m}")).unwrap_or_default()),
    }
}

/// One streamed model call; text and thinking go to the client as they arrive.
async fn stream_turn(key: &str, body: &Value, tx: &mpsc::UnboundedSender<Value>) -> Result<Turn, String> {
    let mut attempt = 0u32;
    let mut resp = loop {
        let r = http()
            .post(format!("{}/messages", api_base()))
            .header("x-api-key", key)
            .header("anthropic-version", API_VERSION)
            .json(body)
            .send()
            .await
            .map_err(|e| format!("could not reach the Anthropic API ({})", net_error(&e)))?;
        let status = r.status().as_u16();
        if r.status().is_success() {
            break r;
        }
        // Overloaded or rate-limited: wait and try again, a few times.
        if matches!(status, 429 | 500 | 502 | 503 | 504 | 529) && attempt < 3 {
            attempt += 1;
            let wait = r
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(2u64.pow(attempt))
                .min(30);
            let _ = tx.send(json!({ "type": "retry", "seconds": wait }));
            tokio::time::sleep(Duration::from_secs(wait)).await;
            continue;
        }
        let text = r.text().await.unwrap_or_default();
        return Err(api_error(status, &text));
    };

    let mut blocks: Vec<Value> = Vec::new();
    let mut bufs: Vec<String> = Vec::new();
    let mut turn = Turn { content: Vec::new(), stop_reason: None, invalid: HashMap::new() };
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let chunk = tokio::time::timeout(STREAM_IDLE, resp.chunk())
            .await
            .map_err(|_| "the Anthropic API stopped responding".to_string())?
            .map_err(|_| "the connection to the Anthropic API dropped".to_string())?;
        let Some(chunk) = chunk else { break };
        pending.extend_from_slice(&chunk);
        while let Some(end) = find_event_end(&pending) {
            let raw: Vec<u8> = pending.drain(..end.1).collect();
            let event = String::from_utf8_lossy(&raw[..end.0]).to_string();
            let data: String = event
                .lines()
                .filter_map(|l| l.strip_prefix("data:"))
                .map(|l| l.strip_prefix(' ').unwrap_or(l))
                .collect::<Vec<_>>()
                .join("\n");
            if data.is_empty() {
                continue;
            }
            let Ok(ev) = serde_json::from_str::<Value>(&data) else { continue };
            match ev["type"].as_str().unwrap_or("") {
                "content_block_start" => {
                    let mut block = ev["content_block"].clone();
                    let mut buf = String::new();
                    match block["type"].as_str() {
                        Some("text") => buf = block["text"].as_str().unwrap_or("").to_string(),
                        Some("thinking") => buf = block["thinking"].as_str().unwrap_or("").to_string(),
                        Some("tool_use") => {
                            block["input"] = json!({});
                            let _ = tx.send(json!({ "type": "tool_call", "id": block["id"], "name": block["name"] }));
                        }
                        _ => {}
                    }
                    blocks.push(block);
                    bufs.push(buf);
                }
                "content_block_delta" => {
                    let i = ev["index"].as_u64().unwrap_or(0) as usize;
                    let (Some(block), Some(buf)) = (blocks.get_mut(i), bufs.get_mut(i)) else { continue };
                    let d = &ev["delta"];
                    match d["type"].as_str().unwrap_or("") {
                        "text_delta" => {
                            let t = d["text"].as_str().unwrap_or("");
                            buf.push_str(t);
                            let _ = tx.send(json!({ "type": "text", "text": t }));
                        }
                        "thinking_delta" => {
                            let t = d["thinking"].as_str().unwrap_or("");
                            buf.push_str(t);
                            let _ = tx.send(json!({ "type": "thinking", "text": t }));
                        }
                        "signature_delta" => block["signature"] = d["signature"].clone(),
                        "input_json_delta" => buf.push_str(d["partial_json"].as_str().unwrap_or("")),
                        _ => {}
                    }
                }
                "content_block_stop" => {
                    let i = ev["index"].as_u64().unwrap_or(0) as usize;
                    let (Some(block), Some(buf)) = (blocks.get_mut(i), bufs.get_mut(i)) else { continue };
                    let buf = std::mem::take(buf);
                    match block["type"].as_str() {
                        Some("text") => block["text"] = json!(buf),
                        Some("thinking") => block["thinking"] = json!(buf),
                        Some("tool_use") => {
                            // Strict: eager streaming hands over unvalidated JSON.
                            match serde_json::from_str::<Value>(if buf.trim().is_empty() { "{}" } else { &buf }) {
                                Ok(v) if v.is_object() => block["input"] = v,
                                _ => {
                                    turn.invalid.insert(block["id"].as_str().unwrap_or("").to_string(), buf);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                "message_delta" => {
                    if let Some(s) = ev["delta"]["stop_reason"].as_str() {
                        turn.stop_reason = Some(s.to_string());
                    }
                }
                "error" => {
                    return Err(format!("Anthropic API error: {}", ev["error"]["message"].as_str().unwrap_or("stream error")));
                }
                _ => {}
            }
        }
    }
    if turn.stop_reason.is_none() {
        return Err("the reply from the Anthropic API was cut off".into());
    }
    // Empty text blocks are not accepted back.
    turn.content = blocks.into_iter().filter(|b| !(b["type"] == "text" && b["text"].as_str().is_some_and(str::is_empty))).collect();
    Ok(turn)
}

/// (end of the event, end including the blank line) of the first complete SSE event.
fn find_event_end(buf: &[u8]) -> Option<(usize, usize)> {
    let mut i = 0;
    while i + 1 < buf.len() {
        if buf[i] == b'\n' && buf[i + 1] == b'\n' {
            return Some((i, i + 2));
        }
        if i + 3 < buf.len() && &buf[i..i + 4] == b"\r\n\r\n" {
            return Some((i, i + 4));
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_are_fixed_to_the_project() {
        let tools = agent_tools();
        let names: Vec<&str> = tools.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(!names.contains(&"list_projects"));
        assert!(names.contains(&"edit_file"));
        for t in tools.as_array().unwrap() {
            assert!(t["input_schema"]["properties"].get("project_id").is_none());
            assert!(t.get("inputSchema").is_none());
        }
    }

    #[test]
    fn dangling_tool_calls_get_results() {
        let mut m = vec![json!({ "role": "assistant", "content": [{ "type": "tool_use", "id": "t1", "name": "read_file", "input": {} }] })];
        close_dangling(&mut m);
        assert_eq!(m.len(), 2);
        assert_eq!(m[1]["content"][0]["tool_use_id"], "t1");
        close_dangling(&mut m);
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn sse_event_boundaries() {
        assert_eq!(find_event_end(b"event: a\ndata: {}\n\nrest"), Some((17, 19)));
        assert_eq!(find_event_end(b"data: {}\r\n\r\n"), Some((8, 12)));
        assert_eq!(find_event_end(b"data: {"), None);
    }

    #[test]
    fn context_block() {
        let ctx = json!({ "path": "ch1.tex", "selection": { "text": "x", "start": { "line": 3 }, "end": { "line": 4 } } });
        let t = context_text(&ctx, "Book", "main.tex");
        assert!(t.contains("Selection: lines 3-4") && t.contains("<selection>\nx\n</selection>"));
    }
}
