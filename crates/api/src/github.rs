//! GitHub sync: link a project to a repository branch, push the project as
//! a commit, pull commits back with a three-way merge, import a repository
//! as a new project, and create a repository.
//!
//! The caller's GitHub token is sent by the browser in the `X-GitHub-Token`
//! header with each request. It is used for that request only and never
//! stored or logged. The browser gets it by signing in with GitHub (OAuth
//! app: THOTEX_GITHUB_CLIENT_ID / THOTEX_GITHUB_CLIENT_SECRET) or from a
//! personal access token pasted by the user.
//!
//! Sync state: `github_links.base_commit` is the last commit both sides agree
//! on and `github_base_files` the git blob SHA of each file in it. A file's
//! local change is detected by computing its blob SHA (git's
//! `sha1("blob <len>\0" + bytes)`), so no copies are kept.
//! - Push: refused while GitHub has commits we have not pulled; otherwise
//!   one commit with the changed, added and deleted files.
//! - Pull: per file, a side that did not change takes the other side's
//!   version; when both changed, text is merged line by line and clashing
//!   lines get git conflict markers (`<<<<<<< ThoTeX` / `>>>>>>> GitHub`).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use uuid::Uuid;

use crate::{
    access::{require_owner, require_read, require_write, set_actor},
    archive::{self, Stored},
    auth::AuthUser,
    error::ApiError,
    files::{mime_for, write_file},
    AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/github/repos", get(list_repos))
        .route("/github/oauth/status", get(oauth_status))
        .route("/github/oauth/authorize", get(oauth_authorize))
        .route("/github/oauth/callback", get(oauth_callback))
        .route("/github/oauth/refresh", post(oauth_refresh))
        .route("/github/app/manifest", post(app_manifest))
        .route("/github/app/created", get(app_created))
        .route("/github/app/installed", get(app_installed))
        .route("/projects/import/github", post(import_repo))
        .route(
            "/projects/{id}/github",
            get(status).post(link).delete(unlink),
        )
        .route("/projects/{id}/github/push", post(push))
        .route("/projects/{id}/github/commits", get(commits))
        .route("/projects/{id}/github/commits/{sha}", get(commit_files))
        .route("/projects/{id}/github/pull", post(pull))
        .route("/projects/{id}/github/branches", get(branches))
        .route("/projects/{id}/github/switch", post(switch_branch))
        .route("/projects/{id}/github/restore", post(restore_commit))
}

// ---- Sign in with GitHub (GitHub App, or an OAuth app) ----
//
// The app comes from the environment (THOTEX_GITHUB_CLIENT_ID / _SECRET,
// optional THOTEX_GITHUB_APP_SLUG) or, more simply, from "Set up GitHub" in
// the UI: GitHub's manifest flow creates a GitHub App and hands its
// credentials back, stored in `app_settings`. Users then "Continue with
// GitHub" (OAuth authorize) and pick repositories by installing the app,
// like Vercel. Tokens live in the user's browser only.

#[derive(Clone)]
struct OauthConfig {
    id: String,
    secret: String,
    /// GitHub App slug (for the install link); None for an OAuth app.
    slug: Option<String>,
    public_url: String,
}

impl OauthConfig {
    fn install_url(&self) -> Option<String> {
        self.slug.as_ref().map(|s| format!("https://github.com/apps/{s}/installations/new"))
    }
}

fn env_nonempty(k: &str) -> Option<String> {
    std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn public_url() -> Option<String> {
    env_nonempty("THOTEX_PUBLIC_URL").map(|u| u.trim_end_matches('/').to_string())
}

/// The database copy, re-read at most once a minute once it exists.
fn app_cache() -> &'static Mutex<Option<(std::time::Instant, Option<(String, String, String)>)>> {
    static C: OnceLock<Mutex<Option<(std::time::Instant, Option<(String, String, String)>)>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

async fn oauth_config(state: &AppState) -> Option<OauthConfig> {
    let public_url = public_url()?;
    if let (Some(id), Some(secret)) = (env_nonempty("THOTEX_GITHUB_CLIENT_ID"), env_nonempty("THOTEX_GITHUB_CLIENT_SECRET")) {
        return Some(OauthConfig { id, secret, slug: env_nonempty("THOTEX_GITHUB_APP_SLUG"), public_url });
    }
    let cached = {
        let c = app_cache().lock().unwrap_or_else(|e| e.into_inner());
        c.as_ref().filter(|(t, _)| t.elapsed() < std::time::Duration::from_secs(60)).map(|(_, v)| v.clone())
    };
    let app = match cached {
        Some(v) => v,
        None => {
            let row: Option<(Value,)> = sqlx::query_as("SELECT value FROM app_settings WHERE key = 'github_app'")
                .fetch_optional(&state.pool)
                .await
                .ok()
                .flatten();
            let v = row.and_then(|(v,)| {
                Some((v["client_id"].as_str()?.to_string(), v["client_secret"].as_str()?.to_string(), v["slug"].as_str()?.to_string()))
            });
            // Only a found app is cached: setup elsewhere shows up at once.
            if v.is_some() {
                *app_cache().lock().unwrap_or_else(|e| e.into_inner()) = Some((std::time::Instant::now(), v.clone()));
            }
            v
        }
    };
    let (id, secret, slug) = app?;
    Some(OauthConfig { id, secret, slug: Some(slug), public_url })
}

fn oauth_redirect(cfg: &OauthConfig) -> String {
    format!("{}/api/v1/github/oauth/callback", cfg.public_url)
}

/// OAuth / manifest `state` values issued in the last 10 minutes.
fn oauth_states() -> &'static Mutex<HashMap<String, std::time::Instant>> {
    static S: OnceLock<Mutex<HashMap<String, std::time::Instant>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

const OAUTH_STATE_TTL: std::time::Duration = std::time::Duration::from_secs(600);

fn new_state() -> String {
    let mut raw = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut raw);
    let state = hex::encode(raw);
    let mut map = oauth_states().lock().unwrap_or_else(|e| e.into_inner());
    map.retain(|_, t| t.elapsed() < OAUTH_STATE_TTL);
    map.insert(state.clone(), std::time::Instant::now());
    state
}

fn take_state(state: Option<&str>) -> bool {
    state.is_some_and(|s| {
        let mut map = oauth_states().lock().unwrap_or_else(|e| e.into_inner());
        map.remove(s).is_some_and(|t| t.elapsed() < OAUTH_STATE_TTL)
    })
}

/// Who may create the server's GitHub App: THOTEX_ADMIN_EMAILS, or else the
/// first real account on the server (test-domain accounts skipped).
async fn is_admin(state: &AppState, user_id: Uuid) -> bool {
    if let Some(list) = env_nonempty("THOTEX_ADMIN_EMAILS") {
        let email: Option<(String,)> = sqlx::query_as("SELECT email FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
        return email.is_some_and(|(e,)| list.split(',').any(|a| a.trim().eq_ignore_ascii_case(&e)));
    }
    // Accounts on reserved test domains (RFC 2606 / 6761) are not people.
    let first: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM users WHERE email !~* '\\.(test|local|localhost|example|invalid)$' ORDER BY created_at, id LIMIT 1",
    )
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten();
    first.is_some_and(|(id,)| id == user_id)
}

