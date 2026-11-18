//! Claude panel: Claude Code on the user's own computer, driven from the
//! editor (also on a phone), the way the VS Code extension drives it.
//!
//! The user runs `thotex-agent.mjs` (served at `GET /agent/thotex-agent.mjs`)
//! on a computer where Claude Code is signed in. It connects out to ThoTeX
//! with a personal token (`GET /agent/runner`, an event stream of jobs) and,
//! for each message, starts `claude -p` there with only ThoTeX's MCP tools,
//! posting what Claude does back (`POST /agent/runner/events`). ThoTeX never
//! sees the user's Claude credentials and does not call Anthropic itself.
//!
//! The editor sends messages (`POST /projects/{id}/agent`, with the open file
//! and selection) and follows the run on `GET /projects/{id}/agent/events`,
//! which starts with the turn so far, so a phone that reconnects picks up
//! where it was. Edits go through the IDE bridge review (`crate::ide`). The
//! conversation shown in the panel is kept per user per project; Claude
//! Code keeps its own session, resumed by id.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use futures_util::stream::{self, Stream};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::{access::require_read, auth::AuthUser, error::ApiError, AppState};

const MAX_MESSAGE_CHARS: usize = 20_000;
const MAX_SELECTION_CHARS: usize = 50_000;
/// What the panel keeps of a tool result.
const MAX_RESULT_CHARS: usize = 4_000;
/// Items of history kept per user per project.
const MAX_ITEMS: usize = 600;
/// A run whose runner went away and did not come back in this time ends.
const RUNNER_GRACE: Duration = Duration::from_secs(60);
/// A run longer than this is stopped.
const MAX_RUN: Duration = Duration::from_secs(60 * 60);
pub const MODELS: [&str; 3] = ["opus", "sonnet", "haiku"];

const RUNNER_SCRIPT: &str = include_str!("../assets/thotex-agent.mjs");

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/agent/thotex-agent.mjs", get(script))
        .route("/agent/runner", get(runner_stream))
        .route("/agent/runner/events", post(runner_events))
        .route("/agent/status", get(status))
        .route("/projects/{id}/agent", get(load).post(send).delete(clear))
        .route("/projects/{id}/agent/events", get(watch))
        .route("/projects/{id}/agent/stop", post(stop))
}

// ---- in-memory hub ----

struct Runner {
    conn: u64,
    name: String,
    tx: mpsc::UnboundedSender<Value>,
}

struct Run {
    id: String,
    user: Uuid,
    project: Uuid,
    /// The items of this turn, starting with the user's message.
    items: Vec<Value>,
    session: Option<String>,
    started: Instant,
    stopping: bool,
}

#[derive(Default)]
struct Hub {
    runners: HashMap<Uuid, Runner>,
    runs: HashMap<String, Run>,
    /// Panels following a project: (user, project) → streams.
    watchers: HashMap<(Uuid, Uuid), Vec<(u64, mpsc::UnboundedSender<Value>)>>,
    next: u64,
}

fn hub() -> std::sync::MutexGuard<'static, Hub> {
    static HUB: OnceLock<Mutex<Hub>> = OnceLock::new();
    HUB.get_or_init(|| Mutex::new(Hub::default())).lock().unwrap_or_else(|e| e.into_inner())
}

impl Hub {
    fn run_of(&self, user: Uuid, project: Uuid) -> Option<&Run> {
        self.runs.values().find(|r| r.user == user && r.project == project)
    }

    fn tell(&mut self, user: Uuid, project: Uuid, ev: &Value) {
        if let Some(ws) = self.watchers.get_mut(&(user, project)) {
            ws.retain(|(_, tx)| tx.send(ev.clone()).is_ok());
        }
    }

    fn tell_user(&mut self, user: Uuid, ev: &Value) {
        for ((u, _), ws) in self.watchers.iter_mut() {
            if *u == user {
                ws.retain(|(_, tx)| tx.send(ev.clone()).is_ok());
            }
        }
    }

