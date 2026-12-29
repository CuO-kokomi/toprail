//! First-class, agent-neutral adapter implementations for Toprail.
//!
//! All 8 first-class coding-agent adapters:
//! - [`claude_code::ClaudeCodeAdapter`]
//! - [`codex::CodexAdapter`]
//! - [`opencode::OpenCodeAdapter`]
//! - [`gemini_cli::GeminiCliAdapter`]
//! - [`antigravity::AntigravityAdapter`]
//! - [`workbuddy::WorkBuddyAdapter`]
//! - [`cursor::CursorAdapter`]
//! - [`kiro::KiroAdapter`]

pub mod antigravity;
pub mod claude_code;
pub mod codex;
pub mod common;
pub mod cursor;
pub mod gemini_cli;
pub mod kiro;
pub mod opencode;
pub mod registry;
pub mod speed;
pub mod workbuddy;

pub use antigravity::AntigravityAdapter;
pub use claude_code::ClaudeCodeAdapter;
pub use codex::CodexAdapter;
pub use cursor::CursorAdapter;
pub use gemini_cli::GeminiCliAdapter;
pub use kiro::KiroAdapter;
pub use opencode::OpenCodeAdapter;
pub use registry::AdapterRegistry;
pub use workbuddy::WorkBuddyAdapter;
