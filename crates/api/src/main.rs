//! ThoTeX API — HTTP frontend for projects, files, builds, and auth.
//!
//! Compilation runs in the separate `thotex-worker` process, which polls the
//! `builds` table. This process never spawns a compiler.
//!
//! Run with:
//!   DATABASE_URL=postgres://thotex:<password>@127.0.0.1:5432/thotex cargo run -p thotex-api
//! or rely on the fallback to /home/hatch/.config/thotex/pg.env (mode 600).

mod access;
mod auth;
mod builds;
mod chat;
mod collab;
mod comments;
mod error;
mod files;
mod history;
mod projects;
mod sharing;
mod ws_proxy;

use std::collections::HashMap;

use axum::{
    extract::State,
    http::{
        header::{AUTHORIZATION, CONTENT_TYPE},
        Method, StatusCode,
    },
    response::Json,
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
}

#[tokio::main]
async fn main() {
    let pool = build_pool().await.unwrap_or_else(|e| {
        eprintln!("FATAL: invalid database configuration: {e}");
        std::process::exit(1);
    });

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

    let state = AppState { pool };

    let api = Router::new()
        .merge(auth::routes())
        .merge(projects::routes())
        .merge(files::routes())
        .merge(builds::routes())
        .merge(sharing::routes())
        .merge(history::routes())
        .merge(comments::routes())
        .merge(chat::routes())
        .merge(collab::routes());

    let app = Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .nest("/api/v1", api)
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

    let app = app.layer(cors).with_state(state);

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

/// Liveness probe: no database access required.
async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok" }))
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
    let pool_options = PgPoolOptions::new().max_connections(5);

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
