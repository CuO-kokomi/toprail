use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::approval::{ApprovalRequest, QuestionRequest};
use crate::error::CoreError;
use crate::history::{ResumeOptions, SessionHistoryEntry, SpawnSpec};
use crate::usage::{AgentUsageSnapshot, TokenTotals};

/// Agent-neutral identifier serialized as a canonical `snake_case` string.
///
/// All 8 first-class adapters (`ClaudeCode`, `Codex`, `OpenCode`, `GeminiCli`,
/// `Antigravity`, `WorkBuddy`, `Cursor`, `Kiro`) are equal first-class citizens
/// alongside future built-ins and `Custom(String)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AgentId {
    ClaudeCode,
    Codex,
    OpenCode,
    GeminiCli,
    Antigravity,
    WorkBuddy,
    Cursor,
    Kiro,
    CopilotCli,
    Cline,
    RooCode,
    Aider,
    Custom(String),
}

impl AgentId {
    /// All 8 first-class coding agents supported by Toprail in deterministic order.
    pub const ALL: [AgentId; 8] = [
        AgentId::ClaudeCode,
        AgentId::Codex,
        AgentId::OpenCode,
        AgentId::GeminiCli,
        AgentId::Antigravity,
        AgentId::WorkBuddy,
        AgentId::Cursor,
        AgentId::Kiro,
    ];

    /// Legacy v0.1 subset of 5 primary agents (retained for backward compatibility).
    pub const PRIMARY_V01: [AgentId; 5] = [
        AgentId::ClaudeCode,
        AgentId::Codex,
        AgentId::OpenCode,
        AgentId::GeminiCli,
        AgentId::Antigravity,
    ];

    pub fn as_str(&self) -> &str {
        match self {
            Self::ClaudeCode => "claude_code",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::GeminiCli => "gemini_cli",
            Self::Antigravity => "antigravity",
            Self::WorkBuddy => "workbuddy",
            Self::Cursor => "cursor",
            Self::Kiro => "kiro",
            Self::CopilotCli => "copilot_cli",
            Self::Cline => "cline",
            Self::RooCode => "roo_code",
            Self::Aider => "aider",
            Self::Custom(id) => id.as_str(),
        }
    }

    /// Canonical English brand display name for CLI/diagnostic tables and logs.
    pub fn display_name(&self) -> &str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::GeminiCli => "Gemini CLI",
            Self::Antigravity => "Antigravity",
            Self::WorkBuddy => "WorkBuddy",
            Self::Cursor => "Cursor",
            Self::Kiro => "Kiro",
            Self::CopilotCli => "Copilot CLI",
            Self::Cline => "Cline",
            Self::RooCode => "Roo Code",
            Self::Aider => "Aider",
            Self::Custom(id) => id.as_str(),
        }
    }
}

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AgentId {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let normalized = s.trim().to_ascii_lowercase().replace('-', "_");
        let id = match normalized.as_str() {
            "claude" | "claude_code" | "claudecode" => Self::ClaudeCode,
            "codex" | "openai_codex" | "codex_cli" => Self::Codex,
            "opencode" | "open_code" => Self::OpenCode,
            "gemini" | "gemini_cli" | "geminicli" => Self::GeminiCli,
            "antigravity" | "agy" => Self::Antigravity,
            "workbuddy" | "work_buddy" | "workbuddy_ai" | "codebuddy" | "code_buddy" => {
                Self::WorkBuddy
            }
            "cursor" | "cursor_cli" | "cursor_agent" => Self::Cursor,
            "kiro" | "kiro_cli" | "kiro_ide" | "kirocrew" => Self::Kiro,
            "copilot" | "copilot_cli" | "github_copilot" => Self::CopilotCli,
            "cline" => Self::Cline,
            "roo" | "roo_code" | "roocode" => Self::RooCode,
            "aider" => Self::Aider,
            other => Self::Custom(other.to_string()),
        };
        Ok(id)
    }
}

impl Serialize for AgentId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for AgentId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(AgentId::from_str(&raw).unwrap_or(AgentId::Custom(raw)))
    }
}

/// Capability matrix advertised by each [`AgentAdapter`].
///
/// The UI enables or hides controls based strictly on these flags rather than
/// branching on hardcoded agent names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct AgentCapabilities {
    pub live_status: bool,
    pub tool_detail: bool,
    pub bidirectional_approval: bool,
    pub interactive_questions: bool,
    pub context_window: bool,
    pub prompt_cache_ttl: bool,
    pub rate_limit_quota: bool,
    pub token_cost_telemetry: bool,
    pub session_history: bool,
    pub session_resume: bool,
    pub terminal_focus: bool,
    pub subagent_tracking: bool,
}

/// Static + discovered metadata for a registered coding agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct AgentDescriptor {
    pub id: AgentId,
    /// Icon key resolved by the frontend icon registry (e.g. `"claude_code"`).
    pub icon_key: String,
    /// Semantic CSS variable/token name (e.g. `"agent-claude"`).
    pub accent_token: String,
    pub capabilities: AgentCapabilities,
    /// A runnable binary or installed application bundle was detected.
    pub installed: bool,
    /// A Hook configuration exists. Can outlive the agent; never implies a live connection.
    pub integration_installed: bool,
    pub version: Option<String>,
    pub binary_path: Option<String>,
}

