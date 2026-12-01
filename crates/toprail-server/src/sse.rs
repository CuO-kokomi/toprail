use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use http::header::{HeaderName, HeaderValue};
use http::HeaderMap;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc, watch};
use toprail_core::HudEvent;

use crate::auth::AuthFailure;
use crate::ServerState;

const SSE_PREFIX_SPACE: &[u8] = b"GET /v1/events ";
const SSE_PREFIX_QUERY: &[u8] = b"GET /v1/events?";
const MAX_SSE_HEADER_BYTES: usize = 16 * 1024;
const PEEK_TIMEOUT: Duration = Duration::from_secs(2);
const HEADER_TIMEOUT: Duration = Duration::from_secs(5);

/// `TcpStream` wrapper that replays already-read prefix bytes before delegating
/// seamlessly to the underlying socket.
pub struct PrefixedTcpStream {
    prefix: Vec<u8>,
    offset: usize,
    inner: TcpStream,
}

impl PrefixedTcpStream {
    fn new(prefix: Vec<u8>, inner: TcpStream) -> Self {
        Self {
            prefix,
            offset: 0,
            inner,
        }
    }
}

impl AsyncRead for PrefixedTcpStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.offset < self.prefix.len() {
            let remaining = &self.prefix[self.offset..];
            let to_copy = remaining.len().min(buf.remaining());
            buf.put_slice(&remaining[..to_copy]);
            self.offset += to_copy;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for PrefixedTcpStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Custom [`axum::serve::Listener`] fed by the loopback dispatcher so `GET /v1/events`
/// streams real chunked HTTP/1.1 Server-Sent Events while every other route flows
/// directly through Axum's router and middleware stack.
pub struct SseAwareListener {
    local_addr: SocketAddr,
    rx: mpsc::Receiver<(PrefixedTcpStream, SocketAddr)>,
}

impl axum::serve::Listener for SseAwareListener {
    type Io = PrefixedTcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.rx.recv().await {
            Some(conn) => conn,
            // Wait quietly until `axum::serve`'s graceful shutdown cancels `accept()`.
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Ok(self.local_addr)
    }
}

/// Spawns the loopback connection dispatcher that routes `GET /v1/events` to the
/// authenticated SSE broadcaster and forwards all other connections to Axum.
pub fn spawn_sse_dispatcher(
    listener: TcpListener,
    local_addr: SocketAddr,
    state: ServerState,
    mut shutdown_rx: watch::Receiver<bool>,
    keepalive_interval: Duration,
) -> (SseAwareListener, tokio::task::JoinHandle<()>) {
    let (axum_tx, axum_rx) = mpsc::channel::<(PrefixedTcpStream, SocketAddr)>(256);

    let handle = tokio::spawn(async move {
        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                }
                accepted = listener.accept() => {
                    match accepted {
                        Ok((stream, peer_addr)) => {
                            let state = state.clone();
                            let shutdown_rx = shutdown_rx.clone();
                            let axum_tx = axum_tx.clone();
                            tokio::spawn(async move {
                                dispatch_connection(
                                    stream,
                                    peer_addr,
                                    state,
                                    shutdown_rx,
                                    axum_tx,
                                    keepalive_interval,
                                )
                                .await;
                            });
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "loopback TCP accept error");
                            tokio::time::sleep(Duration::from_millis(25)).await;
                        }
                    }
                }
            }
        }
    });

    (
        SseAwareListener {
            local_addr,
            rx: axum_rx,
        },
        handle,
    )
}

async fn dispatch_connection(
    mut stream: TcpStream,
    peer_addr: SocketAddr,
    state: ServerState,
    shutdown_rx: watch::Receiver<bool>,
    axum_tx: mpsc::Sender<(PrefixedTcpStream, SocketAddr)>,
    keepalive_interval: Duration,
) {
    let _ = stream.set_nodelay(true);

    let mut prefix = Vec::with_capacity(256);
    let mut chunk = [0u8; 256];

    let is_sse = loop {
        if prefix.starts_with(SSE_PREFIX_SPACE) || prefix.starts_with(SSE_PREFIX_QUERY) {
            break true;
        }
        let still_possible =
            SSE_PREFIX_SPACE.starts_with(&prefix) || SSE_PREFIX_QUERY.starts_with(&prefix);
        if !still_possible || prefix.len() >= SSE_PREFIX_SPACE.len() {
            break false;
        }

        match tokio::time::timeout(PEEK_TIMEOUT, stream.read(&mut chunk)).await {
            Ok(Ok(0)) => return,
            Ok(Ok(n)) => prefix.extend_from_slice(&chunk[..n]),
            Ok(Err(_)) | Err(_) => return,
        }
    };

    if is_sse {
        handle_sse_connection(stream, prefix, state, shutdown_rx, keepalive_interval).await;
    } else {
        let _ = axum_tx
            .send((PrefixedTcpStream::new(prefix, stream), peer_addr))
            .await;
    }
}

