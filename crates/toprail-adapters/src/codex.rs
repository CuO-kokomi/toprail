use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Map, Value};
use toprail_core::{
    config_dir, ActiveTool, AgentAdapter, AgentCapabilities, AgentDescriptor, AgentId,
    AgentSession, AgentUsageSnapshot, ApprovalRequest, ContextUsage, CoreError, CostBasis,
    HookInstallContext, InstallReport, InstallStatus, NormalizedAgentEvent, PricingTable,
    PromptCacheWindow, QuotaWindow, QuotaWindowKind, RawHookEvent, ResumeOptions,
    SessionHistoryEntry, SessionState, SpawnSpec, TelemetrySource, TokenTotals,
};

use crate::common::{
    base_session, clamp_chars, classify_tool, collect_files_recursive, compacting_tool,
    extract_tool_target, file_mtime_utc, first_str, is_stale_passive_error, is_toprail_command,
    json_f64, json_u64, parse_timestamp, project_name_from_cwd, quote_cli_arg,
    read_json_object_or_empty, read_tail_lines, sanitize_summary, write_json_with_backup,
};

const CODEX_HOOK_EVENTS: &[(&str, bool)] = &[
    ("SessionStart", false),
    ("UserPromptSubmit", false),
    ("PreToolUse", false),
    ("PostToolUse", false),
    ("PermissionRequest", true),
    ("PreCompact", false),
    ("PostCompact", false),
    ("Interrupt", false),
    ("Stop", false),
    ("SessionEnd", false),
];

/// Parsed telemetry and live state from a Codex `rollout-*.jsonl` session log.
#[derive(Debug, Clone, PartialEq)]
pub struct CodexRolloutParsed {
    pub session_id: String,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub model: Option<String>,
    pub state: SessionState,
    pub active_tool: Option<ActiveTool>,
    pub context: Option<ContextUsage>,
    pub total_tokens: TokenTotals,
    pub last_turn_tokens: Option<TokenTotals>,
    pub windows: Vec<QuotaWindow>,
    pub plan_tier: Option<String>,
    pub first_user_message: Option<String>,
    pub last_assistant_message: Option<String>,
    pub message_count: u32,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// First-class adapter for OpenAI Codex CLI (`~/.codex/hooks.json` & `sessions/**/rollout-*.jsonl`).
///
/// Security invariant: strictly ZERO `~/.codex/auth.json` or Keychain scraping. All quota,
/// context window, token, and passive session telemetry comes strictly from local rollout JSONL logs
/// and official `hooks.json` events.
#[derive(Debug, Clone)]
pub struct CodexAdapter {
    codex_dir: PathBuf,
    binary_override: Option<PathBuf>,
    pricing: PricingTable,
}

impl Default for CodexAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl CodexAdapter {
    pub fn new() -> Self {
        let codex_dir = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".codex");
        let pricing = PricingTable::load_from_dir(&config_dir(), Utc::now());
        Self {
            codex_dir,
            binary_override: None,
            pricing,
        }
    }

    /// Creates an adapter rooted at a custom `.codex` directory (for isolated tests).
    pub fn with_paths(codex_dir: PathBuf) -> Self {
        Self {
            codex_dir,
            binary_override: None,
            pricing: PricingTable::with_builtin_defaults(),
        }
    }

    pub fn with_binary_override(mut self, binary: Option<PathBuf>) -> Self {
        self.binary_override = binary;
        self
    }

    fn hooks_path(&self) -> PathBuf {
        self.codex_dir.join("hooks.json")
    }

    fn sessions_dir(&self) -> PathBuf {
        self.codex_dir.join("sessions")
    }

    fn is_integration_installed(&self) -> bool {
        let Ok((_, root)) = read_json_object_or_empty(&self.hooks_path()) else {
            return false;
        };
        root.get("hooks")
            .and_then(Value::as_object)
            .is_some_and(|hooks| {
                hooks.values().any(|arr| {
                    arr.as_array()
                        .is_some_and(|groups| groups.iter().any(group_contains_toprail))
                })
            })
    }

    /// Pure parser over Codex `rollout-*.jsonl` lines extracting live status, `token_count`,
    /// context window utilization (`last_token_usage`), and native `rate_limits.primary/secondary`.
    pub fn parse_rollout_lines(
        lines: &[String],
        fallback_id: &str,
        mtime: DateTime<Utc>,
    ) -> Option<CodexRolloutParsed> {
        Self::parse_rollout_iter(lines.iter().map(String::as_str), fallback_id, mtime)
    }

    fn parse_rollout_file(
        path: &Path,
        fallback_id: &str,
        mtime: DateTime<Utc>,
    ) -> Option<CodexRolloutParsed> {
        let file = File::open(path).ok()?;
        let reader = BufReader::new(file);
        Self::parse_rollout_iter(reader.lines().map_while(Result::ok), fallback_id, mtime)
    }