async fn oauth_status(State(state): State<AppState>, auth: AuthUser) -> Json<Value> {
    let cfg = oauth_config(&state).await;
    let can_setup = cfg.is_none() && public_url().is_some() && is_admin(&state, auth.user_id).await;
    Json(json!({ "data": {
        "configured": cfg.is_some(),
        "install_url": cfg.as_ref().and_then(OauthConfig::install_url),
        "can_setup": can_setup,
    } }))
}

/// The GitHub sign-in URL for a popup. (`scope` applies to an OAuth app; a
/// GitHub App's access comes from its installation.)
async fn oauth_authorize(State(state): State<AppState>, _auth: AuthUser) -> Result<Json<Value>, ApiError> {
    let cfg = oauth_config(&state).await.ok_or_else(|| {
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "GITHUB_OAUTH_NOT_CONFIGURED", "Sign-in with GitHub is not configured on this server")
    })?;
    let url = format!(
        "https://github.com/login/oauth/authorize?client_id={}&redirect_uri={}&scope=repo&state={}&allow_signup=true",
        crate::cdn::percent_encode(&cfg.id),
        crate::cdn::percent_encode(&oauth_redirect(&cfg)),
        new_state(),
    );
    Ok(Json(json!({ "data": { "url": url } })))
}

#[derive(Deserialize)]
struct OauthCallback {
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    state: Option<String>,
}

fn js<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_else(|_| "null".into())
}

/// Tokens from GitHub's token endpoint: (access, refresh, expires_at ms).
fn token_set(v: &Value) -> Option<(String, Option<String>, Option<i64>)> {
    let access = v["access_token"].as_str()?.to_string();
    let refresh = v["refresh_token"].as_str().map(str::to_string);
    let expires = v["expires_in"].as_i64().map(|s| chrono::Utc::now().timestamp_millis() + s * 1000);
    Some((access, refresh, expires))
}

/// GitHub redirects the popup here. The tokens go to the page that opened
/// the popup and stay in that browser, like a pasted token.
async fn oauth_callback(State(state): State<AppState>, Query(q): Query<OauthCallback>) -> Response {
    let page = |tokens: Option<&(String, Option<String>, Option<i64>)>, login: Option<&str>, message: &str| {
        let (t, r, e) = match tokens {
            Some((t, r, e)) => (Some(t.as_str()), r.as_deref(), *e),
            None => (None, None, None),
        };
        Html(format!(
            "<!doctype html><meta charset=utf-8><title>GitHub</title><p id=m></p><script>\
             var t={},r={},e={},l={},m={};document.getElementById('m').textContent=m;\
             if(t){{try{{localStorage.setItem('thotex_github_token',t);localStorage.setItem('thotex_github_login',l||'');\
             if(r){{localStorage.setItem('thotex_github_refresh',r)}}else{{localStorage.removeItem('thotex_github_refresh')}}\
             if(e){{localStorage.setItem('thotex_github_expires',String(e))}}else{{localStorage.removeItem('thotex_github_expires')}}}}catch(x){{}}}}\
             if(window.opener){{window.opener.postMessage({{type:'thotex-github',ok:!!t}},location.origin);setTimeout(function(){{window.close()}},300)}}\
             else if(t){{var b='/projects';try{{b=sessionStorage.getItem('thotex_github_return')||b;sessionStorage.removeItem('thotex_github_return')}}catch(x){{}}location.replace(b)}}\
             </script>",
            js(&t),
            js(&r),
            js(&e),
            js(&login),
            js(&message)
        ))
        .into_response()
    };
    let Some(cfg) = oauth_config(&state).await else { return page(None, None, "Sign-in with GitHub is not configured.") };
    let valid = take_state(q.state.as_deref());
    let (Some(code), true) = (q.code.as_deref(), valid) else {
        return page(None, None, "GitHub sign-in failed. Close this window and try again.");
    };
    let resp = http()
        .post("https://github.com/login/oauth/access_token")
        .header("Accept", "application/json")
        .form(&[
            ("client_id", cfg.id.as_str()),
            ("client_secret", cfg.secret.as_str()),
            ("code", code),
            ("redirect_uri", oauth_redirect(&cfg).as_str()),
        ])
        .send()
        .await;
    let tokens = match resp {
        Ok(r) if r.status().is_success() => r.json::<Value>().await.ok().as_ref().and_then(token_set),
        _ => None,
    };
    let Some(tokens) = tokens else {
        return page(None, None, "GitHub refused the sign-in. Close this window and try again.");
    };
    // The account name, to show who is connected.
    let login = match http()
        .get(format!("{}/user", api_base()))
        .bearer_auth(&tokens.0)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r.json::<Value>().await.ok().and_then(|v| v["login"].as_str().map(str::to_string)),
        _ => None,
    };
    page(Some(&tokens), login.as_deref(), "Connected to GitHub. You can close this window.")
}

#[derive(Deserialize)]
struct RefreshBody {
    refresh_token: String,
}

/// A GitHub App's user token lasts 8 hours; the browser trades its refresh
/// token for a new pair here (the client secret stays on the server).
async fn oauth_refresh(State(state): State<AppState>, _auth: AuthUser, Json(body): Json<RefreshBody>) -> Result<Json<Value>, ApiError> {
    let cfg = oauth_config(&state).await.ok_or_else(|| {
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "GITHUB_OAUTH_NOT_CONFIGURED", "Sign-in with GitHub is not configured on this server")
    })?;
    if body.refresh_token.is_empty() || body.refresh_token.len() > 512 {
        return Err(ApiError::bad_request("INVALID_REFRESH_TOKEN", "invalid refresh token"));
    }
    let resp = http()
        .post("https://github.com/login/oauth/access_token")
        .header("Accept", "application/json")
        .form(&[
            ("client_id", cfg.id.as_str()),
            ("client_secret", cfg.secret.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", body.refresh_token.as_str()),
        ])
        .send()
        .await
        .map_err(|_| ApiError::new(StatusCode::FAILED_DEPENDENCY, "GITHUB_UNREACHABLE", "GitHub could not be reached"))?;
    let v: Value = resp.json().await.unwrap_or(Value::Null);
    let (token, refresh, expires) =
        token_set(&v).ok_or_else(|| ApiError::forbidden("GITHUB_AUTH_FAILED", "GitHub refused to renew the sign-in; connect again"))?;
    Ok(Json(json!({ "data": { "token": token, "refresh_token": refresh, "expires_at": expires } })))
}

/// "Set up GitHub": the manifest the browser posts to GitHub, which creates
/// a GitHub App for this server in one click.
async fn app_manifest(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, ApiError> {
    if oauth_config(&state).await.is_some() {
        return Err(ApiError::new(StatusCode::CONFLICT, "GITHUB_APP_EXISTS", "GitHub is already set up on this server"));
    }
    if !is_admin(&state, auth.user_id).await {
        return Err(ApiError::forbidden("NOT_ADMIN", "only the server's administrator can set up GitHub"));
    }
    let base = public_url().ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "PUBLIC_URL_MISSING", "THOTEX_PUBLIC_URL is not set"))?;
    let host = base.split("://").nth(1).unwrap_or(&base).split([':', '/']).next().unwrap_or("server");
    // GitHub App names are unique on GitHub and at most 34 characters; the
    // form lets the administrator change it.
    let name: String = format!("ThoTeX {host}").chars().take(34).collect();
    let manifest = json!({
        "name": name,
        "url": base,
        "hook_attributes": { "url": format!("{base}/api/v1/github/app/webhook"), "active": false },
        "redirect_url": format!("{base}/api/v1/github/app/created"),
        "callback_urls": [format!("{base}/api/v1/github/oauth/callback")],
        "setup_url": format!("{base}/api/v1/github/app/installed"),
        "setup_on_update": true,
        "public": true,
        "request_oauth_on_install": false,
        "default_permissions": { "contents": "write", "metadata": "read", "administration": "write" },
        "default_events": [],
    });
    Ok(Json(json!({ "data": {
        "action": format!("https://github.com/settings/apps/new?state={}", new_state()),
        "manifest": manifest.to_string(),
    } })))
}