    fn runner_info(&self, user: Uuid) -> Value {
        match self.runners.get(&user) {
            Some(r) => json!({ "connected": true, "name": r.name }),
            None => json!({ "connected": false, "name": null }),
        }
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// Apply one event from the runner to the items of a turn.
fn apply(items: &mut Vec<Value>, ev: &Value) {
    match ev["type"].as_str() {
        Some(kind @ ("text" | "thinking")) => {
            let delta = ev["text"].as_str().unwrap_or("");
            if delta.is_empty() {
                return;
            }
            if let Some(last) = items.last_mut().filter(|l| l["kind"] == kind) {
                let joined = format!("{}{delta}", last["text"].as_str().unwrap_or(""));
                last["text"] = Value::String(joined);
            } else {
                items.push(json!({ "kind": kind, "text": delta }));
            }
        }
        Some("break") => {
            // A new text block: the next text starts a new item.
            if items.last().is_some_and(|l| l["kind"] == "text") {
                items.push(json!({ "kind": "sep" }));
            }
        }
        Some("tool") => {
            let name = ev["name"].as_str().unwrap_or("tool");
            items.push(json!({ "kind": "tool", "id": ev["id"], "name": name.strip_prefix("mcp__thotex__").unwrap_or(name), "input": ev["input"] }));
        }
        Some("tool_result") => {
            let id = &ev["id"];
            if let Some(t) = items.iter_mut().rev().find(|t| t["kind"] == "tool" && &t["id"] == id) {
                t["result"] = json!({ "error": ev["error"].as_bool().unwrap_or(false), "text": truncate(ev["text"].as_str().unwrap_or(""), MAX_RESULT_CHARS) });
            }
        }
        _ => {}
    }
}

/// The turn as it is stored: separators dropped, unfinished tools marked.
fn settle(items: Vec<Value>, error: Option<&str>) -> Vec<Value> {
    let mut out: Vec<Value> = items.into_iter().filter(|i| i["kind"] != "sep").collect();
    for t in out.iter_mut().filter(|t| t["kind"] == "tool" && t.get("result").is_none()) {
        t["result"] = json!({ "error": true, "text": "not finished" });
    }
    if let Some(e) = error {
        out.push(json!({ "kind": "error", "text": e }));
    }
    out
}

/// End a run: store the turn, tell the panels.
async fn finish(state: &AppState, run_id: &str, error: Option<String>) {
    let run = {
        let mut h = hub();
        let Some(run) = h.runs.remove(run_id) else { return };
        let error = error.or_else(|| run.stopping.then(|| "Stopped".to_string()));
        let items = settle(run.items, error.as_deref());
        h.tell(run.user, run.project, &json!({ "type": "done", "items": items }));
        (run.user, run.project, run.session, items)
    };
    let (user, project, session, items) = run;
    if let Err(e) = append_history(state, user, project, session.as_deref(), &items).await {
        eprintln!("agent: cannot save the conversation ({})", e.code());
    }
}

async fn history(state: &AppState, user: Uuid, project: Uuid) -> Result<(Vec<Value>, Option<String>), ApiError> {
    let row: Option<(String, Option<String>)> = sqlx::query_as("SELECT messages, session_id FROM agent_chats WHERE project_id = $1 AND user_id = $2")
        .bind(project)
        .bind(user)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(match row {
        Some((m, s)) => (serde_json::from_str(&m).unwrap_or_default(), s),
        None => (Vec::new(), None),
    })
}

async fn append_history(state: &AppState, user: Uuid, project: Uuid, session: Option<&str>, items: &[Value]) -> Result<(), ApiError> {
    let (mut all, old_session) = history(state, user, project).await?;
    all.extend(items.iter().cloned());
    if all.len() > MAX_ITEMS {
        all.drain(..all.len() - MAX_ITEMS);
    }
    let session = session.map(str::to_string).or(old_session);
    sqlx::query(
        "INSERT INTO agent_chats (project_id, user_id, session_id, messages, updated_at) VALUES ($1, $2, $3, $4, now())
         ON CONFLICT (project_id, user_id) DO UPDATE SET session_id = EXCLUDED.session_id, messages = EXCLUDED.messages, updated_at = now()",
    )
    .bind(project)
    .bind(user)
    .bind(session)
    .bind(Value::Array(all).to_string())
    .execute(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    Ok(())
}

fn sse<S>(body: S, every: u64) -> Response
where
    S: Stream<Item = Result<Event, Infallible>> + Send + 'static,
{
    let mut resp = Sse::new(body).keep_alive(KeepAlive::new().interval(Duration::from_secs(every))).into_response();
    // Proxies must pass events through at once.
    resp.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp
}

// ---- runner side (personal token) ----

async fn script() -> Response {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], RUNNER_SCRIPT).into_response()
}

async fn token_user(state: &AppState, headers: &HeaderMap) -> Result<Uuid, ApiError> {
    crate::mcp::user_from(state, headers).await.ok_or_else(ApiError::unauthorized)
}

#[derive(Deserialize)]
struct RunnerQuery {
    #[serde(default)]
    name: Option<String>,
}

/// Removes the runner when its stream ends; its runs end unless it comes back.
struct RunnerGuard {
    state: AppState,
    user: Uuid,
    conn: u64,
}

impl Drop for RunnerGuard {
    fn drop(&mut self) {
        let (user, conn) = (self.user, self.conn);
        let gone = {
            let mut h = hub();
            let gone = h.runners.get(&user).is_some_and(|r| r.conn == conn);
            if gone {
                h.runners.remove(&user);
                let info = h.runner_info(user);
                h.tell_user(user, &json!({ "type": "runner", "runner": info }));
            }
            gone
        };
        if gone {
            let state = self.state.clone();
            tokio::spawn(async move {
                tokio::time::sleep(RUNNER_GRACE).await;
                let orphans: Vec<String> = {
                    let h = hub();
                    if h.runners.contains_key(&user) {
                        return;
                    }
                    h.runs.values().filter(|r| r.user == user).map(|r| r.id.clone()).collect()
                };
                for id in orphans {
                    finish(&state, &id, Some("Claude Code disconnected".into())).await;
                }
            });
        }
    }
}

async fn runner_stream(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<RunnerQuery>) -> Result<Response, ApiError> {
    let user = token_user(&state, &headers).await?;
    let name: String = q.name.unwrap_or_default().trim().chars().filter(|c| !c.is_control()).take(60).collect();
    let name = if name.is_empty() { "computer".to_string() } else { name };
    let (tx, rx) = mpsc::unbounded_channel::<Value>();
    let conn = {
        let mut h = hub();
        h.next += 1;
        let conn = h.next;
        // The newest runner wins; the old stream ends.
        h.runners.insert(user, Runner { conn, name: name.clone(), tx: tx.clone() });
        let info = h.runner_info(user);
        h.tell_user(user, &json!({ "type": "runner", "runner": info }));
        // Runs it may still be working on (a reconnect).
        let active: Vec<&String> = h.runs.values().filter(|r| r.user == user).map(|r| &r.id).collect();
        let _ = tx.send(json!({ "type": "hello", "active": active }));
        conn
    };
    let guard = RunnerGuard { state, user, conn };
    let body = stream::unfold((rx, guard), |(mut rx, g)| async move {
        let v = rx.recv().await?;
        Some((Ok::<_, Infallible>(Event::default().data(v.to_string())), (rx, g)))
    });
    Ok(sse(body, 15))
}

#[derive(Deserialize)]
struct RunnerEvents {
    run: String,
    events: Vec<Value>,
}

async fn runner_events(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<RunnerEvents>) -> Result<Json<Value>, ApiError> {
    let user = token_user(&state, &headers).await?;
    let mut done: Option<Option<String>> = None;
    let stopping = {
        let mut h = hub();
        let Some(run) = h.runs.get_mut(&body.run).filter(|r| r.user == user) else {
            return Err(ApiError::not_found("run"));
        };
        let project = run.project;
        let mut out = Vec::new();
        for ev in body.events.iter().take(500) {
            match ev["type"].as_str() {
                Some("session") => run.session = ev["id"].as_str().map(|s| s.chars().take(100).collect()),
                Some("done") => done = Some(ev["error"].as_str().map(|e| truncate(e, 2000))),
                Some("text" | "thinking" | "break" | "tool" | "tool_result") => {
                    apply(&mut run.items, ev);
                    out.push(ev.clone());
                }
                _ => {}
            }
        }
        let stopping = run.stopping;
        for ev in out {
            h.tell(user, project, &ev);
        }
        stopping
    };
    if let Some(error) = done {
        finish(&state, &body.run, error).await;
    }
    Ok(Json(json!({ "data": { "ok": true, "stop": stopping } })))
}

// ---- editor side (session) ----

async fn status(auth: AuthUser) -> Json<Value> {
    Json(json!({ "data": { "runner": hub().runner_info(auth.user_id) } }))
}

async fn load(State(state): State<AppState>, auth: AuthUser, Path(project): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project).await?;
    let (items, session) = history(&state, auth.user_id, project).await?;
    let h = hub();
    Ok(Json(json!({ "data": {
        "items": items,
        "resumable": session.is_some(),
        "running": h.run_of(auth.user_id, project).is_some(),
        "runner": h.runner_info(auth.user_id),
        "models": MODELS,
    } })))
}

