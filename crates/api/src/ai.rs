//! AI help for failed compiles: explain the error and propose line fixes.
//!
//! Any OpenAI-compatible chat-completions endpoint works; configure it with
//! THOTEX_AI_BASE_URL (e.g. https://api.openai.com/v1), THOTEX_AI_API_KEY and
//! THOTEX_AI_MODEL. Without them the endpoint answers AI_NOT_CONFIGURED.
//!
//! The model sees the end of the build log and numbered excerpts of the
//! project files the log mentions (nothing else), and must answer with JSON.
//! Every proposed fix is checked against the stored file: it is marked
//! `applicable` only when the file and line exist and the text to replace
//! occurs on that line, so the editor never applies a fix blindly.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::post,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{access::require_read, auth::AuthUser, error::ApiError, AppState};

/// Requests per user per window (explanations and writing help together).
const RATE_LIMIT: usize = 60;
const RATE_WINDOW: Duration = Duration::from_secs(3600);
/// What the model may see.
const LOG_TAIL_CHARS: usize = 8_000;
const SOURCE_CHARS: usize = 16_000;
const MAX_FILES: usize = 4;
/// Lines of context around each line the log points at.
const CONTEXT_LINES: usize = 25;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/builds/{build_id}/explain", post(explain))
        .route("/ai/status", axum::routing::get(status))
        .route("/projects/{id}/ai/assist", post(assist))
}

struct AiConfig {
    base: String,
    key: String,
    model: String,
}

fn config() -> Option<AiConfig> {
    let get = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    Some(AiConfig {
        base: get("THOTEX_AI_BASE_URL")?.trim_end_matches('/').to_string(),
        key: get("THOTEX_AI_API_KEY")?,
        model: get("THOTEX_AI_MODEL")?,
    })
}

fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("ThoTeX")
            .timeout(Duration::from_secs(90))
            .build()
            .expect("http client")
    })
}

/// Sliding-window limit per user, in memory.
fn allow(user: Uuid) -> bool {
    static HITS: OnceLock<Mutex<HashMap<Uuid, Vec<Instant>>>> = OnceLock::new();
    let mut map = HITS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let hits = map.entry(user).or_default();
    hits.retain(|t| now.duration_since(*t) < RATE_WINDOW);
    if hits.len() >= RATE_LIMIT {
        return false;
    }
    hits.push(now);
    true
}

/// Whether AI help is available (the client hides the button otherwise).
async fn status(_auth: AuthUser) -> Json<Value> {
    Json(json!({ "data": { "enabled": config().is_some() } }))
}

#[derive(Deserialize, Default)]
struct ExplainRequest {
    /// Answer language, e.g. "id" or "en" (BCP 47; default English).
    #[serde(default)]
    language: Option<String>,
}

/// Project files the log mentions (`(./chapters/a.tex` or `./main.tex:12:`),
/// root file first.
fn mentioned_files(log: &str, root: &str, known: &[String]) -> Vec<String> {
    let mut out = vec![root.to_string()];
    for cand in log.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ':') {
        let p = cand.trim_start_matches("./");
        if p.is_empty() || out.iter().any(|o| o == p) {
            continue;
        }
        if known.iter().any(|k| k == p) {
            out.push(p.to_string());
        }
        if out.len() >= MAX_FILES {
            break;
        }
    }
    out
}

/// Line numbers the log points at (`l.12` after a `!` error, or `file:12:`).
fn error_lines(log: &str) -> Vec<usize> {
    let mut lines = Vec::new();
    for l in log.lines() {
        let t = l.trim_start();
        if let Some(rest) = t.strip_prefix("l.") {
            if let Ok(n) = rest.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("").parse::<usize>() {
                lines.push(n);
            }
        } else if let Some((_, rest)) = t.split_once(".tex:") {
            if let Ok(n) = rest.split(':').next().unwrap_or("").parse::<usize>() {
                lines.push(n);
            }
        }
    }
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// Numbered excerpt of a file: the whole file when short, else windows
/// around the lines the log points at (or the start).
fn excerpt(text: &str, focus: &[usize]) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let keep: Vec<bool> = if lines.len() <= 2 * CONTEXT_LINES + 20 || focus.is_empty() {
        let n = if focus.is_empty() { lines.len().min(4 * CONTEXT_LINES) } else { lines.len() };
        (0..lines.len()).map(|i| i < n).collect()
    } else {
        (0..lines.len())
            .map(|i| focus.iter().any(|&f| (i + 1).abs_diff(f) <= CONTEXT_LINES))
            .collect()
    };
    let mut out = String::new();
    let mut gap = false;
    for (i, l) in lines.iter().enumerate() {
        if keep[i] {
            out.push_str(&format!("{:>5} | {}\n", i + 1, l));
            gap = false;
        } else if !gap {
            out.push_str("  ... |\n");
            gap = true;
        }
    }
    out
}

