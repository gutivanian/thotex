//! References: find papers and turn them into BibTeX.
//!
//! - Search: OpenAlex (free, no account) — `GET /refs/search?q=`.
//! - BibTeX for a DOI (doi.org content negotiation), an arXiv id
//!   (arxiv.org/bibtex) or an OpenAlex work — `GET /refs/bibtex?doi=|arxiv=|openalex=`.
//! - Zotero: the user's Zotero API key (sent per request in `X-Zotero-Key`,
//!   never stored) reads their library or a collection as BibTeX.
//! - Mendeley: OAuth (needs THOTEX_MENDELEY_CLIENT_ID / _SECRET and
//!   THOTEX_PUBLIC_URL); the access token stays in the browser and is sent in
//!   `X-Mendeley-Token`; documents are converted to BibTeX here.
//! ReadCube Papers has no public API: its BibTeX/RIS export is imported in
//! the browser like any other .bib/.ris file.
//!
//! Only these fixed hosts are contacted, so user input never chooses where
//! the server connects.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::{
    extract::Query,
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::{auth::AuthUser, error::ApiError, AppState};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/refs/search", get(search))
        .route("/refs/bibtex", get(bibtex))
        .route("/refs/zotero/collections", get(zotero_collections))
        .route("/refs/zotero/items", get(zotero_items))
        .route("/refs/mendeley/status", get(mendeley_status))
        .route("/refs/mendeley/authorize", get(mendeley_authorize))
        .route("/refs/mendeley/callback", get(mendeley_callback))
        .route("/refs/mendeley/documents", get(mendeley_documents))
}

pub(crate) fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        let contact = std::env::var("THOTEX_CONTACT_EMAIL").unwrap_or_default();
        let agent = if contact.is_empty() { "ThoTeX".to_string() } else { format!("ThoTeX (mailto:{contact})") };
        reqwest::Client::builder()
            .user_agent(agent)
            .timeout(Duration::from_secs(25))
            .build()
            .expect("http client")
    })
}

fn upstream(what: &str) -> impl Fn(reqwest::Error) -> ApiError + '_ {
    move |e| {
        eprintln!("refs: {what}: {}", e.without_url());
        ApiError::new(StatusCode::FAILED_DEPENDENCY, "REFS_UNREACHABLE", format!("{what} did not answer"))
    }
}

/// GET a URL; Ok(body) for 2xx, mapped errors otherwise.
async fn fetch(req: reqwest::RequestBuilder, what: &str) -> Result<String, ApiError> {
    let resp = req.send().await.map_err(upstream(what))?;
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    match status.as_u16() {
        200..=299 => Ok(body),
        401 | 403 => Err(ApiError::forbidden("REFS_AUTH_FAILED", format!("{what} rejected the credentials"))),
        404 => Err(ApiError::new(StatusCode::NOT_FOUND, "REFS_NOT_FOUND", format!("not found at {what}"))),
        429 => Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "REFS_RATE_LIMITED", format!("{what} rate limit reached"))),
        _ => Err(ApiError::new(StatusCode::FAILED_DEPENDENCY, "REFS_ERROR", format!("{what} answered HTTP {}", status.as_u16()))),
    }
}

// ---- BibTeX helpers ----

fn bib_escape(s: &str) -> String {
    s.replace('\\', "\\textbackslash{}")
        .replace('{', "\\{")
        .replace('}', "\\}")
        .replace('&', "\\&")
        .replace('%', "\\%")
        .replace('$', "\\$")
        .replace('#', "\\#")
        .replace('_', "\\_")
}

fn ascii_word(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase()
}

/// Citation key like `knuth1984literate`.
pub fn make_key(first_author: &str, year: Option<i64>, title: &str) -> String {
    let last = first_author.split_whitespace().last().unwrap_or("anon");
    let word = title
        .split_whitespace()
        .map(ascii_word)
        .find(|w| w.len() > 3 && !["the", "with", "from", "into", "that", "this", "about"].contains(&w.as_str()))
        .unwrap_or_default();
    let mut key = format!("{}{}{}", ascii_word(last), year.map(|y| y.to_string()).unwrap_or_default(), word);
    if key.is_empty() {
        key = "ref".to_string();
    }
    key
}

