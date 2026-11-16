//! ThoTeX API — HTTP frontend for projects, files, builds, and auth.
//!
//! Compilation runs in the separate `thotex-worker` process, which polls the
//! `builds` table. This process never spawns a compiler.
//!
//! Run with:
//!   DATABASE_URL=postgres://thotex:<password>@127.0.0.1:5432/thotex cargo run -p thotex-api
//! or rely on the fallback to /home/hatch/.config/thotex/pg.env (mode 600).

mod access;
mod agent;
mod ai;
mod archive;
mod auth;
mod builds;
mod cdn;
mod chat;
mod comments;
mod dashboard;
mod error;
mod files;
mod git;
mod github;
mod history;
mod ide;
mod linked;
mod mcp;
mod oauth;
mod projects;
mod refs;
mod secret;
mod sharing;
mod suggestions;
mod synctex;
mod tex;
mod ws_proxy;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::{
    extract::State,
    http::{
        header::{self, HeaderValue, AUTHORIZATION, CONTENT_TYPE},
        Method, StatusCode,
    },
    response::{IntoResponse, Json, Response},
    routing::get,
    Router,
};
use serde_json::json;
use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions},
    PgPool,
};
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    services::{ServeDir, ServeFile},
};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    /// Failed sign-in attempts per normalized email: (count, window start).
    pub login_attempts: Arc<Mutex<HashMap<String, (u32, Instant)>>>,
}

#[tokio::main]
async fn main() {
    let pool = build_pool().await.unwrap_or_else(|e| {
        eprintln!("FATAL: invalid database configuration: {e}");
        std::process::exit(1);
    });
    run_migrations(&pool).await;

    // Extra origins (comma-separated) via THOTEX_CORS_ORIGINS, e.g. a local
    // dev server on another port.
    let mut origins = vec![
        "http://127.0.0.1:5173".parse().expect("valid CORS origin"),
        "https://thotex.gutivanian.id"
            .parse()
            .expect("valid CORS origin"),
    ];
    for o in std::env::var("THOTEX_CORS_ORIGINS")
        .unwrap_or_default()
        .split(',')
    {
        match o.trim().parse() {
            Ok(v) if !o.trim().is_empty() => origins.push(v),
            _ => {}
        }
    }
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([AUTHORIZATION, CONTENT_TYPE]);

    let state = AppState {
        pool,
        login_attempts: Arc::new(Mutex::new(HashMap::new())),
    };

    let api = Router::new()
        .merge(auth::routes())
        .merge(projects::routes())
        .merge(files::routes())
        .merge(builds::routes())
        .merge(sharing::routes())
        .merge(history::routes())
        .merge(comments::routes())
        .merge(chat::routes())
        .merge(archive::routes())
        .merge(github::routes())
        .merge(suggestions::routes())
        .merge(ai::routes())
        .merge(git::routes())
        .merge(dashboard::routes())
        .merge(refs::routes())
        .merge(linked::routes())
        .merge(ide::routes())
        .merge(agent::routes())
        .merge(tex::routes())
        .merge(oauth::api_routes())
        // Unknown API paths answer with the JSON envelope, never the SPA.
        .fallback(api_not_found);

    let app = Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .nest("/api/v1", api)
        .merge(git::smart_routes())
        .merge(mcp::routes())
        .merge(oauth::public_routes())
        .merge(ws_proxy::routes());

    // Serve the statically-built SvelteKit SPA (apps/web/build) at every
    // otherwise-unmatched path, with index.html as the SPA fallback. This is
    // what makes https://thotex.gutivanian.id/ render the app instead of 404.
    // API routes above always win; the fallback only runs when nothing matched.
    // Missing build dir at startup = API-only mode (warning, not fatal) so a
    // frontend build problem can never take the API down.
    let web_dir = std::env::var("THOTEX_WEB_DIR")
        .unwrap_or_else(|_| "/home/hatch/workspace/thotex/apps/web/build".to_string());
    let index = std::path::Path::new(&web_dir).join("index.html");
    let app = if index.exists() {
        eprintln!("serving web UI from {web_dir}");
        // NOTE: plain `fallback` (not `not_found_service`, which forces a 404
        // status) so SPA routes return 200 with index.html.
        app.fallback_service(ServeDir::new(&web_dir).fallback(ServeFile::new(index)))
    } else {
        eprintln!("WARN: web build dir {web_dir} missing or has no index.html; serving API only");
        app
    };

    let app = app
        .layer(axum::middleware::map_response(harden_response))
        .layer(cors)
        .with_state(state);

    // THOTEX_BIND overrides the listen address (default 127.0.0.1:3001).
    let bind = std::env::var("THOTEX_BIND").unwrap_or_else(|_| "127.0.0.1:3001".to_string());
    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .unwrap_or_else(|e| {
            eprintln!("FATAL: cannot bind {bind}: {e}");
            std::process::exit(1);
        });
    println!("thotex-api listening on {bind}");
    if let Err(e) = axum::serve(listener, app).await {
        eprintln!("FATAL: server error: {e}");
        std::process::exit(1);
    }
}

