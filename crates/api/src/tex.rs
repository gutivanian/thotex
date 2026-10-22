//! TeX tools: the live code check (chktex), installed packages with their
//! CTAN documentation, the fonts XeLaTeX and LuaLaTeX can use, and the
//! build-queue tools — change-marked PDFs (latexdiff), exports (HTML, ODT,
//! arXiv package) and snippet previews — with their downloads.
//!
//! chktex runs here (it only reads its stdin: `-I0` stops it from following
//! \input), with a timeout and a concurrency limit. Everything that runs TeX
//! goes through the worker's sandbox.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path as FsPath, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use crate::{access::require_read, auth::AuthUser, builds::artifacts_dir, error::ApiError, AppState};

/// Largest text chktex is given.
const MAX_LINT_BYTES: usize = 1_048_576;
const MAX_LINT_RESULTS: usize = 500;
/// chktex runs per user and minute.
const LINT_RATE: u32 = 60;
/// Preview preamble and body limits.
const MAX_PREVIEW_PART: usize = 64 * 1024;
/// Older sides of a comparison: total size.
const MAX_OLD_BYTES: usize = 20 * 1024 * 1024;
/// Font files served for the font browser.
const MAX_FONT_BYTES: u64 = 40 * 1024 * 1024;
const MAX_FONT_FACES: usize = 5_000;
/// Export downloads (zipped on the fly).
const MAX_ZIP_BYTES: u64 = 200 * 1024 * 1024;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/tex/tools", get(tools))
        .route("/tex/packages", get(packages))
        .route("/tex/packages/{name}", get(package_info))
        .route("/tex/fonts", get(fonts))
        .route("/tex/fonts/{font_id}", get(font_file))
        .route("/projects/{id}/lint", post(lint))
        .route("/projects/{id}/diff", post(create_diff))
        .route("/projects/{id}/exports", post(create_export))
        .route("/projects/{id}/preview", post(create_preview))
        .route("/builds/{build_id}/export", get(download_export))
}

// ---- TeX Live ----

/// TeX Live's bin directory (`THOTEX_TEXBIN`, else the dev-VM install).
fn texbin() -> PathBuf {
    std::env::var_os("THOTEX_TEXBIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/home/hatch/texlive/2026/bin/x86_64-linux"))
}

fn tool_path(name: &str) -> Option<PathBuf> {
    let p = texbin().join(name);
    p.exists().then_some(p)
}

/// `<root>/<year>` from `<root>/<year>/bin/<arch>`.
fn tex_year_dir() -> Option<PathBuf> {
    texbin().parent()?.parent().map(FsPath::to_path_buf)
}

/// TEXMF trees to read ls-R and fonts from: `THOTEX_TEXMF` (colon-separated),
/// else a TeX Live install next to the bin directory, else the Debian / Ubuntu
/// packaged layout (container images).
fn texmf_roots() -> Vec<PathBuf> {
    if let Ok(list) = std::env::var("THOTEX_TEXMF") {
        return list.split(':').filter(|p| !p.is_empty()).map(PathBuf::from).collect();
    }
    let mut roots = Vec::new();
    if let Some(year) = tex_year_dir() {
        roots.push(year.join("texmf-dist"));
        if let Some(root) = year.parent() {
            roots.push(root.join("texmf-local"));
        }
    }
    for p in ["/usr/share/texlive/texmf-dist", "/usr/share/texmf", "/usr/local/share/texmf"] {
        roots.push(PathBuf::from(p));
    }
    roots.into_iter().filter(|p| p.is_dir()).collect()
}

async fn tools(_auth: AuthUser) -> Json<Value> {
    let inst = installed().await;
    let has = |n: &str| tool_path(n).is_some();
    Json(json!({ "data": {
        "lint": has("chktex"),
        "diff": has("latexdiff"),
        "html": has("make4ht"),
        "odt": has("make4ht"),
        "arxiv": has("latexpand"),
        "svg": has("dvisvgm"),
        "preview": inst.packages.binary_search(&"preview".to_string()).is_ok(),
    } }))
}

// ---- installed packages ----

#[derive(Default)]
struct Installed {
    packages: Vec<String>,
    classes: Vec<String>,
}