async fn clear(State(state): State<AppState>, auth: AuthUser, Path(project): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project).await?;
    if hub().run_of(auth.user_id, project).is_some() {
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
    #[serde(default)]
    model: Option<String>,
    /// What the editor shows: open file and selection.
    #[serde(default)]
    context: Value,
}

/// The editor's state, put before the user's words.
fn context_text(ctx: &Value) -> String {
    let mut out = String::from("<editor_context>\n");
    if let Some(path) = ctx["path"].as_str() {
        out.push_str(&format!("Open file: {path}\n"));
        let sel = &ctx["selection"];
        let (sl, el) = (sel["start"]["line"].as_u64().unwrap_or(0), sel["end"]["line"].as_u64().unwrap_or(0));
        let text = sel["text"].as_str().unwrap_or("");
        if text.is_empty() {
            if sl > 0 {
                out.push_str(&format!("Cursor: line {sl}\n"));
            }
        } else {
            out.push_str(&format!("Selection: lines {sl}-{el}\n<selection>\n{}\n</selection>\n", truncate(text, MAX_SELECTION_CHARS)));
        }
    } else {
        out.push_str("Open file: none\n");
    }
    out.push_str("</editor_context>");
    out
}

/// The short label of the context shown on the user's message.
fn context_chip(ctx: &Value) -> Option<String> {
    let path = ctx["path"].as_str()?;
    let sel = &ctx["selection"];
    if sel["text"].as_str().is_some_and(|t| !t.is_empty()) {
        let (sl, el) = (sel["start"]["line"].as_u64().unwrap_or(0), sel["end"]["line"].as_u64().unwrap_or(0));
        return Some(if el > sl { format!("{path}:{sl}–{el}") } else { format!("{path}:{sl}") });
    }
    Some(path.to_string())
}

