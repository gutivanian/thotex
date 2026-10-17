//! WebSocket reverse proxy for the Hocuspocus collaboration server.
//!
//! Browsers on the public internet cannot reach the collab service's
//! loopback port (127.0.0.1:1234), so this module accepts WebSocket upgrades
//! at `/collab` (and any sub-path) and relays frames bidirectionally to the
//! upstream server. The request path and query string are forwarded
//! unchanged; Hocuspocus multiplexes documents via its own protocol messages,
//! so the proxy is intentionally transparent — it performs no auth itself
//! (the collab server authenticates every connection).
//!
//! Upstream address: `COLLAB_UPSTREAM` env var, default `127.0.0.1:1234`.

use axum::{
    extract::{
        ws::{CloseFrame, Message as AxMessage, WebSocket, WebSocketUpgrade},
        RawQuery,
    },
    http::Uri,
    response::IntoResponse,
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message as WsMessage;

fn upstream_base() -> String {
    std::env::var("COLLAB_UPSTREAM").unwrap_or_else(|_| "127.0.0.1:1234".to_string())
}

pub fn routes() -> Router<super::AppState> {
    Router::new()
        .route("/collab", get(proxy))
        .route("/collab/{*rest}", get(proxy))
}

async fn proxy(ws: WebSocketUpgrade, uri: Uri, RawQuery(query): RawQuery) -> impl IntoResponse {
    // Forward everything after "/collab" (usually empty — Hocuspocus routes
    // documents via protocol messages, not the URL path).
    let rest = uri.path().strip_prefix("/collab").unwrap_or("").to_string();
    ws.on_upgrade(move |client_socket| async move {
        relay(client_socket, rest, query.unwrap_or_default()).await;
    })
}

async fn relay(mut client: WebSocket, rest: String, query: String) {
    let mut url = format!("ws://{}/{rest}", upstream_base());
    if !query.is_empty() {
        url.push('?');
        url.push_str(&query);
    }
    eprintln!("collab proxy: dialing {url}");
    let (upstream, _) = match tokio_tungstenite::connect_async(&url).await {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("collab proxy: upstream connect to {url} failed: {e}");
            let _ = client.close().await;
            return;
        }
    };
    eprintln!("collab proxy: upstream connected");

    let (mut up_sink, mut up_stream) = upstream.split();
    let (mut cl_sink, mut cl_stream) = client.split();

    let client_to_upstream = async {
        while let Some(msg) = cl_stream.next().await {
            let msg = match msg {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("collab proxy: client stream error: {e}");
                    break;
                }
            };
            let out = match msg {
                // axum and tungstenite wrap `Bytes` in distinct `Utf8Bytes`
                // newtypes; convert through &str (both ends are valid UTF-8).
                AxMessage::Text(t) => WsMessage::Text(t.as_str().into()),
                AxMessage::Binary(b) => WsMessage::Binary(b),
                AxMessage::Ping(b) => WsMessage::Ping(b),
                AxMessage::Pong(b) => WsMessage::Pong(b),
                AxMessage::Close(frame) => WsMessage::Close(frame.map(|f| {
                    tokio_tungstenite::tungstenite::protocol::CloseFrame {
                        code: f.code.into(),
                        reason: f.reason.as_str().into(),
                    }
                })),
            };
            if up_sink.send(out).await.is_err() {
                break;
            }
        }
    };

    let upstream_to_client = async {
        while let Some(msg) = up_stream.next().await {
            let msg = match msg {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("collab proxy: upstream stream error: {e}");
                    break;
                }
            };
            let out = match msg {
                WsMessage::Text(t) => AxMessage::Text(t.as_str().into()),
                WsMessage::Binary(b) => AxMessage::Binary(b),
                WsMessage::Ping(b) => AxMessage::Ping(b),
                WsMessage::Pong(b) => AxMessage::Pong(b),
                WsMessage::Close(frame) => AxMessage::Close(frame.map(|f| CloseFrame {
                    code: f.code.into(),
                    reason: f.reason.as_str().into(),
                })),
                WsMessage::Frame(_) => continue,
            };
            if cl_sink.send(out).await.is_err() {
                break;
            }
        }
    };

    // Whichever direction ends first, the relay is over; dropping the split
    // halves closes both sockets.
    tokio::select! {
        _ = client_to_upstream => {},
        _ = upstream_to_client => {},
    }
}
