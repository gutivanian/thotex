//! Git over HTTPS and branches.
//!
//! Every project has a bare repository (`<THOTEX_GIT_ROOT>/<project_id>.git`)
//! served by `git http-backend` at `/git/<project_id>.git`:
//!   git clone https://<host>/git/<project_id>.git
//! Authentication is HTTP Basic with a personal git token as the password
//! (any user name); members may fetch, editors and the owner may push.
//!
//! The project files are the truth: they are the working copy of the
//! project's current branch (`git_state.branch`, `main` by default). Before
//! a fetch they are written to that branch as a commit (only when the tree
//! changed). A push to the current branch is merged into the project
//! three-way against the last synced commit (`git_state`), like a GitHub
//! pull: a side that did not change takes the other side's version; text
//! changed on both sides is merged line by line, clashing lines getting
//! `<<<<<<< ThoTeX` / `>>>>>>> Git` markers. Other branches are stored as
//! pushed; the API lists, creates, compares, deletes and merges them into
//! the project, switches the project to one of them, and restores the
//! project to any commit.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};

use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path, Query, RawQuery, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::Engine as _;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use sha1::{Digest as _, Sha1};
use sha2::Sha256;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::{
    access::{project_role, require_read, require_write, set_actor, Role},
    archive::{classify, Stored},
    auth::AuthUser,
    error::ApiError,
    files::{mime_for, write_file},
    AppState,
};

/// Largest push accepted.
const MAX_PUSH_BYTES: usize = 100 * 1024 * 1024;
/// Largest response read back from git.
const MAX_GIT_OUTPUT: usize = 512 * 1024 * 1024;
const MAX_TOKENS_PER_USER: i64 = 10;

pub(crate) fn git_root() -> PathBuf {
    PathBuf::from(std::env::var("THOTEX_GIT_ROOT").unwrap_or_else(|_| "/home/hatch/workspace/thotex/git".to_string()))
}

fn git_bin() -> String {
    std::env::var("THOTEX_GIT_BIN").unwrap_or_else(|_| "git".to_string())
}

fn repo_dir(project_id: Uuid) -> PathBuf {
    git_root().join(format!("{project_id}.git"))
}

/// JSON API (under /api/v1).
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/git/tokens", get(list_tokens).post(create_token))
        .route("/git/tokens/{token_id}", axum::routing::delete(delete_token))
        .route("/projects/{id}/git", get(repo_info))
        .route("/projects/{id}/branches", get(list_branches).post(create_branch).delete(delete_branch))
        .route("/projects/{id}/branches/compare", get(compare_branch))
        .route("/projects/{id}/branches/merge", post(merge_branch))
        .route("/projects/{id}/branches/switch", post(switch_branch))
        .route("/projects/{id}/git/restore", post(restore_commit))
        .route("/projects/{id}/git/commits", get(list_commits))
        .route("/projects/{id}/git/commits/{sha}", get(commit_changes))
}

/// Git smart HTTP (top level, outside /api/v1).
pub fn smart_routes() -> Router<AppState> {
    Router::new()
        .route("/git/{repo}/info/refs", get(smart))
        .route("/git/{repo}/git-upload-pack", post(smart))
        .route("/git/{repo}/git-receive-pack", post(smart))
        .layer(DefaultBodyLimit::disable())
}

// ---- running git ----

fn git_cmd(repo: Option<&PathBuf>) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(git_bin());
    cmd.env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", git_root())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(r) = repo {
        cmd.arg("--git-dir").arg(r);
    }
    cmd
}

/// Run git; Ok(stdout) on success, Err(stderr) otherwise.
async fn run(repo: &PathBuf, args: &[&str], input: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let mut cmd = git_cmd(Some(repo));
    cmd.args(args);
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn git: {e}"))?;
    let writer = match (input, child.stdin.take()) {
        (Some(data), Some(mut stdin)) => Some(tokio::spawn(async move {
            let _ = stdin.write_all(&data).await;
            let _ = stdin.shutdown().await;
        })),
        _ => None,
    };
    let out = child.wait_with_output().await.map_err(|e| format!("git: {e}"))?;
    if let Some(w) = writer {
        let _ = w.await;
    }
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(500).collect())
    }
}

fn internal(e: String) -> ApiError {
    ApiError::internal(format!("git: {e}"))
}

/// Create the bare repository on first use.
async fn ensure_repo(project_id: Uuid) -> Result<PathBuf, ApiError> {
    let dir = repo_dir(project_id);
    if tokio::fs::metadata(dir.join("HEAD")).await.is_ok() {
        return Ok(dir);
    }
    tokio::fs::create_dir_all(git_root()).await.map_err(ApiError::internal)?;
    let out = git_cmd(None)
        .args(["init", "--quiet", "--bare", "--template="])
        .arg(&dir)
        .output()
        .await
        .map_err(|e| ApiError::internal(format!("git init: {e}")))?;
    if !out.status.success() {
        return Err(ApiError::internal(format!("git init: {}", String::from_utf8_lossy(&out.stderr))));
    }
    for (k, v) in [
        ("symbolic-ref", "HEAD refs/heads/main"),
    ] {
        let args: Vec<&str> = std::iter::once(k).chain(v.split(' ')).collect();
        run(&dir, &args, None).await.map_err(internal)?;
    }
    for (k, v) in [
        ("receive.denyNonFastForwards", "true"),
        ("receive.denyDeletes", "false"),
        ("receive.maxInputSize", "104857600"),
        ("core.logAllRefUpdates", "false"),
        ("http.receivepack", "true"),
    ] {
        run(&dir, &["config", k, v], None).await.map_err(internal)?;
    }
    Ok(dir)
}

