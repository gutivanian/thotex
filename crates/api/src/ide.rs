//! IDE bridge: Claude Code (or any MCP client) on the user's computer works
//! with the ThoTeX editor the user has open, the way an IDE extension does.
//!
//! The editor tab opens an event stream (`GET /ide/events`) and reports its
//! state (`POST /ide/state`): project, file, selection, open files, unsaved
//! files, compile errors and whether edits need review. The MCP tools read
//! that state (`get_selection`, `get_editor_state`) and send commands to the
//! tab: open a file, or show an edit as a diff and wait for Accept / Reject
//! (`POST /ide/review/{id}`). Everything lives in memory: a tab exists while
//! its stream is open, and the user's most recently focused tab is "the"
//! editor.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::{
    extract::{Path, Query},
    http::{header, HeaderValue},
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
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use crate::{auth::AuthUser, error::ApiError, AppState};

/// How long an edit waits for Accept / Reject in the editor.
pub const REVIEW_TIMEOUT: Duration = Duration::from_secs(300);
/// A client that called the MCP endpoint this recently counts as connected.
const CONNECTED_FOR: Duration = Duration::from_secs(600);
const MAX_TABS_PER_USER: usize = 20;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/ide/events", get(events))
        .route("/ide/state", post(report))
        .route("/ide/review/{id}", post(decide))
        .route("/ide/status", get(status))
}

// ---- in-memory hub ----

struct Tab {
    conn: u64,
    tx: mpsc::UnboundedSender<Value>,
    state: Value,
    focused_at: Instant,
}

#[derive(Default)]
struct UserIde {
    tabs: HashMap<String, Tab>,
    /// MCP client name and when it last called.
    client: Option<(String, Instant)>,
}

pub struct Decision {
    pub accept: bool,
    pub feedback: Option<String>,
}

struct Pending {
    user: Uuid,
    project: Uuid,
    /// The tab showing the diff: closing it ends the wait.
    tab: String,
    tx: oneshot::Sender<Decision>,
}

#[derive(Default)]
struct Hub {
    users: HashMap<Uuid, UserIde>,
    reviews: HashMap<String, Pending>,
    next_conn: u64,
}

fn hub() -> std::sync::MutexGuard<'static, Hub> {
    static HUB: OnceLock<Mutex<Hub>> = OnceLock::new();
    HUB.get_or_init(|| Mutex::new(Hub::default())).lock().unwrap_or_else(|e| e.into_inner())
}

/// An MCP call from `client` (its `clientInfo.name` when known).
pub fn touch_client(user: Uuid, client: Option<&str>) {
    let mut h = hub();
    let u = h.users.entry(user).or_default();
    let name = client
        .map(str::to_string)
        .or_else(|| u.client.as_ref().map(|(n, _)| n.clone()))
        .unwrap_or_else(|| "MCP client".to_string());
    u.client = Some((name, Instant::now()));
}

/// The state reported by the user's most recently focused editor tab.
pub fn active_state(user: Uuid) -> Option<Value> {
    let h = hub();
    let u = h.users.get(&user)?;
    u.tabs
        .values()
        .filter(|t| !t.state.is_null())
        .max_by_key(|t| t.focused_at)
        .map(|t| t.state.clone())
}

/// Send a command to the user's active tab on `project` (any project when
/// None). Returns false when no such tab is open.
pub fn send(user: Uuid, project: Option<Uuid>, event: Value) -> bool {
    send_to(&hub(), user, project, event).is_some()
}

/// The tab that got the event.
fn send_to(h: &Hub, user: Uuid, project: Option<Uuid>, event: Value) -> Option<String> {
    let u = h.users.get(&user)?;
    let want = project.map(|p| p.to_string());
    let (key, tab) = u
        .tabs
        .iter()
        .filter(|(_, t)| !t.state.is_null())
        .filter(|(_, t)| want.as_deref().map_or(true, |p| t.state["project_id"].as_str() == Some(p)))
        .max_by_key(|(_, t)| t.focused_at)?;
    tab.tx.send(event).ok().map(|()| key.clone())
}