fn tail(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut start = s.len() - max;
    while !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..]
}

/// The JSON object in a model answer (tolerates ```json fences and prose).
fn json_in(text: &str) -> Option<Value> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    serde_json::from_str(text.get(start..=end)?).ok()
}

/// Content of a chat-completions answer: plain JSON, or an SSE stream of
/// `data:` chunks (some gateways stream regardless of `stream: false`).
fn answer_text(body: &str) -> Option<String> {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        return v["choices"][0]["message"]["content"].as_str().map(str::to_string);
    }
    let mut out = String::new();
    for line in body.lines() {
        let Some(data) = line.strip_prefix("data:") else { continue };
        let data = data.trim();
        if data == "[DONE]" {
            break;
        }
        if let Ok(v) = serde_json::from_str::<Value>(data) {
            if let Some(piece) = v["choices"][0]["delta"]["content"].as_str() {
                out.push_str(piece);
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

const SYSTEM: &str = "You are an expert LaTeX assistant inside an online LaTeX editor. \
A compile failed. Explain the cause briefly and propose minimal fixes. \
Answer ONLY with a JSON object, no prose outside it: \
{\"summary\": string, \"fixes\": [{\"file\": string, \"line\": number, \"find\": string, \"replace\": string, \"explanation\": string}]}. \
Rules: `file` is a project path from the excerpts; `line` is the 1-based line number shown in the excerpt; \
`find` is an exact substring of that line (copy it character for character) and `replace` is what it should become; \
keep fixes small (one line each, at most 5 fixes); if a package or file is missing, say so in the summary and give no fix for it. \
Never invent lines that are not in the excerpts.";

async fn explain(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(build_id): Path<Uuid>,
    body: axum::body::Bytes,
) -> Result<Json<Value>, ApiError> {
    let req: ExplainRequest = if body.is_empty() {
        ExplainRequest::default()
    } else {
        serde_json::from_slice(&body).map_err(|_| ApiError::bad_request("INVALID_BODY", "expected {\"language\": \"id\"}"))?
    };
    let row: Option<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT project_id, status, root_file, log FROM builds WHERE id = $1",
    )
    .bind(build_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let Some((project_id, status, root_file, log)) = row else {
        return Err(ApiError::not_found("build"));
    };
    // Outsiders get the same 404 as for a missing build.
    require_read(&state, auth.user_id, project_id)
        .await
        .map_err(|_| ApiError::not_found("build"))?;
    if status == "QUEUED" || status == "PREPARING" || status == "RUNNING" {
        return Err(ApiError::conflict("BUILD_NOT_FINISHED", "wait for the compile to finish"));
    }
    let cfg = config().ok_or_else(|| {
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "AI_NOT_CONFIGURED", "AI help is not configured on this server")
    })?;
    if !allow(auth.user_id) {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "AI_RATE_LIMITED", "too many AI requests; try again later"));
    }

    // Project text files the log mentions, with numbered excerpts.
    let files: Vec<(String, String)> = sqlx::query_as(
        "SELECT path, content FROM files WHERE project_id = $1 AND content_bytes IS NULL",
    )
    .bind(project_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::internal)?;
    let known: Vec<String> = files.iter().map(|(p, _)| p.clone()).collect();
    let by_path: HashMap<&str, &str> = files.iter().map(|(p, c)| (p.as_str(), c.as_str())).collect();
    let focus = error_lines(&log);
    let mut sources = String::new();
    for path in mentioned_files(&log, &root_file, &known) {
        let Some(text) = by_path.get(path.as_str()) else { continue };
        let block = format!("=== {path} ===\n{}\n", excerpt(text, &focus));
        if sources.len() + block.len() > SOURCE_CHARS {
            break;
        }
        sources.push_str(&block);
    }
    let language = req
        .language
        .as_deref()
        .filter(|l| l.len() <= 20 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or("en");
    let user_msg = format!(
        "Main document: {root_file}\nAnswer language (BCP 47): {language}\n\n--- end of the compile log ---\n{}\n\n--- project files ---\n{sources}",
        tail(&log, LOG_TAIL_CHARS)
    );

    let resp = http()
        .post(format!("{}/chat/completions", cfg.base))
        .bearer_auth(&cfg.key)
        .json(&json!({
            "model": cfg.model,
            "stream": false,
            "temperature": 0.2,
            "messages": [
                { "role": "system", "content": SYSTEM },
                { "role": "user", "content": user_msg },
            ],
        }))
        .send()
        .await
        .map_err(|e| {
            eprintln!("ai: request failed: {}", e.without_url());
            ApiError::new(StatusCode::BAD_GATEWAY, "AI_UNREACHABLE", "the AI service did not answer")
        })?;
    let code = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !code.is_success() {
        eprintln!("ai: HTTP {code}: {}", text.chars().take(300).collect::<String>());
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "AI_ERROR", format!("the AI service answered HTTP {}", code.as_u16())));
    }
    let content = answer_text(&text)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "AI_ERROR", "the AI service sent no answer"))?;
    let parsed = json_in(&content).unwrap_or_else(|| json!({ "summary": content, "fixes": [] }));

    // Check every fix against the stored file before the editor may apply it.
    let mut fixes = Vec::new();
    for f in parsed["fixes"].as_array().into_iter().flatten().take(5) {
        let file = f["file"].as_str().unwrap_or("").trim_start_matches("./").to_string();
        let line = f["line"].as_u64().unwrap_or(0) as usize;
        let find = f["find"].as_str().unwrap_or("").to_string();
        let replace = f["replace"].as_str().unwrap_or("").to_string();
        let applicable = !find.is_empty()
            && find != replace
            && line > 0
            && by_path
                .get(file.as_str())
                .and_then(|t| t.lines().nth(line - 1))
                .is_some_and(|l| l.contains(&find));
        fixes.push(json!({
            "file": file,
            "line": line,
            "find": find,
            "replace": replace,
            "explanation": f["explanation"].as_str().unwrap_or(""),
            "applicable": applicable,
        }));
    }
    Ok(Json(json!({ "data": {
        "summary": parsed["summary"].as_str().unwrap_or("").chars().take(4000).collect::<String>(),
        "fixes": fixes,
        "model": cfg.model,
    } })))
}

