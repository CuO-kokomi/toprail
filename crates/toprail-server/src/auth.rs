use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use rand::rngs::OsRng;
use rand::TryRngCore;
use serde_json::json;
use subtle::ConstantTimeEq;
use toprail_core::{RuntimeConnectionInfo, PROTOCOL_VERSION};

use crate::ServerState;

/// Loopback authentication, DNS-rebinding (`Host`) guard, and CSRF (`Origin`) blocker.
#[derive(Clone)]
pub struct LoopbackAuth {
    port: u16,
    token: String,
}

impl fmt::Debug for LoopbackAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoopbackAuth")
            .field("port", &self.port)
            .field("token", &"[REDACTED]")
            .finish()
    }
}

impl LoopbackAuth {
    /// Generates a fresh 256-bit cryptographically secure random hex Bearer token
    /// sourced directly from the operating system CSPRNG (`OsRng` / `getrandom`).
    pub fn generate(port: u16) -> Self {
        Self::try_generate(port).expect("OS CSPRNG unavailable for Bearer token generation")
    }

    /// Fallible variant of [`Self::generate`] returning any OS CSPRNG error.
    pub fn try_generate(port: u16) -> Result<Self, std::io::Error> {
        let mut bytes = [0u8; 32];
        OsRng
            .try_fill_bytes(&mut bytes)
            .map_err(|err| std::io::Error::other(err.to_string()))?;
        let token = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        Ok(Self { port, token })
    }

    /// Constructs an authenticator with an explicit port and token (primarily for testing).
    pub fn from_token(port: u16, token: String) -> Self {
        Self { port, token }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn runtime_info(&self) -> RuntimeConnectionInfo {
        RuntimeConnectionInfo {
            port: self.port,
            token: self.token.clone(),
            pid: std::process::id(),
            started_at: Utc::now(),
            protocol_version: PROTOCOL_VERSION,
        }
    }

    /// Enforces all loopback security invariants in strict order:
    /// 1. Rejects **any** request carrying an `Origin` header (`403 Forbidden`, CSRF guard).
    /// 2. Requires a loopback-only `Host` header (`127.0.0.1`, `localhost`, or `[::1]`
    ///    with optional matching port; `403 Forbidden`, DNS-rebinding guard).
    /// 3. Validates `Authorization: Bearer <token>` in constant time (`401 Unauthorized`).
    pub fn validate_headers(&self, headers: &HeaderMap) -> Result<(), AuthFailure> {
        if headers.contains_key(http::header::ORIGIN) {
            return Err(AuthFailure::OriginForbidden);
        }

        let host = headers
            .get(http::header::HOST)
            .and_then(|v| v.to_str().ok())
            .ok_or(AuthFailure::InvalidHost)?;

        if !self.is_valid_loopback_host(host) {
            return Err(AuthFailure::InvalidHost);
        }

        let auth_header = headers
            .get(http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or(AuthFailure::MissingBearer)?;

        let provided = auth_header
            .strip_prefix("Bearer ")
            .ok_or(AuthFailure::MissingBearer)?;

        if self.verify_token_constant_time(provided) {
            Ok(())
        } else {
            Err(AuthFailure::InvalidBearer)
        }
    }

    /// Constant-time Bearer token comparison using [`subtle::ConstantTimeEq`].
    pub fn verify_token_constant_time(&self, provided: &str) -> bool {
        if provided.is_empty() || self.token.is_empty() {
            return false;
        }
        provided.len() == self.token.len()
            && bool::from(provided.as_bytes().ct_eq(self.token.as_bytes()))
    }

    fn is_valid_loopback_host(&self, host: &str) -> bool {
        let trimmed = host.trim();
        let allowed = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
            format!("[::1]:{}", self.port),
            "127.0.0.1".to_string(),
            "localhost".to_string(),
            "[::1]".to_string(),
        ];
        allowed
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(trimmed))
    }
}

/// Structured authentication / security rejection reasons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthFailure {
    OriginForbidden,
    InvalidHost,
    MissingBearer,
    InvalidBearer,
}

