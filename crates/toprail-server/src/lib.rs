//! Loopback-only (`127.0.0.1`) HTTP/SSE hook ingestion, statusline telemetry,
//! and blocking approval server for Toprail.
//!
//! Security invariants:
//! - Binds strictly to `127.0.0.1` (never `0.0.0.0`).
//! - Authenticates every request with a 256-bit OS CSPRNG Bearer token (constant-time check).
//! - Writes `runtime.json` atomically with owner-only (`0600`) permissions and cleans up on drop/shutdown.
//! - Rejects non-loopback `Host` headers (`403`, DNS rebinding) and any `Origin` header (`403`, CSRF).
//! - Caps JSON payloads at 512 KiB (`413 Payload Too Large`).
//! - Blocking approvals/questions always fail open (`204 No Content`) on defer, timeout, or shutdown.

pub mod auth;
pub mod pending;
pub mod routes;
pub mod sse;

#[cfg(test)]
mod tests;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::{broadcast, mpsc, watch};
use toprail_core::{runtime_file_path, AgentId, HudEvent, RawHookEvent, RuntimeConnectionInfo};

use crate::auth::{LoopbackAuth, RuntimeFileGuard};
use crate::pending::PendingBroker;

/// Default maximum HTTP request body size (512 KiB).
pub const DEFAULT_MAX_BODY_BYTES: usize = 512 * 1024;
/// Default blocking approval/question wait timeout before failing open (`204 No Content`).
pub const DEFAULT_APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);
/// Default SSE keep-alive comment interval.
pub const DEFAULT_SSE_KEEPALIVE: Duration = Duration::from_secs(15);

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("failed to bind loopback socket: {0}")]
    Bind(#[from] std::io::Error),

    #[error("failed to write runtime connection info: {0}")]
    RuntimeFile(std::io::Error),

    #[error("server already shut down")]
    Closed,
}

/// Raw statusline telemetry event ingested via `POST /v1/statusline/{agent}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct StatuslineEvent {
    pub agent_id: AgentId,
    pub received_at: DateTime<Utc>,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Port to bind on `127.0.0.1`; `0` requests an ephemeral OS-assigned port.
    pub port: u16,
    /// Maximum HTTP request body size in bytes (default: 512 KiB).
    pub max_body_bytes: usize,
    /// Optional path where `runtime.json` is written atomically with `0600` permissions.
    /// Defaults to `Some(toprail_core::runtime_file_path())`; set `None` for in-memory tests.
    pub runtime_file: Option<PathBuf>,
    /// Maximum time a blocking approval/question HTTP request is held before failing open (`204`).
    pub approval_timeout: Duration,
    /// Keep-alive comment interval for `GET /v1/events` SSE clients.
    pub sse_keepalive: Duration,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: 0,
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            runtime_file: Some(runtime_file_path()),
            approval_timeout: DEFAULT_APPROVAL_TIMEOUT,
            sse_keepalive: DEFAULT_SSE_KEEPALIVE,
        }
    }
}

impl ServerConfig {
    /// Ephemeral loopback config without touching `~/.config/toprail/runtime.json` (ideal for tests).
    pub fn in_memory() -> Self {
        Self {
            runtime_file: None,
            ..Self::default()
        }
    }

    /// Ephemeral loopback config writing `runtime.json` to an explicit path.
    pub fn with_runtime_file(path: PathBuf) -> Self {
        Self {
            runtime_file: Some(path),
            ..Self::default()
        }
    }
}

/// Shared state injected into Axum handlers and SSE connections.
#[derive(Clone)]
pub struct ServerState {
    pub auth: Arc<LoopbackAuth>,
    pub pending: Arc<PendingBroker>,
    pub event_tx: mpsc::Sender<RawHookEvent>,
    pub statusline_tx: Option<mpsc::Sender<StatuslineEvent>>,
    pub hud_tx: broadcast::Sender<HudEvent>,
    pub started_at: Instant,
    pub max_body_bytes: usize,
    pub approval_timeout: Duration,
    pub shutdown_rx: watch::Receiver<bool>,
}

/// Running loopback server handle with connection info (`port`, `token`, `pid`),
/// pending approval broker, SSE broadcaster, and automatic drop/shutdown cleanup.
pub struct ServerHandle {
    pub info: RuntimeConnectionInfo,
    pub addr: SocketAddr,
    pub pending: Arc<PendingBroker>,
    pub hud_tx: broadcast::Sender<HudEvent>,
    statusline_rx: Option<mpsc::Receiver<StatuslineEvent>>,
    runtime_guard: Option<RuntimeFileGuard>,
    shutdown_tx: Option<watch::Sender<bool>>,
    server_task: Option<tokio::task::JoinHandle<()>>,
    dispatcher_task: Option<tokio::task::JoinHandle<()>>,
}

