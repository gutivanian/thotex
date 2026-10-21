//! Project ZIP export and import.
//!
//! Export: every file of the project, text and binary, in one ZIP
//! (`GET /projects/{id}/export.zip`, any member).
//! Import: a ZIP becomes a new project owned by the caller
//! (`POST /projects/import?name=…`, body = the ZIP bytes). OS clutter
//! (`__MACOSX/`, `.DS_Store`, `.git/` …) is skipped, a single wrapping folder
//! is unwrapped, every path is validated (no `..`, no absolute paths, no
//! symlinks), the usual per-file and per-project limits apply, and the main
//! document is detected from `\documentclass`.

use std::io::{Cursor, Read, Write};

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::{
    access::{require_read, set_actor},
    auth::AuthUser,
    error::ApiError,
    files::{mime_for, write_file, MAX_BINARY_BYTES, MAX_CONTENT_BYTES, MAX_FILES_PER_PROJECT},
    AppState,
};

/// Largest ZIP accepted for import.
pub const MAX_ZIP_BYTES: usize = 50 * 1_048_576;
/// Largest total size of the files inside an imported ZIP.
const MAX_UNPACKED_BYTES: u64 = 200 * 1_048_576;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/projects/{id}/export.zip", get(export_zip))
        .route(
            "/projects/import",
            post(import_zip).layer(DefaultBodyLimit::max(MAX_ZIP_BYTES + 1024)),
        )
}

// ---- export ----

/// `attachment` header with an ASCII fallback and the UTF-8 name (RFC 6266).
pub(crate) fn attachment(name: &str, ext: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .collect();
    let ascii = ascii.trim_matches('_');
    let ascii = if ascii.is_empty() { "project" } else { ascii };
    format!(
        "attachment; filename=\"{ascii}.{ext}\"; filename*=UTF-8''{}.{ext}",
        crate::cdn::percent_encode(name)
    )
}

async fn export_zip(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let (name,): (String,) = sqlx::query_as("SELECT name FROM projects WHERE id = $1")
        .bind(project_id)
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::internal)?;
    let files: Vec<(String, String, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT path, content, content_bytes FROM files WHERE project_id = $1 ORDER BY path",
    )
    .bind(project_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;

    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o644);
        for (path, content, data) in &files {
            zw.start_file(path.as_str(), opts).map_err(|e| e.to_string())?;
            zw.write_all(data.as_deref().unwrap_or(content.as_bytes()))
                .map_err(|e| e.to_string())?;
        }
        Ok(zw.finish().map_err(|e| e.to_string())?.into_inner())
    })
    .await
    .map_err(ApiError::internal)?
    .map_err(ApiError::internal)?;

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_DISPOSITION, attachment(&name, "zip")),
            (header::CACHE_CONTROL, "private, no-store".to_string()),
        ],
        bytes,
    )
        .into_response())
}

// ---- import ----

/// A file ready to store: text in `content`, or binary bytes.
pub(crate) enum Stored {
    Text(String),
    Binary(Vec<u8>),
}

/// Extensions that are always stored as binary, even when the bytes happen
/// to be valid UTF-8.
const BINARY_EXT: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "webp", "tif", "tiff", "ico", "pdf", "eps", "ps", "svgz",
    "zip", "gz", "tgz", "7z", "rar", "ttf", "otf", "woff", "woff2", "eot", "pfb", "mp3", "mp4",
    "wav", "ogg", "webm", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt",
];

/// Text when the bytes are UTF-8 without NUL and the extension is not a
/// binary format; binary otherwise. Err with the reason when over a limit.
pub(crate) fn classify(path: &str, bytes: Vec<u8>) -> Result<Stored, String> {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let binary_ext = BINARY_EXT.contains(&ext.as_str());
    if !binary_ext && !bytes.contains(&0) {
        if let Ok(text) = String::from_utf8(bytes.clone()) {
            if text.len() > MAX_CONTENT_BYTES {
                return Err(format!("text file larger than {} MiB", MAX_CONTENT_BYTES / 1_048_576));
            }
            return Ok(Stored::Text(text));
        }
    }
    if bytes.len() > MAX_BINARY_BYTES {
        return Err(format!("file larger than {} MiB", MAX_BINARY_BYTES / 1_048_576));
    }
    Ok(Stored::Binary(bytes))
}