/// Normalized lifecycle state for any AI coding agent session.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionState {
    Idle,
    Thinking,
    RunningTool,
    WaitingApproval,
    WaitingAnswer,
    WaitingUser,
    Completed,
    Error { code: AgentErrorCode },
    Disconnected,
}

/// Duration (3 minutes) during which a [`SessionState::Error`] retains high
/// attention priority (`90`). Older errors decay to [`STALE_ERROR_ATTENTION_PRIORITY`]
/// so dead/stale errored sessions never crowd out live healthy sessions.
pub const FRESH_ERROR_PRIORITY_SECS: i64 = 180;

/// Decayed attention priority for [`SessionState::Error`] sessions older than
/// [`FRESH_ERROR_PRIORITY_SECS`] (ranks below `Idle (20)` and above `Disconnected (0)`).
pub const STALE_ERROR_ATTENTION_PRIORITY: u8 = 15;

impl SessionState {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Thinking | Self::RunningTool)
    }

    /// Higher score = higher urgency for dominant-pill selection.
    ///
    /// For age-aware error decay, use [`Self::attention_priority_with_age`] or
    /// [`crate::state_machine::effective_priority_at`].
    pub fn attention_priority(&self) -> u8 {
        match self {
            Self::WaitingApproval => 100,
            Self::WaitingAnswer => 95,
            Self::Error { .. } => 90,
            Self::RunningTool => 70,
            Self::Thinking => 65,
            Self::WaitingUser => 50,
            Self::Completed => 40,
            Self::Idle => 20,
            Self::Disconnected => 0,
        }
    }

    /// Age-aware attention priority: [`Self::Error`] keeps high priority (`90`)
    /// only while fresh (`age_secs <= FRESH_ERROR_PRIORITY_SECS` / 3 minutes),
    /// then decays to [`STALE_ERROR_ATTENTION_PRIORITY`] (`15`, below `Idle (20)`).
    pub fn attention_priority_with_age(&self, age_secs: i64) -> u8 {
        match self {
            Self::Error { .. } if age_secs > FRESH_ERROR_PRIORITY_SECS => {
                STALE_ERROR_ATTENTION_PRIORITY
            }
            _ => self.attention_priority(),
        }
    }
}

/// Structured error categories surfaced by agents (localized on the frontend).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentErrorCode {
    RateLimit,
    QuotaExhausted,
    AuthRequired,
    AuthExpired,
    OrgNotAllowed,
    ContextOverflow,
    NetworkError,
    ToolFailed,
    ProcessCrashed,
    Unknown,
}

/// Normalized tool category for icon/color semantics across all agents.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCategory {
    Shell,
    FileRead,
    FileEdit,
    FileWrite,
    Search,
    Web,
    Mcp,
    Subagent,
    #[default]
    Other,
}

/// Currently executing tool inside an active session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ActiveTool {
    pub name: String,
    pub category: ToolCategory,
    /// Short, sanitized summary (command line, filename, or URL).
    pub target: Option<String>,
    pub started_at: DateTime<Utc>,
}

/// Tracks the 5-minute prompt-cache warmth TTL window so developers can avoid
/// accidental cache-miss token spikes after stepping away briefly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct PromptCacheWindow {
    pub last_turn_at: DateTime<Utc>,
    pub ttl_secs: u64,
    pub expires_at: DateTime<Utc>,
    pub cached_tokens: Option<u64>,
}

impl PromptCacheWindow {
    pub const DEFAULT_TTL_SECS: u64 = 300;

    pub fn from_turn(
        last_turn_at: DateTime<Utc>,
        ttl_secs: u64,
        cached_tokens: Option<u64>,
    ) -> Self {
        let expires_at = last_turn_at + Duration::seconds(ttl_secs as i64);
        Self {
            last_turn_at,
            ttl_secs,
            expires_at,
            cached_tokens,
        }
    }

    pub fn remaining_secs(&self, now: DateTime<Utc>) -> u64 {
        let diff = (self.expires_at - now).num_seconds();
        if diff > 0 {
            diff as u64
        } else {
            0
        }
    }

    pub fn is_warm(&self, now: DateTime<Utc>) -> bool {
        self.remaining_secs(now) > 0
    }
}

/// Live context window utilization for a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ContextUsage {
    pub used_tokens: Option<u64>,
    pub window_size: Option<u64>,
    pub used_percent: f64,
    pub model: Option<String>,
}

/// Lightweight metadata for an active child subagent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SubagentInfo {
    pub id: String,
    pub label: Option<String>,
    pub state: SessionState,
    pub active_tool: Option<ActiveTool>,
    pub started_at: DateTime<Utc>,
}