/// Whether edits to `project` should be reviewed in an open editor tab.
pub fn reviews_edits(user: Uuid, project: Uuid) -> bool {
    let h = hub();
    let Some(u) = h.users.get(&user) else { return false };
    let p = project.to_string();
    u.tabs
        .values()
        .filter(|t| t.state["project_id"].as_str() == Some(p.as_str()))
        .max_by_key(|t| t.focused_at)
        .is_some_and(|t| t.state["review_edits"].as_bool().unwrap_or(true))
}

/// Show an edit as a diff in the user's editor and wait for the decision.
/// Err with a message for the model when nobody decides.
pub async fn review(user: Uuid, project: Uuid, path: &str, old: &str, new: &str, summary: &str) -> Result<Decision, String> {
    let id = Uuid::new_v4().simple().to_string();
    let (tx, rx) = oneshot::channel();
    let event = json!({ "type": "review", "id": id, "path": path, "old": old, "new": new, "summary": summary });
    {
        let mut h = hub();
        let Some(tab) = send_to(&h, user, Some(project), event) else {
            return Err("the ThoTeX editor for this project is not open".into());
        };
        h.reviews.insert(id.clone(), Pending { user, project, tab, tx });
    }
    let out = match tokio::time::timeout(REVIEW_TIMEOUT, rx).await {
        Ok(Ok(d)) => Ok(d),
        Ok(Err(_)) => Err("the ThoTeX editor was closed before a decision; the edit was not applied".into()),
        Err(_) => Err("no decision in ThoTeX within 5 minutes; the edit was not applied".into()),
    };
    if hub().reviews.remove(&id).is_some() {
        // Timed out: take the diff off the user's screen.
        send(user, Some(project), json!({ "type": "review_closed", "id": id }));
    }
    out
}

/// Take the user's undecided diffs on `project` off the screen; their edits
/// are not applied (a stopped Claude run).
pub fn close_reviews(user: Uuid, project: Uuid) {
    let ids: Vec<String> = {
        let mut h = hub();
        let ids: Vec<String> = h.reviews.iter().filter(|(_, p)| p.user == user && p.project == project).map(|(k, _)| k.clone()).collect();
        for id in &ids {
            h.reviews.remove(id);
        }
        ids
    };
    for id in ids {
        send(user, Some(project), json!({ "type": "review_closed", "id": id }));
    }
}

// ---- editor endpoints ----

#[derive(Deserialize)]
struct TabQuery {
    tab: String,
}

fn valid_tab(tab: &str) -> Result<(), ApiError> {
    if (8..=64).contains(&tab.len()) && tab.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        Ok(())
    } else {
        Err(ApiError::bad_request("INVALID_TAB", "invalid tab id"))
    }
}

/// Removes the tab when its stream ends.
struct TabGuard {
    user: Uuid,
    tab: String,
    conn: u64,
}

impl Drop for TabGuard {
    fn drop(&mut self) {
        let mut h = hub();
        let closed = h
            .users
            .get_mut(&self.user)
            .is_some_and(|u| u.tabs.get(&self.tab).is_some_and(|t| t.conn == self.conn) && u.tabs.remove(&self.tab).is_some());
        if closed {
            // Diffs on this tab can no longer be decided: dropping the
            // senders ends the waits.
            let (user, tab) = (self.user, &self.tab);
            h.reviews.retain(|_, p| !(p.user == user && &p.tab == tab));
        }
    }
}

