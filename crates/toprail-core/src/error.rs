use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Structured error type for `toprail-core` operations.
///
/// Frontend UI maps [`CoreErrorCode`] variants to localized strings via `i18next`.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("invalid configuration: {detail}")]
    InvalidConfig { detail: String },

    #[error("unsupported operation: {operation}")]
    Unsupported { operation: String },

    #[error("agent not installed: {agent}")]
    AgentNotInstalled { agent: String },

    #[error("not found: {resource}")]
    NotFound { resource: String },
}

/// Wire-safe structured error code for IPC responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoreErrorCode {
    IoError,
    SerializationError,
    DatabaseError,
    InvalidConfig,
    Unsupported,
    AgentNotInstalled,
    NotFound,
}

impl CoreError {
    pub fn code(&self) -> CoreErrorCode {
        match self {
            Self::Io(_) => CoreErrorCode::IoError,
            Self::Serde(_) => CoreErrorCode::SerializationError,
            Self::Database(_) => CoreErrorCode::DatabaseError,
            Self::InvalidConfig { .. } => CoreErrorCode::InvalidConfig,
            Self::Unsupported { .. } => CoreErrorCode::Unsupported,
            Self::AgentNotInstalled { .. } => CoreErrorCode::AgentNotInstalled,
            Self::NotFound { .. } => CoreErrorCode::NotFound,
        }
    }
}
