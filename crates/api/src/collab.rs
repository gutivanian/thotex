//! WebSocket stub for the collaboration PoC decision.
//!
//! Phase 0 only: accept the upgrade, send a placeholder message, then close.
//! Real collaboration semantics are decided separately.

use axum::{
    extract::ws::{Message, WebSocketUpgrade},
    response::IntoResponse,
    routing::get,
    Router,
};

use crate::AppState;

pub fn routes() -> Router<AppState> {
    Router::new().route("/ws", get(ws_handler))
}

async fn ws_handler(ws: WebSocketUpgrade) -> impl IntoResponse {
    ws.on_upgrade(|mut socket| async move {
        let _ = socket
            .send(Message::Text("collab PoC pending".into()))
            .await;
        // Dropping the socket closes the connection (stub).
    })
}