impl ServerHandle {
    /// Takes ownership of the built-in statusline telemetry receiver (when created via [`start_server`]).
    pub fn take_statusline_rx(&mut self) -> Option<mpsc::Receiver<StatuslineEvent>> {
        self.statusline_rx.take()
    }

    /// Returns the `runtime.json` path managed by this server, if enabled.
    pub fn runtime_file_path(&self) -> Option<&Path> {
        self.runtime_guard.as_ref().map(RuntimeFileGuard::path)
    }

    /// Gracefully shuts down the loopback server, releases all pending blocking approvals
    /// fail-open (`204 No Content`), closes active SSE streams, and removes `runtime.json`.
    pub async fn shutdown(mut self) {
        self.trigger_shutdown_sync();
        if let Some(handle) = self.dispatcher_task.take() {
            let _ = tokio::time::timeout(Duration::from_secs(2), handle).await;
        }
        if let Some(handle) = self.server_task.take() {
            let _ = tokio::time::timeout(Duration::from_secs(2), handle).await;
        }
    }

    fn trigger_shutdown_sync(&mut self) {
        self.pending.cancel_all();
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(mut guard) = self.runtime_guard.take() {
            guard.cleanup_now();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.trigger_shutdown_sync();
    }
}

/// Starts the authenticated loopback HTTP/SSE server on `127.0.0.1` with a built-in
/// statusline telemetry channel retrievable via [`ServerHandle::take_statusline_rx`].
pub async fn start_server(
    config: ServerConfig,
    event_tx: mpsc::Sender<RawHookEvent>,
) -> Result<ServerHandle, ServerError> {
    let (statusline_tx, statusline_rx) = mpsc::channel(128);
    let mut handle = start_server_internal(config, event_tx, Some(statusline_tx)).await?;
    handle.statusline_rx = Some(statusline_rx);
    Ok(handle)
}

/// Starts the authenticated loopback HTTP/SSE server using caller-provided hook and
/// statusline channels.
pub async fn start_server_with_statusline(
    config: ServerConfig,
    event_tx: mpsc::Sender<RawHookEvent>,
    statusline_tx: mpsc::Sender<StatuslineEvent>,
) -> Result<ServerHandle, ServerError> {
    start_server_internal(config, event_tx, Some(statusline_tx)).await
}

async fn start_server_internal(
    config: ServerConfig,
    event_tx: mpsc::Sender<RawHookEvent>,
    statusline_tx: Option<mpsc::Sender<StatuslineEvent>>,
) -> Result<ServerHandle, ServerError> {
    let listener =
        tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], config.port))).await?;
    let addr = listener.local_addr()?;

    let auth = Arc::new(LoopbackAuth::try_generate(addr.port())?);
    let info = auth.runtime_info();

    let runtime_guard = match config.runtime_file {
        Some(path) => {
            Some(RuntimeFileGuard::create(path, &info).map_err(ServerError::RuntimeFile)?)
        }
        None => None,
    };

    let pending = Arc::new(PendingBroker::new());
    let (hud_tx, _hud_rx) = broadcast::channel::<HudEvent>(256);
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    let state = ServerState {
        auth: Arc::clone(&auth),
        pending: Arc::clone(&pending),
        event_tx,
        statusline_tx,
        hud_tx: hud_tx.clone(),
        started_at: Instant::now(),
        max_body_bytes: config.max_body_bytes,
        approval_timeout: config.approval_timeout,
        shutdown_rx: shutdown_rx.clone(),
    };

    let router = routes::build_router(state.clone(), config.max_body_bytes);
    let (sse_listener, dispatcher_task) = sse::spawn_sse_dispatcher(
        listener,
        addr,
        state,
        shutdown_rx.clone(),
        config.sse_keepalive,
    );

    let mut graceful_rx = shutdown_rx;
    let server_task = tokio::spawn(async move {
        let server = axum::serve(sse_listener, router).with_graceful_shutdown(async move {
            if *graceful_rx.borrow() {
                return;
            }
            while graceful_rx.changed().await.is_ok() {
                if *graceful_rx.borrow() {
                    break;
                }
            }
        });
        if let Err(err) = server.await {
            tracing::error!(error = %err, "toprail loopback server terminated with error");
        }
    });

    Ok(ServerHandle {
        info,
        addr,
        pending,
        hud_tx,
        statusline_rx: None,
        runtime_guard,
        shutdown_tx: Some(shutdown_tx),
        server_task: Some(server_task),
        dispatcher_task: Some(dispatcher_task),
    })
}