async fn rev(repo: &PathBuf, spec: &str) -> Option<String> {
    run(repo, &["rev-parse", "--verify", "--quiet", spec], None)
        .await
        .ok()
        .map(|o| String::from_utf8_lossy(&o).trim().to_string())
        .filter(|s| !s.is_empty())
}

/// One project lock for export, import and pushes.
fn lock_for(project_id: Uuid) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<Uuid, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let mut map = LOCKS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    map.entry(project_id).or_default().clone()
}

// ---- trees ----

enum Node {
    Blob([u8; 20]),
    Tree(BTreeMap<String, Node>),
}

fn object_sha(kind: &str, data: &[u8]) -> [u8; 20] {
    let mut h = Sha1::new();
    h.update(format!("{kind} {}\0", data.len()).as_bytes());
    h.update(data);
    h.finalize().into()
}

fn tree_sha(dir: &BTreeMap<String, Node>) -> [u8; 20] {
    // git orders entries by name, a subtree compared as "name/".
    let mut entries: Vec<(String, Vec<u8>)> = dir
        .iter()
        .map(|(name, node)| match node {
            Node::Blob(sha) => {
                let mut e = format!("100644 {name}\0").into_bytes();
                e.extend_from_slice(sha);
                (name.clone(), e)
            }
            Node::Tree(sub) => {
                let mut e = format!("40000 {name}\0").into_bytes();
                e.extend_from_slice(&tree_sha(sub));
                (format!("{name}/"), e)
            }
        })
        .collect();
    entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let body: Vec<u8> = entries.into_iter().flat_map(|(_, e)| e).collect();
    object_sha("tree", &body)
}

fn insert_blob(dir: &mut BTreeMap<String, Node>, parts: &[&str], sha: [u8; 20]) {
    match parts {
        [] => {}
        [name] => {
            dir.insert(name.to_string(), Node::Blob(sha));
        }
        [first, rest @ ..] => {
            let node = dir.entry(first.to_string()).or_insert_with(|| Node::Tree(BTreeMap::new()));
            if let Node::Tree(sub) = node {
                insert_blob(sub, rest, sha);
            }
        }
    }
}

/// git tree SHA of a set of files (path -> bytes).
fn files_tree(files: &[(String, Vec<u8>)]) -> String {
    let mut root: BTreeMap<String, Node> = BTreeMap::new();
    for (path, data) in files {
        let parts: Vec<&str> = path.split('/').collect();
        insert_blob(&mut root, &parts, object_sha("blob", data));
    }
    hex::encode(tree_sha(&root))
}

async fn project_files(state: &AppState, project_id: Uuid) -> Result<Vec<(String, Vec<u8>)>, ApiError> {
    let rows: Vec<(String, String, Option<Vec<u8>>)> =
        sqlx::query_as("SELECT path, content, content_bytes FROM files WHERE project_id = $1 ORDER BY path")
            .bind(project_id)
            .fetch_all(&state.pool)
            .await
            .map_err(ApiError::internal)?;
    Ok(rows.into_iter().map(|(p, c, b)| (p, b.unwrap_or_else(|| c.into_bytes()))).collect())
}

/// Files of a commit (regular files only).
async fn commit_files(repo: &PathBuf, commit: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let listing = run(repo, &["ls-tree", "-r", "-z", commit], None).await?;
    let mut entries: Vec<(String, String)> = Vec::new();
    for rec in listing.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let rec = String::from_utf8_lossy(rec);
        let Some((meta, path)) = rec.split_once('\t') else { continue };
        let mut it = meta.split(' ');
        let (mode, kind, sha) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next().unwrap_or(""));
        if kind == "blob" && mode != "120000" {
            entries.push((path.to_string(), sha.to_string()));
        }
    }
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let input: String = entries.iter().map(|(_, s)| format!("{s}\n")).collect();
    let out = run(repo, &["cat-file", "--batch"], Some(input.into_bytes())).await?;
    // "<sha> blob <size>\n<content>\n" per entry, in input order.
    let mut files = Vec::new();
    let mut pos = 0usize;
    for (path, _) in entries {
        let Some(nl) = out[pos..].iter().position(|b| *b == b'\n') else { break };
        let head = String::from_utf8_lossy(&out[pos..pos + nl]).to_string();
        let size: usize = head.rsplit(' ').next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let start = pos + nl + 1;
        let end = (start + size).min(out.len());
        files.push((path, out[start..end].to_vec()));
        pos = end + 1;
    }
    Ok(files)
}

/// The current branch's head after an export, and its name.
struct Exported {
    head: Option<String>,
    branch: String,
}

/// Write the project files to the current branch when they differ from it.
/// `head` is None for a project with no files and no commits.
async fn export(
    state: &AppState,
    project_id: Uuid,
    repo: &PathBuf,
    merge_parent: Option<&str>,
    message: &str,
) -> Result<Exported, ApiError> {
    // Unchanged since the last export: nothing to read or write. Every git
    // request (clone and fetch make two) passes here, and reading all files
    // from a remote database costs seconds.
    let (fp, last_fp, last_commit, branch) = files_fingerprint(state, project_id).await?;
    let head = rev(repo, &format!("refs/heads/{branch}")).await;
    if merge_parent.is_none() && head.is_some() && last_fp.as_deref() == Some(fp.as_str()) && last_commit == head {
        return Ok(Exported { head, branch });
    }
    let files = project_files(state, project_id).await?;
    let head_tree = rev(repo, &format!("refs/heads/{branch}^{{tree}}")).await;
    let tree = files_tree(&files);
    if merge_parent.is_none() && (head_tree.as_deref() == Some(tree.as_str()) || (head.is_none() && files.is_empty())) {
        save_synced(state, project_id, head.as_deref(), Some(&fp)).await?;
        return Ok(Exported { head, branch });
    }
    let now = chrono::Utc::now().timestamp();
    let mut stream: Vec<u8> = Vec::new();
    stream.extend_from_slice(
        format!(
            "commit refs/heads/{branch}\ncommitter ThoTeX <noreply@thotex> {now} +0000\ndata {}\n{message}\n",
            message.len()
        )
        .as_bytes(),
    );
    if let Some(h) = &head {
        stream.extend_from_slice(format!("from {h}\n").as_bytes());
    }
    if let Some(m) = merge_parent {
        stream.extend_from_slice(format!("merge {m}\n").as_bytes());
    }
    stream.extend_from_slice(b"deleteall\n");
    for (path, data) in &files {
        stream.extend_from_slice(format!("M 100644 inline {path}\ndata {}\n", data.len()).as_bytes());
        stream.extend_from_slice(data);
        stream.push(b'\n');
    }
    run(repo, &["fast-import", "--quiet", "--done"], Some([stream, b"done\n".to_vec()].concat()))
        .await
        .map_err(internal)?;
    let new_head = rev(repo, &format!("refs/heads/{branch}")).await;
    // `fp` was taken before the files were read: if they changed in between,
    // the next request sees a different fingerprint and exports again.
    save_synced(state, project_id, new_head.as_deref(), Some(&fp)).await?;
    Ok(Exported { head: new_head, branch })
}