fn system_prompt(project: Uuid, name: &str, root: &str) -> String {
    format!(
        "You are Claude Code working inside ThoTeX, a collaborative LaTeX editor, through its MCP server `thotex`. \
The user talks to you from the Claude panel next to their ThoTeX editor, often on a phone.\n\
Project: \"{name}\" (project_id {project}), main document {root}. Work only through the thotex tools and pass project_id {project} to them.\n\
Each message starts with an <editor_context> block: the file open in the editor and the selected lines. \"This\", \"here\" and \"the selection\" mean that.\n\
Read a file before editing it and prefer edit_file for small changes. Every edit is shown to the user as a diff to accept or reject; when they reject one, follow their feedback. \
Compile when it helps to check a change; the editor shows the new PDF. Refer to places as path:line (e.g. chapters/intro.tex:12).\n\
Keep replies short and reply in the language the user writes in. Never try to read files outside the project, or files of the server through LaTeX."
    )
}

async fn send(State(state): State<AppState>, auth: AuthUser, Path(project): Path<Uuid>, Json(body): Json<SendBody>) -> Result<Json<Value>, ApiError> {
    let user = auth.user_id;
    require_read(&state, user, project).await?;
    let text = body.text.trim().to_string();
    if text.is_empty() || text.chars().count() > MAX_MESSAGE_CHARS {
        return Err(ApiError::bad_request("INVALID_MESSAGE", format!("a message has 1 to {MAX_MESSAGE_CHARS} characters")));
    }
    let model = body.model.filter(|m| MODELS.contains(&m.as_str()));
    let (name, root): (String, Option<String>) = sqlx::query_as("SELECT name, root_file FROM projects WHERE id = $1")
        .bind(project)
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let root = root.unwrap_or_else(|| "main.tex".to_string());
    let (_, session) = history(&state, user, project).await?;
    let prompt = format!("{}\n\n{text}", context_text(&body.context));
    let run_id = Uuid::new_v4().simple().to_string();
    let user_item = json!({ "kind": "user", "text": text, "ctx": context_chip(&body.context) });
    {
        let mut h = hub();
        if h.run_of(user, project).is_some() {
            return Err(ApiError::conflict("AGENT_BUSY", "Claude is still working on this project"));
        }
        let Some(runner) = h.runners.get(&user) else {
            return Err(ApiError::conflict("NO_RUNNER", "Claude Code is not connected"));
        };
        let job = json!({
            "type": "run", "run": run_id, "project_id": project, "prompt": prompt,
            "system": system_prompt(project, &name, &root), "session": session, "model": model,
        });
        if runner.tx.send(job).is_err() {
            return Err(ApiError::conflict("NO_RUNNER", "Claude Code is not connected"));
        }
        h.runs.insert(
            run_id.clone(),
            Run { id: run_id.clone(), user, project, items: vec![user_item.clone()], session: None, started: Instant::now(), stopping: false },
        );
        h.tell(user, project, &json!({ "type": "turn", "items": [user_item] }));
    }
    // A run that never ends (a stuck computer) is stopped.
    let (st, id) = (state.clone(), run_id.clone());
    tokio::spawn(async move {
        tokio::time::sleep(MAX_RUN).await;
        let alive = hub().runs.get(&id).is_some_and(|r| r.started.elapsed() >= MAX_RUN);
        if alive {
            stop_run(&id);
            tokio::time::sleep(Duration::from_secs(10)).await;
            finish(&st, &id, Some("Stopped after an hour".into())).await;
        }
    });
    Ok(Json(json!({ "data": { "run": run_id } })))
}

