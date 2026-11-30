//! Loopback-only (`127.0.0.1`) HTTP hook ingestion & blocking approval server.
//!
//! Security invariants:
//! - Binds strictly to `127.0.0.1` (never `0.0.0.0`).
//! - Authenticates every request with a 256-bit CSPRNG Bearer token (constant-time check).
//! - Rejects non-loopback `Host` headers and rejects any request carrying an `Origin` header.

pub mod auth;
pub mod pending;
pub mod routes;

use std::net::SocketAddr;
use std::sync::Arc;

use thiserror::Error;
use tokio::sync::mpsc;
use toprail_core::{RawHookEvent, RuntimeConnectionInfo};

use crate::auth::LoopbackAuth;
use crate::pending::PendingBroker;

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("failed to bind loopback socket: {0}")]
    Bind(#[from] std::io::Error),

    #[error("server already shut down")]
    Closed,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Port to bind on `127.0.0.1`; `0` requests an ephemeral OS-assigned port.
    pub port: u16,
    /// Maximum HTTP request body size in bytes (default: 512 KiB).
    pub max_body_bytes: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: 0,
            max_body_bytes: 512 * 1024,
        }
    }
}

/// Shared state injected into Axum handlers.
#[derive(Clone)]
pub struct ServerState {
    pub auth: Arc<LoopbackAuth>,
    pub pending: Arc<PendingBroker>,
    pub event_tx: mpsc::Sender<RawHookEvent>,
}

/// Running loopback server handle with connection info (`port`, `token`, `pid`).
pub struct ServerHandle {
    pub info: RuntimeConnectionInfo,
    pub addr: SocketAddr,
    pub pending: Arc<PendingBroker>,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl ServerHandle {
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Starts the authenticated loopback HTTP server on `127.0.0.1`.
pub async fn start_server(
    config: ServerConfig,
    event_tx: mpsc::Sender<RawHookEvent>,
) -> Result<ServerHandle, ServerError> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], config.port))).await?;
    let addr = listener.local_addr()?;
    let auth = Arc::new(LoopbackAuth::generate(addr.port()));
    let pending = Arc::new(PendingBroker::new());

    let state = ServerState {
        auth: Arc::clone(&auth),
        pending: Arc::clone(&pending),
        event_tx,
    };

    let router = routes::build_router(state, config.max_body_bytes);
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();

    tokio::spawn(async move {
        let server = axum::serve(listener, router).with_graceful_shutdown(async {
            let _ = shutdown_rx.await;
        });
        if let Err(err) = server.await {
            tracing::error!(error = %err, "toprail loopback server terminated with error");
        }
    });

    let info = auth.runtime_info();
    Ok(ServerHandle {
        info,
        addr,
        pending,
        shutdown_tx: Some(shutdown_tx),
    })
}