/// Fingerprint of the project's files (computed in the database, so no file
/// content travels), plus the fingerprint and commit stored at the last
/// export and the current branch.
async fn files_fingerprint(state: &AppState, project_id: Uuid) -> Result<(String, Option<String>, Option<String>, String), ApiError> {
    sqlx::query_as(
        "SELECT (SELECT md5(coalesce(string_agg(path || ':' || md5(content) || ':' || coalesce(md5(content_bytes), ''), '/' ORDER BY path), ''))
                   FROM files WHERE project_id = $1),
                g.files_fp, g.synced_commit, coalesce(g.branch, 'main')
         FROM (SELECT 1) one LEFT JOIN git_state g ON g.project_id = $1",
    )
    .bind(project_id)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::internal)
}

/// `files_fp` None: the files are not known to match (after a push merged
/// into them), so the next export compares them in full.
async fn save_synced(state: &AppState, project_id: Uuid, commit: Option<&str>, files_fp: Option<&str>) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO git_state (project_id, synced_commit, files_fp, updated_at) VALUES ($1, $2, $3, now())
         ON CONFLICT (project_id) DO UPDATE SET synced_commit = EXCLUDED.synced_commit, files_fp = EXCLUDED.files_fp, updated_at = now()",
    )
    .bind(project_id)
    .bind(commit)
    .bind(files_fp)
    .execute(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    Ok(())
}