pub struct Work {
    pub kind: &'static str,
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<i64>,
    pub venue: String,
    pub doi: String,
    pub url: String,
    pub volume: String,
    pub pages: String,
}

pub fn to_bibtex(w: &Work) -> (String, String) {
    let key = make_key(w.authors.first().map(String::as_str).unwrap_or(""), w.year, &w.title);
    let mut fields: Vec<(String, String)> = vec![("title".into(), format!("{{{}}}", bib_escape(&w.title)))];
    if !w.authors.is_empty() {
        fields.push(("author".into(), bib_escape(&w.authors.join(" and "))));
    }
    if let Some(y) = w.year {
        fields.push(("year".into(), y.to_string()));
    }
    if !w.venue.is_empty() {
        let field = if w.kind == "article" { "journal" } else { "booktitle" };
        fields.push((field.into(), bib_escape(&w.venue)));
    }
    for (k, v) in [("volume", &w.volume), ("pages", &w.pages), ("doi", &w.doi), ("url", &w.url)] {
        if !v.is_empty() {
            fields.push((k.into(), v.clone()));
        }
    }
    let body: Vec<String> = fields.iter().map(|(k, v)| format!("  {k} = {{{v}}}")).collect();
    (key.clone(), format!("@{}{{{key},\n{}\n}}\n", w.kind, body.join(",\n")))
}

/// Key of the first entry of a BibTeX text.
fn first_key(bib: &str) -> Option<String> {
    let at = bib.find('@')?;
    let open = bib[at..].find('{')? + at;
    let comma = bib[open..].find(',')? + open;
    let key = bib[open + 1..comma].trim();
    (!key.is_empty()).then(|| key.to_string())
}

// ---- OpenAlex ----

fn openalex_work(v: &Value) -> Work {
    let authors: Vec<String> = v["authorships"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["author"]["display_name"].as_str().map(str::to_string))
        .collect();
    let doi = v["doi"].as_str().unwrap_or("").trim_start_matches("https://doi.org/").to_string();
    let venue = v["primary_location"]["source"]["display_name"].as_str().unwrap_or("").to_string();
    let kind = match v["type"].as_str().unwrap_or("") {
        "article" | "review" | "letter" => "article",
        "book" => "book",
        "proceedings-article" => "inproceedings",
        _ => "misc",
    };
    Work {
        kind,
        title: v["display_name"].as_str().or_else(|| v["title"].as_str()).unwrap_or("").to_string(),
        authors,
        year: v["publication_year"].as_i64(),
        venue,
        doi,
        url: v["primary_location"]["landing_page_url"].as_str().unwrap_or("").to_string(),
        volume: v["biblio"]["volume"].as_str().unwrap_or("").to_string(),
        pages: match (v["biblio"]["first_page"].as_str(), v["biblio"]["last_page"].as_str()) {
            (Some(a), Some(b)) => format!("{a}--{b}"),
            (Some(a), None) => a.to_string(),
            _ => String::new(),
        },
    }
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    #[serde(default)]
    page: Option<u32>,
}

async fn search(_auth: AuthUser, Query(q): Query<SearchQuery>) -> Result<Json<Value>, ApiError> {
    let text = q.q.trim();
    if text.is_empty() || text.chars().count() > 300 {
        return Err(ApiError::bad_request("INVALID_QUERY", "search text must be 1-300 characters"));
    }
    let page = q.page.unwrap_or(1).clamp(1, 20).to_string();
    let body = fetch(
        http().get("https://api.openalex.org/works").query(&[
            ("search", text),
            ("per-page", "10"),
            ("page", page.as_str()),
            ("select", "id,display_name,publication_year,doi,authorships,primary_location,type,biblio"),
        ]),
        "OpenAlex",
    )
    .await?;
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let results: Vec<Value> = v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let w = openalex_work(r);
            let (key, bib) = to_bibtex(&w);
            json!({
                "id": r["id"].as_str().unwrap_or("").trim_start_matches("https://openalex.org/"),
                "title": w.title, "authors": w.authors, "year": w.year, "venue": w.venue, "doi": w.doi,
                "key": key, "bibtex": bib,
            })
        })
        .collect();
    Ok(Json(json!({ "data": { "results": results, "count": v["meta"]["count"] } })))
}