/// .sty and .cls names from TeX Live's ls-R databases (re-read hourly, so a
/// `tlmgr install` shows up without a restart).
async fn installed() -> Arc<Installed> {
    static CACHE: OnceLock<Mutex<Option<(Instant, Arc<Installed>)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Some((at, v)) = cache.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if at.elapsed() < Duration::from_secs(3600) {
            return v.clone();
        }
    }
    let v = Arc::new(tokio::task::spawn_blocking(scan_ls_r).await.unwrap_or_default());
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), v.clone()));
    v
}

fn scan_ls_r() -> Installed {
    let mut sty = BTreeSet::new();
    let mut cls = BTreeSet::new();
    for db in texmf_roots().into_iter().map(|r| r.join("ls-R")) {
        let Ok(text) = std::fs::read_to_string(&db) else { continue };
        for line in text.lines() {
            if line.ends_with(':') || line.starts_with('%') || line.contains(' ') {
                continue;
            }
            if let Some(n) = line.strip_suffix(".sty") {
                sty.insert(n.to_string());
            } else if let Some(n) = line.strip_suffix(".cls") {
                cls.insert(n.to_string());
            }
        }
    }
    Installed { packages: sty.into_iter().collect(), classes: cls.into_iter().collect() }
}

async fn packages(_auth: AuthUser) -> Json<Value> {
    let inst = installed().await;
    Json(json!({ "data": { "packages": inst.packages, "classes": inst.classes } }))
}

fn valid_package(name: &str) -> bool {
    !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Package description from CTAN, installed state and documentation links.
async fn package_info(_auth: AuthUser, Path(name): Path<String>) -> Result<Json<Value>, ApiError> {
    if !valid_package(&name) {
        return Err(ApiError::bad_request("INVALID_PACKAGE", "invalid package name"));
    }
    let inst = installed().await;
    let installed = inst.packages.binary_search(&name).is_ok() || inst.classes.binary_search(&name).is_ok();
    let (info, ctan) = ctan_info(&name).await;
    Ok(Json(json!({ "data": {
        "name": name,
        "installed": installed,
        "found": info.is_some(),
        "ctan": ctan,
        "caption": info.as_ref().map(|i| i.0.clone()),
        "description": info.as_ref().map(|i| i.1.clone()),
        "version": info.as_ref().and_then(|i| i.2.clone()),
        "doc_url": format!("https://texdoc.org/serve/{name}/0"),
        "ctan_url": format!("https://ctan.org/pkg/{name}"),
    } })))
}

type CtanInfo = Option<(String, String, Option<String>)>;

/// (caption, description, version) from CTAN's JSON API, cached a day, and
/// how the lookup went ("ok", "not found", or the failure).
async fn ctan_info(name: &str) -> (CtanInfo, String) {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, CtanInfo)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some((at, v)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(name) {
        if at.elapsed() < Duration::from_secs(24 * 3600) {
            return (v.clone(), "cached".into());
        }
    }
    // After a failure CTAN is left alone for a while, so hover cards (which
    // wait for this answer) still show the installed state at once.
    static DOWN_SINCE: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    let down = DOWN_SINCE.get_or_init(|| Mutex::new(None));
    if down.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
        return (None, "error: unreachable (retrying later)".into());
    }
    let sent = crate::refs::http()
        .get(format!("https://ctan.org/json/2.0/pkg/{name}"))
        .timeout(Duration::from_secs(6))
        .send()
        .await;
    let resp = match sent {
        Ok(r) => r,
        Err(e) => {
            *down.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
            let why = if e.is_timeout() { "timeout" } else if e.is_connect() { "connect failed" } else { "request failed" };
            return (None, format!("error: {why}"));
        }
    };
    let status = resp.status();
    let found = if status.is_success() {
        let Ok(v) = resp.json::<Value>().await else { return (None, "error: invalid JSON".into()) };
        (v.get("errors").is_none() && v["id"].is_string()).then(|| {
            let desc = v["descriptions"]
                .as_array()
                .and_then(|a| a.iter().find(|d| d["language"].is_null() || d["language"] == "en").or(a.first()))
                .and_then(|d| d["text"].as_str())
                .map(strip_html)
                .unwrap_or_default();
            let desc: String = desc.chars().take(700).collect();
            let version = v["version"]["number"].as_str().filter(|s| !s.is_empty()).map(str::to_string);
            (v["caption"].as_str().unwrap_or("").to_string(), desc, version)
        })
    } else if status == reqwest::StatusCode::NOT_FOUND {
        None
    } else {
        // Not cached: CTAN may answer next time.
        return (None, format!("error: HTTP {}", status.as_u16()));
    };
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() > 2000 {
        map.clear();
    }
    map.insert(name.to_string(), (Instant::now(), found.clone()));
    let note = if found.is_some() { "ok" } else { "not found" };
    (found, note.into())
}