async fn events(auth: AuthUser, Query(q): Query<TabQuery>) -> Result<Response, ApiError> {
    valid_tab(&q.tab)?;
    let (tx, rx) = mpsc::unbounded_channel::<Value>();
    let conn = {
        let mut h = hub();
        h.next_conn += 1;
        let conn = h.next_conn;
        let u = h.users.entry(auth.user_id).or_default();
        if !u.tabs.contains_key(&q.tab) && u.tabs.len() >= MAX_TABS_PER_USER {
            // Drop the stalest tab rather than refuse a new one.
            if let Some(old) = u.tabs.iter().min_by_key(|(_, t)| t.focused_at).map(|(k, _)| k.clone()) {
                u.tabs.remove(&old);
            }
        }
        let state = u.tabs.remove(&q.tab).map(|t| t.state).unwrap_or(Value::Null);
        u.tabs.insert(q.tab.clone(), Tab { conn, tx: tx.clone(), state, focused_at: Instant::now() });
        conn
    };
    let _ = tx.send(json!({ "type": "hello" }));
    let guard = TabGuard { user: auth.user_id, tab: q.tab, conn };
    let body: std::pin::Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>> = Box::pin(stream::unfold((rx, guard), |(mut rx, g)| async move {
        let v = rx.recv().await?;
        Some((Ok(Event::default().data(v.to_string())), (rx, g)))
    }));
    let mut resp = Sse::new(body).keep_alive(KeepAlive::new().interval(Duration::from_secs(20))).into_response();
    // Proxies must pass events through at once.
    resp.headers_mut().insert("x-accel-buffering", HeaderValue::from_static("no"));
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    Ok(resp)
}

#[derive(Deserialize)]
struct Report {
    tab: String,
    /// The user is working in this tab now.
    #[serde(default)]
    focused: bool,
    state: Value,
}

const MAX_STATE_BYTES: usize = 256 * 1024;

async fn report(auth: AuthUser, Json(body): Json<Report>) -> Result<Json<Value>, ApiError> {
    valid_tab(&body.tab)?;
    if !body.state.is_object() || body.state.to_string().len() > MAX_STATE_BYTES {
        return Err(ApiError::bad_request("INVALID_STATE", "state must be an object under 256 KiB"));
    }
    if body.state["project_id"].as_str().and_then(|p| p.parse::<Uuid>().ok()).is_none() {
        return Err(ApiError::bad_request("INVALID_STATE", "state.project_id is required"));
    }
    let mut h = hub();
    let Some(tab) = h.users.get_mut(&auth.user_id).and_then(|u| u.tabs.get_mut(&body.tab)) else {
        // The stream is not open (yet, or any more): the editor reconnects.
        return Err(ApiError::not_found("tab"));
    };
    tab.state = body.state;
    if body.focused {
        tab.focused_at = Instant::now();
    }
    Ok(Json(json!({ "data": { "ok": true } })))
}

#[derive(Deserialize)]
struct DecideBody {
    accept: bool,
    #[serde(default)]
    feedback: Option<String>,
}

async fn decide(auth: AuthUser, Path(id): Path<String>, Json(body): Json<DecideBody>) -> Result<Json<Value>, ApiError> {
    let pending = {
        let mut h = hub();
        match h.reviews.get(&id) {
            Some(p) if p.user == auth.user_id => h.reviews.remove(&id),
            _ => None,
        }
    };
    let Some(p) = pending else {
        return Err(ApiError::not_found("review"));
    };
    let feedback = body.feedback.map(|f| f.chars().take(2000).collect::<String>()).filter(|f| !f.trim().is_empty());
    let _ = p.tx.send(Decision { accept: body.accept, feedback });
    Ok(Json(json!({ "data": { "ok": true } })))
}

async fn status(auth: AuthUser) -> Json<Value> {
    let h = hub();
    let u = h.users.get(&auth.user_id);
    let client = u.and_then(|u| u.client.as_ref()).filter(|(_, at)| at.elapsed() < CONNECTED_FOR);
    Json(json!({ "data": {
        "connected": client.is_some(),
        "client": client.map(|(n, _)| n.clone()),
        "seconds_ago": client.map(|(_, at)| at.elapsed().as_secs()),
        "tabs": u.map_or(0, |u| u.tabs.len()),
    } }))
}