/// GitHub sends the administrator back here after creating the app; the
/// code is traded for the app's credentials, then the app is installed.
async fn app_created(State(state): State<AppState>, Query(q): Query<OauthCallback>) -> Response {
    let fail = |m: &str| Html(format!("<!doctype html><meta charset=utf-8><title>GitHub</title><p>{}</p>", html_escape(m))).into_response();
    let (Some(code), true) = (q.code.as_deref(), take_state(q.state.as_deref())) else {
        return fail("GitHub setup failed or expired. Start again from ThoTeX.");
    };
    if !code.chars().all(|c| c.is_ascii_alphanumeric()) {
        return fail("GitHub setup failed. Start again from ThoTeX.");
    }
    let resp = http()
        .post(format!("{}/app-manifests/{code}/conversions", api_base()))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await;
    let app: Option<Value> = match resp {
        Ok(r) if r.status().is_success() => r.json().await.ok(),
        _ => None,
    };
    let Some(app) = app.filter(|a| a["client_id"].is_string() && a["client_secret"].is_string() && a["slug"].is_string()) else {
        return fail("GitHub did not hand over the app. Start again from ThoTeX.");
    };
    let stored = json!({
        "app_id": app["id"],
        "slug": app["slug"],
        "client_id": app["client_id"],
        "client_secret": app["client_secret"],
        "webhook_secret": app["webhook_secret"],
        "pem": app["pem"],
        "html_url": app["html_url"],
    });
    let saved = sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at) VALUES ('github_app', $1, now())
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(&stored)
    .execute(&state.pool)
    .await;
    if saved.is_err() {
        return fail("The GitHub App was created but could not be saved. Delete it on GitHub and start again.");
    }
    *app_cache().lock().unwrap_or_else(|e| e.into_inner()) = None;
    let slug = app["slug"].as_str().unwrap_or_default();
    println!("github: app {slug} created");
    Redirect::to(&format!("https://github.com/apps/{slug}/installations/new")).into_response()
}

/// After an install or a change of repositories: tell the opener (the
/// GitHub panel refreshes its list) or go back to the projects.
async fn app_installed() -> Response {
    Html(
        "<!doctype html><meta charset=utf-8><title>GitHub</title><p>Done. You can close this window.</p><script>\
         if(window.opener){window.opener.postMessage({type:'thotex-github-installed'},location.origin);setTimeout(function(){window.close()},300)}\
         else{var b='/projects';try{b=sessionStorage.getItem('thotex_github_return')||b;sessionStorage.removeItem('thotex_github_return')}catch(x){}location.replace(b)}</script>",
    )
    .into_response()
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

// ---- GitHub client ----

fn api_base() -> String {
    // Override only for tests against a stand-in server.
    std::env::var("THOTEX_GITHUB_API").unwrap_or_else(|_| "https://api.github.com".to_string())
}

fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("ThoTeX")
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .expect("http client")
    })
}

struct Gh {
    token: String,
    base: String,
}

fn token_from(headers: &HeaderMap) -> Result<Gh, ApiError> {
    let token = headers
        .get("x-github-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.len() <= 512 && t.chars().all(|c| c.is_ascii_graphic()))
        .ok_or_else(|| {
            ApiError::bad_request("GITHUB_TOKEN_REQUIRED", "a GitHub access token is required")
        })?;
    Ok(Gh { token: token.to_string(), base: api_base() })
}

/// Map an unexpected GitHub answer. Never 401: that status means "your
/// ThoTeX session ended" to the web app.
fn gh_error(status: u16, body: &Value, remaining: Option<&str>) -> ApiError {
    let msg = body["message"].as_str().unwrap_or("unexpected response").to_string();
    match status {
        401 => ApiError::forbidden("GITHUB_AUTH_FAILED", "GitHub rejected the sign-in; connect GitHub again"),
        403 | 429 if remaining == Some("0") || status == 429 => ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "GITHUB_RATE_LIMITED",
            "GitHub rate limit reached; try again later",
        ),
        403 => ApiError::forbidden(
            "GITHUB_FORBIDDEN",
            format!("GitHub refused: {msg} (the token needs Contents read/write on this repository)"),
        ),
        404 => ApiError::new(
            StatusCode::NOT_FOUND,
            "GITHUB_NOT_FOUND",
            "repository or branch not found, or the token cannot see it",
        ),
        _ => ApiError::new(StatusCode::BAD_GATEWAY, "GITHUB_ERROR", format!("GitHub: {msg}")),
    }
}

impl Gh {
    /// One API call; returns the status and JSON body (Null when empty).
    async fn call(&self, method: reqwest::Method, path: &str, body: Option<&Value>) -> Result<(u16, Value), ApiError> {
        let mut req = http()
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = req.send().await.map_err(|e| {
            eprintln!("github: request failed: {}", e.without_url());
            ApiError::new(StatusCode::BAD_GATEWAY, "GITHUB_UNREACHABLE", "could not reach GitHub")
        })?;
        let status = resp.status().as_u16();
        let remaining = resp
            .headers()
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let text = resp.text().await.unwrap_or_default();
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status == 401 || ((status == 403 || status == 429) && (remaining.as_deref() == Some("0") || status == 429)) {
            return Err(gh_error(status, &value, remaining.as_deref()));
        }
        Ok((status, value))
    }

    /// Call and require a 2xx answer.
    async fn ok(&self, method: reqwest::Method, path: &str, body: Option<&Value>) -> Result<Value, ApiError> {
        let (status, value) = self.call(method, path, body).await?;
        if (200..300).contains(&status) {
            Ok(value)
        } else {
            Err(gh_error(status, &value, None))
        }
    }

    async fn get(&self, path: &str) -> Result<Value, ApiError> {
        self.ok(reqwest::Method::GET, path, None).await
    }

    /// Head commit of a branch; None when the branch (or the whole
    /// repository) has no commits yet.
    async fn head(&self, repo: &str, branch: &str) -> Result<Option<String>, ApiError> {
        let (status, v) = self
            .call(reqwest::Method::GET, &format!("/repos/{repo}/git/ref/heads/{branch}"), None)
            .await?;
        match status {
            200 => Ok(v["object"]["sha"].as_str().map(str::to_string)),
            // 404: no such branch; 409: "Git Repository is empty".
            404 | 409 => Ok(None),
            _ => Err(gh_error(status, &v, None)),
        }
    }