fn strip_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- fonts ----

struct Face {
    file_id: String,
    family: String,
    style: String,
    path: PathBuf,
    source: &'static str,
}

/// OpenType / TrueType faces visible to the compiler (TeX Live's font tree
/// and the system fonts), read once.
async fn font_faces() -> Arc<Vec<Face>> {
    static FACES: tokio::sync::OnceCell<Arc<Vec<Face>>> = tokio::sync::OnceCell::const_new();
    FACES
        .get_or_init(|| async { Arc::new(tokio::task::spawn_blocking(scan_fonts).await.unwrap_or_default()) })
        .await
        .clone()
}

fn scan_fonts() -> Vec<Face> {
    let mut roots: Vec<(PathBuf, &'static str)> = Vec::new();
    for tree in texmf_roots() {
        for sub in ["fonts/opentype", "fonts/truetype"] {
            roots.push((tree.join(sub), "texlive"));
        }
    }
    roots.push((PathBuf::from("/usr/share/fonts"), "system"));
    roots.push((PathBuf::from("/usr/local/share/fonts"), "system"));
    let mut faces = Vec::new();
    let mut seen = BTreeSet::new();
    for (root, source) in roots {
        let mut stack = vec![(root, 0u8)];
        while let Some((dir, depth)) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for entry in rd.flatten() {
                let path = entry.path();
                let Ok(meta) = std::fs::metadata(&path) else { continue };
                if meta.is_dir() {
                    if depth < 8 {
                        stack.push((path, depth + 1));
                    }
                    continue;
                }
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                if !matches!(ext.as_str(), "otf" | "ttf" | "ttc" | "otc") || meta.len() > MAX_FONT_BYTES {
                    continue;
                }
                let Ok(real) = std::fs::canonicalize(&path) else { continue };
                if !seen.insert(real.clone()) {
                    continue;
                }
                let file_id = hex::encode(&Sha256::digest(real.to_string_lossy().as_bytes())[..8]);
                for (family, style) in read_font_names(&real) {
                    faces.push(Face { file_id: file_id.clone(), family, style, path: real.clone(), source });
                }
                if faces.len() >= MAX_FONT_FACES {
                    return faces;
                }
            }
        }
    }
    faces
}

fn be16(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]) as usize)
}

fn be32(b: &[u8], at: usize) -> Option<u64> {
    Some(u32::from_be_bytes([*b.get(at)?, *b.get(at + 1)?, *b.get(at + 2)?, *b.get(at + 3)?]) as u64)
}

/// (family, style) of every face in a font file (several in a collection).
fn read_font_names(path: &FsPath) -> Vec<(String, String)> {
    let Ok(mut f) = File::open(path) else { return Vec::new() };
    let mut head = [0u8; 12];
    if f.read_exact(&mut head).is_err() {
        return Vec::new();
    }
    let mut bases = Vec::new();
    if &head[0..4] == b"ttcf" {
        let n = be32(&head, 8).unwrap_or(0).min(64) as usize;
        let mut buf = vec![0u8; 4 * n];
        if f.read_exact(&mut buf).is_err() {
            return Vec::new();
        }
        bases.extend((0..n).filter_map(|i| be32(&buf, 4 * i)));
    } else {
        bases.push(0);
    }
    bases.into_iter().filter_map(|base| face_names(&mut f, base)).collect()
}

fn face_names(f: &mut File, base: u64) -> Option<(String, String)> {
    f.seek(SeekFrom::Start(base)).ok()?;
    let mut hdr = [0u8; 12];
    f.read_exact(&mut hdr).ok()?;
    let tables = be16(&hdr, 4)?;
    if tables > 256 {
        return None;
    }
    let mut recs = vec![0u8; 16 * tables];
    f.read_exact(&mut recs).ok()?;
    let rec = recs.chunks(16).find(|r| &r[0..4] == b"name")?;
    let (offset, len) = (be32(rec, 8)?, be32(rec, 12)?);
    if len > 1 << 20 {
        return None;
    }
    // Table offsets are from the start of the file, in collections too.
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut table = vec![0u8; len as usize];
    f.read_exact(&mut table).ok()?;
    parse_name_table(&table)
}