// ---- writing assistant ----

const MAX_ASSIST_TEXT: usize = 12_000;
const MAX_ASSIST_CONTEXT: usize = 6_000;

#[derive(Deserialize)]
struct AssistRequest {
    action: String,
    text: String,
    #[serde(default)]
    instruction: Option<String>,
    /// Surrounding source, to keep terminology consistent (read only).
    #[serde(default)]
    context: Option<String>,
    #[serde(default)]
    language: Option<String>,
}

fn assist_task(action: &str, instruction: Option<&str>) -> Result<String, ApiError> {
    let t = match action {
        "improve" => "Improve the clarity, flow and style of the text.",
        "grammar" => "Fix spelling, grammar and punctuation only; change nothing else.",
        "shorten" => "Make the text more concise without losing meaning.",
        "expand" => "Expand the text with more explanation and detail, in the same voice.",
        "formal" => "Rewrite the text in a formal academic register.",
        "simplify" => "Rewrite the text in simpler words for a general reader.",
        "translate_en" => "Translate the text into English.",
        "translate_id" => "Translate the text into Indonesian (Bahasa Indonesia).",
        "custom" => {
            let i = instruction.map(str::trim).filter(|i| !i.is_empty()).ok_or_else(|| {
                ApiError::bad_request("INSTRUCTION_REQUIRED", "describe what to do with the text")
            })?;
            return Ok(format!("Apply this instruction to the text: {}", i.chars().take(500).collect::<String>()));
        }
        "ask" => {
            let i = instruction.map(str::trim).filter(|i| !i.is_empty()).ok_or_else(|| {
                ApiError::bad_request("INSTRUCTION_REQUIRED", "type a question")
            })?;
            return Ok(format!("Answer this question about the text: {}", i.chars().take(500).collect::<String>()));
        }
        _ => return Err(ApiError::bad_request("INVALID_ACTION", "unknown action")),
    };
    Ok(t.to_string())
}