    fn parse_rollout_iter<I, S>(
        lines: I,
        fallback_id: &str,
        mtime: DateTime<Utc>,
    ) -> Option<CodexRolloutParsed>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut session_id =
            extract_uuid_from_str(fallback_id).unwrap_or_else(|| fallback_id.to_string());
        let mut cwd: Option<String> = None;
        let mut git_branch: Option<String> = None;
        let mut model: Option<String> = None;
        let mut state = SessionState::Idle;
        let mut active_tool: Option<ActiveTool> = None;
        let mut context: Option<ContextUsage> = None;
        let mut total_tokens = TokenTotals::default();
        let mut last_turn_tokens: Option<TokenTotals> = None;
        let mut windows: Vec<QuotaWindow> = Vec::new();
        let mut plan_tier: Option<String> = None;
        let mut first_user_message: Option<String> = None;
        let mut last_assistant_message: Option<String> = None;
        let mut message_count: u32 = 0;
        let mut started_at: Option<DateTime<Utc>> = None;
        let mut updated_at: Option<DateTime<Utc>> = None;
        let mut saw_relevant = false;

        for raw_line in lines {
            let trimmed = raw_line.as_ref().trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(root) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            let Some(root_obj) = root.as_object() else {
                continue;
            };
            let Some(kind) = root_obj.get("type").and_then(Value::as_str) else {
                continue;
            };

            let ts = root_obj.get("timestamp").and_then(parse_timestamp);
            if let Some(t) = ts {
                if started_at.is_none() || Some(t) < started_at {
                    started_at = Some(t);
                }
                if updated_at.is_none() || Some(t) > updated_at {
                    updated_at = Some(t);
                }
            }
            let event_ts = ts.unwrap_or(mtime);
            let payload = root_obj
                .get("payload")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();

            match kind {
                "session_meta" => {
                    if let Some(id) = first_str(&payload, &["session_id", "id"]) {
                        session_id = id.to_string();
                    }
                    if let Some(path) = first_str(&payload, &["cwd"]) {
                        cwd = Some(path.to_string());
                    }
                    if let Some(branch) = payload
                        .get("git")
                        .and_then(Value::as_object)
                        .and_then(|g| first_str(g, &["branch"]))
                    {
                        git_branch = Some(branch.to_string());
                    }
                    saw_relevant = true;
                }
                "turn_context" => {
                    let m = first_str(&payload, &["model"]).or_else(|| {
                        payload
                            .get("collaboration_mode")
                            .and_then(|c| c.get("settings"))
                            .and_then(Value::as_object)
                            .and_then(|s| first_str(s, &["model"]))
                    });
                    if let Some(m) = m {
                        model = Some(m.to_string());
                    }
                    if cwd.is_none() {
                        if let Some(path) = first_str(&payload, &["cwd"]) {
                            cwd = Some(path.to_string());
                        }
                    }
                    saw_relevant = true;
                }
                "event_msg" => {
                    let Some(payload_type) = first_str(&payload, &["type"]) else {
                        continue;
                    };
                    match payload_type {
                        "thread_settings_applied" => {
                            if let Some(m) = payload
                                .get("thread_settings")
                                .and_then(Value::as_object)
                                .and_then(|s| first_str(s, &["model"]))
                            {
                                model = Some(m.to_string());
                            }
                            saw_relevant = true;
                        }
                        "task_started" => {
                            state = SessionState::Thinking;
                            active_tool = None;
                            saw_relevant = true;
                        }
                        "user_message" => {
                            state = SessionState::Thinking;
                            active_tool = None;
                            message_count = message_count.saturating_add(1);
                            if first_user_message.is_none() {
                                if let Some(msg) = first_str(&payload, &["message", "text"]) {
                                    let clean = sanitize_summary(msg, 120);
                                    if !clean.is_empty() {
                                        first_user_message = Some(clean);
                                    }
                                }
                            }
                            saw_relevant = true;
                        }
                        "context_compacted" => {
                            state = SessionState::Thinking;
                            active_tool = None;
                            saw_relevant = true;
                        }
                        "task_complete" => {
                            state = SessionState::WaitingUser;
                            active_tool = None;
                            if let Some(msg) = first_str(
                                &payload,
                                &["last_agent_message", "last_assistant_message", "message"],
                            ) {
                                let clean = sanitize_summary(msg, 300);
                                if !clean.is_empty() {
                                    last_assistant_message = Some(clean);
                                }
                            }
                            saw_relevant = true;
                        }
                        "turn_aborted" => {
                            state = SessionState::Idle;
                            active_tool = None;
                            saw_relevant = true;
                        }
                        "token_count" => {
                            // 1. Native rate_limits.primary (5h) & secondary (7d)
                            if let Some(rl) = payload.get("rate_limits").and_then(Value::as_object)
                            {
                                if let Some(plan) = first_str(rl, &["plan_type", "plan"]) {
                                    plan_tier = Some(plan.to_string());
                                }
                                let mut parsed_windows = Vec::new();
                                if let Some(primary) = rl.get("primary").and_then(Value::as_object)
                                {
                                    if let Some(w) =
                                        parse_codex_rate_bucket("primary", primary, event_ts, 300)
                                    {
                                        parsed_windows.push(w);
                                    }
                                }
                                if let Some(secondary) =
                                    rl.get("secondary").and_then(Value::as_object)
                                {
                                    if let Some(w) = parse_codex_rate_bucket(
                                        "secondary",
                                        secondary,
                                        event_ts,
                                        10_080,
                                    ) {
                                        parsed_windows.push(w);
                                    }
                                }
                                if !parsed_windows.is_empty() {
                                    windows = parsed_windows;
                                }
                            }

                            // 2. Context usage strictly from `last_token_usage` (never cumulative).
                            if let Some(info) = payload.get("info").and_then(Value::as_object) {
                                let window_size = info
                                    .get("model_context_window")
                                    .map(|v| json_u64(Some(v)))
                                    .filter(|&w| w > 0);

                                if let Some(last) =
                                    info.get("last_token_usage").and_then(Value::as_object)
                                {
                                    let turn = parse_codex_tokens(last);
                                    let used = json_u64(last.get("total_tokens"));
                                    let effective_used = if used > 0 {
                                        used
                                    } else {
                                        turn.input_tokens
                                            .saturating_add(turn.cache_read_tokens)
                                            .saturating_add(turn.output_tokens)
                                    };
                                    last_turn_tokens = Some(turn);
                                    if let Some(limit) = window_size {
                                        if effective_used > 0 {
                                            context = Some(ContextUsage {
                                                used_tokens: Some(effective_used),
                                                window_size: Some(limit),
                                                used_percent: ((effective_used as f64
                                                    / limit as f64)
                                                    * 100.0)
                                                    .clamp(0.0, 100.0),
                                                model: model.clone(),
                                            });
                                        }
                                    }
                                }

                                // 3. Cumulative session token totals from `total_token_usage`.
                                if let Some(tot) =
                                    info.get("total_token_usage").and_then(Value::as_object)
                                {
                                    total_tokens = parse_codex_tokens(tot);
                                }
                            }
                            saw_relevant = true;
                        }
                        _ => {}
                    }
                }
                "response_item" => {
                    let Some(payload_type) = first_str(&payload, &["type"]) else {
                        continue;
                    };
                    match payload_type {
                        "function_call" | "custom_tool_call" => {
                            let name = first_str(&payload, &["name"]).unwrap_or("tool");
                            let args_val = payload
                                .get("arguments")
                                .or_else(|| payload.get("input"))
                                .unwrap_or(&Value::Null);
                            state = SessionState::RunningTool;
                            active_tool = Some(ActiveTool {
                                name: name.to_string(),
                                category: classify_tool(name),
                                target: extract_tool_target(name, args_val),
                                started_at: event_ts,
                            });
                            saw_relevant = true;
                        }
                        "function_call_output" | "custom_tool_call_output" => {
                            if state == SessionState::RunningTool {
                                state = SessionState::Thinking;
                                active_tool = None;
                            }
                            saw_relevant = true;
                        }
                        "message" => {
                            let role = first_str(&payload, &["role"]).unwrap_or("");
                            let text = extract_codex_content_text(payload.get("content"));
                            if role == "user" {
                                message_count = message_count.saturating_add(1);
                                if first_user_message.is_none() {
                                    let clean = sanitize_summary(&text, 120);
                                    if !clean.is_empty() {
                                        first_user_message = Some(clean);
                                    }
                                }
                            } else if role == "assistant" {
                                message_count = message_count.saturating_add(1);
                                let clean = sanitize_summary(&text, 300);
                                if !clean.is_empty() {
                                    last_assistant_message = Some(clean);
                                }
                            }
                            saw_relevant = true;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }

        if !saw_relevant {
            return None;
        }

        Some(CodexRolloutParsed {
            session_id,
            cwd,
            git_branch,
            model,
            state,
            active_tool,
            context,
            total_tokens,
            last_turn_tokens,
            windows,
            plan_tier,
            first_user_message,
            last_assistant_message,
            message_count,
            started_at: started_at.unwrap_or(mtime),
            updated_at: updated_at.unwrap_or(mtime),
        })
    }

    fn collect_rollout_files(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for dir in [
            self.sessions_dir(),
            self.codex_dir.join("archived_sessions"),
        ] {
            if !dir.is_dir() {
                continue;
            }
            collect_files_recursive(
                &dir,
                &|p| {
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    name.starts_with("rollout-") && name.ends_with(".jsonl")
                },
                &mut files,
            );
        }
        files
    }
}

#[async_trait]
impl AgentAdapter for CodexAdapter {
    fn id(&self) -> AgentId {
        AgentId::Codex
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary_path = self
            .binary_override
            .clone()
            .or_else(|| which::which("codex").ok())
            .map(|p| p.to_string_lossy().into_owned());
        let dir_exists = self.codex_dir.exists();
        AgentDescriptor {
            id: self.id(),
            icon_key: "codex".into(),
            accent_token: "agent-codex".into(),
            capabilities: AgentCapabilities {
                live_status: true,
                tool_detail: true,
                bidirectional_approval: true,
                interactive_questions: false,
                context_window: true,
                prompt_cache_ttl: true,
                rate_limit_quota: true,
                token_cost_telemetry: true,
                session_history: true,
                session_resume: true,
                terminal_focus: true,
                subagent_tracking: false,
            },
            installed: binary_path.is_some() || dir_exists,
            integration_installed: self.is_integration_installed(),
            version: None,
            binary_path,
        }
    }

    async fn normalize_hook_event(&self, raw: RawHookEvent) -> Option<NormalizedAgentEvent> {
        let obj = raw.payload.as_object()?;
        let event_name = if raw.event_name.trim().is_empty() {
            first_str(obj, &["hook_event_name", "hookEventName", "event"])?
        } else {
            raw.event_name.trim()
        };

        let transcript_path =
            first_str(obj, &["transcript_path", "transcriptPath"]).map(str::to_string);
        let session_id = raw
            .session_id
            .clone()
            .or_else(|| first_str(obj, &["session_id", "sessionId"]).map(str::to_string))
            .or_else(|| transcript_path.as_deref().and_then(extract_uuid_from_str))
            .unwrap_or_else(|| "default".to_string());

        let cwd = raw
            .cwd
            .clone()
            .or_else(|| first_str(obj, &["cwd"]).map(str::to_string));
        let model = first_str(obj, &["model"]).map(str::to_string);

        match event_name {
            "SessionEnd" => Some(NormalizedAgentEvent::SessionEnded {
                agent_id: AgentId::Codex,
                session_id,
            }),
            "SessionStart" | "Interrupt" => {
                let mut session = base_session(
                    AgentId::Codex,
                    session_id,
                    SessionState::Idle,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.model = model;
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "UserPromptSubmit" | "PostToolUse" | "PostCompact" => {
                let mut session = base_session(
                    AgentId::Codex,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.model = model;
                session.prompt_cache = Some(PromptCacheWindow::from_turn(
                    raw.received_at,
                    PromptCacheWindow::DEFAULT_TTL_SECS,
                    None,
                ));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "PreCompact" => {
                let mut session = base_session(
                    AgentId::Codex,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.model = model;
                session.active_tool = Some(compacting_tool(raw.received_at));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "PreToolUse" => {
                let tool_name = first_str(obj, &["tool_name", "toolName"]).unwrap_or("tool");
                let tool_input = obj
                    .get("tool_input")
                    .or_else(|| obj.get("toolInput"))
                    .unwrap_or(&Value::Null);
                let mut session = base_session(
                    AgentId::Codex,
                    session_id,
                    SessionState::RunningTool,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.model = model;
                session.active_tool = Some(ActiveTool {
                    name: tool_name.to_string(),
                    category: classify_tool(tool_name),
                    target: extract_tool_target(tool_name, tool_input),
                    started_at: raw.received_at,
                });
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "PermissionRequest" => {
                let tool_name = first_str(obj, &["tool_name", "toolName"]).unwrap_or("tool");
                let tool_input = obj
                    .get("tool_input")
                    .or_else(|| obj.get("toolInput"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let request_id = first_str(obj, &["request_id", "call_id", "id"])
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        format!("codex-perm-{}", raw.received_at.timestamp_millis())
                    });
                Some(NormalizedAgentEvent::ApprovalRequested {
                    request: ApprovalRequest {
                        request_id,
                        agent_id: AgentId::Codex,
                        session_id: Some(session_id),
                        tool_name: tool_name.to_string(),
                        tool_category: classify_tool(tool_name),
                        summary: extract_tool_target(tool_name, &tool_input),
                        raw_args: tool_input,
                        always_allow_rule: obj.get("permission_rule").cloned(),
                        supports_always_allow: true,
                        created_at: raw.received_at,
                    },
                })
            }
            "Stop" => {
                let mut session = base_session(
                    AgentId::Codex,
                    session_id,
                    SessionState::WaitingUser,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.model = model;
                session.last_summary = first_str(
                    obj,
                    &[
                        "last_assistant_message",
                        "lastAssistantMessage",
                        "last_agent_message",
                    ],
                )
                .map(|m| sanitize_summary(m, 200));
                session.prompt_cache = Some(PromptCacheWindow::from_turn(
                    raw.received_at,
                    PromptCacheWindow::DEFAULT_TTL_SECS,
                    None,
                ));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            _ => None,
        }
    }

    async fn poll_passive_sessions(&self) -> Vec<AgentSession> {
        let now = Utc::now();
        let cutoff = now - Duration::minutes(30);
        let mut sessions = Vec::new();

        for file in self.collect_rollout_files() {
            let Some(mtime) = file_mtime_utc(&file) else {
                continue;
            };
            if mtime < cutoff {
                continue;
            }
            let fallback_id = file
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("default");
            let lines = read_tail_lines(&file, 256 * 1024);
            let Some(parsed) = Self::parse_rollout_lines(&lines, fallback_id, mtime) else {
                continue;
            };
            if parsed.updated_at < cutoff
                || is_stale_passive_error(&parsed.state, parsed.updated_at, now)
            {
                continue;
            }

            let mut session = base_session(
                AgentId::Codex,
                parsed.session_id,
                parsed.state,
                parsed.cwd,
                None,
                parsed.updated_at,
            );
            session.started_at = parsed.started_at;
            session.git_branch = parsed.git_branch;
            session.model = parsed.model.clone();
            session.active_tool = parsed.active_tool;
            session.context = parsed.context;
            session.last_summary = parsed.last_assistant_message;
            session.turn_tokens = parsed.last_turn_tokens;
            session.transcript_path = Some(file.display().to_string());
            if let Some(m) = &parsed.model {
                session.estimated_cost_usd =
                    self.pricing.calculate_cost_usd(m, &parsed.total_tokens);
            }
            let cached = parsed
                .last_turn_tokens
                .map(|t| t.cache_read_tokens)
                .filter(|&c| c > 0);
            session.prompt_cache = Some(PromptCacheWindow::from_turn(
                parsed.updated_at,
                PromptCacheWindow::DEFAULT_TTL_SECS,
                cached,
            ));
            sessions.push(session);
        }

        sessions.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        sessions
    }

    async fn fetch_usage_telemetry(&self) -> Option<AgentUsageSnapshot> {
        let now = Utc::now();
        let start_of_today = now
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .map(|naive| DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc))
            .unwrap_or(now - Duration::hours(24));

        let mut files: Vec<(DateTime<Utc>, PathBuf)> = self
            .collect_rollout_files()
            .into_iter()
            .filter_map(|p| file_mtime_utc(&p).map(|m| (m, p)))
            .collect();
        files.sort_by_key(|a| std::cmp::Reverse(a.0));

        let mut latest_windows: Vec<QuotaWindow> = Vec::new();
        let mut plan_tier: Option<String> = None;
        let mut active_model: Option<String> = None;
        let mut tokens_today = TokenTotals::default();
        let mut cost_today_usd = 0.0;
        let mut latest_ts: Option<DateTime<Utc>> = None;

        for (mtime, path) in files.into_iter().take(64) {
            let fallback_id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("default");
            let lines = read_tail_lines(&path, 256 * 1024);
            let Some(parsed) = Self::parse_rollout_lines(&lines, fallback_id, mtime) else {
                continue;
            };

            if latest_windows.is_empty() && !parsed.windows.is_empty() {
                let fresh_windows: Vec<QuotaWindow> = parsed
                    .windows
                    .iter()
                    .filter(|w| w.is_fresh_at(parsed.updated_at, now))
                    .cloned()
                    .collect();
                if !fresh_windows.is_empty() {
                    latest_windows = fresh_windows;
                    plan_tier = parsed.plan_tier.clone();
                    latest_ts = Some(parsed.updated_at);
                }
            }
            if active_model.is_none() {
                active_model = parsed.model.clone();
            }
            if parsed.updated_at >= start_of_today {
                tokens_today += parsed.total_tokens;
                if let Some(m) = &parsed.model {
                    cost_today_usd += self
                        .pricing
                        .calculate_cost_usd(m, &parsed.total_tokens)
                        .unwrap_or(0.0);
                }
                if latest_ts.is_none() {
                    latest_ts = Some(parsed.updated_at);
                }
            }
        }

        if latest_windows.is_empty() && tokens_today.total_tokens() == 0 && cost_today_usd <= 0.0 {
            return None;
        }

        let cost_basis = if !latest_windows.is_empty() {
            CostBasis::SubscriptionQuota
        } else {
            CostBasis::ApiEquivalent
        };

        Some(AgentUsageSnapshot {
            agent_id: AgentId::Codex,
            windows: latest_windows,
            tokens_today,
            cost_today_usd: (cost_today_usd > 0.0).then_some(cost_today_usd),
            cost_basis,
            plan_tier,
            active_model,
            source: TelemetrySource::LocalLogs,
            updated_at: latest_ts.unwrap_or(now),
        })
    }

    async fn scan_session_history(&self, since: Option<DateTime<Utc>>) -> Vec<SessionHistoryEntry> {
        let mut entries = Vec::new();

        for path in self.collect_rollout_files() {
            let mtime = file_mtime_utc(&path).unwrap_or_else(Utc::now);
            if let Some(cutoff) = since {
                if mtime < cutoff {
                    continue;
                }
            }
            let fallback_id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("default");
            let Some(parsed) = Self::parse_rollout_file(&path, fallback_id, mtime) else {
                continue;
            };
            if since.is_some_and(|cutoff| parsed.updated_at < cutoff) {
                continue;
            }

            let cwd = parsed.cwd.unwrap_or_default();
            let project_name = project_name_from_cwd(&cwd).unwrap_or_else(|| "unknown".into());
            let cost_usd = parsed
                .model
                .as_deref()
                .and_then(|m| self.pricing.calculate_cost_usd(m, &parsed.total_tokens));

            entries.push(SessionHistoryEntry {
                id: parsed.session_id.clone(),
                agent_id: AgentId::Codex,
                cwd,
                project_name,
                title: parsed
                    .first_user_message
                    .clone()
                    .unwrap_or_else(|| clamp_chars(&parsed.session_id, 36)),
                snippet: parsed.last_assistant_message.or(parsed.first_user_message),
                model: parsed.model,
                tokens: parsed.total_tokens,
                cost_usd,
                message_count: parsed.message_count.max(1),
                started_at: parsed.started_at,
                updated_at: parsed.updated_at,
                source_path: path.display().to_string(),
                resumable: true,
            });
        }

        entries.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        entries
    }

    fn build_resume_command(
        &self,
        entry: &SessionHistoryEntry,
        opts: &ResumeOptions,
    ) -> Option<SpawnSpec> {
        let mut args = vec!["resume".into(), entry.id.clone()];
        args.extend(opts.extra_args.clone());
        Some(SpawnSpec {
            program: self
                .binary_override
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "codex".into()),
            args,
            cwd: if entry.cwd.is_empty() {
                None
            } else {
                Some(entry.cwd.clone())
            },
            env: HashMap::new(),
        })
    }

    async fn install_integration(
        &self,
        ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError> {
        if !self.codex_dir.exists()
            && self.binary_override.is_none()
            && which::which("codex").is_err()
        {
            return Ok(InstallReport {
                agent_id: self.id(),
                status: InstallStatus::SkippedNotFound,
                changes: Vec::new(),
            });
        }

        let hooks_path = self.hooks_path();
        let (before_raw, mut root) = read_json_object_or_empty(&hooks_path)?;
        let root_obj = root
            .as_object_mut()
            .ok_or_else(|| CoreError::InvalidConfig {
                detail: "codex_hooks_not_object".into(),
            })?;

        let hook_bin = quote_cli_arg(&ctx.hook_binary_path.to_string_lossy());
        let hooks_obj = root_obj
            .entry("hooks")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or_else(|| CoreError::InvalidConfig {
                detail: "codex_hooks_map_not_object".into(),
            })?;

        for &(event, blocking) in CODEX_HOOK_EVENTS {
            let cmd = if blocking {
                format!("{hook_bin} hook --agent codex --event {event} --blocking")
            } else {
                format!("{hook_bin} hook --agent codex --event {event}")
            };

            let arr = hooks_obj
                .entry(event.to_string())
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
                .ok_or_else(|| CoreError::InvalidConfig {
                    detail: format!("codex_hook_event_not_array:{event}"),
                })?;

            arr.retain(|entry| !group_contains_toprail(entry));
            arr.push(json!({
                "hooks": [{
                    "type": "command",
                    "command": cmd,
                    "timeout": if blocking { 300 } else { 5 }
                }]
            }));
        }

        let mut changes = Vec::new();
        if let Some(change) = write_json_with_backup(&hooks_path, &before_raw, &root, ctx.dry_run)?
        {
            changes.push(change);
        }

        let status = if ctx.dry_run {
            InstallStatus::PreviewOnly
        } else if changes.is_empty() {
            InstallStatus::AlreadyInstalled
        } else {
            InstallStatus::Installed
        };

        Ok(InstallReport {
            agent_id: self.id(),
            status,
            changes,
        })
    }

    async fn uninstall_integration(
        &self,
        ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError> {
        let hooks_path = self.hooks_path();
        if !hooks_path.exists() {
            return Ok(InstallReport {
                agent_id: self.id(),
                status: InstallStatus::Uninstalled,
                changes: Vec::new(),
            });
        }

        let (before_raw, mut root) = read_json_object_or_empty(&hooks_path)?;
        if let Some(hooks_obj) = root.get_mut("hooks").and_then(Value::as_object_mut) {
            let mut empty_keys = Vec::new();
            for (event, val) in hooks_obj.iter_mut() {
                if let Some(arr) = val.as_array_mut() {
                    arr.retain(|entry| !group_contains_toprail(entry));
                    if arr.is_empty() {
                        empty_keys.push(event.clone());
                    }
                }
            }
            for k in empty_keys {
                hooks_obj.remove(&k);
            }
        }

        let mut changes = Vec::new();
        if let Some(change) = write_json_with_backup(&hooks_path, &before_raw, &root, ctx.dry_run)?
        {
            changes.push(change);
        }

        Ok(InstallReport {
            agent_id: self.id(),
            status: if ctx.dry_run {
                InstallStatus::PreviewOnly
            } else {
                InstallStatus::Uninstalled
            },
            changes,
        })
    }
}

fn group_contains_toprail(entry: &Value) -> bool {
    if let Some(cmd) = entry.get("command").and_then(Value::as_str) {
        if is_toprail_command(cmd) {
            return true;
        }
    }
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter().any(|h| {
                h.get("command")
                    .and_then(Value::as_str)
                    .is_some_and(is_toprail_command)
            })
        })
}

fn parse_codex_rate_bucket(
    id: &str,
    dict: &Map<String, Value>,
    base_ts: DateTime<Utc>,
    default_minutes: u64,
) -> Option<QuotaWindow> {
    let used = json_f64(
        dict.get("used_percent")
            .or_else(|| dict.get("used_percentage")),
    )?;
    let window_mins = dict
        .get("window_minutes")
        .and_then(|v| v.as_u64())
        .filter(|&m| m > 0)
        .or_else(|| {
            dict.get("limit_window_seconds")
                .and_then(|v| v.as_u64())
                .filter(|&s| s > 0)
                .map(|s| (s / 60).max(1))
        })
        .unwrap_or(default_minutes);

    let mut resets_at = dict
        .get("resets_at")
        .or_else(|| dict.get("reset_at"))
        .and_then(parse_timestamp);
    if resets_at.is_none() {
        if let Some(after_secs) = dict
            .get("resets_in_seconds")
            .or_else(|| dict.get("reset_after_seconds"))
            .and_then(|v| v.as_i64())
        {
            if after_secs > 0 {
                resets_at = Some(base_ts + Duration::seconds(after_secs));
            }
        }
    }

    let kind = if window_mins % 1_440 == 0 {
        QuotaWindowKind::RollingDays {
            days: (window_mins / 1_440) as u32,
        }
    } else if window_mins % 60 == 0 {
        QuotaWindowKind::RollingHours {
            hours: (window_mins / 60) as u32,
        }
    } else {
        QuotaWindowKind::Custom {
            duration_secs: window_mins * 60,
        }
    };

    Some(QuotaWindow {
        id: id.to_string(),
        kind,
        used_percent: used.clamp(0.0, 100.0),
        resets_at,
    })
}

fn parse_codex_tokens(obj: &Map<String, Value>) -> TokenTotals {
    let raw_input = json_u64(obj.get("input_tokens"));
    let cached = json_u64(
        obj.get("cached_input_tokens")
            .or_else(|| obj.get("cache_read_tokens")),
    );
    let output = json_u64(obj.get("output_tokens"));
    let reasoning = json_u64(
        obj.get("reasoning_output_tokens")
            .or_else(|| obj.get("reasoning_tokens")),
    );
    // OpenAI reports `cached_input_tokens` as a subset of `input_tokens`; split cleanly.
    let uncached_input = raw_input.saturating_sub(cached);
    let non_reasoning_output = output.saturating_sub(reasoning);
    TokenTotals {
        input_tokens: uncached_input,
        output_tokens: non_reasoning_output,
        cache_read_tokens: cached,
        cache_write_tokens: 0,
        reasoning_tokens: reasoning,
    }
}

fn extract_codex_content_text(content: Option<&Value>) -> String {
    let Some(val) = content else {
        return String::new();
    };
    if let Some(s) = val.as_str() {
        return s.to_string();
    }
    if let Some(arr) = val.as_array() {
        return arr
            .iter()
            .filter_map(|part| {
                part.as_str()
                    .or_else(|| part.get("text").and_then(Value::as_str))
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    String::new()
}

fn extract_uuid_from_str(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    if bytes.len() < 36 {
        return None;
    }
    for start in 0..=(bytes.len() - 36) {
        let slice = &bytes[start..start + 36];
        if slice[8] == b'-'
            && slice[13] == b'-'
            && slice[18] == b'-'
            && slice[23] == b'-'
            && slice
                .iter()
                .enumerate()
                .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit())
        {
            return std::str::from_utf8(slice).ok().map(str::to_string);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use toprail_core::ToolCategory;

    fn temp_root(prefix: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "toprail-{prefix}-{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[tokio::test]
    async fn normalizes_codex_hooks_and_reads_passive_rollout_with_quotas() {
        let root = temp_root("codex-rollout");
        let sessions_dir = root.join("sessions/2026/11/30");
        std::fs::create_dir_all(&sessions_dir).unwrap();

        let rollout_path = sessions_dir
            .join("rollout-2026-11-30T10-00-00-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee.jsonl");
        let now = Utc::now();
        let ts = now.to_rfc3339();
        let lines = [
            json!({
                "timestamp": ts,
                "type": "session_meta",
                "payload": {
                    "id": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
                    "cwd": "/work/toprail",
                    "git": { "branch": "main" }
                }
            })
            .to_string(),
            json!({
                "timestamp": ts,
                "type": "turn_context",
                "payload": { "model": "gpt-5.3-codex" }
            })
            .to_string(),
            json!({
                "timestamp": ts,
                "type": "event_msg",
                "payload": { "type": "user_message", "message": "Audit loopback auth middleware" }
            })
            .to_string(),
            json!({
                "timestamp": ts,
                "type": "response_item",
                "payload": {
                    "type": "function_call",
                    "name": "exec_command",
                    "arguments": "{\"cmd\":\"cargo test -p toprail-server\"}"
                }
            })
            .to_string(),
            json!({
                "timestamp": ts,
                "type": "event_msg",
                "payload": {
                    "type": "token_count",
                    "rate_limits": {
                        "plan_type": "plus",
                        "primary": { "used_percent": 33.0, "window_minutes": 300, "resets_at": (now + Duration::hours(3)).to_rfc3339() },
                        "secondary": { "used_percent": 14.5, "window_minutes": 10080, "resets_at": (now + Duration::days(5)).to_rfc3339() }
                    },
                    "info": {
                        "model_context_window": 400000,
                        "last_token_usage": {
                            "input_tokens": 80000,
                            "cached_input_tokens": 60000,
                            "output_tokens": 4000,
                            "reasoning_output_tokens": 1000,
                            "total_tokens": 84000
                        },
                        "total_token_usage": {
                            "input_tokens": 250000,
                            "cached_input_tokens": 180000,
                            "output_tokens": 12000,
                            "reasoning_output_tokens": 3000
                        }
                    }
                }
            })
            .to_string(),
        ];
        std::fs::write(&rollout_path, lines.join("\n") + "\n").unwrap();

        let adapter = CodexAdapter::with_paths(root.clone());

        // Passive live session detection
        let passive = adapter.poll_passive_sessions().await;
        assert_eq!(passive.len(), 1);
        assert_eq!(passive[0].id, "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee");
        assert_eq!(passive[0].state, SessionState::RunningTool);
        assert_eq!(
            passive[0].active_tool.as_ref().unwrap().category,
            ToolCategory::Shell
        );
        // Context % uses `last_token_usage` (84k / 400k = 21%), NOT cumulative total_token_usage!
        let ctx = passive[0].context.as_ref().unwrap();
        assert!((ctx.used_percent - 21.0).abs() < 0.1);

        // Safe usage telemetry (from rollout JSONL, zero auth.json!)
        let usage = adapter.fetch_usage_telemetry().await.unwrap();
        assert_eq!(usage.cost_basis, CostBasis::SubscriptionQuota);
        assert_eq!(usage.source, TelemetrySource::LocalLogs);
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.plan_tier.as_deref(), Some("plus"));

        // History scan + resume spec
        let history = adapter.scan_session_history(None).await;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].title, "Audit loopback auth middleware");
        let resume = adapter
            .build_resume_command(&history[0], &ResumeOptions::default())
            .unwrap();
        assert_eq!(resume.program, "codex");
        assert_eq!(
            resume.args,
            vec!["resume", "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"]
        );

        // Hook normalization: PermissionRequest + PreCompact + Interrupt
        let perm = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::Codex,
                event_name: "PermissionRequest".into(),
                session_id: Some("sid-1".into()),
                pid: Some(1234),
                cwd: Some("/work/toprail".into()),
                received_at: now,
                payload: json!({
                    "tool_name": "exec_command",
                    "tool_input": { "cmd": "rm -rf target/tmp" }
                }),
            })
            .await
            .unwrap();
        assert!(matches!(
            perm,
            NormalizedAgentEvent::ApprovalRequested { .. }
        ));

        let interrupt = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::Codex,
                event_name: "Interrupt".into(),
                session_id: Some("sid-1".into()),
                pid: Some(1234),
                cwd: None,
                received_at: now,
                payload: json!({}),
            })
            .await
            .unwrap();
        assert!(matches!(
            interrupt,
            NormalizedAgentEvent::SessionUpdated { ref session } if session.state == SessionState::Idle
        ));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn merge_installs_and_uninstalls_codex_hooks_preserving_other_tools() {
        let root = temp_root("codex-install");
        let hooks_file = root.join("hooks.json");
        std::fs::write(
            &hooks_file,
            serde_json::to_string_pretty(&json!({
                "hooks": {
                    "PreToolUse": [{
                        "hooks": [{ "type": "command", "command": "/opt/other/codex-watch" }]
                    }]
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let adapter = CodexAdapter::with_paths(root.clone());
        let ctx = HookInstallContext {
            hook_binary_path: PathBuf::from("/usr/local/bin/toprail-hook"),
            server_port: 0,
            dry_run: false,
            enable_statusline: false,
        };

        let rep = adapter.install_integration(&ctx).await.unwrap();
        assert_eq!(rep.status, InstallStatus::Installed);
        assert!(root.join("hooks.json.bak").exists());
        assert!(adapter.descriptor().integration_installed);

        let after: Value =
            serde_json::from_str(&std::fs::read_to_string(&hooks_file).unwrap()).unwrap();
        assert_eq!(after["hooks"]["PreToolUse"].as_array().unwrap().len(), 2);
        assert!(
            after["hooks"]["PermissionRequest"]
                .as_array()
                .unwrap()
                .len()
                == 1
        );

        let un = adapter.uninstall_integration(&ctx).await.unwrap();
        assert_eq!(un.status, InstallStatus::Uninstalled);
        let after_un: Value =
            serde_json::from_str(&std::fs::read_to_string(&hooks_file).unwrap()).unwrap();
        assert_eq!(after_un["hooks"]["PreToolUse"].as_array().unwrap().len(), 1);
        assert!(after_un["hooks"].get("PermissionRequest").is_none());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn populates_codex_quota_windows_from_prior_day_rollout_when_today_tokens_are_zero() {
        let root = temp_root("codex-prior-day-quota");
        let sessions_dir = root.join("sessions/2026/11/28");
        std::fs::create_dir_all(&sessions_dir).unwrap();

        let prior_ts = (Utc::now() - Duration::days(3)).to_rfc3339();
        let future_5h = (Utc::now() + Duration::hours(4)).to_rfc3339();
        let future_7d = (Utc::now() + Duration::days(5)).to_rfc3339();
        let rollout_path = sessions_dir
            .join("rollout-2026-11-28T10-00-00-11111111-2222-3333-4444-555555555555.jsonl");
        std::fs::write(
            &rollout_path,
            format!(
                "{}\n{}\n",
                json!({
                    "timestamp": prior_ts,
                    "type": "turn_context",
                    "payload": { "model": "gpt-5.3-codex" }
                }),
                json!({
                    "timestamp": prior_ts,
                    "type": "event_msg",
                    "payload": {
                        "type": "token_count",
                        "rate_limits": {
                            "plan_type": "pro",
                            "primary": { "used_percent": 18.0, "limit_window_seconds": 18000, "resets_at": future_5h },
                            "secondary": { "used_percent": 7.0, "limit_window_seconds": 604800, "resets_at": future_7d }
                        }
                    }
                })
            ),
        )
        .unwrap();

        let adapter = CodexAdapter::with_paths(root.clone());
        let usage = adapter
            .fetch_usage_telemetry()
            .await
            .expect("should return prior-day Codex quota windows even with 0 today tokens");
        assert_eq!(usage.tokens_today.total_tokens(), 0);
        assert_eq!(usage.cost_basis, CostBasis::SubscriptionQuota);
        assert_eq!(usage.plan_tier.as_deref(), Some("pro"));
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.windows[0].id, "primary");
        assert!((usage.windows[0].used_percent - 18.0).abs() < 0.01);
        assert_eq!(usage.windows[1].id, "secondary");
        assert!((usage.windows[1].used_percent - 7.0).abs() < 0.01);

        let _ = std::fs::remove_dir_all(&root);
    }
}
