use chrono::Utc;
use http::HeaderMap;
use rand::RngCore;
use subtle::ConstantTimeEq;
use toprail_core::{RuntimeConnectionInfo, PROTOCOL_VERSION};

/// Loopback authentication and DNS-rebinding / CSRF header validator.
#[derive(Debug, Clone)]
pub struct LoopbackAuth {
    port: u16,
    token: String,
}

impl LoopbackAuth {
    /// Generates a fresh 256-bit cryptographically secure random Bearer token.
    pub fn generate(port: u16) -> Self {
        let mut bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut bytes);
        let token = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        Self { port, token }
    }

    pub fn from_token(port: u16, token: String) -> Self {
        Self { port, token }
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

    /// Rejects any browser-originated request (`Origin` present), any non-loopback `Host`
    /// (DNS rebinding guard), or invalid/missing Bearer token (constant-time comparison).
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

        if provided.len() == self.token.len()
            && bool::from(provided.as_bytes().ct_eq(self.token.as_bytes()))
        {
            Ok(())
        } else {
            Err(AuthFailure::InvalidBearer)
        }
    }

    fn is_valid_loopback_host(&self, host: &str) -> bool {
        let allowed = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
            format!("[::1]:{}", self.port),
            "127.0.0.1".to_string(),
            "localhost".to_string(),
            "[::1]".to_string(),
        ];
        allowed.iter().any(|candidate| candidate.eq_ignore_ascii_case(host))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthFailure {
    OriginForbidden,
    InvalidHost,
    MissingBearer,
    InvalidBearer,
}