/// Ask the runner to stop a run and take its diffs off the screen.
fn stop_run(run_id: &str) -> bool {
    let (user, project, sent) = {
        let mut h = hub();
        let Some(run) = h.runs.get_mut(run_id) else { return false };
        run.stopping = true;
        let (user, project) = (run.user, run.project);
        let sent = h.runners.get(&user).is_some_and(|r| r.tx.send(json!({ "type": "stop", "run": run_id })).is_ok());
        (user, project, sent)
    };
    crate::ide::close_reviews(user, project);
    sent
}

async fn stop(State(state): State<AppState>, auth: AuthUser, Path(project): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project).await?;
    let Some(id) = hub().run_of(auth.user_id, project).map(|r| r.id.clone()) else {
        return Ok(Json(json!({ "data": { "ok": true } })));
    };
    if !stop_run(&id) {
        // No runner to tell: end it here.
        finish(&state, &id, None).await;
    } else {
        // The runner reports `done`; end it anyway if it does not.
        let st = state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(15)).await;
            finish(&st, &id, None).await;
        });
    }
    Ok(Json(json!({ "data": { "ok": true } })))
}

/// Removes a panel's stream from the watchers.
struct WatchGuard {
    key: (Uuid, Uuid),
    id: u64,
}

impl Drop for WatchGuard {
    fn drop(&mut self) {
        let mut h = hub();
        if let Some(ws) = h.watchers.get_mut(&self.key) {
            ws.retain(|(i, _)| *i != self.id);
            if ws.is_empty() {
                h.watchers.remove(&self.key);
            }
        }
    }
}

