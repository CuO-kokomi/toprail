use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::agent::AgentId;
use crate::usage::TokenTotals;

/// Unified historical session record indexed into SQLite FTS5 across all agents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SessionHistoryEntry {
    pub id: String,
    pub agent_id: AgentId,
    pub cwd: String,
    pub project_name: String,
    pub title: String,
    pub snippet: Option<String>,
    pub model: Option<String>,
    pub tokens: TokenTotals,
    pub cost_usd: Option<f64>,
    pub message_count: u32,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub source_path: String,
    pub resumable: bool,
}

/// Options supplied when resuming a historical session in a terminal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ResumeOptions {
    pub preferred_terminal: Option<String>,
    pub extra_args: Vec<String>,
}

/// Safe, shell-injection-free process spawn specification returned by adapters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SpawnSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: HashMap<String, String>,
}
