//! First-class, agent-neutral adapter implementations for Toprail.
//!
//! Primary v0.1 parity adapters:
//! - [`claude_code::ClaudeCodeAdapter`]
//! - [`codex::CodexAdapter`]
//! - [`opencode::OpenCodeAdapter`]
//! - [`gemini_cli::GeminiCliAdapter`]
//! - [`antigravity::AntigravityAdapter`]

pub mod antigravity;
pub mod claude_code;
pub mod codex;
pub mod common;
pub mod gemini_cli;
pub mod opencode;
pub mod registry;

pub use antigravity::AntigravityAdapter;
pub use claude_code::ClaudeCodeAdapter;
pub use codex::CodexAdapter;
pub use gemini_cli::GeminiCliAdapter;
pub use opencode::OpenCodeAdapter;
pub use registry::AdapterRegistry;
