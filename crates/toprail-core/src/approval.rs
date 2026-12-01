use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::agent::{AgentId, ToolCategory};

/// Pending bidirectional tool-permission approval queued in the HUD inbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ApprovalRequest {
    pub request_id: String,
    pub agent_id: AgentId,
    pub session_id: Option<String>,
    pub tool_name: String,
    pub tool_category: ToolCategory,
    pub summary: Option<String>,
    pub raw_args: serde_json::Value,
    /// Agent-supplied rule payload echoed back when user picks `AlwaysAllow`.
    pub always_allow_rule: Option<serde_json::Value>,
    pub supports_always_allow: bool,
    pub created_at: DateTime<Utc>,
}

/// User decision returned from the HUD to resolve a pending [`ApprovalRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum ApprovalDecision {
    Allow,
    AlwaysAllow,
    Deny {
        reason: Option<String>,
    },
    /// Fail-open: release the hook connection (HTTP 204) so the terminal prompt takes over.
    DismissToTerminal,
}

/// Single option inside a multi-choice agent question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct QuestionOption {
    pub label: String,
    pub description: Option<String>,
}

/// One question prompt within a [`QuestionRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct QuestionItem {
    pub question: String,
    pub header: Option<String>,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
}

/// Pending interactive question batch (e.g. Claude `AskUserQuestion` or OpenCode `/question`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct QuestionRequest {
    pub request_id: String,
    pub agent_id: AgentId,
    pub session_id: Option<String>,
    pub questions: Vec<QuestionItem>,
    pub raw_payload: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

/// User answer payload sent back to resolve a [`QuestionRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct QuestionAnswer {
    pub request_id: String,
    /// Maps each question prompt string to one or more chosen option labels.
    pub answers: HashMap<String, Vec<String>>,
}
