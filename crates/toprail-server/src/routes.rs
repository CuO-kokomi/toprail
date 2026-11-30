use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use toprail_core::{RawHookEvent, PROTOCOL_VERSION};

use crate::ServerState;

/// Builds the authenticated Axum router for Toprail loopback endpoints:
/// - `GET  /v1/health`
/// - `POST /v1/events`
/// - `POST /v1/permission`
/// - `POST /v1/statusline`
pub fn build_router(state: ServerState, max_body_bytes: usize) -> Router {
    Router::new()
        .route("/v1/health", get(health_handler))
        .route("/v1/events", post(events_handler))
        .route("/v1/permission", post(permission_handler))
        .route("/v1/statusline", post(statusline_handler))
        .layer(DefaultBodyLimit::max(max_body_bytes))
        .with_state(state)
}

async fn health_handler(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    state
        .auth
        .validate_headers(&headers)
        .map_err(|_| StatusCode::UNAUTHORIZED)?;

    Ok(Json(json!({
        "status": "ok",
        "protocol_version": PROTOCOL_VERSION,
        "pid": std::process::id(),
    })))
}

async fn events_handler(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(event): Json<RawHookEvent>,
) -> Result<StatusCode, StatusCode> {
    state
        .auth
        .validate_headers(&headers)
        .map_err(|_| StatusCode::UNAUTHORIZED)?;

    let _ = state.event_tx.try_send(event);
    Ok(StatusCode::ACCEPTED)
}

async fn permission_handler(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(_payload): Json<Value>,
) -> Result<StatusCode, StatusCode> {
    state
        .auth
        .validate_headers(&headers)
        .map_err(|_| StatusCode::UNAUTHORIZED)?;

    // Stage 2B connects blocking approval/question resolution via `state.pending`.
    // Fail-open (204 No Content) lets the terminal handle confirmation when unresolved.
    Ok(StatusCode::NO_CONTENT)
}

async fn statusline_handler(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(_payload): Json<Value>,
) -> Result<StatusCode, StatusCode> {
    state
        .auth
        .validate_headers(&headers)
        .map_err(|_| StatusCode::UNAUTHORIZED)?;

    Ok(StatusCode::ACCEPTED)
}