impl AuthFailure {
    pub fn status_code(self) -> StatusCode {
        match self {
            Self::OriginForbidden | Self::InvalidHost => StatusCode::FORBIDDEN,
            Self::MissingBearer | Self::InvalidBearer => StatusCode::UNAUTHORIZED,
        }
    }

    pub fn error_code(self) -> &'static str {
        match self {
            Self::OriginForbidden => "origin_forbidden",
            Self::InvalidHost => "invalid_host",
            Self::MissingBearer => "missing_bearer",
            Self::InvalidBearer => "invalid_bearer",
        }
    }
}

impl IntoResponse for AuthFailure {
    fn into_response(self) -> Response {
        (
            self.status_code(),
            Json(json!({ "error": self.error_code() })),
        )
            .into_response()
    }
}

/// Axum middleware enforcing `Origin` block (`403`), loopback `Host` (`403`),
/// constant-time Bearer token authentication (`401`), and early `Content-Length` cap (`413`).
pub async fn auth_middleware(
    State(state): State<ServerState>,
    req: Request,
    next: Next,
) -> Response {
    if let Err(failure) = state.auth.validate_headers(req.headers()) {
        return failure.into_response();
    }

    if let Some(len) = req
        .headers()
        .get(http::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<usize>().ok())
    {
        if len > state.max_body_bytes {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(json!({ "error": "payload_too_large" })),
            )
                .into_response();
        }
    }

    next.run(req).await
}

/// Atomically writes [`RuntimeConnectionInfo`] to `path` with strict owner-only permissions
/// (`0600` on Unix before writing token bytes; restrictive user-only location on Windows).
pub fn write_runtime_info_atomic(
    path: &Path,
    info: &RuntimeConnectionInfo,
) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }

    let serialized = serde_json::to_vec_pretty(info)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;

    let mut suffix_bytes = [0u8; 8];
    let _ = OsRng.try_fill_bytes(&mut suffix_bytes);
    let suffix: String = suffix_bytes.iter().map(|b| format!("{b:02x}")).collect();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("runtime.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.{}.{suffix}.tmp", info.pid));

    let write_res = (|| -> Result<(), std::io::Error> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);

        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }

        let mut file = opts.open(&tmp_path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(&serialized)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);

        #[cfg(windows)]
        {
            if path.exists() {
                let _ = fs::remove_file(path);
            }
        }

        fs::rename(&tmp_path, path)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }

        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }

    write_res
}

/// Removes `runtime.json` only if it still belongs to this process (`expected_pid` and `expected_token`),
/// preventing a shutting-down instance from deleting a newly started replacement's runtime file.
pub fn cleanup_runtime_info(path: &Path, expected_pid: u32, expected_token: &str) {
    let Ok(bytes) = fs::read(path) else {
        return;
    };
    let Ok(existing) = serde_json::from_slice::<RuntimeConnectionInfo>(&bytes) else {
        return;
    };
    if existing.pid == expected_pid
        && existing.token.len() == expected_token.len()
        && bool::from(existing.token.as_bytes().ct_eq(expected_token.as_bytes()))
    {
        let _ = fs::remove_file(path);
    }
}

/// RAII guard that removes `runtime.json` when the server shuts down or is dropped.
#[derive(Debug)]
pub struct RuntimeFileGuard {
    path: PathBuf,
    pid: u32,
    token: String,
    cleaned: bool,
}

impl RuntimeFileGuard {
    pub fn create(path: PathBuf, info: &RuntimeConnectionInfo) -> Result<Self, std::io::Error> {
        write_runtime_info_atomic(&path, info)?;
        Ok(Self {
            path,
            pid: info.pid,
            token: info.token.clone(),
            cleaned: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn cleanup_now(&mut self) {
        if !self.cleaned {
            cleanup_runtime_info(&self.path, self.pid, &self.token);
            self.cleaned = true;
        }
    }
}

impl Drop for RuntimeFileGuard {
    fn drop(&mut self) {
        self.cleanup_now();
    }
}