/// Typographic family (ID 16, else 1) and style (17, else 2), preferring
/// Windows English names.
fn parse_name_table(t: &[u8]) -> Option<(String, String)> {
    let count = be16(t, 2)?;
    let storage = be16(t, 4)?;
    let mut best: HashMap<usize, (u8, String)> = HashMap::new();
    for i in 0..count {
        let r = 6 + 12 * i;
        let (platform, encoding, lang, id, len, off) =
            (be16(t, r)?, be16(t, r + 2)?, be16(t, r + 4)?, be16(t, r + 6)?, be16(t, r + 8)?, be16(t, r + 10)?);
        if !matches!(id, 1 | 2 | 16 | 17) {
            continue;
        }
        let Some(bytes) = t.get(storage + off..storage + off + len) else { continue };
        let utf16 = |b: &[u8]| {
            let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units)
        };
        let (score, text) = match (platform, encoding) {
            (3, 1 | 10) => (if lang == 0x409 { 3 } else { 2 }, utf16(bytes)),
            (0, _) => (2, utf16(bytes)),
            (1, 0) => (1, bytes.iter().map(|&b| b as char).collect()),
            _ => continue,
        };
        let text = text.trim().to_string();
        if text.is_empty() {
            continue;
        }
        if best.get(&id).map_or(true, |(s, _)| score > *s) {
            best.insert(id, (score, text));
        }
    }
    let family = best.get(&16).or_else(|| best.get(&1))?.1.clone();
    let style = best.get(&17).or_else(|| best.get(&2)).map(|x| x.1.clone()).unwrap_or_else(|| "Regular".into());
    Some((family, style))
}

async fn fonts(_auth: AuthUser) -> Json<Value> {
    let faces = font_faces().await;
    let mut families: BTreeMap<(String, &'static str), Vec<Value>> = BTreeMap::new();
    for f in faces.iter() {
        families
            .entry((f.family.clone(), f.source))
            .or_default()
            .push(json!({ "style": f.style, "id": f.file_id }));
    }
    let list: Vec<Value> = families
        .into_iter()
        .map(|((family, source), styles)| json!({ "family": family, "source": source, "styles": styles }))
        .collect();
    Json(json!({ "data": { "fonts": list } }))
}

/// A font file, for previewing it in the browser.
async fn font_file(_auth: AuthUser, Path(font_id): Path<String>) -> Result<Response, ApiError> {
    let faces = font_faces().await;
    let face = faces.iter().find(|f| f.file_id == font_id).ok_or_else(|| ApiError::not_found("font"))?;
    let bytes = tokio::fs::read(&face.path).await.map_err(|_| ApiError::not_found("font"))?;
    let ext = face.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mime = match ext.as_str() {
        "otf" => "font/otf",
        "ttf" => "font/ttf",
        _ => "font/collection",
    };
    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=86400")],
        bytes,
    )
        .into_response())
}

// ---- code check ----

#[derive(Deserialize)]
struct LintBody {
    text: String,
}

fn lint_allowed(user: Uuid) -> bool {
    static HITS: OnceLock<Mutex<HashMap<Uuid, (u32, Instant)>>> = OnceLock::new();
    let mut map = HITS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    if map.len() > 10_000 {
        map.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(60));
    }
    let e = map.entry(user).or_insert((0, Instant::now()));
    if e.1.elapsed() >= Duration::from_secs(60) {
        *e = (0, Instant::now());
    }
    e.0 += 1;
    e.0 <= LINT_RATE
}