// ---- BibTeX by identifier ----

#[derive(Deserialize)]
struct BibQuery {
    #[serde(default)]
    doi: Option<String>,
    #[serde(default)]
    arxiv: Option<String>,
    #[serde(default)]
    openalex: Option<String>,
}

fn clean_doi(raw: &str) -> Option<String> {
    let d = raw
        .trim()
        .trim_start_matches("https://doi.org/")
        .trim_start_matches("http://doi.org/")
        .trim_start_matches("doi:")
        .trim();
    let ok = d.starts_with("10.")
        && d.contains('/')
        && d.len() <= 200
        && d.chars().all(|c| !c.is_whitespace() && !c.is_control() && c != '"' && c != '<' && c != '>');
    ok.then(|| d.to_string())
}

fn clean_arxiv(raw: &str) -> Option<String> {
    let a = raw
        .trim()
        .trim_start_matches("https://arxiv.org/abs/")
        .trim_start_matches("http://arxiv.org/abs/")
        .trim_start_matches("arXiv:")
        .trim_start_matches("arxiv:")
        .trim();
    let new_style = {
        let (main, ver) = a.split_once('v').unwrap_or((a, ""));
        let parts: Vec<&str> = main.split('.').collect();
        parts.len() == 2
            && parts[0].len() == 4
            && parts[0].chars().all(|c| c.is_ascii_digit())
            && (4..=5).contains(&parts[1].len())
            && parts[1].chars().all(|c| c.is_ascii_digit())
            && ver.chars().all(|c| c.is_ascii_digit())
    };
    let old_style = a.split_once('/').is_some_and(|(cat, num)| {
        !cat.is_empty()
            && cat.chars().all(|c| c.is_ascii_alphabetic() || c == '-' || c == '.')
            && num.len() >= 7
            && num.chars().take(7).all(|c| c.is_ascii_digit())
    });
    (new_style || old_style).then(|| a.to_string())
}

async fn bibtex(_auth: AuthUser, Query(q): Query<BibQuery>) -> Result<Json<Value>, ApiError> {
    let bib = if let Some(raw) = q.doi.as_deref() {
        let doi = clean_doi(raw).ok_or_else(|| ApiError::bad_request("INVALID_DOI", "a DOI looks like 10.1000/xyz123"))?;
        fetch(
            http().get(format!("https://doi.org/{}", crate::cdn::percent_encode(&doi).replace("%2F", "/"))).header(header::ACCEPT, "application/x-bibtex; charset=utf-8"),
            "doi.org",
        )
        .await?
    } else if let Some(raw) = q.arxiv.as_deref() {
        let id = clean_arxiv(raw).ok_or_else(|| ApiError::bad_request("INVALID_ARXIV", "an arXiv id looks like 2101.00001"))?;
        fetch(http().get(format!("https://arxiv.org/bibtex/{id}")), "arXiv").await?
    } else if let Some(raw) = q.openalex.as_deref() {
        let id = raw.trim().trim_start_matches("https://openalex.org/");
        if !(id.starts_with('W') && id.len() <= 20 && id[1..].chars().all(|c| c.is_ascii_digit())) {
            return Err(ApiError::bad_request("INVALID_OPENALEX", "an OpenAlex work id looks like W2741809807"));
        }
        let body = fetch(http().get(format!("https://api.openalex.org/works/{id}")), "OpenAlex").await?;
        let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        to_bibtex(&openalex_work(&v)).1
    } else {
        return Err(ApiError::bad_request("MISSING_ID", "send doi, arxiv or openalex"));
    };
    let bib = bib.trim().to_string();
    if !bib.starts_with('@') {
        return Err(ApiError::new(StatusCode::FAILED_DEPENDENCY, "REFS_ERROR", "the service did not return BibTeX"));
    }
    Ok(Json(json!({ "data": { "key": first_key(&bib), "bibtex": format!("{bib}\n") } })))
}