/// Unified live session snapshot across all supported coding agents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct AgentSession {
    pub id: String,
    pub agent_id: AgentId,
    pub state: SessionState,
    pub active_tool: Option<ActiveTool>,
    pub cwd: Option<String>,
    pub project_name: Option<String>,
    pub git_branch: Option<String>,
    pub model: Option<String>,
    pub pid: Option<u32>,
    pub tty: Option<String>,
    pub transcript_path: Option<String>,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub context: Option<ContextUsage>,
    pub prompt_cache: Option<PromptCacheWindow>,
    pub subagents: Vec<SubagentInfo>,
    pub last_summary: Option<String>,
    pub turn_tokens: Option<TokenTotals>,
    pub estimated_cost_usd: Option<f64>,
}

/// Raw inbound hook payload delivered by `toprail-hook` or an HTTP hook.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RawHookEvent {
    pub agent_id: AgentId,
    pub event_name: String,
    pub session_id: Option<String>,
    pub pid: Option<u32>,
    pub cwd: Option<String>,
    pub received_at: DateTime<Utc>,
    pub payload: serde_json::Value,
}

/// Normalized event produced by an [`AgentAdapter`] from a raw hook payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum NormalizedAgentEvent {
    SessionUpdated {
        session: AgentSession,
    },
    SessionEnded {
        agent_id: AgentId,
        session_id: String,
    },
    ApprovalRequested {
        request: ApprovalRequest,
    },
    QuestionRequested {
        request: QuestionRequest,
    },
    UsageReported {
        snapshot: AgentUsageSnapshot,
    },
    ContextReported {
        agent_id: AgentId,
        session_id: String,
        context: ContextUsage,
        cost_usd: Option<f64>,
    },
}

/// Context passed into adapter integration installers (`toprail install` / UI).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct HookInstallContext {
    pub hook_binary_path: PathBuf,
    pub server_port: u16,
    pub dry_run: bool,
    pub enable_statusline: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallStatus {
    Installed,
    AlreadyInstalled,
    Uninstalled,
    PreviewOnly,
    SkippedNotFound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct InstallChange {
    pub file_path: String,
    pub backup_path: Option<String>,
    pub diff_preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct InstallReport {
    pub agent_id: AgentId,
    pub status: InstallStatus,
    pub changes: Vec<InstallChange>,
}

/// Agent-agnostic adapter trait implemented equally by every supported AI coding agent.
#[async_trait]
pub trait AgentAdapter: Send + Sync {
    fn id(&self) -> AgentId;

    fn descriptor(&self) -> AgentDescriptor;

    async fn normalize_hook_event(&self, raw: RawHookEvent) -> Option<NormalizedAgentEvent>;

    async fn poll_passive_sessions(&self) -> Vec<AgentSession>;

    async fn fetch_usage_telemetry(&self) -> Option<AgentUsageSnapshot>;

    async fn scan_session_history(&self, since: Option<DateTime<Utc>>) -> Vec<SessionHistoryEntry>;

    fn build_resume_command(
        &self,
        entry: &SessionHistoryEntry,
        opts: &ResumeOptions,
    ) -> Option<SpawnSpec>;

    async fn preview_install(&self, ctx: &HookInstallContext) -> Result<InstallReport, CoreError> {
        let mut preview_ctx = ctx.clone();
        preview_ctx.dry_run = true;
        self.install_integration(&preview_ctx).await
    }

    async fn install_integration(
        &self,
        ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError>;

    async fn uninstall_integration(
        &self,
        ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_eight_agents_serialize_parse_and_display_cleanly() {
        assert_eq!(AgentId::ALL.len(), 8);
        assert_eq!(
            AgentId::ALL,
            [
                AgentId::ClaudeCode,
                AgentId::Codex,
                AgentId::OpenCode,
                AgentId::GeminiCli,
                AgentId::Antigravity,
                AgentId::WorkBuddy,
                AgentId::Cursor,
                AgentId::Kiro,
            ]
        );

        assert_eq!(AgentId::Codex.display_name(), "Codex");
        assert_eq!(AgentId::WorkBuddy.display_name(), "WorkBuddy");
        assert_eq!(AgentId::Cursor.display_name(), "Cursor");
        assert_eq!(AgentId::Kiro.display_name(), "Kiro");

        for agent in AgentId::ALL {
            let serialized = serde_json::to_string(&agent).unwrap();
            let roundtrip: AgentId = serde_json::from_str(&serialized).unwrap();
            assert_eq!(roundtrip, agent);
            assert_eq!(AgentId::from_str(agent.as_str()).unwrap(), agent);
        }

        // Alias normalization
        assert_eq!(AgentId::from_str("codebuddy").unwrap(), AgentId::WorkBuddy);
        assert_eq!(
            AgentId::from_str("workbuddy-ai").unwrap(),
            AgentId::WorkBuddy
        );
        assert_eq!(AgentId::from_str("cursor-agent").unwrap(), AgentId::Cursor);
        assert_eq!(AgentId::from_str("kiro-cli").unwrap(), AgentId::Kiro);
    }
}