/// chktex warnings for a file's text: line, column (1-based), length.
async fn lint(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<LintBody>,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    if body.text.len() > MAX_LINT_BYTES {
        return Err(ApiError::bad_request("TEXT_TOO_LARGE", "the code check reads at most 1 MiB"));
    }
    let chktex = tool_path("chktex")
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "TOOL_MISSING", "chktex is not installed on the server"))?;
    if !lint_allowed(auth.user_id) {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED", "too many code checks; try again in a minute"));
    }
    static SLOTS: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    let _slot = SLOTS
        .get_or_init(|| tokio::sync::Semaphore::new(3))
        .acquire()
        .await
        .map_err(ApiError::internal)?;
    let dir = std::env::temp_dir().join("thotex-chktex");
    tokio::fs::create_dir_all(&dir).await.map_err(ApiError::internal)?;
    let mut child = tokio::process::Command::new(&chktex)
        .args(["-q", "-I0", "-f", "%l\t%c\t%d\t%n\t%k\t%m\n"])
        .current_dir(&dir)
        .env_clear()
        .env("HOME", &dir)
        .env("PATH", format!("{}:/usr/bin:/bin", texbin().display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(ApiError::internal)?;
    let mut stdin = child.stdin.take().ok_or_else(|| ApiError::internal("chktex stdin"))?;
    let text = body.text.into_bytes();
    tokio::spawn(async move {
        let _ = stdin.write_all(&text).await;
    });
    let out = tokio::time::timeout(Duration::from_secs(8), child.wait_with_output())
        .await
        .map_err(|_| ApiError::new(StatusCode::GATEWAY_TIMEOUT, "LINT_TIMEOUT", "the code check took too long"))?
        .map_err(ApiError::internal)?;
    let mut items = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let parts: Vec<&str> = line.splitn(6, '\t').collect();
        if parts.len() < 6 {
            continue;
        }
        let num = |s: &str| s.trim().parse::<u32>().unwrap_or(0);
        let severity = match parts[4].trim() {
            "Error" => "error",
            "Warning" => "warning",
            _ => "info",
        };
        items.push(json!({
            "line": num(parts[0]),
            "column": num(parts[1]),
            "length": num(parts[2]),
            "code": num(parts[3]),
            "severity": severity,
            "message": parts[5].trim(),
        }));
        if items.len() >= MAX_LINT_RESULTS {
            break;
        }
    }
    Ok(Json(json!({ "data": { "items": items } })))
}

// ---- build-queue tools ----

/// Engine, main document and active-build limit of a project.
async fn project_settings(state: &AppState, project_id: Uuid) -> Result<(String, Option<String>, i32), ApiError> {
    sqlx::query_as(
        "SELECT COALESCE(to_jsonb(p) ->> 'engine', 'xelatex'), to_jsonb(p) ->> 'root_file',
                COALESCE((to_jsonb(p) ->> 'max_active_builds')::int, 2)
         FROM projects p WHERE p.id = $1",
    )
    .bind(project_id)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::internal)
}

fn root_file(requested: Option<&str>, default: Option<String>) -> Result<String, ApiError> {
    let raw = requested.map(str::to_string).or(default).unwrap_or_else(|| "main.tex".to_string());
    thotex_common::validate_relative_path(&raw)
        .map_err(|e| ApiError::bad_request("INVALID_PATH", format!("invalid root_file: {e}")))
}

struct Queued<'a> {
    project_id: Uuid,
    engine: &'a str,
    root: &'a str,
    kind: &'static str,
    options: Value,
    /// Most active builds of this group (previews have their own).
    limit: i32,
}

/// Insert a QUEUED build (and the older files of a comparison) atomically.
async fn queue(state: &AppState, q: Queued<'_>, old: Option<Vec<(String, Vec<u8>)>>) -> Result<Uuid, ApiError> {
    let mut tx = state.pool.begin().await.map_err(ApiError::internal)?;
    crate::builds::lock_project_builds(&mut tx, q.project_id).await?;
    let row: Option<(Uuid,)> = sqlx::query_as(
        "WITH active AS (
             SELECT COUNT(*) AS n FROM builds
             WHERE project_id = $1 AND status IN ('QUEUED', 'PREPARING', 'RUNNING')
               AND (kind = 'preview') = ($4 = 'preview')
         )
         INSERT INTO builds (project_id, engine, root_file, kind, options)
         SELECT $1, $2, $3, $4, $5::jsonb FROM active WHERE active.n < $6
         RETURNING id",
    )
    .bind(q.project_id)
    .bind(q.engine)
    .bind(q.root)
    .bind(q.kind)
    .bind(q.options.to_string())
    .bind(i64::from(q.limit))
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::internal)?;
    let Some((build_id,)) = row else {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "TOO_MANY_BUILDS",
            format!("at most {} active builds for this project", q.limit),
        ));
    };
    if let Some(old) = old {
        let (paths, contents): (Vec<String>, Vec<Vec<u8>>) = old.into_iter().unzip();
        sqlx::query(
            "INSERT INTO build_old_files (build_id, path, content)
             SELECT $1, p, c FROM UNNEST($2::text[], $3::bytea[]) AS t(p, c)",
        )
        .bind(build_id)
        .bind(&paths)
        .bind(&contents)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::internal)?;
    }
    tx.commit().await.map_err(ApiError::internal)?;
    Ok(build_id)
}