    /// path -> blob SHA of every regular file at `commit`.
    async fn tree(&self, repo: &str, commit: &str) -> Result<(String, HashMap<String, String>), ApiError> {
        let c = self.get(&format!("/repos/{repo}/git/commits/{commit}")).await?;
        let tree_sha = c["tree"]["sha"].as_str().unwrap_or_default().to_string();
        let t = self.get(&format!("/repos/{repo}/git/trees/{tree_sha}?recursive=1")).await?;
        if t["truncated"].as_bool() == Some(true) {
            return Err(ApiError::bad_request("REPO_TOO_LARGE", "the repository has too many files"));
        }
        let mut files = HashMap::new();
        for e in t["tree"].as_array().into_iter().flatten() {
            // Regular files only: no symlinks (120000) or submodules.
            if e["type"] == "blob" && e["mode"] != "120000" {
                if let (Some(p), Some(s)) = (e["path"].as_str(), e["sha"].as_str()) {
                    files.insert(p.to_string(), s.to_string());
                }
            }
        }
        Ok((tree_sha, files))
    }

    /// Every file of `commit`, through one zip download, checked and
    /// classified like a ZIP import.
    async fn contents(&self, repo: &str, commit: &str) -> Result<archive::Unpacked, ApiError> {
        let resp = http()
            .get(format!("{}/repos/{repo}/zipball/{commit}", self.base))
            .bearer_auth(&self.token)
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|e| {
                eprintln!("github: zipball failed: {}", e.without_url());
                ApiError::new(StatusCode::BAD_GATEWAY, "GITHUB_UNREACHABLE", "could not download the repository")
            })?;
        if !resp.status().is_success() {
            return Err(gh_error(resp.status().as_u16(), &Value::Null, None));
        }
        if resp.content_length().is_some_and(|n| n as usize > archive::MAX_ZIP_BYTES) {
            return Err(ApiError::bad_request("REPO_TOO_LARGE", "the repository download exceeds 50 MiB"));
        }
        let bytes = resp.bytes().await.map_err(|_| {
            ApiError::new(StatusCode::BAD_GATEWAY, "GITHUB_UNREACHABLE", "repository download was interrupted")
        })?;
        if bytes.len() > archive::MAX_ZIP_BYTES {
            return Err(ApiError::bad_request("REPO_TOO_LARGE", "the repository download exceeds 50 MiB"));
        }
        tokio::task::spawn_blocking(move || archive::unpack(&bytes))
            .await
            .map_err(ApiError::internal)?
    }

    async fn create_blob(&self, repo: &str, data: &[u8]) -> Result<String, ApiError> {
        let v = self
            .ok(
                reqwest::Method::POST,
                &format!("/repos/{repo}/git/blobs"),
                Some(&json!({
                    "content": base64::engine::general_purpose::STANDARD.encode(data),
                    "encoding": "base64",
                })),
            )
            .await?;
        Ok(v["sha"].as_str().unwrap_or_default().to_string())
    }
}

// ---- validation and local state ----

fn valid_repo(raw: &str) -> Result<String, ApiError> {
    let repo = raw.trim().trim_end_matches(".git");
    let repo = repo
        .strip_prefix("https://github.com/")
        .unwrap_or(repo)
        .trim_matches('/');
    let ok_part = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s != "."
            && s != ".."
            && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match repo.split_once('/') {
        Some((owner, name)) if ok_part(owner) && ok_part(name) => Ok(format!("{owner}/{name}")),
        _ => Err(ApiError::bad_request("INVALID_REPO", "repository must look like owner/name")),
    }
}

fn valid_branch(raw: &str) -> Result<String, ApiError> {
    let b = raw.trim();
    let ok = !b.is_empty()
        && b.len() <= 100
        && !b.starts_with('/')
        && !b.ends_with('/')
        && !b.ends_with(".lock")
        && !b.contains("..")
        && !b.contains("//")
        && !b.starts_with('-')
        && b.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'));
    if ok {
        Ok(b.to_string())
    } else {
        Err(ApiError::bad_request("INVALID_BRANCH", "invalid branch name"))
    }
}

/// git's blob SHA-1 of some content.
pub fn blob_sha(data: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(format!("blob {}\0", data.len()).as_bytes());
    h.update(data);
    hex::encode(h.finalize())
}

struct LocalFile {
    data: Vec<u8>,
    binary: bool,
    sha: String,
}

async fn local_files(state: &AppState, project_id: Uuid) -> Result<HashMap<String, LocalFile>, ApiError> {
    let rows: Vec<(String, String, Option<Vec<u8>>)> =
        sqlx::query_as("SELECT path, content, content_bytes FROM files WHERE project_id = $1")
            .bind(project_id)
            .fetch_all(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    Ok(rows
        .into_iter()
        .map(|(path, content, bytes)| {
            let binary = bytes.is_some();
            let data = bytes.unwrap_or_else(|| content.into_bytes());
            let sha = blob_sha(&data);
            (path, LocalFile { data, binary, sha })
        })
        .collect())
}

struct Link {
    repo: String,
    branch: String,
    base_commit: Option<String>,
    synced_at: Option<chrono::DateTime<chrono::Utc>>,
}

async fn load_link(state: &AppState, project_id: Uuid) -> Result<Option<Link>, ApiError> {
    let row: Option<(String, String, Option<String>, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT repo, branch, base_commit, synced_at FROM github_links WHERE project_id = $1",
    )
    .bind(project_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    Ok(row.map(|(repo, branch, base_commit, synced_at)| Link { repo, branch, base_commit, synced_at }))
}

async fn require_link(state: &AppState, project_id: Uuid) -> Result<Link, ApiError> {
    load_link(state, project_id)
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "NOT_LINKED", "this project is not linked to GitHub"))
}

async fn base_files(state: &AppState, project_id: Uuid) -> Result<HashMap<String, String>, ApiError> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT path, blob_sha FROM github_base_files WHERE project_id = $1")
            .bind(project_id)
            .fetch_all(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    Ok(rows.into_iter().collect())
}

/// Record a new agreed state: the commit and the blob SHA of each file in it.
async fn save_base(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    project_id: Uuid,
    commit: &str,
    files: &HashMap<String, String>,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE github_links SET base_commit = $2, synced_at = now() WHERE project_id = $1")
        .bind(project_id)
        .bind(commit)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::internal)?;
    sqlx::query("DELETE FROM github_base_files WHERE project_id = $1")
        .bind(project_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::internal)?;
    let (paths, shas): (Vec<String>, Vec<String>) = files.iter().map(|(p, s)| (p.clone(), s.clone())).unzip();
    sqlx::query(
        "INSERT INTO github_base_files (project_id, path, blob_sha)
         SELECT $1, p, s FROM unnest($2::text[], $3::text[]) AS t(p, s)",
    )
    .bind(project_id)
    .bind(&paths)
    .bind(&shas)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::internal)?;
    Ok(())
}

/// Local changes since the agreed state: (changed or added, deleted).
fn local_changes(local: &HashMap<String, LocalFile>, base: &HashMap<String, String>) -> (Vec<String>, Vec<String>) {
    let mut changed: Vec<String> = local
        .iter()
        .filter(|(p, f)| base.get(*p) != Some(&f.sha))
        .map(|(p, _)| p.clone())
        .collect();
    let mut deleted: Vec<String> = base.keys().filter(|p| !local.contains_key(*p)).cloned().collect();
    changed.sort();
    deleted.sort();
    (changed, deleted)
}

/// One sync at a time per project (push, pull and link touch the same state).
struct SyncGuard(Uuid);

fn busy() -> &'static Mutex<HashSet<Uuid>> {
    static BUSY: OnceLock<Mutex<HashSet<Uuid>>> = OnceLock::new();
    BUSY.get_or_init(|| Mutex::new(HashSet::new()))
}