async fn synced(state: &AppState, project_id: Uuid) -> Result<Option<String>, ApiError> {
    let row: Option<(Option<String>,)> = sqlx::query_as("SELECT synced_commit FROM git_state WHERE project_id = $1")
        .bind(project_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(row.and_then(|(c,)| c))
}

// ---- three-way merge into the project ----

fn merge_text(base: &str, ours: &str, theirs: &str, label: &str) -> Result<String, String> {
    let mut opts = diffy::MergeOptions::new();
    opts.set_conflict_style(diffy::ConflictStyle::Merge);
    let relabel = |s: String| {
        let mut out = s
            .lines()
            .map(|l| {
                if l.starts_with("<<<<<<< ") {
                    "<<<<<<< ThoTeX".to_string()
                } else if l.starts_with(">>>>>>> ") {
                    format!(">>>>>>> {label}")
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        if s.ends_with('\n') {
            out.push('\n');
        }
        out
    };
    opts.merge(base, ours, theirs).map_err(relabel)
}

/// Bring `theirs` (a commit's files) into the project, three-way against
/// `base`. Returns a summary like a GitHub pull.
async fn merge_into_project(
    state: &AppState,
    project_id: Uuid,
    actor: Uuid,
    base: Vec<(String, Vec<u8>)>,
    theirs: Vec<(String, Vec<u8>)>,
    label: &str,
) -> Result<Value, ApiError> {
    let base: HashMap<String, Vec<u8>> = base.into_iter().collect();
    let theirs: HashMap<String, Vec<u8>> = theirs.into_iter().collect();
    let ours: HashMap<String, Vec<u8>> = project_files(state, project_id).await?.into_iter().collect();
    let mut paths: BTreeSet<&String> = BTreeSet::new();
    paths.extend(base.keys());
    paths.extend(theirs.keys());
    paths.extend(ours.keys());

    let mut writes: Vec<(String, Vec<u8>)> = Vec::new();
    let mut deletes: Vec<String> = Vec::new();
    let mut conflicts: Vec<Value> = Vec::new();
    for path in paths {
        let (b, t, o) = (base.get(path), theirs.get(path), ours.get(path));
        if t == b || o == t {
            continue;
        }
        if o == b {
            match t {
                Some(data) => writes.push((path.clone(), data.clone())),
                None => deletes.push(path.clone()),
            }
            continue;
        }
        match (o, t) {
            (Some(_), None) => conflicts.push(json!({ "path": path, "resolution": "deleted there, kept ThoTeX version" })),
            (None, Some(data)) => {
                conflicts.push(json!({ "path": path, "resolution": "deleted in ThoTeX, restored their version" }));
                writes.push((path.clone(), data.clone()));
            }
            (Some(od), Some(td)) => {
                let texts = (std::str::from_utf8(od), std::str::from_utf8(td));
                if let (Ok(os), Ok(ts)) = texts {
                    let bs = b.and_then(|x| std::str::from_utf8(x).ok()).unwrap_or("");
                    match merge_text(bs, os, ts, label) {
                        Ok(merged) => {
                            if merged.as_bytes() != od.as_slice() {
                                writes.push((path.clone(), merged.into_bytes()));
                            }
                            conflicts.push(json!({ "path": path, "resolution": "merged" }));
                        }
                        Err(marked) => {
                            writes.push((path.clone(), marked.into_bytes()));
                            conflicts.push(json!({ "path": path, "resolution": "conflict markers" }));
                        }
                    }
                } else {
                    conflicts.push(json!({ "path": path, "resolution": "binary file changed on both sides, kept ThoTeX version" }));
                }
            }
            (None, None) => {}
        }
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    set_actor(&mut tx, actor).await?;
    let mut updated = Vec::new();
    let mut skipped = Vec::new();
    for (path, data) in writes {
        if thotex_common::validate_relative_path(&path).is_err() {
            skipped.push(json!({ "path": path, "reason": "invalid path" }));
            continue;
        }
        let stored = match classify(&path, data) {
            Ok(s) => s,
            Err(reason) => {
                skipped.push(json!({ "path": path, "reason": reason }));
                continue;
            }
        };
        let blocked: Option<(i32,)> = sqlx::query_as(
            "SELECT 1::int4 FROM files WHERE project_id = $1
               AND (starts_with(path, $2 || '/') OR starts_with($2, path || '/')) LIMIT 1",
        )
        .bind(project_id)
        .bind(&path)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
        if blocked.is_some() {
            skipped.push(json!({ "path": path, "reason": "a file and a folder share this path" }));
            continue;
        }
        let (content, bytes, mime) = match &stored {
            Stored::Text(t) => (t.as_str(), None, None),
            Stored::Binary(b) => ("", Some(b.as_slice()), Some(mime_for(&path))),
        };
        match write_file(&mut tx, project_id, &path, content, bytes, mime).await? {
            Some(_) => updated.push(path),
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
    tx.commit().await.map_err(ApiError::internal)?;
    let clashes = conflicts.iter().filter(|c| c["resolution"] != "merged").count();
    Ok(json!({
        "updated": updated, "deleted": deletes, "conflicts": conflicts,
        "conflict_count": clashes, "skipped": skipped,
    }))
}

/// After a push: merge the current branch's new head into the project.
async fn import_branch(state: &AppState, project_id: Uuid, actor: Uuid, repo: &PathBuf, branch: &str) -> Result<(), ApiError> {
    let Some(head) = rev(repo, &format!("refs/heads/{branch}")).await else { return Ok(()) };
    let base_commit = synced(state, project_id).await?;
    if base_commit.as_deref() == Some(head.as_str()) {
        return Ok(());
    }
    let base = match &base_commit {
        Some(c) => commit_files(repo, c).await.unwrap_or_default(),
        None => Vec::new(),
    };
    let theirs = commit_files(repo, &head).await.map_err(internal)?;
    let summary = merge_into_project(state, project_id, actor, base, theirs, "Git").await?;
    save_synced(state, project_id, Some(&head), None).await?;
    println!("git: push to {project_id} merged: {summary}");
    Ok(())
}

// ---- smart HTTP ----

/// Git token from HTTP Basic auth (the password, or the user name when the
/// password is empty).
fn basic_token(headers: &HeaderMap) -> Option<String> {
    let v = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let b64 = v.strip_prefix("Basic ").or_else(|| v.strip_prefix("basic "))?;
    let raw = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    let text = String::from_utf8(raw).ok()?;
    let (user, pass) = text.split_once(':').unwrap_or((text.as_str(), ""));
    let t = if pass.is_empty() { user } else { pass };
    (!t.is_empty()).then(|| t.to_string())
}

fn hash_token(token: &str) -> String {
    hex::encode(<Sha256 as sha2::Digest>::digest(token.as_bytes()))
}

fn challenge() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Basic realm=\"ThoTeX git\"")],
        "authentication required: use a ThoTeX git token as the password\n",
    )
        .into_response()
}

fn plain(status: StatusCode, msg: &str) -> Response {
    (status, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], format!("{msg}\n")).into_response()
}

async fn smart(
    State(state): State<AppState>,
    Path(repo_name): Path<String>,
    method: Method,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    uri: axum::http::Uri,
    body: Body,
) -> Response {
    let Some(project_id) = repo_name.strip_suffix(".git").unwrap_or(&repo_name).parse::<Uuid>().ok() else {
        return plain(StatusCode::NOT_FOUND, "repository not found");
    };
    let query = query.unwrap_or_default();
    let path = uri.path();
    let rest = path.split_once(&repo_name).map(|(_, r)| r.trim_start_matches('/')).unwrap_or("").to_string();
    let push = rest == "git-receive-pack" || query.contains("service=git-receive-pack");

    let Some(token) = basic_token(&headers) else { return challenge() };
    let user: Option<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE git_tokens SET last_used_at = now() WHERE token_hash = $1 RETURNING id, user_id",
    )
    .bind(hash_token(&token))
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    let Some((_, user_id)) = user else { return challenge() };
    let role = match project_role(&state, user_id, project_id).await {
        Ok(r) => r,
        Err(_) => return plain(StatusCode::NOT_FOUND, "repository not found"),
    };
    if push && role == Role::Viewer {
        return plain(StatusCode::FORBIDDEN, "view-only access: pushing is not allowed");
    }

    let repo = match ensure_repo(project_id).await {
        Ok(r) => r,
        Err(_) => return plain(StatusCode::INTERNAL_SERVER_ERROR, "repository unavailable"),
    };
    let lock = lock_for(project_id);
    let _guard = lock.lock().await;
    // The repository shows the project as it is now.
    let branch = match export(&state, project_id, &repo, None, "Changes from ThoTeX").await {
        Ok(e) => e.branch,
        Err(_) => return plain(StatusCode::INTERNAL_SERVER_ERROR, "could not prepare the repository"),
    };
    let head_before = rev(&repo, &format!("refs/heads/{branch}")).await;

    let mut cmd = git_cmd(None);
    cmd.arg("http-backend")
        .env("GIT_PROJECT_ROOT", git_root())
        .env("GIT_HTTP_EXPORT_ALL", "1")
        .env("PATH_INFO", format!("/{project_id}.git/{rest}"))
        .env("REQUEST_METHOD", method.as_str())
        .env("QUERY_STRING", &query)
        .env("REMOTE_USER", user_id.to_string())
        .env("REMOTE_ADDR", "127.0.0.1")
        .env("GIT_HTTP_MAX_REQUEST_BUFFER", "100M")
        .stdin(Stdio::piped());
    if let Some(ct) = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()) {
        cmd.env("CONTENT_TYPE", ct);
    }
    if let Some(enc) = headers.get(header::CONTENT_ENCODING).and_then(|v| v.to_str().ok()) {
        cmd.env("HTTP_CONTENT_ENCODING", enc);
    }
    if let Some(p) = headers.get("git-protocol").and_then(|v| v.to_str().ok()) {
        cmd.env("GIT_PROTOCOL", p);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("git: http-backend: {e}");
            return plain(StatusCode::INTERNAL_SERVER_ERROR, "git is not available on this server");
        }
    };
    let mut stdin = child.stdin.take();
    let mut stdout = child.stdout.take();
    let feeder = tokio::spawn(async move {
        let mut total = 0usize;
        let mut stream = body.into_data_stream();
        let mut ok = true;
        if let Some(w) = stdin.as_mut() {
            while let Some(chunk) = stream.next().await {
                let Ok(chunk) = chunk else {
                    ok = false;
                    break;
                };
                total += chunk.len();
                if total > MAX_PUSH_BYTES || w.write_all(&chunk).await.is_err() {
                    ok = false;
                    break;
                }
            }
            let _ = w.shutdown().await;
        }
        drop(stdin);
        ok
    });
    let mut out: Vec<u8> = Vec::new();
    if let Some(r) = stdout.as_mut() {
        let mut limited = r.take(MAX_GIT_OUTPUT as u64);
        let _ = limited.read_to_end(&mut out).await;
    }
    let fed = feeder.await.unwrap_or(false);
    let status = child.wait().await.ok();
    if !fed {
        return plain(StatusCode::PAYLOAD_TOO_LARGE, "push too large or interrupted");
    }
    if status.is_some_and(|s| !s.success()) && out.is_empty() {
        return plain(StatusCode::INTERNAL_SERVER_ERROR, "git failed");
    }

    // A push to the current branch is merged into the project.
    if rest == "git-receive-pack" {
        let head_after = rev(&repo, &format!("refs/heads/{branch}")).await;
        if head_after != head_before {
            if let Err(e) = import_branch(&state, project_id, user_id, &repo, &branch).await {
                let _ = e;
                eprintln!("git: import of {project_id} failed");
            }
        }
    }
    cgi_response(out)
}