/// Whether a source contains `\documentclass` outside a comment.
pub(crate) fn has_documentclass(text: &str) -> bool {
    text.lines().any(|l| {
        let code = l.split('%').next().unwrap_or("");
        code.contains("\\documentclass")
    })
}

/// Main document: a `.tex` file with `\documentclass` — `main.tex` first,
/// then the shallowest, then by name. Falls back to `main.tex` or the first
/// `.tex` file.
pub(crate) fn detect_root<'a>(files: impl Iterator<Item = (&'a str, Option<&'a str>)>) -> Option<String> {
    let mut tex: Vec<(&str, bool)> = files
        .filter(|(p, _)| p.to_ascii_lowercase().ends_with(".tex"))
        .map(|(p, text)| (p, text.is_some_and(has_documentclass)))
        .collect();
    let rank = |p: &str| (p != "main.tex", p.matches('/').count(), p.to_string());
    tex.sort_by_key(|(p, _)| rank(*p));
    tex.iter()
        .find(|(_, dc)| *dc)
        .or_else(|| tex.iter().find(|(p, _)| *p == "main.tex"))
        .or_else(|| tex.first())
        .map(|(p, _)| p.to_string())
}

/// Path segments that are never imported.
fn ignored(path: &str) -> bool {
    path.split('/').any(|seg| {
        matches!(seg, "__MACOSX" | ".git" | ".DS_Store" | "Thumbs.db" | "desktop.ini" | ".svn")
            || seg.starts_with("._")
    })
}

#[derive(Serialize)]
pub(crate) struct Skipped {
    pub(crate) path: String,
    pub(crate) reason: String,
}

pub(crate) struct Unpacked {
    pub(crate) files: Vec<(String, Stored)>,
    pub(crate) skipped: Vec<Skipped>,
}

/// Read and check every entry. Runs on a blocking thread.
pub(crate) fn unpack(bytes: &[u8]) -> Result<Unpacked, ApiError> {
    let invalid = |e: zip::result::ZipError| {
        ApiError::bad_request("INVALID_ZIP", format!("not a readable ZIP file: {e}"))
    };
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(invalid)?;
    if archive.len() > (MAX_FILES_PER_PROJECT as usize) * 20 {
        return Err(ApiError::bad_request(
            "TOO_MANY_FILES",
            format!("at most {MAX_FILES_PER_PROJECT} files per project"),
        ));
    }
    let mut raw: Vec<(String, Vec<u8>)> = Vec::new();
    let mut skipped = Vec::new();
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let mut entry = match archive.by_index(i) {
            Ok(e) => e,
            Err(e) => {
                skipped.push(Skipped { path: format!("entry {i}"), reason: e.to_string() });
                continue;
            }
        };
        let name = entry.name().replace('\\', "/");
        if entry.is_dir() || ignored(&name) {
            continue;
        }
        // Symlinks would point outside the project once materialized.
        if entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            skipped.push(Skipped { path: name, reason: "symbolic link".into() });
            continue;
        }
        if entry.enclosed_name().is_none() {
            skipped.push(Skipped { path: name, reason: "unsafe path".into() });
            continue;
        }
        let limit = MAX_BINARY_BYTES as u64;
        if entry.size() > limit {
            skipped.push(Skipped { path: name, reason: "file larger than 10 MiB".into() });
            continue;
        }
        // Never trust the declared size: read at most limit + 1 bytes.
        let mut data = Vec::new();
        if let Err(e) = (&mut entry).take(limit + 1).read_to_end(&mut data) {
            skipped.push(Skipped { path: name, reason: format!("unreadable: {e}") });
            continue;
        }
        if data.len() as u64 > limit {
            skipped.push(Skipped { path: name, reason: "file larger than 10 MiB".into() });
            continue;
        }
        total += data.len() as u64;
        if total > MAX_UNPACKED_BYTES {
            return Err(ApiError::bad_request(
                "ZIP_TOO_LARGE",
                format!("the files inside exceed {} MiB", MAX_UNPACKED_BYTES / 1_048_576),
            ));
        }
        raw.push((name, data));
    }

    // One folder wrapping everything (as when zipping a folder): unwrap it.
    let first = |p: &str| p.split('/').next().unwrap_or("").to_string();
    if let Some((head, _)) = raw.first() {
        let top = first(head);
        if raw.iter().all(|(p, _)| p.contains('/') && first(p) == top) {
            for (p, _) in raw.iter_mut() {
                *p = p[top.len() + 1..].to_string();
            }
        }
    }

    let mut files: Vec<(String, Stored)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (name, data) in raw {
        let path = match thotex_common::validate_relative_path(&name) {
            Ok(p) => p,
            Err(e) => {
                skipped.push(Skipped { path: name, reason: format!("invalid path: {e}") });
                continue;
            }
        };
        // A file and a folder cannot share a path; neither can two files.
        let clash = seen.contains(&path)
            || seen.iter().any(|s: &String| {
                path.starts_with(&format!("{s}/")) || s.starts_with(&format!("{path}/"))
            });
        if clash {
            skipped.push(Skipped { path, reason: "conflicts with another file".into() });
            continue;
        }
        if files.len() as i64 >= MAX_FILES_PER_PROJECT {
            skipped.push(Skipped { path, reason: format!("over {MAX_FILES_PER_PROJECT} files") });
            continue;
        }
        match classify(&path, data) {
            Ok(stored) => {
                seen.insert(path.clone());
                files.push((path, stored));
            }
            Err(reason) => skipped.push(Skipped { path, reason }),
        }
    }
    Ok(Unpacked { files, skipped })
}