fn queued(build_id: Uuid) -> (StatusCode, Json<Value>) {
    (StatusCode::CREATED, Json(json!({ "data": { "build_id": build_id, "status": "QUEUED" } })))
}

#[derive(Deserialize)]
struct DiffBody {
    /// Compare with the project as it was at this time…
    #[serde(default)]
    at: Option<DateTime<Utc>>,
    /// …as of a version in the file history…
    #[serde(default)]
    version_id: Option<Uuid>,
    /// …or with a git branch.
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    root_file: Option<String>,
}

/// Text files of the project at a point in history (the newest version of
/// each path saved by then, unless that version is a deletion).
async fn history_snapshot(state: &AppState, project_id: Uuid, at: DateTime<Utc>) -> Result<Vec<(String, Vec<u8>)>, ApiError> {
    let rows: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT DISTINCT ON (path) path, op, content, content_bytes IS NOT NULL
         FROM file_versions WHERE project_id = $1 AND updated_at <= $2
         ORDER BY path, updated_at DESC",
    )
    .bind(project_id)
    .bind(at)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    Ok(rows
        .into_iter()
        .filter(|(_, op, _, binary)| op == "edit" && !binary)
        .map(|(path, _, content, _)| (path, content.into_bytes()))
        .collect())
}

/// A PDF of the main document with the changes since a version, a time or
/// a branch marked (latexdiff). Any member, like compiling.
async fn create_diff(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<DiffBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let (engine, root_default, max_active) = project_settings(&state, project_id).await?;
    let root = root_file(body.root_file.as_deref(), root_default)?;
    let (old, against) = match (body.version_id, body.at, body.branch.as_deref()) {
        (Some(version_id), None, None) => {
            let row: Option<(DateTime<Utc>,)> =
                sqlx::query_as("SELECT updated_at FROM file_versions WHERE id = $1 AND project_id = $2")
                    .bind(version_id)
                    .bind(project_id)
                    .fetch_optional(&state.pool)
                    .await
                    .map_err(ApiError::internal)?;
            let (at,) = row.ok_or_else(|| ApiError::not_found("version"))?;
            (history_snapshot(&state, project_id, at).await?, json!({ "version_id": version_id, "at": at }))
        }
        (None, Some(at), None) => (history_snapshot(&state, project_id, at).await?, json!({ "at": at })),
        (None, None, Some(branch)) => {
            (crate::git::branch_text_files(&state, project_id, branch).await?, json!({ "branch": branch }))
        }
        _ => return Err(ApiError::bad_request("INVALID_COMPARISON", "send one of version_id, at or branch")),
    };
    if !old.iter().any(|(p, _)| *p == root) {
        return Err(ApiError::bad_request("NO_OLD_VERSION", format!("{root} did not exist in that version")));
    }
    if old.iter().map(|(_, c)| c.len()).sum::<usize>() > MAX_OLD_BYTES {
        return Err(ApiError::bad_request("TOO_LARGE", "the older version is too large to compare"));
    }
    let id = queue(
        &state,
        Queued { project_id, engine: &engine, root: &root, kind: "diff", options: json!({ "against": against }), limit: max_active },
        Some(old),
    )
    .await?;
    Ok(queued(id))
}

#[derive(Deserialize)]
struct ExportBody {
    format: String,
    #[serde(default)]
    root_file: Option<String>,
}

/// HTML (zip), OpenDocument text or an arXiv source package.
async fn create_export(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<ExportBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let kind = match body.format.as_str() {
        "html" => "html",
        "odt" => "odt",
        "arxiv" => "arxiv",
        _ => return Err(ApiError::bad_request("INVALID_FORMAT", "format must be html, odt or arxiv")),
    };
    let (engine, root_default, max_active) = project_settings(&state, project_id).await?;
    let root = root_file(body.root_file.as_deref(), root_default)?;
    let id = queue(&state, Queued { project_id, engine: &engine, root: &root, kind, options: json!({}), limit: max_active }, None).await?;
    Ok(queued(id))
}