/// Turn CGI output (headers, blank line, body) into a response.
fn cgi_response(out: Vec<u8>) -> Response {
    let split = out
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (i, 4))
        .or_else(|| out.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2)));
    let Some((at, sep)) = split else {
        return plain(StatusCode::BAD_GATEWAY, "unexpected git output");
    };
    let head = String::from_utf8_lossy(&out[..at]).to_string();
    let body = Bytes::copy_from_slice(&out[at + sep..]);
    let mut status = StatusCode::OK;
    let mut resp = Response::new(Body::from(body));
    for line in head.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if k.eq_ignore_ascii_case("status") {
            if let Some(code) = v.split(' ').next().and_then(|c| c.parse::<u16>().ok()) {
                status = StatusCode::from_u16(code).unwrap_or(StatusCode::OK);
            }
        } else if let (Ok(name), Ok(value)) = (header::HeaderName::try_from(k), HeaderValue::from_str(v)) {
            resp.headers_mut().insert(name, value);
        }
    }
    *resp.status_mut() = status;
    resp
}

// ---- JSON API: tokens ----

async fn list_tokens(State(state): State<AppState>, auth: AuthUser) -> Result<Json<Value>, ApiError> {
    let rows: Vec<(Uuid, String, chrono::DateTime<chrono::Utc>, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT id, label, created_at, last_used_at FROM git_tokens WHERE user_id = $1 ORDER BY created_at DESC",
    )
    .bind(auth.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let list: Vec<Value> = rows
        .into_iter()
        .map(|(id, label, created_at, last_used_at)| json!({ "id": id, "label": label, "created_at": created_at, "last_used_at": last_used_at }))
        .collect();
    Ok(Json(json!({ "data": { "tokens": list } })))
}

#[derive(Deserialize, Default)]
struct TokenRequest {
    #[serde(default)]
    label: Option<String>,
}

async fn create_token(State(state): State<AppState>, auth: AuthUser, body: Bytes) -> Result<(StatusCode, Json<Value>), ApiError> {
    let req: TokenRequest = if body.is_empty() {
        TokenRequest::default()
    } else {
        serde_json::from_slice(&body).map_err(|_| ApiError::bad_request("INVALID_BODY", "expected {\"label\": \"…\"}"))?
    };
    let label: String = req.label.unwrap_or_default().trim().chars().take(80).collect();
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM git_tokens WHERE user_id = $1")
        .bind(auth.user_id)
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    if n >= MAX_TOKENS_PER_USER {
        return Err(ApiError::bad_request("TOO_MANY_TOKENS", format!("at most {MAX_TOKENS_PER_USER} git tokens; delete one first")));
    }
    let mut raw = [0u8; 20];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut raw);
    let token = format!("thx_{}", hex::encode(raw));
    let (id,): (Uuid,) = sqlx::query_as("INSERT INTO git_tokens (user_id, token_hash, label) VALUES ($1, $2, $3) RETURNING id")
        .bind(auth.user_id)
        .bind(hash_token(&token))
        .bind(&label)
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok((StatusCode::CREATED, Json(json!({ "data": { "id": id, "label": label, "token": token } }))))
}