// ---- Zotero ----

fn zotero_key(headers: &HeaderMap) -> Result<String, ApiError> {
    headers
        .get("x-zotero-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|k| !k.is_empty() && k.len() <= 64 && k.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(str::to_string)
        .ok_or_else(|| ApiError::bad_request("ZOTERO_KEY_REQUIRED", "a Zotero API key is required"))
}

/// `users/<id>` of the key's owner, or `groups/<id>` when asked.
async fn zotero_library(key: &str, group: Option<&str>) -> Result<String, ApiError> {
    if let Some(g) = group.filter(|g| !g.is_empty()) {
        if !g.chars().all(|c| c.is_ascii_digit()) || g.len() > 12 {
            return Err(ApiError::bad_request("INVALID_GROUP", "group id must be a number"));
        }
        return Ok(format!("groups/{g}"));
    }
    // The key goes into the URL path: only the characters Zotero keys have.
    if key.is_empty() || key.len() > 64 || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(ApiError::forbidden("REFS_AUTH_FAILED", "Zotero rejected the key"));
    }
    // An unknown key answers 404 here: that is a rejected key, not a missing item.
    let body = fetch(http().get(format!("https://api.zotero.org/keys/{key}")).header("Zotero-API-Version", "3"), "Zotero")
        .await
        .map_err(|e| if e.code() == "REFS_NOT_FOUND" { ApiError::forbidden("REFS_AUTH_FAILED", "Zotero rejected the key") } else { e })?;
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let id = v["userID"].as_i64().ok_or_else(|| ApiError::forbidden("REFS_AUTH_FAILED", "Zotero rejected the key"))?;
    Ok(format!("users/{id}"))
}

#[derive(Deserialize)]
struct ZoteroQuery {
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    collection: Option<String>,
    #[serde(default)]
    q: Option<String>,
}

async fn zotero_collections(_auth: AuthUser, headers: HeaderMap, Query(q): Query<ZoteroQuery>) -> Result<Json<Value>, ApiError> {
    let key = zotero_key(&headers)?;
    let lib = zotero_library(&key, q.group.as_deref()).await?;
    let body = fetch(
        http()
            .get(format!("https://api.zotero.org/{lib}/collections"))
            .query(&[("limit", "100")])
            .header("Zotero-API-Key", &key)
            .header("Zotero-API-Version", "3"),
        "Zotero",
    )
    .await?;
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let list: Vec<Value> = v
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| json!({ "key": c["key"], "name": c["data"]["name"], "items": c["meta"]["numItems"] }))
        .collect();
    Ok(Json(json!({ "data": { "library": lib, "collections": list } })))
}

async fn zotero_items(_auth: AuthUser, headers: HeaderMap, Query(q): Query<ZoteroQuery>) -> Result<Json<Value>, ApiError> {
    let key = zotero_key(&headers)?;
    let lib = zotero_library(&key, q.group.as_deref()).await?;
    let path = match q.collection.as_deref().filter(|c| !c.is_empty()) {
        Some(c) if c.len() == 8 && c.chars().all(|x| x.is_ascii_alphanumeric()) => format!("{lib}/collections/{c}/items/top"),
        Some(_) => return Err(ApiError::bad_request("INVALID_COLLECTION", "invalid collection key")),
        None => format!("{lib}/items/top"),
    };
    let mut params: Vec<(&str, String)> = vec![("format", "bibtex".into()), ("limit", "100".into())];
    if let Some(text) = q.q.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        params.push(("q", text.chars().take(200).collect()));
    }
    let bib = fetch(
        http()
            .get(format!("https://api.zotero.org/{path}"))
            .query(&params)
            .header("Zotero-API-Key", &key)
            .header("Zotero-API-Version", "3"),
        "Zotero",
    )
    .await?;
    let entries = bib.matches("\n@").count() + usize::from(bib.trim_start().starts_with('@'));
    Ok(Json(json!({ "data": { "bibtex": bib, "entries": entries } })))
}