async fn handle_sse_connection(
    mut stream: TcpStream,
    mut buf: Vec<u8>,
    state: ServerState,
    mut shutdown_rx: watch::Receiver<bool>,
    keepalive_interval: Duration,
) {
    // Finish reading the HTTP/1.1 request headers up to the blank line.
    let header_end = loop {
        if let Some(idx) = find_header_end(&buf) {
            break idx;
        }
        if buf.len() >= MAX_SSE_HEADER_BYTES {
            let _ = write_json_error(
                &mut stream,
                431,
                "Request Header Fields Too Large",
                "headers_too_large",
            )
            .await;
            return;
        }
        let mut tmp = [0u8; 1024];
        match tokio::time::timeout(HEADER_TIMEOUT, stream.read(&mut tmp)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return,
            Ok(Ok(n)) => buf.extend_from_slice(&tmp[..n]),
        }
    };

    let headers = match parse_http_headers(&buf[..header_end]) {
        Ok(map) => map,
        Err(_) => {
            let _ = write_json_error(&mut stream, 400, "Bad Request", "malformed_headers").await;
            return;
        }
    };

    if let Err(failure) = state.auth.validate_headers(&headers) {
        let _ = write_auth_failure(&mut stream, failure).await;
        return;
    }

    // Subscribe BEFORE sending `200 OK` so any event broadcast immediately after
    // the client sees the connected preamble is guaranteed to be received.
    let mut rx = state.hud_tx.subscribe();

    let response_head = concat!(
        "HTTP/1.1 200 OK\r\n",
        "content-type: text/event-stream\r\n",
        "cache-control: no-cache\r\n",
        "connection: keep-alive\r\n",
        "transfer-encoding: chunked\r\n",
        "x-accel-buffering: no\r\n",
        "\r\n"
    );
    if stream.write_all(response_head.as_bytes()).await.is_err() {
        return;
    }
    if write_sse_chunk(&mut stream, ": connected\n\n")
        .await
        .is_err()
    {
        return;
    }

    let mut keepalive = tokio::time::interval(keepalive_interval);
    keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Skip the immediate first tick so we don't emit a duplicate comment on connect.
    keepalive.tick().await;

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    let _ = stream.write_all(b"0\r\n\r\n").await;
                    let _ = stream.flush().await;
                    break;
                }
            }
            recv = rx.recv() => {
                match recv {
                    Ok(event) => {
                        let frame = format_sse_event(&event);
                        if write_sse_chunk(&mut stream, &frame).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        let comment = format!(": lagged {skipped}\n\n");
                        if write_sse_chunk(&mut stream, &comment).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        let _ = stream.write_all(b"0\r\n\r\n").await;
                        let _ = stream.flush().await;
                        break;
                    }
                }
            }
            _ = keepalive.tick() => {
                if write_sse_chunk(&mut stream, ": keep-alive\n\n").await.is_err() {
                    break;
                }
            }
        }
    }
}

/// Formats a normalized [`HudEvent`] as a standard SSE event frame.
pub fn format_sse_event(event: &HudEvent) -> String {
    let event_name = match event {
        HudEvent::SessionCompleted { .. } => "session_completed",
        HudEvent::ApprovalRequested { .. } => "approval_requested",
        HudEvent::QuestionRequested { .. } => "question_requested",
        HudEvent::SessionFailed { .. } => "session_failed",
        HudEvent::QuotaThresholdReached { .. } => "quota_threshold_reached",
    };
    let data = serde_json::to_string(event).unwrap_or_else(|_| "{}".to_string());
    format!("event: {event_name}\ndata: {data}\n\n")
}

async fn write_sse_chunk(stream: &mut TcpStream, payload: &str) -> io::Result<()> {
    let bytes = payload.as_bytes();
    let header = format!("{:x}\r\n", bytes.len());
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(bytes).await?;
    stream.write_all(b"\r\n").await?;
    stream.flush().await
}

async fn write_auth_failure(stream: &mut TcpStream, failure: AuthFailure) -> io::Result<()> {
    let status = failure.status_code();
    let reason = status.canonical_reason().unwrap_or("Error");
    write_json_error(stream, status.as_u16(), reason, failure.error_code()).await
}

async fn write_json_error(
    stream: &mut TcpStream,
    status_code: u16,
    reason: &str,
    error_code: &str,
) -> io::Result<()> {
    let body = format!(r#"{{"error":"{error_code}"}}"#);
    let resp = format!(
        "HTTP/1.1 {status_code} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .or_else(|| buf.windows(2).position(|w| w == b"\n\n"))
}

fn parse_http_headers(raw: &[u8]) -> Result<HeaderMap, ()> {
    let text = std::str::from_utf8(raw).map_err(|_| ())?;
    let mut lines = text.lines();
    // Skip request line (`GET /v1/events HTTP/1.1`).
    let _req_line = lines.next().ok_or(())?;

    let mut headers = HeaderMap::new();
    for line in lines {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.is_empty() {
            break;
        }
        let (name_str, val_str) = trimmed.split_once(':').ok_or(())?;
        let name = HeaderName::from_bytes(name_str.trim().as_bytes()).map_err(|_| ())?;
        let value = HeaderValue::from_str(val_str.trim()).map_err(|_| ())?;
        headers.append(name, value);
    }
    Ok(headers)
}