async fn delete_token(State(state): State<AppState>, auth: AuthUser, Path(token_id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let r = sqlx::query("DELETE FROM git_tokens WHERE id = $1 AND user_id = $2")
        .bind(token_id)
        .bind(auth.user_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    if r.rows_affected() == 0 {
        return Err(ApiError::not_found("token"));
    }
    Ok(Json(json!({ "data": { "deleted": true } })))
}

// ---- JSON API: repository and branches ----

/// Repository path for `git clone` and whether git works on this server.
async fn repo_info(State(state): State<AppState>, auth: AuthUser, Path(project_id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    let role = require_read(&state, auth.user_id, project_id).await?;
    let version = git_cmd(None).arg("--version").output().await.ok().filter(|o| o.status.success());
    Ok(Json(json!({ "data": {
        "path": format!("/git/{project_id}.git"),
        "available": version.is_some(),
        "can_push": role.can_write(),
    } })))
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

/// Text files of a branch (for comparing with it), with `main` brought up to
/// date with the project first. NO_BRANCH when it does not exist.
pub(crate) async fn branch_text_files(state: &AppState, project_id: Uuid, name: &str) -> Result<Vec<(String, Vec<u8>)>, ApiError> {
    let name = valid_branch(name)?;
    let (repo, lock) = prepared(state, project_id).await?;
    let _g = lock.lock().await;
    export(state, project_id, &repo, None, "Changes from ThoTeX").await?;
    let commit = rev(&repo, &format!("refs/heads/{name}"))
        .await
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "NO_BRANCH", "no such branch"))?;
    let files = commit_files(&repo, &commit).await.map_err(internal)?;
    Ok(files.into_iter().filter(|(_, b)| std::str::from_utf8(b).is_ok() && !b.contains(&0)).collect())
}

/// Repository with `main` matching the project, under the project lock.
async fn prepared(_state: &AppState, project_id: Uuid) -> Result<(PathBuf, Arc<tokio::sync::Mutex<()>>), ApiError> {
    let repo = ensure_repo(project_id).await?;
    Ok((repo, lock_for(project_id)))
}

async fn list_branches(State(state): State<AppState>, auth: AuthUser, Path(project_id): Path<Uuid>) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let (repo, lock) = prepared(&state, project_id).await?;
    let _g = lock.lock().await;
    let current = export(&state, project_id, &repo, None, "Changes from ThoTeX").await?.branch;
    let out = run(
        &repo,
        &["for-each-ref", "--sort=-committerdate", "--format=%(refname:short)%00%(objectname)%00%(committerdate:iso-strict)%00%(subject)", "refs/heads"],
        None,
    )
    .await
    .map_err(internal)?;
    let mut list = Vec::new();
    for line in String::from_utf8_lossy(&out).lines() {
        let parts: Vec<&str> = line.split('\0').collect();
        if parts.len() < 4 {
            continue;
        }
        let (name, sha, date, subject) = (parts[0], parts[1], parts[2], parts[3]);
        let (mut ahead, mut behind) = (0u64, 0u64);
        if name != current {
            if let Ok(c) = run(&repo, &["rev-list", "--left-right", "--count", &format!("refs/heads/{current}...{sha}")], None).await {
                let s = String::from_utf8_lossy(&c);
                let mut it = s.split_whitespace();
                behind = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                ahead = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
            }
        }
        list.push(json!({ "name": name, "commit": sha, "date": date, "subject": subject, "ahead": ahead, "behind": behind, "current": name == current }));
    }
    Ok(Json(json!({ "data": { "current": current, "branches": list } })))
}

#[derive(Deserialize)]
struct BranchBody {
    name: String,
}

#[derive(Deserialize)]
struct BranchQuery {
    name: String,
}

async fn create_branch(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<BranchBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let name = valid_branch(&body.name)?;
    if name == "HEAD" {
        return Err(ApiError::bad_request("INVALID_BRANCH", "invalid branch name"));
    }
    let (repo, lock) = prepared(&state, project_id).await?;
    let _g = lock.lock().await;
    let Some(head) = export(&state, project_id, &repo, None, "Changes from ThoTeX").await?.head else {
        return Err(ApiError::bad_request("EMPTY_PROJECT", "the project has no files yet"));
    };
    if rev(&repo, &format!("refs/heads/{name}")).await.is_some() {
        return Err(ApiError::conflict("BRANCH_EXISTS", "that branch already exists"));
    }
    run(&repo, &["update-ref", &format!("refs/heads/{name}"), &head, ""], None)
        .await
        .map_err(|e| ApiError::bad_request("INVALID_BRANCH", format!("git refused the name: {e}")))?;
    Ok((StatusCode::CREATED, Json(json!({ "data": { "name": name, "commit": head } }))))
}

async fn delete_branch(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(q): Query<BranchQuery>,
) -> Result<Json<Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let name = valid_branch(&q.name)?;
    let (repo, lock) = prepared(&state, project_id).await?;
    let _g = lock.lock().await;
    if name == current_branch(&state, project_id).await? {
        return Err(ApiError::bad_request("PROTECTED_BRANCH", "the project is on this branch; switch to another branch first"));
    }
    if rev(&repo, &format!("refs/heads/{name}")).await.is_none() {
        return Err(ApiError::not_found("branch"));
    }
    run(&repo, &["update-ref", "-d", &format!("refs/heads/{name}")], None).await.map_err(internal)?;
    Ok(Json(json!({ "data": { "deleted": name } })))
}