async fn watch(State(state): State<AppState>, auth: AuthUser, Path(project): Path<Uuid>) -> Result<Response, ApiError> {
    let user = auth.user_id;
    require_read(&state, user, project).await?;
    let (tx, rx) = mpsc::unbounded_channel::<Value>();
    let id = {
        let mut h = hub();
        h.next += 1;
        let id = h.next;
        let run = h.run_of(user, project);
        let hello = json!({
            "type": "hello",
            "running": run.is_some(),
            "items": run.map(|r| r.items.clone()).unwrap_or_default(),
            "runner": h.runner_info(user),
        });
        let _ = tx.send(hello);
        h.watchers.entry((user, project)).or_default().push((id, tx));
        id
    };
    let guard = WatchGuard { key: (user, project), id };
    let body = stream::unfold((rx, guard), |(mut rx, g)| async move {
        let v = rx.recv().await?;
        Some((Ok::<_, Infallible>(Event::default().data(v.to_string())), (rx, g)))
    });
    Ok(sse(body, 15))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_build_the_turn() {
        let mut items = vec![json!({ "kind": "user", "text": "hi" })];
        for ev in [
            json!({ "type": "thinking", "text": "Let me " }),
            json!({ "type": "thinking", "text": "look." }),
            json!({ "type": "text", "text": "Reading " }),
            json!({ "type": "text", "text": "it." }),
            json!({ "type": "tool", "id": "t1", "name": "mcp__thotex__read_file", "input": { "path": "main.tex" } }),
            json!({ "type": "tool_result", "id": "t1", "error": false, "text": "1\\documentclass" }),
            json!({ "type": "text", "text": "Done." }),
            json!({ "type": "break" }),
            json!({ "type": "text", "text": "Next." }),
            json!({ "type": "tool", "id": "t2", "name": "mcp__thotex__compile", "input": {} }),
        ] {
            apply(&mut items, &ev);
        }
        let out = settle(items, Some("Stopped"));
        let kinds: Vec<&str> = out.iter().map(|i| i["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["user", "thinking", "text", "tool", "text", "text", "tool", "error"]);
        assert_eq!(out[1]["text"], "Let me look.");
        assert_eq!(out[2]["text"], "Reading it.");
        assert_eq!(out[3]["name"], "read_file");
        assert_eq!(out[3]["result"]["error"], false);
        assert_eq!(out[6]["result"]["error"], true);
    }

    #[test]
    fn context_block_and_chip() {
        let ctx = json!({ "path": "ch/a.tex", "selection": { "text": "x\ny", "start": { "line": 3, "col": 1 }, "end": { "line": 4, "col": 2 } } });
        let t = context_text(&ctx);
        assert!(t.contains("Open file: ch/a.tex\nSelection: lines 3-4\n<selection>\nx\ny\n</selection>"));
        assert_eq!(context_chip(&ctx).as_deref(), Some("ch/a.tex:3–4"));
        let cur = json!({ "path": "a.tex", "selection": { "text": "", "start": { "line": 7 }, "end": { "line": 7 } } });
        assert!(context_text(&cur).contains("Cursor: line 7"));
        assert_eq!(context_chip(&cur).as_deref(), Some("a.tex"));
        assert!(context_text(&json!({})).contains("Open file: none"));
        assert_eq!(context_chip(&json!({})), None);
    }
}