#[derive(Deserialize)]
struct ImportQuery {
    #[serde(default)]
    name: Option<String>,
}

async fn import_zip(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<ImportQuery>,
    body: Bytes,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    if body.len() > MAX_ZIP_BYTES {
        return Err(ApiError::bad_request(
            "ZIP_TOO_LARGE",
            format!("the ZIP exceeds {} MiB", MAX_ZIP_BYTES / 1_048_576),
        ));
    }
    let name = q.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Imported project");
    if name.chars().count() > 200 {
        return Err(ApiError::bad_request("INVALID_NAME", "project name must be 1-200 characters"));
    }
    let name = name.to_string();
    let unpacked = tokio::task::spawn_blocking(move || unpack(&body))
        .await
        .map_err(ApiError::internal)??;
    if unpacked.files.is_empty() {
        return Err(ApiError::bad_request(
            "EMPTY_ZIP",
            "the ZIP contains no files that can be imported",
        ));
    }
    let root_file = detect_root(unpacked.files.iter().map(|(p, s)| {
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
    tx.commit().await.map_err(ApiError::internal)?;

    Ok((
        StatusCode::CREATED,
        Json(json!({ "data": {
            "project_id": project_id,
            "name": name,
            "root_file": root_file,
            "files": unpacked.files.len(),
            "skipped": unpacked.skipped,
        } })),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zw = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        for (p, d) in entries {
            zw.start_file(*p, opts).unwrap();
            zw.write_all(d).unwrap();
        }
        zw.finish().unwrap().into_inner()
    }

    #[test]
    fn unwraps_folder_and_skips_clutter() {
        let z = zip_of(&[
            ("paper/main.tex", b"\\documentclass{article}"),
            ("paper/fig/a.png", b"\x89PNG\x00"),
            ("__MACOSX/paper/._main.tex", b"x"),
            ("paper/.DS_Store", b"x"),
        ]);
        let u = unpack(&z).ok().unwrap();
        let paths: Vec<&str> = u.files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths, ["main.tex", "fig/a.png"]);
        assert!(matches!(u.files[1].1, Stored::Binary(_)));
    }

    #[test]
    fn root_detection() {
        let files = [
            ("chapters/intro.tex", Some("\\section{Intro}")),
            ("thesis.tex", Some("% \\documentclass{x}\n\\documentclass{report}")),
            ("old/draft.tex", Some("\\documentclass{article}")),
        ];
        assert_eq!(detect_root(files.iter().copied()).as_deref(), Some("thesis.tex"));
        let none = [("a.tex", Some("% \\documentclass{x}")), ("b.tex", Some(""))];
        assert_eq!(detect_root(none.iter().copied()).as_deref(), Some("a.tex"));
        assert_eq!(detect_root([("x.bib", Some(""))].iter().copied()), None);
    }

    #[test]
    fn attachment_header() {
        assert_eq!(
            attachment("Tesis Akhir", "zip"),
            "attachment; filename=\"Tesis_Akhir.zip\"; filename*=UTF-8''Tesis%20Akhir.zip"
        );
    }
}