impl SyncGuard {
    fn take(project_id: Uuid) -> Result<Self, ApiError> {
        let mut set = busy().lock().unwrap_or_else(|e| e.into_inner());
        if !set.insert(project_id) {
            return Err(ApiError::conflict("SYNC_IN_PROGRESS", "another GitHub sync is running for this project"));
        }
        Ok(Self(project_id))
    }
}

impl Drop for SyncGuard {
    fn drop(&mut self) {
        busy().lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

// ---- handlers ----

/// The caller's repositories, most recently updated first (for the picker).
async fn list_repos(_auth: AuthUser, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    let gh = token_from(&headers)?;
    let user = gh.get("/user").await?;
    // All of them (for the picker's search), 100 per page, at most 1000.
    let mut repos: Vec<Value> = Vec::new();
    for page in 1..=10 {
        let batch = gh
            .get(&format!("/user/repos?per_page=100&page={page}&sort=updated&affiliation=owner,collaborator,organization_member"))
            .await?;
        let batch = batch.as_array().cloned().unwrap_or_default();
        let full = batch.len() == 100;
        repos.extend(batch);
        if !full {
            break;
        }
    }
    let list: Vec<Value> = repos
        .iter()
        .map(|r| {
            json!({
                "full_name": r["full_name"],
                "private": r["private"],
                "default_branch": r["default_branch"],
                "can_push": r["permissions"]["push"],
            })
        })
        .collect();
    Ok(Json(json!({ "data": { "login": user["login"], "repos": list } })))
}

/// Link state, local changes since the last sync and, when a token is
/// sent, whether GitHub has commits to pull.
async fn status(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let Some(link) = load_link(&state, project_id).await? else {
        return Ok(Json(json!({ "data": { "linked": false } })));
    };
    let local = local_files(&state, project_id).await?;
    let base = base_files(&state, project_id).await?;
    let (changed, deleted) = local_changes(&local, &base);
    let mut remote = Value::Null;
    if headers.contains_key("x-github-token") {
        let gh = token_from(&headers)?;
        let head = gh.head(&link.repo, &link.branch).await?;
        remote = json!({
            "head": head,
            "has_new_commits": head.is_some() && head != link.base_commit,
        });
    }
    Ok(Json(json!({ "data": {
        "linked": true,
        "repo": link.repo,
        "branch": link.branch,
        "base_commit": link.base_commit,
        "synced_at": link.synced_at,
        "local_changes": { "changed": changed, "deleted": deleted },
        "remote": remote,
    } })))
}

/// Commits on the linked repository branch, newest first (History → GitHub).
async fn commits(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let Some(link) = load_link(&state, project_id).await? else {
        return Ok(Json(json!({ "data": { "linked": false, "commits": [] } })));
    };
    let gh = token_from(&headers)?;
    let list = gh
        .get(&format!(
            "/repos/{}/commits?sha={}&per_page=50",
            link.repo,
            crate::cdn::percent_encode(&link.branch)
        ))
        .await?;
    let commits: Vec<Value> = list
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let message = c["commit"]["message"].as_str().unwrap_or_default();
            json!({
                "sha": c["sha"],
                "message": message.lines().next().unwrap_or_default(),
                "author": c["author"]["login"].as_str().or(c["commit"]["author"]["name"].as_str()),
                "date": c["commit"]["author"]["date"],
                "url": c["html_url"],
                "synced": c["sha"].as_str() == link.base_commit.as_deref(),
            })
        })
        .collect();
    Ok(Json(json!({ "data": { "linked": true, "repo": link.repo, "branch": link.branch, "commits": commits } })))
}

/// Files a commit on the linked repository changed.
async fn commit_files(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, sha)): Path<(Uuid, String)>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    if !(7..=40).contains(&sha.len()) || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request("INVALID_COMMIT", "invalid commit id"));
    }
    let link = load_link(&state, project_id)
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "NOT_LINKED", "this project is not linked to GitHub"))?;
    let gh = token_from(&headers)?;
    let c = gh.get(&format!("/repos/{}/commits/{sha}", link.repo)).await?;
    let files: Vec<Value> = c["files"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            json!({
                "path": f["filename"],
                "status": f["status"],
                "additions": f["additions"],
                "deletions": f["deletions"],
            })
        })
        .collect();
    Ok(Json(json!({ "data": { "sha": c["sha"], "files": files } })))
}

#[derive(Deserialize)]
struct LinkRequest {
    repo: String,
    #[serde(default)]
    branch: Option<String>,
    /// Create the repository first (under the token's user, or an
    /// organization when `repo` names one).
    #[serde(default)]
    create: bool,
    #[serde(default = "default_private")]
    private: bool,
}

fn default_private() -> bool {
    true
}