#[derive(Deserialize)]
struct PreviewBody {
    /// The main document up to \begin{document}.
    preamble: String,
    /// What to typeset (an equation, a TikZ picture, a table…).
    body: String,
    /// "pdf" (default) or "svg".
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    root_file: Option<String>,
}

/// The preview document: the project's preamble, then the snippet alone on
/// a page cropped to it (preview package).
fn preview_source(preamble: &str, body: &str, svg: bool) -> String {
    let preamble = match preamble.find("\\begin{document}") {
        Some(i) => &preamble[..i],
        None => preamble,
    };
    // dvisvgm draws TikZ from its own specials (no Ghostscript needed).
    let driver = if svg { "\\def\\pgfsysdriver{pgfsys-dvisvgm.def}\n" } else { "" };
    format!(
        "{driver}{preamble}\n\\usepackage[active,tightpage]{{preview}}\n\\setlength\\PreviewBorder{{4pt}}\n\\begin{{document}}\n\\begin{{preview}}\n{body}\n\\end{{preview}}\n\\end{{document}}\n"
    )
}

/// Typeset a snippet on its own. A newer request replaces queued ones.
async fn create_preview(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(body): Json<PreviewBody>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    if body.preamble.len() > MAX_PREVIEW_PART || body.body.len() > MAX_PREVIEW_PART || body.body.trim().is_empty() {
        return Err(ApiError::bad_request("INVALID_PREVIEW", "preamble and body must be at most 64 KiB, and the body not empty"));
    }
    if !body.preamble.contains("\\documentclass") {
        return Err(ApiError::bad_request("INVALID_PREVIEW", "the preamble must start with \\documentclass"));
    }
    let svg = match body.format.as_deref() {
        None | Some("pdf") => false,
        Some("svg") => true,
        _ => return Err(ApiError::bad_request("INVALID_FORMAT", "format must be pdf or svg")),
    };
    let (engine, root_default, _) = project_settings(&state, project_id).await?;
    let root = root_file(body.root_file.as_deref(), root_default)?;
    sqlx::query(
        "UPDATE builds SET status = 'CANCELLED', completed_at = now()
         WHERE project_id = $1 AND kind = 'preview' AND status = 'QUEUED'",
    )
    .bind(project_id)
    .execute(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let source = preview_source(&body.preamble, &body.body, svg);
    let options = json!({ "source": source, "format": if svg { "svg" } else { "pdf" } });
    let id = queue(&state, Queued { project_id, engine: &engine, root: &root, kind: "preview", options, limit: 2 }, None).await?;
    Ok(queued(id))
}

/// What a tool build produced: the change-marked or preview PDF, the SVG,
/// the .odt, or a zip of the HTML pages / arXiv package.
async fn download_export(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(build_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let row: Option<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT b.project_id, b.kind, b.status, p.name FROM builds b JOIN projects p ON p.id = b.project_id WHERE b.id = $1",
    )
    .bind(build_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let (project_id, kind, status, name) = row.ok_or_else(|| ApiError::not_found("build"))?;
    require_read(&state, auth.user_id, project_id).await.map_err(|_| ApiError::not_found("build"))?;
    if status != "SUCCEEDED" {
        return Err(ApiError::not_found("export"));
    }
    let dir = PathBuf::from(artifacts_dir()).join(build_id.to_string());
    let missing = || ApiError::new(StatusCode::NOT_FOUND, "EXPORT_GONE", "this export is no longer stored; run it again");
    let file = |bytes: Vec<u8>, mime: &str, disposition: String| {
        (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, mime.to_string()),
                (header::CONTENT_DISPOSITION, disposition),
                (header::CACHE_CONTROL, "private, no-store".to_string()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
                // A downloaded SVG or HTML must never run as this origin.
                (header::CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:".to_string()),
            ],
            bytes,
        )
            .into_response()
    };
    let read_regular = |p: PathBuf| async move {
        match tokio::fs::symlink_metadata(&p).await {
            Ok(m) if m.file_type().is_file() => tokio::fs::read(&p).await.ok(),
            _ => None,
        }
    };
    match kind.as_str() {
        "preview" => {
            if let Some(svg) = read_regular(dir.join("output.svg")).await {
                return Ok(file(svg, "image/svg+xml", crate::archive::attachment(&format!("{name}-figure"), "svg")));
            }
            let pdf = read_regular(dir.join("output.pdf")).await.ok_or_else(missing)?;
            Ok(file(pdf, "application/pdf", crate::archive::attachment(&format!("{name}-figure"), "pdf")))
        }
        "diff" => {
            let pdf = read_regular(dir.join("output.pdf")).await.ok_or_else(missing)?;
            Ok(file(pdf, "application/pdf", crate::archive::attachment(&format!("{name}-changes"), "pdf")))
        }
        "odt" => {
            let mut rd = tokio::fs::read_dir(dir.join("export")).await.map_err(|_| missing())?;
            while let Ok(Some(entry)) = rd.next_entry().await {
                if entry.path().extension().is_some_and(|e| e == "odt") {
                    let bytes = read_regular(entry.path()).await.ok_or_else(missing)?;
                    return Ok(file(bytes, "application/vnd.oasis.opendocument.text", crate::archive::attachment(&name, "odt")));
                }
            }
            Err(missing())
        }
        "html" | "arxiv" => {
            let export = dir.join("export");
            if tokio::fs::metadata(&export).await.is_err() {
                return Err(missing());
            }
            let bytes = tokio::task::spawn_blocking(move || zip_dir(&export))
                .await
                .map_err(ApiError::internal)?
                .map_err(ApiError::internal)?;
            let suffix = if kind == "html" { "html" } else { "arxiv" };
            Ok(file(bytes, "application/zip", crate::archive::attachment(&format!("{name}-{suffix}"), "zip")))
        }
        _ => Err(ApiError::bad_request("NOT_AN_EXPORT", "use the artifact of an ordinary build")),
    }
}

/// Zip a directory (regular files only; symlinks are skipped).
fn zip_dir(root: &FsPath) -> Result<Vec<u8>, String> {
    let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o644);
    let mut stack = vec![PathBuf::new()];
    let mut total = 0u64;
    while let Some(rel) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(root.join(&rel)) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let child = rel.join(entry.file_name());
            let Ok(meta) = std::fs::symlink_metadata(entry.path()) else { continue };
            if meta.is_dir() {
                stack.push(child);
            } else if meta.file_type().is_file() {
                total += meta.len();
                if total > MAX_ZIP_BYTES {
                    return Err("export too large".into());
                }
                let name: Vec<String> = child.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
                zw.start_file(name.join("/"), opts).map_err(|e| e.to_string())?;
                let data = std::fs::read(entry.path()).map_err(|e| e.to_string())?;
                zw.write_all(&data).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(zw.finish().map_err(|e| e.to_string())?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_document() {
        let s = preview_source("\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\nx", "\\tikz\\draw (0,0)--(1,1);", true);
        assert!(s.starts_with("\\def\\pgfsysdriver{pgfsys-dvisvgm.def}\n\\documentclass{article}"));
        assert!(s.contains("\\usepackage[active,tightpage]{preview}"));
        assert_eq!(s.matches("\\begin{document}").count(), 1);
        assert!(s.contains("\\begin{preview}\n\\tikz\\draw (0,0)--(1,1);\n\\end{preview}"));
    }

    #[test]
    fn name_table() {
        // format 0, two records (Windows English, family and style), storage at 30.
        let fam: Vec<u8> = "Test Sans".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        let sty: Vec<u8> = "Bold".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        let mut t = vec![0, 0, 0, 2, 0, 30];
        for (id, len, off) in [(1u16, fam.len() as u16, 0u16), (2, sty.len() as u16, fam.len() as u16)] {
            for v in [3u16, 1, 0x409, id, len, off] {
                t.extend(v.to_be_bytes());
            }
        }
        t.extend(&fam);
        t.extend(&sty);
        assert_eq!(parse_name_table(&t), Some(("Test Sans".into(), "Bold".into())));
    }

    #[test]
    fn html_text() {
        assert_eq!(strip_html("<p>Tables &amp; <b>figures</b>\n here</p>"), "Tables & figures here");
    }
}