/// Files that differ between the project (its current branch) and a branch.
async fn compare_branch(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(q): Query<BranchQuery>,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let name = valid_branch(&q.name)?;
    let (repo, lock) = prepared(&state, project_id).await?;
    let _g = lock.lock().await;
    let current = export(&state, project_id, &repo, None, "Changes from ThoTeX").await?.branch;
    if rev(&repo, &format!("refs/heads/{name}")).await.is_none() {
        return Err(ApiError::not_found("branch"));
    }
    let out = run(&repo, &["diff", "--name-status", "-z", &format!("refs/heads/{current}...refs/heads/{name}")], None)
        .await
        .map_err(internal)?;
    let fields: Vec<String> = out
        .split(|b| *b == 0)
        .filter(|f| !f.is_empty())
        .map(|f| String::from_utf8_lossy(f).to_string())
        .collect();
    let mut changes = Vec::new();
    let mut i = 0;
    while i + 1 < fields.len() {
        let status = fields[i].clone();
        // Renames/copies carry two paths.
        let step = if status.starts_with('R') || status.starts_with('C') { 3 } else { 2 };
        changes.push(json!({ "status": status.chars().next().unwrap_or('M').to_string(), "path": fields[i + step - 1] }));
        i += step;
    }
    Ok(Json(json!({ "data": { "branch": name, "changes": changes } })))
}

#[derive(Deserialize)]
struct CommitsQuery {
    #[serde(default)]
    branch: Option<String>,
}

/// Commits on a branch of the project's repository, newest first (History →
/// Git). The project's current files are exported first, so the list is
/// up to date.
async fn list_commits(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Query(q): Query<CommitsQuery>,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let asked = match q.branch.as_deref().map(str::trim).filter(|b| !b.is_empty()) {
        Some(b) => Some(valid_branch(b)?),
        None => None,
    };
    let (repo, lock) = prepared(&state, project_id).await?;
    let _g = lock.lock().await;
    let current = export(&state, project_id, &repo, None, "Changes from ThoTeX").await?.branch;
    let name = asked.unwrap_or_else(|| current.clone());
    if rev(&repo, &format!("refs/heads/{name}")).await.is_none() {
        // A project with no files has no commits yet.
        if name == current {
            return Ok(Json(json!({ "data": { "branch": name, "commits": [] } })));
        }
        return Err(ApiError::not_found("branch"));
    }
    let out = run(
        &repo,
        &["log", "-n", "100", "--format=%H%x00%an%x00%cI%x00%P%x00%s%x1e", &format!("refs/heads/{name}")],
        None,
    )
    .await
    .map_err(internal)?;
    let commits: Vec<Value> = String::from_utf8_lossy(&out)
        .split('\u{1e}')
        .filter_map(|rec| {
            let rec = rec.trim_start_matches('\n');
            let parts: Vec<&str> = rec.split('\0').collect();
            (parts.len() >= 5).then(|| {
                json!({
                    "sha": parts[0],
                    "author": parts[1],
                    "date": parts[2],
                    "merge": parts[3].split_whitespace().count() > 1,
                    "message": parts[4],
                })
            })
        })
        .collect();
    Ok(Json(json!({ "data": { "branch": name, "current": current, "commits": commits } })))
}

/// Files a commit changed (against its first parent).
async fn commit_changes(
    State(state): State<AppState>,
    auth: AuthUser,
    Path((project_id, sha)): Path<(Uuid, String)>,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    if !(7..=40).contains(&sha.len()) || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request("INVALID_COMMIT", "invalid commit id"));
    }
    let (repo, _lock) = prepared(&state, project_id).await?;
    let Some(full) = rev(&repo, &format!("{sha}^{{commit}}")).await else {
        return Err(ApiError::not_found("commit"));
    };
    let out = run(&repo, &["diff-tree", "-r", "--root", "--no-commit-id", "--name-status", "-z", "-m", "--first-parent", &full], None)
        .await
        .map_err(internal)?;
    let fields: Vec<String> = out
        .split(|b| *b == 0)
        .filter(|f| !f.is_empty())
        .map(|f| String::from_utf8_lossy(f).to_string())
        .collect();
    let mut files = Vec::new();
    let mut i = 0;
    while i + 1 < fields.len() {
        let status = fields[i].clone();
        let step = if status.starts_with('R') || status.starts_with('C') { 3 } else { 2 };
        if i + step - 1 >= fields.len() {
            break;
        }
        files.push(json!({ "status": status.chars().next().unwrap_or('M').to_string(), "path": fields[i + step - 1] }));
        i += step;
    }
    Ok(Json(json!({ "data": { "sha": full, "files": files } })))
}

/// Merge a branch into the project (three-way against the merge base) and
/// record a merge commit on the current branch.
async fn merge_branch(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<BranchBody>,
) -> Result<Json<Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let name = valid_branch(&body.name)?;
    let (repo, lock) = prepared(&state, project_id).await?;
    let _g = lock.lock().await;
    let current = export(&state, project_id, &repo, None, "Changes from ThoTeX").await?.branch;
    if name == current {
        return Err(ApiError::bad_request("INVALID_BRANCH", "the project is already on this branch"));
    }
    let Some(tip) = rev(&repo, &format!("refs/heads/{name}")).await else {
        return Err(ApiError::not_found("branch"));
    };
    let base = run(&repo, &["merge-base", &format!("refs/heads/{current}"), &tip], None)
        .await
        .map(|o| String::from_utf8_lossy(&o).trim().to_string())
        .ok();
    if base.as_deref() == Some(tip.as_str()) {
        return Ok(Json(json!({ "data": { "merged": false, "reason": "the branch has nothing new" } })));
    }
    let base_files = match &base {
        Some(b) => commit_files(&repo, b).await.map_err(internal)?,
        None => Vec::new(),
    };
    let theirs = commit_files(&repo, &tip).await.map_err(internal)?;
    let summary = merge_into_project(&state, project_id, auth.user_id, base_files, theirs, &name).await?;
    let commit = export(&state, project_id, &repo, Some(tip.as_str()), &format!("Merge branch '{name}'")).await?.head;
    let mut out = summary;
    out["merged"] = json!(true);
    out["commit"] = json!(commit);
    Ok(Json(json!({ "data": out })))
}