/// Link the project to an empty repository (or a new branch of one) and
/// push the project as its first commit. A repository branch that already
/// has commits is refused: import it as a new project instead.
async fn link(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<LinkRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require_owner(&state, auth.user_id, project_id).await?;
    let gh = token_from(&headers)?;
    let _guard = SyncGuard::take(project_id)?;
    if load_link(&state, project_id).await?.is_some() {
        return Err(ApiError::conflict("ALREADY_LINKED", "unlink the current repository first"));
    }
    let mut repo = valid_repo(&body.repo)?;
    let info = if body.create {
        let user = gh.get("/user").await?;
        let login = user["login"].as_str().unwrap_or_default();
        let (owner, name) = repo.split_once('/').unwrap_or_default();
        let path = if owner.eq_ignore_ascii_case(login) { "/user/repos".to_string() } else { format!("/orgs/{owner}/repos") };
        let (status, v) = gh
            .call(
                reqwest::Method::POST,
                &path,
                Some(&json!({ "name": name, "private": body.private, "auto_init": false })),
            )
            .await?;
        if status == 422 {
            return Err(ApiError::conflict("REPO_EXISTS", "a repository with that name already exists"));
        }
        if !(200..300).contains(&status) {
            return Err(gh_error(status, &v, None));
        }
        v
    } else {
        gh.get(&format!("/repos/{repo}")).await?
    };
    if info["permissions"]["push"].as_bool() == Some(false) {
        return Err(ApiError::forbidden("GITHUB_FORBIDDEN", "the token cannot push to this repository"));
    }
    repo = info["full_name"].as_str().map(str::to_string).unwrap_or(repo);
    let default_branch = info["default_branch"].as_str().unwrap_or("main").to_string();
    let branch = match body.branch.as_deref().filter(|b| !b.trim().is_empty()) {
        Some(b) => valid_branch(b)?,
        None => default_branch.clone(),
    };
    if gh.head(&repo, &branch).await?.is_some() {
        return Err(ApiError::conflict(
            "BRANCH_NOT_EMPTY",
            "that branch already has commits; import the repository as a new project, or pick a new branch",
        ));
    }
    let local = local_files(&state, project_id).await?;
    if local.is_empty() {
        return Err(ApiError::bad_request("EMPTY_PROJECT", "the project has no files to push"));
    }
    sqlx::query("INSERT INTO github_links (project_id, repo, branch, linked_by) VALUES ($1, $2, $3, $4)")
        .bind(project_id)
        .bind(&repo)
        .bind(&branch)
        .bind(auth.user_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let pushed = match push_files(&state, &gh, project_id, &repo, &branch, &default_branch, None, &local, &HashMap::new(), "Initial commit from ThoTeX").await {
        Ok(p) => p,
        Err(e) => {
            // Keep nothing half-linked.
            let _ = sqlx::query("DELETE FROM github_links WHERE project_id = $1")
                .bind(project_id)
                .execute(&state.pool)
                .await;
            return Err(e);
        }
    };
    Ok((
        StatusCode::CREATED,
        Json(json!({ "data": { "repo": repo, "branch": branch, "commit": pushed } })),
    ))
}

async fn unlink(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require_owner(&state, auth.user_id, project_id).await?;
    let _guard = SyncGuard::take(project_id)?;
    require_link(&state, project_id).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    for table in ["github_base_files", "github_links"] {
        sqlx::query(&format!("DELETE FROM {table} WHERE project_id = $1"))
            .bind(project_id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::internal)?;
    }
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": { "linked": false } })))
}

/// Commit the local state on top of `parent` (None: the branch has no
/// commits yet). Returns the new commit SHA and records it as the base.
#[allow(clippy::too_many_arguments)]
async fn push_files(
    state: &AppState,
    gh: &Gh,
    project_id: Uuid,
    repo: &str,
    branch: &str,
    default_branch: &str,
    parent: Option<&str>,
    local: &HashMap<String, LocalFile>,
    base: &HashMap<String, String>,
    message: &str,
) -> Result<String, ApiError> {
    let mut parent = parent.map(str::to_string);
    let mut base_tree: Option<String> = None;
    let mut pending: BTreeSet<&String> = local.keys().collect();
    if let Some(p) = &parent {
        let c = gh.get(&format!("/repos/{repo}/git/commits/{p}")).await?;
        base_tree = c["tree"]["sha"].as_str().map(str::to_string);
    } else {
        // An empty repository accepts no git objects until it has a commit:
        // create the first file through the contents API. A new branch of a
        // non-empty repository starts from the default branch's tree.
        if let Some(start) = gh.head(repo, default_branch).await? {
            if branch != default_branch {
                gh.ok(
                    reqwest::Method::POST,
                    &format!("/repos/{repo}/git/refs"),
                    Some(&json!({ "ref": format!("refs/heads/{branch}"), "sha": start })),
                )
                .await?;
                let c = gh.get(&format!("/repos/{repo}/git/commits/{start}")).await?;
                base_tree = c["tree"]["sha"].as_str().map(str::to_string);
                parent = Some(start);
            }
        }
        if parent.is_none() {
            let first = *pending.iter().next().ok_or_else(|| {
                ApiError::bad_request("EMPTY_PROJECT", "the project has no files to push")
            })?;
            let v = gh
                .ok(
                    reqwest::Method::PUT,
                    &format!("/repos/{repo}/contents/{}", encode_path(first)),
                    Some(&json!({
                        "message": message,
                        "content": base64::engine::general_purpose::STANDARD.encode(&local[first].data),
                        "branch": branch,
                    })),
                )
                .await?;
            parent = v["commit"]["sha"].as_str().map(str::to_string);
            base_tree = v["commit"]["tree"]["sha"].as_str().map(str::to_string);
            pending.remove(first);
        }
    }
    let parent = parent.ok_or_else(|| ApiError::internal("GitHub returned no commit"))?;

    // Changed/added files become new blobs; deletions are sha: null entries.
    let mut entries: Vec<Value> = Vec::new();
    for path in pending {
        let f = &local[path];
        if base.get(path) == Some(&f.sha) && base_tree.is_some() {
            continue;
        }
        let sha = gh.create_blob(repo, &f.data).await?;
        entries.push(json!({ "path": path, "mode": "100644", "type": "blob", "sha": sha }));
    }
    for path in base.keys().filter(|p| !local.contains_key(*p)) {
        entries.push(json!({ "path": path, "mode": "100644", "type": "blob", "sha": Value::Null }));
    }
    let commit = if entries.is_empty() {
        parent.clone()
    } else {
        let mut tree_req = json!({ "tree": entries });
        if let Some(bt) = &base_tree {
            tree_req["base_tree"] = json!(bt);
        }
        let tree = gh.ok(reqwest::Method::POST, &format!("/repos/{repo}/git/trees"), Some(&tree_req)).await?;
        let c = gh
            .ok(
                reqwest::Method::POST,
                &format!("/repos/{repo}/git/commits"),
                Some(&json!({ "message": message, "tree": tree["sha"], "parents": [parent] })),
            )
            .await?;
        let sha = c["sha"].as_str().unwrap_or_default().to_string();
        let (status, v) = gh
            .call(
                reqwest::Method::PATCH,
                &format!("/repos/{repo}/git/refs/heads/{branch}"),
                Some(&json!({ "sha": sha, "force": false })),
            )
            .await?;
        if status == 422 {
            return Err(ApiError::conflict("REMOTE_CHANGED", "GitHub has new commits; pull first"));
        }
        if !(200..300).contains(&status) {
            return Err(gh_error(status, &v, None));
        }
        sha
    };
    let shas: HashMap<String, String> = local.iter().map(|(p, f)| (p.clone(), f.sha.clone())).collect();
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    save_base(&mut tx, project_id, &commit, &shas).await?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(commit)
}

/// Percent-encode each segment of a repository path for a URL.
fn encode_path(path: &str) -> String {
    path.split('/').map(crate::cdn::percent_encode).collect::<Vec<_>>().join("/")
}

#[derive(Deserialize, Default)]
struct PushRequest {
    #[serde(default)]
    message: Option<String>,
}

async fn push(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    // The body is optional ({"message": …}).
    let body: PushRequest = if body.is_empty() {
        PushRequest::default()
    } else {
        serde_json::from_slice(&body)
            .map_err(|_| ApiError::bad_request("INVALID_BODY", "expected {\"message\": \"…\"}"))?
    };
    require_write(&state, auth.user_id, project_id).await?;
    let gh = token_from(&headers)?;
    let _guard = SyncGuard::take(project_id)?;
    let link = require_link(&state, project_id).await?;
    let head = gh.head(&link.repo, &link.branch).await?;
    if head.is_some() && head != link.base_commit {
        return Err(ApiError::conflict("REMOTE_CHANGED", "GitHub has new commits; pull first"));
    }
    let local = local_files(&state, project_id).await?;
    let base = base_files(&state, project_id).await?;
    let (changed, deleted) = local_changes(&local, &base);
    if head.is_some() && changed.is_empty() && deleted.is_empty() {
        return Ok(Json(json!({ "data": { "pushed": false, "commit": head } })));
    }
    let message = body
        .message
        .map(|m| m.trim().chars().take(5000).collect::<String>())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| "Update from ThoTeX".to_string());
    let commit = push_files(&state, &gh, project_id, &link.repo, &link.branch, &link.branch, head.as_deref(), &local, &base, &message).await?;
    Ok(Json(json!({ "data": {
        "pushed": true, "commit": commit, "changed": changed, "deleted": deleted,
    } })))
}