// ---- Mendeley (OAuth) ----

struct MendeleyConfig {
    id: String,
    secret: String,
    public_url: String,
}

fn mendeley_config() -> Option<MendeleyConfig> {
    let get = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    Some(MendeleyConfig {
        id: get("THOTEX_MENDELEY_CLIENT_ID")?,
        secret: get("THOTEX_MENDELEY_CLIENT_SECRET")?,
        public_url: get("THOTEX_PUBLIC_URL")?.trim_end_matches('/').to_string(),
    })
}

fn redirect_uri(cfg: &MendeleyConfig) -> String {
    format!("{}/api/v1/refs/mendeley/callback", cfg.public_url)
}

/// OAuth `state` values issued in the last 10 minutes.
fn states() -> &'static Mutex<HashMap<String, (Uuid, Instant)>> {
    static S: OnceLock<Mutex<HashMap<String, (Uuid, Instant)>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

async fn mendeley_status(_auth: AuthUser) -> Json<Value> {
    Json(json!({ "data": { "configured": mendeley_config().is_some() } }))
}

async fn mendeley_authorize(auth: AuthUser) -> Result<Json<Value>, ApiError> {
    let cfg = mendeley_config()
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "MENDELEY_NOT_CONFIGURED", "Mendeley is not configured on this server"))?;
    let mut raw = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut raw);
    let state = hex::encode(raw);
    {
        let mut map = states().lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(600));
        map.insert(state.clone(), (auth.user_id, Instant::now()));
    }
    let url = format!(
        "https://api.mendeley.com/oauth/authorize?client_id={}&redirect_uri={}&response_type=code&scope=all&state={state}",
        crate::cdn::percent_encode(&cfg.id),
        crate::cdn::percent_encode(&redirect_uri(&cfg)),
    );
    Ok(Json(json!({ "data": { "url": url } })))
}

#[derive(Deserialize)]
struct CallbackQuery {
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    state: Option<String>,
}