async fn current_branch(state: &AppState, project_id: Uuid) -> Result<String, ApiError> {
    let row: Option<(String,)> = sqlx::query_as("SELECT branch FROM git_state WHERE project_id = $1")
        .bind(project_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    Ok(row.map_or_else(|| "main".to_string(), |(b,)| b))
}

/// Make the project's files exactly `target` (writes, creations and
/// deletions; every change is kept in the file history). Returns the same
/// summary as a merge.
pub(crate) async fn replace_project_files(
    state: &AppState,
    project_id: Uuid,
    actor: Uuid,
    target: Vec<(String, Vec<u8>)>,
    label: &str,
) -> Result<Value, ApiError> {
    // With the current files as the base, every difference is "changed only
    // on their side" and is applied as is.
    let current = project_files(state, project_id).await?;
    merge_into_project(state, project_id, actor, current, target, label).await
}

/// Switch the project to another branch: the current files are committed
/// to the current branch first, then replaced by the branch's files.
async fn switch_branch(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<BranchBody>,
) -> Result<Json<Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    let name = valid_branch(&body.name)?;
    let (repo, lock) = prepared(&state, project_id).await?;
    let _g = lock.lock().await;
    let current = export(&state, project_id, &repo, None, "Changes from ThoTeX").await?.branch;
    if name == current {
        return Ok(Json(json!({ "data": { "switched": false, "branch": name } })));
    }
    let Some(tip) = rev(&repo, &format!("refs/heads/{name}")).await else {
        return Err(ApiError::not_found("branch"));
    };
    let files = commit_files(&repo, &tip).await.map_err(internal)?;
    let mut out = replace_project_files(&state, project_id, auth.user_id, files, &name).await?;
    // Unknown fingerprint: the next export compares the files in full (and
    // commits anything that could not be written, so nothing is lost).
    sqlx::query(
        "INSERT INTO git_state (project_id, synced_commit, files_fp, branch, updated_at) VALUES ($1, $2, NULL, $3, now())
         ON CONFLICT (project_id) DO UPDATE SET synced_commit = EXCLUDED.synced_commit, files_fp = NULL, branch = EXCLUDED.branch, updated_at = now()",
    )
    .bind(project_id)
    .bind(&tip)
    .bind(&name)
    .execute(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    // Clones check out the branch the project is on.
    let _ = run(&repo, &["symbolic-ref", "HEAD", &format!("refs/heads/{name}")], None).await;
    out["switched"] = json!(true);
    out["branch"] = json!(name);
    out["from"] = json!(current);
    out["commit"] = json!(tip);
    Ok(Json(json!({ "data": out })))
}

#[derive(Deserialize)]
struct RestoreBody {
    sha: String,
}

pub(crate) fn valid_sha(sha: &str) -> Result<(), ApiError> {
    if (7..=40).contains(&sha.len()) && sha.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(ApiError::bad_request("INVALID_COMMIT", "invalid commit id"))
    }
}

/// Restore the project to the files of a commit, recorded as a new commit
/// on the current branch (the state before it stays in history).
async fn restore_commit(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<RestoreBody>,
) -> Result<Json<Value>, ApiError> {
    require_write(&state, auth.user_id, project_id).await?;
    valid_sha(&body.sha)?;
    let (repo, lock) = prepared(&state, project_id).await?;
    let _g = lock.lock().await;
    export(&state, project_id, &repo, None, "Changes from ThoTeX").await?;
    let Some(full) = rev(&repo, &format!("{}^{{commit}}", body.sha)).await else {
        return Err(ApiError::not_found("commit"));
    };
    let files = commit_files(&repo, &full).await.map_err(internal)?;
    let mut out = replace_project_files(&state, project_id, auth.user_id, files, "Git").await?;
    let commit = export(&state, project_id, &repo, None, &format!("Restore to {}", &full[..7])).await?.head;
    out["restored"] = json!(full);
    out["commit"] = json!(commit);
    Ok(Json(json!({ "data": out })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_sha_matches_git() {
        // Checked against `git fast-import` + `git rev-parse main^{tree}`.
        let files: Vec<(String, Vec<u8>)> = vec![
            ("main.tex".into(), b"\\documentclass{article}\n".to_vec()),
            ("chapters/a.tex".into(), b"A\n".to_vec()),
            ("chapters/b-c.tex".into(), b"B\n".to_vec()),
            ("chapters.tex".into(), b"x\n".to_vec()),
            ("img/logo.png".into(), vec![0, 1, 2, 255]),
            ("a b.tex".into(), b"space\n".to_vec()),
        ];
        assert_eq!(files_tree(&files), "88349bf460ceb50854222f69a5a050f4248619f6");
    }

    #[test]
    fn cgi_output_is_parsed() {
        let r = cgi_response(b"Status: 403 Forbidden\r\nContent-Type: text/plain\r\n\r\nno".to_vec());
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "text/plain");
    }

    #[test]
    fn basic_auth_token() {
        let mut h = HeaderMap::new();
        let v = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode("x:thx_abc"));
        h.insert(header::AUTHORIZATION, HeaderValue::from_str(&v).unwrap());
        assert_eq!(basic_token(&h).as_deref(), Some("thx_abc"));
    }
}