/// Three-way line merge; Err carries the text with conflict markers.
fn merge_text(base: &str, ours: &str, theirs: &str) -> Result<String, String> {
    let mut opts = diffy::MergeOptions::new();
    opts.set_conflict_style(diffy::ConflictStyle::Merge);
    let relabel = |s: String| {
        s.lines()
            .map(|l| {
                if l.starts_with("<<<<<<< ") {
                    "<<<<<<< ThoTeX"
                } else if l.starts_with(">>>>>>> ") {
                    ">>>>>>> GitHub"
                } else {
                    l
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + if s.ends_with('\n') { "\n" } else { "" }
    };
    opts.merge(base, ours, theirs).map_err(relabel)
}

async fn pull(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let gh = token_from(&headers)?;
    let _guard = SyncGuard::take(project_id)?;
    let link = require_link(&state, project_id).await?;
    let Some(head) = gh.head(&link.repo, &link.branch).await? else {
        return Ok(Json(json!({ "data": { "pulled": false, "reason": "the branch has no commits" } })));
    };
    if Some(&head) == link.base_commit.as_ref() {
        return Ok(Json(json!({ "data": { "pulled": false, "commit": head } })));
    }
    let (_, remote) = gh.tree(&link.repo, &head).await?;
    let unpacked = gh.contents(&link.repo, &head).await?;
    let mut remote_data: HashMap<String, Stored> = unpacked.files.into_iter().collect();
    // Old versions of files changed on both sides, for the merge.
    let base = base_files(&state, project_id).await?;
    let base_unpacked = match &link.base_commit {
        Some(b) => Some(gh.contents(&link.repo, b).await?),
        None => None,
    };
    let mut base_text: HashMap<String, String> = HashMap::new();
    for (p, s) in base_unpacked.map(|u| u.files).unwrap_or_default() {
        if let Stored::Text(t) = s {
            base_text.insert(p, t);
        }
    }
    let local = local_files(&state, project_id).await?;

    let mut paths: BTreeSet<String> = BTreeSet::new();
    paths.extend(base.keys().cloned());
    paths.extend(remote.keys().cloned());
    paths.extend(local.keys().cloned());

    let mut writes: Vec<(String, Stored)> = Vec::new();
    let mut deletes: Vec<String> = Vec::new();
    let mut conflicts: Vec<Value> = Vec::new();
    let mut skipped: Vec<Value> = unpacked
        .skipped
        .iter()
        .map(|s| json!({ "path": s.path, "reason": s.reason }))
        .collect();
    for path in &paths {
        let b = base.get(path);
        let r = remote.get(path);
        let l = local.get(path).map(|f| &f.sha);
        if r == b || l == r {
            continue; // GitHub did not change it, or both made the same change.
        }
        if l == b {
            // Only GitHub changed it.
            match r {
                None => deletes.push(path.clone()),
                Some(_) => match remote_data.remove(path) {
                    Some(s) if thotex_common::validate_relative_path(path).is_ok() => writes.push((path.clone(), s)),
                    _ => skipped.push(json!({ "path": path, "reason": "not importable" })),
                },
            }
            continue;
        }
        // Changed on both sides.
        let ours = local.get(path);
        let theirs = remote_data.remove(path);
        match (ours, theirs) {
            (Some(_), None) => conflicts.push(json!({
                "path": path, "resolution": if r.is_none() { "deleted on GitHub, kept ThoTeX version" } else { "kept ThoTeX version" },
            })),
            (None, Some(t)) => {
                conflicts.push(json!({ "path": path, "resolution": "deleted in ThoTeX, restored GitHub version" }));
                writes.push((path.clone(), t));
            }
            (Some(o), Some(Stored::Text(t))) if !o.binary => {
                let mine = String::from_utf8_lossy(&o.data).into_owned();
                let old = base_text.get(path).map(String::as_str).unwrap_or("");
                match merge_text(old, &mine, &t) {
                    Ok(merged) => {
                        if merged != mine {
                            writes.push((path.clone(), Stored::Text(merged)));
                        }
                        conflicts.push(json!({ "path": path, "resolution": "merged" }));
                    }
                    Err(marked) => {
                        writes.push((path.clone(), Stored::Text(marked)));
                        conflicts.push(json!({ "path": path, "resolution": "conflict markers" }));
                    }
                }
            }
            (Some(_), Some(_)) => conflicts.push(json!({
                "path": path, "resolution": "binary file changed on both sides, kept ThoTeX version",
            })),
            (None, None) => {}
        }
    }
    // Merged results never shrink below "merged": only real clashes count.
    let clashes = conflicts.iter().filter(|c| c["resolution"] != "merged").count();

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    set_actor(&mut tx, auth.user_id).await?;
    let mut updated = Vec::new();
    for (path, stored) in &writes {
        let (content, bytes, mime) = match stored {
            Stored::Text(t) => (t.as_str(), None, None),
            Stored::Binary(b) => ("", Some(b.as_slice()), Some(mime_for(path))),
        };
        // A folder in the way (or a file where a folder is needed) cannot
        // be written; report it instead of failing the pull.
        let blocked: Option<(i32,)> = sqlx::query_as(
            "SELECT 1::int4 FROM files WHERE project_id = $1
               AND (starts_with(path, $2 || '/') OR starts_with($2, path || '/')) LIMIT 1",
        )
        .bind(project_id)
        .bind(path)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
        if blocked.is_some() {
            skipped.push(json!({ "path": path, "reason": "a file and a folder share this path" }));
            continue;
        }
        match write_file(&mut tx, project_id, path, content, bytes, mime).await? {
            Some(_) => updated.push(path.clone()),
            None => skipped.push(json!({ "path": path, "reason": "project file limit reached" })),
        }
    }
    for path in &deletes {
        sqlx::query("DELETE FROM files WHERE project_id = $1 AND path = $2")
            .bind(project_id)
            .bind(path)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::internal)?;
    }
    save_base(&mut tx, project_id, &head, &remote).await?;
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(Json(json!({ "data": {
        "pulled": true,
        "commit": head,
        "updated": updated,
        "deleted": deletes,
        "conflicts": conflicts,
        "conflict_count": clashes,
        "skipped": skipped,
    } })))
}

/// Branches of the linked repository (the one the project is on first).
async fn branches(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let link = require_link(&state, project_id).await?;
    let gh = token_from(&headers)?;
    let mut names: Vec<String> = Vec::new();
    for page in 1..=3 {
        let list = gh.get(&format!("/repos/{}/branches?per_page=100&page={page}", link.repo)).await?;
        let batch: Vec<String> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["name"].as_str().map(str::to_string))
            .collect();
        let done = batch.len() < 100;
        names.extend(batch);
        if done {
            break;
        }
    }
    names.sort_by_key(|n| (n != &link.branch, n.to_lowercase()));
    if !names.contains(&link.branch) {
        // The linked branch has no commits yet.
        names.insert(0, link.branch.clone());
    }
    Ok(Json(json!({ "data": { "current": link.branch, "branches": names } })))
}

#[derive(Deserialize)]
struct SwitchRequest {
    branch: String,
    /// Create the branch on GitHub from the last synced commit; the
    /// project's files (and unpushed changes) stay as they are.
    #[serde(default)]
    create: bool,
    /// Switch even with unpushed changes (they stay in the file history).
    #[serde(default)]
    discard: bool,
}

/// Switch the project to another branch of the linked repository.
async fn switch_branch(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<SwitchRequest>,
) -> Result<Json<Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let branch = valid_branch(&body.branch)?;
    let gh = token_from(&headers)?;
    let _guard = SyncGuard::take(project_id)?;
    let link = require_link(&state, project_id).await?;
    if branch == link.branch {
        return Ok(Json(json!({ "data": { "switched": false, "branch": branch } })));
    }
    if body.create {
        let Some(base) = link.base_commit.as_deref() else {
            return Err(ApiError::bad_request("NOTHING_TO_BRANCH", "push the project to GitHub first"));
        };
        let (status, v) = gh
            .call(
                reqwest::Method::POST,
                &format!("/repos/{}/git/refs", link.repo),
                Some(&json!({ "ref": format!("refs/heads/{branch}"), "sha": base })),
            )
            .await?;
        match status {
            200 | 201 => {}
            422 => return Err(ApiError::conflict("BRANCH_EXISTS", "that branch already exists on GitHub")),
            _ => return Err(gh_error(status, &v, None)),
        }
        sqlx::query("UPDATE github_links SET branch = $2 WHERE project_id = $1")
            .bind(project_id)
            .bind(&branch)
            .execute(&state.pool)
            .await
            .map_err(ApiError::internal)?;
        return Ok(Json(json!({ "data": { "switched": true, "created": true, "branch": branch, "from": link.branch } })));
    }
    let Some(head) = gh.head(&link.repo, &branch).await? else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "NO_BRANCH", "no such branch on GitHub"));
    };
    if !body.discard {
        let local = local_files(&state, project_id).await?;
        let base = base_files(&state, project_id).await?;
        let (changed, deleted) = local_changes(&local, &base);
        if !changed.is_empty() || !deleted.is_empty() {
            return Err(ApiError::conflict(
                "LOCAL_CHANGES",
                format!("{} unpushed change(s); push them first or switch anyway", changed.len() + deleted.len()),
            ));
        }
    }
    let (_, tree) = gh.tree(&link.repo, &head).await?;
    let unpacked = gh.contents(&link.repo, &head).await?;
    let mut out = crate::git::replace_project_files(&state, project_id, auth.user_id, stored_bytes(unpacked.files), &branch).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    sqlx::query("UPDATE github_links SET branch = $2 WHERE project_id = $1")
        .bind(project_id)
        .bind(&branch)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    save_base(&mut tx, project_id, &head, &tree).await?;
    tx.commit().await.map_err(ApiError::internal)?;
    out["switched"] = json!(true);
    out["branch"] = json!(branch);
    out["from"] = json!(link.branch);
    out["commit"] = json!(head);
    Ok(Json(json!({ "data": out })))
}