const ASSIST_SYSTEM: &str = "You are a writing assistant inside a LaTeX editor. \
The user's text is LaTeX source. Keep every LaTeX command, environment, math, \\label, \\ref and \\cite exactly as it is \
(only change the prose around them), keep line breaks where sensible, and never wrap the answer in code fences. \
When asked to rewrite, reply with ONLY the rewritten LaTeX text. When asked a question, reply with a short plain answer.";

async fn assist(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(project_id): Path<Uuid>,
    Json(req): Json<AssistRequest>,
) -> Result<Json<Value>, ApiError> {
    require_read(&state, auth.user_id, project_id).await?;
    let task = assist_task(&req.action, req.instruction.as_deref())?;
    if req.text.trim().is_empty() || req.text.chars().count() > MAX_ASSIST_TEXT {
        return Err(ApiError::bad_request("INVALID_TEXT", format!("select 1-{MAX_ASSIST_TEXT} characters of text")));
    }
    let cfg = config().ok_or_else(|| {
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "AI_NOT_CONFIGURED", "AI help is not configured on this server")
    })?;
    if !allow(auth.user_id) {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "AI_RATE_LIMITED", "too many AI requests; try again later"));
    }
    let language = req
        .language
        .as_deref()
        .filter(|l| l.len() <= 20 && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or("en");
    let context: String = req.context.as_deref().unwrap_or("").chars().take(MAX_ASSIST_CONTEXT).collect();
    let user_msg = format!(
        "Task: {task}\nInterface language for any explanation (BCP 47): {language}\n\n--- surrounding source (for context, do not rewrite) ---\n{context}\n\n--- text ---\n{}",
        req.text
    );
    let resp = http()
        .post(format!("{}/chat/completions", cfg.base))
        .bearer_auth(&cfg.key)
        .json(&json!({
            "model": cfg.model,
            "stream": false,
            "temperature": 0.4,
            "messages": [
                { "role": "system", "content": ASSIST_SYSTEM },
                { "role": "user", "content": user_msg },
            ],
        }))
        .send()
        .await
        .map_err(|e| {
            eprintln!("ai: assist request failed: {}", e.without_url());
            ApiError::new(StatusCode::BAD_GATEWAY, "AI_UNREACHABLE", "the AI service did not answer")
        })?;
    let code = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !code.is_success() {
        return Err(ApiError::new(StatusCode::BAD_GATEWAY, "AI_ERROR", format!("the AI service answered HTTP {}", code.as_u16())));
    }
    let mut text = answer_text(&body)
        .ok_or_else(|| ApiError::new(StatusCode::BAD_GATEWAY, "AI_ERROR", "the AI service sent no answer"))?;
    // Some models still fence the answer.
    if let Some(inner) = text.trim().strip_prefix("```").and_then(|t| t.rsplit_once("```")).map(|(a, _)| a.to_string()) {
        text = inner.split_once('\n').map(|(_, rest)| rest.to_string()).unwrap_or(inner);
    }
    Ok(Json(json!({ "data": {
        "action": req.action,
        "text": text.trim_end().to_string(),
        "replaces_selection": req.action != "ask",
        "model": cfg.model,
    } })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_error_lines_and_files() {
        let log = "(./main.tex\n! Undefined control sequence.\nl.12 \\foo\n(./chapters/a.tex)\n./chapters/a.tex:7: oops\n";
        assert_eq!(error_lines(log), vec![7, 12]);
        let known = vec!["main.tex".to_string(), "chapters/a.tex".to_string()];
        assert_eq!(mentioned_files(log, "main.tex", &known), vec!["main.tex", "chapters/a.tex"]);
    }

    #[test]
    fn reads_plain_and_streamed_answers() {
        let plain = r#"{"choices":[{"message":{"content":"hi"}}]}"#;
        assert_eq!(answer_text(plain).as_deref(), Some("hi"));
        let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"h\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"i\"}}]}\n\ndata: [DONE]\n";
        assert_eq!(answer_text(sse).as_deref(), Some("hi"));
        assert_eq!(json_in("```json\n{\"a\":1}\n```").unwrap()["a"], 1);
    }
}