async fn api_not_found() -> error::ApiError {
    error::ApiError::not_found("route")
}

/// Largest plain-text rejection body re-wrapped into the JSON envelope.
const MAX_REWRAP_BYTES: usize = 64 * 1024;

/// Every response: baseline security headers. Client errors produced by the
/// framework itself (JSON/query/path rejections, body limits, 405) come back
/// as plain text; re-wrap them in the API's `{code, message}` envelope.
async fn harden_response(response: Response) -> Response {
    let status = response.status();
    let is_json = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    let is_upgrade = status == StatusCode::SWITCHING_PROTOCOLS;
    let mut response = if status.is_client_error() && !is_json && !is_upgrade {
        let (parts, body) = response.into_parts();
        let text = axum::body::to_bytes(body, MAX_REWRAP_BYTES)
            .await
            .map(|b| String::from_utf8_lossy(&b).trim().to_string())
            .unwrap_or_default();
        let code = match status {
            StatusCode::NOT_FOUND => "NOT_FOUND",
            StatusCode::METHOD_NOT_ALLOWED => "METHOD_NOT_ALLOWED",
            StatusCode::PAYLOAD_TOO_LARGE => "PAYLOAD_TOO_LARGE",
            StatusCode::UNSUPPORTED_MEDIA_TYPE => "UNSUPPORTED_MEDIA_TYPE",
            StatusCode::UNPROCESSABLE_ENTITY => "INVALID_BODY",
            _ => "BAD_REQUEST",
        };
        let message = match status {
            StatusCode::PAYLOAD_TOO_LARGE => "request body is too large".to_string(),
            StatusCode::METHOD_NOT_ALLOWED => "method not allowed for this route".to_string(),
            _ if text.is_empty() => status
                .canonical_reason()
                .unwrap_or("bad request")
                .to_lowercase(),
            _ => text,
        };
        let mut wrapped = error::ApiError::new(status, code, message).into_response();
        for (name, value) in parts.headers.iter() {
            if *name != header::CONTENT_TYPE && *name != header::CONTENT_LENGTH {
                wrapped.headers_mut().insert(name.clone(), value.clone());
            }
        }
        wrapped
    } else {
        response
    };
    let headers = response.headers_mut();
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "strict-origin-when-cross-origin"),
        (header::STRICT_TRANSPORT_SECURITY, "max-age=31536000"),
        (
            header::CONTENT_SECURITY_POLICY,
            "frame-ancestors 'none'; object-src 'none'; base-uri 'self'",
        ),
    ] {
        if !headers.contains_key(&name) {
            headers.insert(name, HeaderValue::from_static(value));
        }
    }
    response
}