/// Mendeley redirects the browser here; the token is handed to the page that
/// opened the window and kept in that browser only.
async fn mendeley_callback(Query(q): Query<CallbackQuery>) -> Response {
    let page = |token: Option<&str>, message: &str| {
        let token_js = serde_json::to_string(&token).unwrap_or_else(|_| "null".into());
        let msg_js = serde_json::to_string(message).unwrap_or_else(|_| "\"\"".into());
        Html(format!(
            "<!doctype html><meta charset=utf-8><title>Mendeley</title><p id=m></p><script>\
             var t={token_js},m={msg_js};document.getElementById('m').textContent=m;\
             if(t){{try{{localStorage.setItem('thotex_mendeley_token',t)}}catch(e){{}}}}\
             if(window.opener){{window.opener.postMessage({{type:'thotex-mendeley',ok:!!t}},location.origin);setTimeout(function(){{window.close()}},300)}}\
             </script>"
        ))
        .into_response()
    };
    let Some(cfg) = mendeley_config() else { return page(None, "Mendeley is not configured.") };
    let valid = q.state.as_deref().is_some_and(|s| {
        let mut map = states().lock().unwrap_or_else(|e| e.into_inner());
        map.remove(s).is_some_and(|(_, t)| t.elapsed() < Duration::from_secs(600))
    });
    let (Some(code), true) = (q.code.as_deref(), valid) else {
        return page(None, "Connection to Mendeley failed. Close this window and try again.");
    };
    let resp = http()
        .post("https://api.mendeley.com/oauth/token")
        .basic_auth(&cfg.id, Some(&cfg.secret))
        .form(&[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", redirect_uri(&cfg).as_str())])
        .send()
        .await;
    let token = match resp {
        Ok(r) if r.status().is_success() => r.json::<Value>().await.ok().and_then(|v| v["access_token"].as_str().map(str::to_string)),
        _ => None,
    };
    match token {
        Some(t) => page(Some(&t), "Mendeley connected. You can close this window."),
        None => page(None, "Mendeley refused the connection. Close this window and try again."),
    }
}

fn mendeley_work(d: &Value) -> Work {
    let authors: Vec<String> = d["authors"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| format!("{} {}", a["first_name"].as_str().unwrap_or(""), a["last_name"].as_str().unwrap_or("")).trim().to_string())
        .filter(|a| !a.is_empty())
        .collect();
    let kind = match d["type"].as_str().unwrap_or("") {
        "journal" => "article",
        "book" => "book",
        "conference_proceedings" => "inproceedings",
        _ => "misc",
    };
    Work {
        kind,
        title: d["title"].as_str().unwrap_or("").to_string(),
        authors,
        year: d["year"].as_i64(),
        venue: d["source"].as_str().unwrap_or("").to_string(),
        doi: d["identifiers"]["doi"].as_str().unwrap_or("").to_string(),
        url: d["websites"][0].as_str().unwrap_or("").to_string(),
        volume: d["volume"].as_str().unwrap_or("").to_string(),
        pages: d["pages"].as_str().unwrap_or("").to_string(),
    }
}

async fn mendeley_documents(_auth: AuthUser, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    if mendeley_config().is_none() {
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "MENDELEY_NOT_CONFIGURED", "Mendeley is not configured on this server"));
    }
    let token = headers
        .get("x-mendeley-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.len() <= 4096 && t.chars().all(|c| c.is_ascii_graphic()))
        .ok_or_else(|| ApiError::bad_request("MENDELEY_TOKEN_REQUIRED", "connect Mendeley first"))?;
    let body = fetch(
        http()
            .get("https://api.mendeley.com/documents")
            .query(&[("limit", "200"), ("view", "bib")])
            .bearer_auth(token)
            .header(header::ACCEPT, "application/vnd.mendeley-document.1+json"),
        "Mendeley",
    )
    .await?;
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let mut bib = String::new();
    let mut n = 0;
    for d in v.as_array().into_iter().flatten() {
        bib.push_str(&to_bibtex(&mendeley_work(d)).1);
        bib.push('\n');
        n += 1;
    }
    Ok(Json(json!({ "data": { "bibtex": bib, "entries": n } })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers() {
        assert_eq!(clean_doi("https://doi.org/10.1093/comjnl/27.2.97").as_deref(), Some("10.1093/comjnl/27.2.97"));
        assert!(clean_doi("11.1/x").is_none());
        assert_eq!(clean_arxiv("arXiv:1706.03762v5").as_deref(), Some("1706.03762v5"));
        assert_eq!(clean_arxiv("hep-th/9711200").as_deref(), Some("hep-th/9711200"));
        assert!(clean_arxiv("../etc").is_none());
    }

    #[test]
    fn bibtex_from_fields() {
        let w = Work {
            kind: "article",
            title: "Literate Programming & more".into(),
            authors: vec!["Donald E. Knuth".into()],
            year: Some(1984),
            venue: "The Computer Journal".into(),
            doi: "10.1093/comjnl/27.2.97".into(),
            url: String::new(),
            volume: "27".into(),
            pages: "97--111".into(),
        };
        let (key, bib) = to_bibtex(&w);
        assert_eq!(key, "knuth1984literate");
        assert!(bib.starts_with("@article{knuth1984literate,"));
        assert!(bib.contains("title = {{Literate Programming \\& more}}"));
        assert_eq!(first_key(&bib).as_deref(), Some("knuth1984literate"));
    }
}