fn stored_bytes(files: Vec<(String, Stored)>) -> Vec<(String, Vec<u8>)> {
    files
        .into_iter()
        .map(|(p, s)| {
            let data = match s {
                Stored::Text(t) => t.into_bytes(),
                Stored::Binary(b) => b,
            };
            (p, data)
        })
        .collect()
}

#[derive(Deserialize)]
struct RestoreRequest {
    sha: String,
}

/// Restore the project's files to a commit of the linked repository. The
/// result is an ordinary local change: push it to record it on GitHub.
async fn restore_commit(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<RestoreRequest>,
) -> Result<Json<Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    crate::git::valid_sha(&body.sha)?;
    let gh = token_from(&headers)?;
    let _guard = SyncGuard::take(project_id)?;
    let link = require_link(&state, project_id).await?;
    let unpacked = gh.contents(&link.repo, &body.sha).await?;
    let mut out = crate::git::replace_project_files(&state, project_id, auth.user_id, stored_bytes(unpacked.files), "GitHub").await?;
    out["restored"] = json!(body.sha);
    Ok(Json(json!({ "data": out })))
}

#[derive(Deserialize)]
struct ImportRequest {
    repo: String,
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

/// A repository branch becomes a new project, linked for later syncs.
async fn import_repo(
    State(state): State<AppState>,
    auth: AuthUser,
    headers: HeaderMap,
    Json(body): Json<ImportRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let gh = token_from(&headers)?;
    let repo = valid_repo(&body.repo)?;
    let info = gh.get(&format!("/repos/{repo}")).await?;
    let repo = info["full_name"].as_str().map(str::to_string).unwrap_or(repo);
    let branch = match body.branch.as_deref().filter(|b| !b.trim().is_empty()) {
        Some(b) => valid_branch(b)?,
        None => info["default_branch"].as_str().unwrap_or("main").to_string(),
    };
    let head = gh.head(&repo, &branch).await?.ok_or_else(|| {
        ApiError::bad_request("EMPTY_REPO", "that branch has no commits to import")
    })?;
    let (_, tree) = gh.tree(&repo, &head).await?;
    let unpacked = gh.contents(&repo, &head).await?;
    if unpacked.files.is_empty() {
        return Err(ApiError::bad_request("EMPTY_ZIP", "the repository has no files that can be imported"));
    }
    let name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| repo.split('/').nth(1).unwrap_or("Imported project"))
        .chars()
        .take(200)
        .collect::<String>();
    let root_file = archive::detect_root(unpacked.files.iter().map(|(p, s)| {
        (p.as_str(), match s {
            Stored::Text(t) => Some(t.as_str()),
            Stored::Binary(_) => None,
        })
    }));

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    set_actor(&mut tx, auth.user_id).await?;
    let (project_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO projects (owner_id, name, root_file) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(auth.user_id)
    .bind(&name)
    .bind(&root_file)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    for (path, stored) in &unpacked.files {
        let (content, bytes, mime) = match stored {
            Stored::Text(t) => (t.as_str(), None, None),
            Stored::Binary(b) => ("", Some(b.as_slice()), Some(mime_for(path))),
        };
        write_file(&mut tx, project_id, path, content, bytes, mime).await?;
    }
    sqlx::query("INSERT INTO github_links (project_id, repo, branch, linked_by) VALUES ($1, $2, $3, $4)")
        .bind(project_id)
        .bind(&repo)
        .bind(&branch)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    save_base(&mut tx, project_id, &head, &tree).await?;
    tx.commit().await.map_err(ApiError::internal)?;
    let skipped: Vec<Value> = unpacked
        .skipped
        .iter()
        .map(|s| json!({ "path": s.path, "reason": s.reason }))
        .collect();
    Ok((
        StatusCode::CREATED,
        Json(json!({ "data": {
            "project_id": project_id, "name": name, "root_file": root_file,
            "repo": repo, "branch": branch, "commit": head,
            "files": unpacked.files.len(), "skipped": skipped,
        } })),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_blob_sha() {
        // `printf 'hello\n' | git hash-object --stdin`
        assert_eq!(blob_sha(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
    }

    #[test]
    fn repo_and_branch_names() {
        assert_eq!(valid_repo("https://github.com/a-b/c.d.git").ok().as_deref(), Some("a-b/c.d"));
        assert!(valid_repo("a/b/c").is_err());
        assert!(valid_repo("../x").is_err());
        assert!(valid_branch("feature/x-1").is_ok());
        assert!(valid_branch("a..b").is_err());
        assert!(valid_branch("-x").is_err());
    }

    #[test]
    fn merge_marks_conflicts() {
        // Changes far apart merge cleanly.
        let base = "1\n2\n3\n4\n5\n6\n7\n8\n";
        assert_eq!(
            merge_text(base, "one\n2\n3\n4\n5\n6\n7\n8\n", "1\n2\n3\n4\n5\n6\n7\neight\n").ok().as_deref(),
            Some("one\n2\n3\n4\n5\n6\n7\neight\n")
        );
        let base = "a\nb\nc\n";
        let marked = merge_text(base, "a\nX\nc\n", "a\nY\nc\n").unwrap_err();
        assert!(marked.contains("<<<<<<< ThoTeX\nX\n=======\nY\n>>>>>>> GitHub"), "{marked}");
    }
}