/// Apply `migrations/*.sql` files not yet recorded in `schema_migrations`,
/// in name order, each in its own transaction. Stops at the first failure
/// (the API keeps running; the failure is logged). The directory comes from
/// THOTEX_MIGRATIONS_DIR; a missing directory skips the step.
async fn run_migrations(pool: &PgPool) {
    let dir = std::env::var("THOTEX_MIGRATIONS_DIR")
        .unwrap_or_else(|_| "/home/hatch/workspace/thotex/migrations".to_string());
    let mut files: Vec<String> = match std::fs::read_dir(&dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".sql"))
            .collect(),
        Err(e) => {
            eprintln!("migrations: cannot read {dir} ({e}); skipped");
            return;
        }
    };
    files.sort();
    if let Err(e) = sqlx::query(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
             filename text PRIMARY KEY,
             applied_at timestamptz NOT NULL DEFAULT now())",
    )
    .execute(pool)
    .await
    {
        eprintln!("migrations: cannot ensure schema_migrations: {e}");
        return;
    }
    let applied: Vec<(String,)> = match sqlx::query_as("SELECT filename FROM schema_migrations")
        .fetch_all(pool)
        .await
    {
        Ok(rows) => rows,
        Err(e) => {
            eprintln!("migrations: cannot list applied migrations: {e}");
            return;
        }
    };
    for file in files {
        if applied.iter().any(|(f,)| *f == file) {
            continue;
        }
        let path = std::path::Path::new(&dir).join(&file);
        let sql = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("migrations: cannot read {file}: {e}; stopping");
                return;
            }
        };
        let result = async {
            let mut tx = pool.begin().await?;
            sqlx::raw_sql(&sql).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO schema_migrations (filename) VALUES ($1)")
                .bind(&file)
                .execute(&mut *tx)
                .await?;
            tx.commit().await
        }
        .await;
        match result {
            Ok(()) => println!("migrations: applied {file}"),
            Err(e) => {
                eprintln!("migrations: {file} failed ({e}); stopping");
                return;
            }
        }
    }
}

/// Liveness probe: no database access required.
async fn health() -> Json<serde_json::Value> {
    // `build`: the commit this binary was built from (see build.rs).
    Json(json!({ "status": "ok", "build": env!("THOTEX_BUILD") }))
}

/// Readiness probe: tries to acquire a pooled connection.
async fn ready(State(state): State<AppState>) -> (StatusCode, Json<serde_json::Value>) {
    match state.pool.acquire().await {
        Ok(_) => (StatusCode::OK, Json(json!({ "status": "ok" }))),
        Err(e) => {
            eprintln!("readiness check failed: {e}");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "status": "degraded" })),
            )
        }
    }
}

/// Build the pool from `DATABASE_URL`, falling back to the operator-managed
/// `/home/hatch/.config/thotex/pg.env` (mode 600, never committed).
async fn build_pool() -> Result<PgPool, String> {
    let pool_options = PgPoolOptions::new()
        // The UI fires several requests at once; each holds a connection.
        // Managed Postgres plans cap connections (Aiven hobbyist: ~20 for
        // every service together), so keep the default modest.
        .max_connections(
            std::env::var("THOTEX_DB_MAX_CONNECTIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(8),
        )
        .min_connections(2)
        // A ping on every acquire costs a round trip to the database (about
        // 300 ms to the remote one on the dev VM, doubling every query). Only
        // connections idle long enough to have been dropped are checked.
        .test_before_acquire(false)
        .before_acquire(|conn, meta| {
            Box::pin(async move {
                if meta.idle_for > std::time::Duration::from_secs(30) {
                    sqlx::Connection::ping(conn).await?;
                }
                Ok(true)
            })
        });

    if let Ok(url) = std::env::var("DATABASE_URL") {
        if !url.trim().is_empty() {
            return pool_options
                .connect(&url)
                .await
                .map_err(|e| format!("DATABASE_URL invalid: {e}"));
        }
    }

    let vars = read_env_file("/home/hatch/.config/thotex/pg.env")?;
    let get = |k: &str| {
        vars.get(k)
            .cloned()
            .ok_or_else(|| format!("pg.env missing {k}"))
    };
    let options = PgConnectOptions::new()
        .host(&get("PGHOST")?)
        .port(
            get("PGPORT")?
                .parse::<u16>()
                .map_err(|e| format!("bad PGPORT: {e}"))?,
        )
        .database(&get("PGDATABASE")?)
        .username(&get("PGUSER")?)
        .password(&get("PGPASSWORD")?);

    pool_options
        .connect_with(options)
        .await
        .map_err(|e| format!("database unreachable via pg.env: {e}"))
}

fn read_env_file(path: &str) -> Result<HashMap<String, String>, String> {
    let content = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    let mut vars = HashMap::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            vars.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    Ok(vars)
}
