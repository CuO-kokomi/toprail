use std::collections::HashMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Map, Value};
use toprail_core::{
    config_dir, ActiveTool, AgentAdapter, AgentCapabilities, AgentDescriptor, AgentErrorCode,
    AgentId, AgentSession, AgentUsageSnapshot, ApprovalDecision, ApprovalRequest, ContextUsage,
    CoreError, CostBasis, HookInstallContext, InstallReport, InstallStatus, NormalizedAgentEvent,
    PricingTable, RawHookEvent, ResumeOptions, SessionHistoryEntry, SessionState, SpawnSpec,
    TelemetrySource, TokenTotals,
};

use crate::common::{
    base_session, clamp_chars, classify_error_code, classify_tool, collect_files_recursive,
    compacting_tool, extract_tool_target, file_mtime_utc, first_str, is_toprail_command, json_u64,
    parse_timestamp, project_name_from_cwd, quote_cli_arg, read_json_object_or_empty,
    sanitize_summary, write_json_with_backup,
};

const GEMINI_HOOK_EVENTS: &[(&str, bool)] = &[
    ("SessionStart", false),
    ("SessionEnd", false),
    ("BeforeAgent", false),
    ("AfterAgent", false),
    ("BeforeModel", false),
    ("AfterModel", false),
    ("BeforeTool", true),
    ("AfterTool", false),
    ("PreCompress", false),
    ("Notification", false),
];

/// Parsed Gemini CLI chat session JSON (`~/.gemini/tmp/<hash>/chats/session-*.json`).
#[derive(Debug, Clone)]
pub struct GeminiSessionParsed {
    pub entry: SessionHistoryEntry,
    pub last_context: Option<ContextUsage>,
    pub last_turn_tokens: Option<TokenTotals>,
}

/// First-class adapter for Google Gemini CLI (`~/.gemini/settings.json` synchronous hooks
/// and `~/.gemini/tmp/<hash>/chats/session-*.json`).
#[derive(Debug, Clone)]
pub struct GeminiCliAdapter {
    gemini_home: PathBuf,
    binary_override: Option<PathBuf>,
    pricing: PricingTable,
}

impl Default for GeminiCliAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl GeminiCliAdapter {
    pub fn new() -> Self {
        let gemini_home = std::env::var("GEMINI_CLI_HOME")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::home_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join(".gemini")
            });
        let pricing = PricingTable::load_from_dir(&config_dir(), Utc::now());
        Self {
            gemini_home,
            binary_override: None,
            pricing,
        }
    }

    /// Creates an adapter rooted at a custom `.gemini` home directory (for isolated tests).
    pub fn with_paths(gemini_home: PathBuf) -> Self {
        Self {
            gemini_home,
            binary_override: None,
            pricing: PricingTable::with_builtin_defaults(),
        }
    }

    pub fn with_binary_override(mut self, binary: Option<PathBuf>) -> Self {
        self.binary_override = binary;
        self
    }

    fn settings_path(&self) -> PathBuf {
        self.gemini_home.join("settings.json")
    }

    fn tmp_dir(&self) -> PathBuf {
        self.gemini_home.join("tmp")
    }

    fn is_integration_installed(&self) -> bool {
        let Ok((_, root)) = read_json_object_or_empty(&self.settings_path()) else {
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

    /// Builds Gemini CLI's synchronous `BeforeTool` stdout JSON response for a user decision.
    pub fn build_before_tool_response(decision: &ApprovalDecision) -> Value {
        match decision {
            ApprovalDecision::Allow | ApprovalDecision::AlwaysAllow => {
                json!({ "decision": "allow" })
            }
            ApprovalDecision::Deny { reason } => {
                let mut obj = Map::new();
                obj.insert("decision".to_string(), Value::String("deny".to_string()));
                if let Some(r) = reason.as_deref().filter(|s| !s.trim().is_empty()) {
                    obj.insert("reason".to_string(), Value::String(r.to_string()));
                }
                Value::Object(obj)
            }
            ApprovalDecision::DismissToTerminal => json!({}),
        }
    }

    /// Parses a Gemini CLI `session-*.json` chat transcript into a [`GeminiSessionParsed`].
    pub fn parse_session_file(&self, path: &Path) -> Option<GeminiSessionParsed> {
        let raw = std::fs::read_to_string(path).ok()?;
        let root: Value = serde_json::from_str(&raw).ok()?;
        let obj = root.as_object()?;
        let mtime = file_mtime_utc(path).unwrap_or_else(Utc::now);

        let fallback_id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("gemini-session");
        let session_id = first_str(obj, &["sessionId", "session_id", "id"])
            .unwrap_or(fallback_id)
            .to_string();

        let project_hash = first_str(obj, &["projectHash", "project_hash"]).map(str::to_string);
        let cwd = first_str(
            obj,
            &["cwd", "workspace", "projectPath", "workingDirectory"],
        )
        .map(str::to_string)
        .or_else(|| self.resolve_cwd_for_hash(path))
        .unwrap_or_default();

        let started_at = obj
            .get("startTime")
            .or_else(|| obj.get("startedAt"))
            .or_else(|| obj.get("created_at"))
            .and_then(parse_timestamp)
            .unwrap_or(mtime);
        let mut updated_at = obj
            .get("lastUpdated")
            .or_else(|| obj.get("updatedAt"))
            .or_else(|| obj.get("updated_at"))
            .and_then(parse_timestamp)
            .unwrap_or(mtime);

        let messages = obj.get("messages").and_then(Value::as_array)?;
        let mut first_user: Option<String> = None;
        let mut last_assistant: Option<String> = None;
        let mut model: Option<String> = None;
        let mut totals = TokenTotals::default();
        let mut last_turn_tokens: Option<TokenTotals> = None;
        let mut last_prompt_used: Option<u64> = None;
        let mut message_count: u32 = 0;

        for msg in messages {
            let Some(m_obj) = msg.as_object() else {
                continue;
            };
            if let Some(ts) = m_obj.get("timestamp").and_then(parse_timestamp) {
                if ts > updated_at {
                    updated_at = ts;
                }
            }
            let role = first_str(m_obj, &["type", "role"]).unwrap_or("");
            let content_text = extract_gemini_content(m_obj.get("content"));

            if matches!(role, "user" | "human") {
                message_count = message_count.saturating_add(1);
                if first_user.is_none() {
                    let clean = sanitize_summary(&content_text, 120);
                    if !clean.is_empty() {
                        first_user = Some(clean);
                    }
                }
            } else if matches!(role, "gemini" | "model" | "assistant") {
                message_count = message_count.saturating_add(1);
                let clean = sanitize_summary(&content_text, 200);
                if !clean.is_empty() {
                    last_assistant = Some(clean);
                }
                if let Some(m) = first_str(m_obj, &["model"]) {
                    model = Some(m.to_string());
                }
                if let Some(toks) = m_obj.get("tokens").and_then(Value::as_object) {
                    let raw_input = json_u64(toks.get("input"));
                    let cached = json_u64(toks.get("cached"));
                    let output =
                        json_u64(toks.get("output")).saturating_add(json_u64(toks.get("tool")));
                    let thoughts = json_u64(toks.get("thoughts"));
                    let uncached_input = raw_input.saturating_sub(cached);
                    let turn = TokenTotals {
                        input_tokens: uncached_input,
                        output_tokens: output,
                        cache_read_tokens: cached,
                        cache_write_tokens: 0,
                        reasoning_tokens: thoughts,
                    };
                    totals += turn;
                    last_turn_tokens = Some(turn);
                    let prompt_tokens = raw_input.max(uncached_input.saturating_add(cached));
                    if prompt_tokens > 0 {
                        last_prompt_used = Some(prompt_tokens);
                    }
                }
            }
        }

        if message_count == 0 {
            return None;
        }

        let cost_usd = model
            .as_deref()
            .and_then(|m| self.pricing.calculate_cost_usd(m, &totals));

        let last_context = last_prompt_used.map(|used| {
            let limit = model
                .as_deref()
                .and_then(|m| self.pricing.lookup(m))
                .and_then(|p| p.max_context_tokens)
                .unwrap_or(1_048_576);
            ContextUsage {
                used_tokens: Some(used),
                window_size: Some(limit),
                used_percent: ((used as f64 / limit as f64) * 100.0).clamp(0.0, 100.0),
                model: model.clone(),
            }
        });

        let project_name = project_name_from_cwd(&cwd)
            .or(project_hash)
            .unwrap_or_else(|| "unknown".to_string());

        Some(GeminiSessionParsed {
            entry: SessionHistoryEntry {
                id: session_id.clone(),
                agent_id: AgentId::GeminiCli,
                cwd,
                project_name,
                title: first_user
                    .clone()
                    .unwrap_or_else(|| clamp_chars(&session_id, 36)),
                snippet: last_assistant.or(first_user),
                model,
                tokens: totals,
                cost_usd,
                message_count,
                started_at,
                updated_at,
                source_path: path.display().to_string(),
                resumable: true,
            },
            last_context,
            last_turn_tokens,
        })
    }

    fn resolve_cwd_for_hash(&self, session_file: &Path) -> Option<String> {
        // Check sibling `../.project_root` or `../project.json` if written by Gemini CLI.
        let hash_dir = session_file.parent()?.parent()?;
        let root_file = hash_dir.join(".project_root");
        if root_file.is_file() {
            if let Ok(content) = std::fs::read_to_string(&root_file) {
                let trimmed = content.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
        None
    }

    fn collect_session_files(&self) -> Vec<PathBuf> {
        let tmp = self.tmp_dir();
        if !tmp.is_dir() {
            return Vec::new();
        }
        let mut files = Vec::new();
        collect_files_recursive(
            &tmp,
            &|p| {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let in_chats = p
                    .parent()
                    .and_then(|d| d.file_name())
                    .and_then(|n| n.to_str())
                    == Some("chats");
                in_chats && name.starts_with("session-") && name.ends_with(".json")
            },
            &mut files,
        );
        files
    }
}

#[async_trait]
impl AgentAdapter for GeminiCliAdapter {
    fn id(&self) -> AgentId {
        AgentId::GeminiCli
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary_path = self
            .binary_override
            .clone()
            .or_else(|| which::which("gemini").ok())
            .map(|p| p.to_string_lossy().into_owned());
        let has_local_state = self.settings_path().is_file() || self.tmp_dir().is_dir();
        AgentDescriptor {
            id: self.id(),
            icon_key: "gemini_cli".into(),
            accent_token: "agent-gemini".into(),
            capabilities: AgentCapabilities {
                live_status: true,
                tool_detail: true,
                bidirectional_approval: true,
                interactive_questions: false,
                context_window: true,
                prompt_cache_ttl: false,
                rate_limit_quota: false,
                token_cost_telemetry: true,
                session_history: true,
                session_resume: true,
                terminal_focus: true,
                subagent_tracking: false,
            },
            installed: binary_path.is_some() || has_local_state,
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

        let session_id = raw
            .session_id
            .clone()
            .or_else(|| first_str(obj, &["session_id", "sessionId"]).map(str::to_string))
            .unwrap_or_else(|| "default".to_string());
        let cwd = raw
            .cwd
            .clone()
            .or_else(|| first_str(obj, &["cwd", "workingDirectory"]).map(str::to_string));
        let model = first_str(obj, &["model"]).map(str::to_string);
        let transcript_path =
            first_str(obj, &["transcript_path", "transcriptPath"]).map(str::to_string);

        match event_name {
            "SessionEnd" => Some(NormalizedAgentEvent::SessionEnded {
                agent_id: AgentId::GeminiCli,
                session_id,
            }),
            "SessionStart" => {
                let mut session = base_session(
                    AgentId::GeminiCli,
                    session_id,
                    SessionState::Idle,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.model = model;
                session.transcript_path = transcript_path;
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "BeforeAgent" | "BeforeModel" | "BeforeToolSelection" => {
                let mut session = base_session(
                    AgentId::GeminiCli,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.model = model;
                session.transcript_path = transcript_path;
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "AfterAgent" => {
                let mut session = base_session(
                    AgentId::GeminiCli,
                    session_id,
                    SessionState::WaitingUser,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.model = model;
                session.transcript_path = transcript_path;
                session.last_summary = first_str(obj, &["prompt_response", "response", "message"])
                    .map(|s| sanitize_summary(s, 200));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "AfterModel" => {
                if let Some(err) = first_str(obj, &["error", "error_message"]) {
                    let mut session = base_session(
                        AgentId::GeminiCli,
                        session_id,
                        SessionState::Error {
                            code: classify_error_code(err),
                        },
                        cwd,
                        raw.pid,
                        raw.received_at,
                    );
                    session.model = model;
                    session.last_summary = Some(sanitize_summary(err, 160));
                    return Some(NormalizedAgentEvent::SessionUpdated { session });
                }

                let mut session = base_session(
                    AgentId::GeminiCli,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.model = model.clone();
                session.transcript_path = transcript_path;

                if let Some(usage) = obj
                    .get("llm_response")
                    .and_then(|r| r.get("usageMetadata"))
                    .or_else(|| obj.get("usage"))
                    .or_else(|| obj.get("tokens"))
                    .and_then(Value::as_object)
                {
                    let raw_in =
                        json_u64(usage.get("promptTokenCount").or_else(|| usage.get("input")));
                    let cached = json_u64(
                        usage
                            .get("cachedContentTokenCount")
                            .or_else(|| usage.get("cached")),
                    );
                    let out = json_u64(
                        usage
                            .get("candidatesTokenCount")
                            .or_else(|| usage.get("output")),
                    );
                    let thoughts = json_u64(
                        usage
                            .get("thoughtsTokenCount")
                            .or_else(|| usage.get("thoughts")),
                    );
                    let turn = TokenTotals {
                        input_tokens: raw_in.saturating_sub(cached),
                        output_tokens: out,
                        cache_read_tokens: cached,
                        cache_write_tokens: 0,
                        reasoning_tokens: thoughts,
                    };
                    session.turn_tokens = Some(turn);
                    if let Some(m) = &model {
                        session.estimated_cost_usd = self.pricing.calculate_cost_usd(m, &turn);
                    }
                    if raw_in > 0 {
                        let limit = model
                            .as_deref()
                            .and_then(|m| self.pricing.lookup(m))
                            .and_then(|p| p.max_context_tokens)
                            .unwrap_or(1_048_576);
                        session.context = Some(ContextUsage {
                            used_tokens: Some(raw_in),
                            window_size: Some(limit),
                            used_percent: ((raw_in as f64 / limit as f64) * 100.0)
                                .clamp(0.0, 100.0),
                            model,
                        });
                    }
                }
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "BeforeTool" | "BeforeToolApproval" => {
                let tool_name =
                    first_str(obj, &["tool_name", "toolName", "name"]).unwrap_or("tool");
                let tool_input = obj
                    .get("tool_input")
                    .or_else(|| obj.get("toolInput"))
                    .or_else(|| obj.get("args"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));

                let requires_approval = event_name == "BeforeToolApproval"
                    || obj
                        .get("requires_confirmation")
                        .or_else(|| obj.get("require_approval"))
                        .or_else(|| obj.get("blocking"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false);

                if requires_approval {
                    let request_id = first_str(obj, &["request_id", "call_id", "id"])
                        .map(str::to_string)
                        .unwrap_or_else(|| {
                            format!("gemini-tool-{}", raw.received_at.timestamp_millis())
                        });
                    return Some(NormalizedAgentEvent::ApprovalRequested {
                        request: ApprovalRequest {
                            request_id,
                            agent_id: AgentId::GeminiCli,
                            session_id: Some(session_id),
                            tool_name: tool_name.to_string(),
                            tool_category: classify_tool(tool_name),
                            summary: extract_tool_target(tool_name, &tool_input),
                            raw_args: tool_input,
                            always_allow_rule: None,
                            supports_always_allow: false,
                            created_at: raw.received_at,
                        },
                    });
                }

                let mut session = base_session(
                    AgentId::GeminiCli,
                    session_id,
                    SessionState::RunningTool,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.model = model;
                session.transcript_path = transcript_path;
                session.active_tool = Some(ActiveTool {
                    name: tool_name.to_string(),
                    category: classify_tool(tool_name),
                    target: extract_tool_target(tool_name, &tool_input),
                    started_at: raw.received_at,
                });
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "AfterTool" => {
                let is_error = obj
                    .get("tool_response")
                    .and_then(|r| r.get("error"))
                    .is_some_and(|e| !e.is_null())
                    || obj
                        .get("error")
                        .is_some_and(|e| !e.is_null() && e != &Value::Bool(false));
                let state = if is_error {
                    SessionState::Error {
                        code: AgentErrorCode::ToolFailed,
                    }
                } else {
                    SessionState::Thinking
                };
                let mut session = base_session(
                    AgentId::GeminiCli,
                    session_id,
                    state,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.model = model;
                session.transcript_path = transcript_path;
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "PreCompress" => {
                let mut session = base_session(
                    AgentId::GeminiCli,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.model = model;
                session.transcript_path = transcript_path;
                session.active_tool = Some(compacting_tool(raw.received_at));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "Notification" => {
                let ntype = first_str(obj, &["notification_type", "notificationType", "type"])
                    .unwrap_or("");
                let state = match ntype.to_ascii_lowercase().as_str() {
                    "toolpermission" | "tool_permission" | "permission" => {
                        SessionState::WaitingApproval
                    }
                    "error" | "rate_limit" => SessionState::Error {
                        code: classify_error_code(
                            first_str(obj, &["message", "error"]).unwrap_or(ntype),
                        ),
                    },
                    _ => SessionState::WaitingUser,
                };
                let mut session = base_session(
                    AgentId::GeminiCli,
                    session_id,
                    state,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.last_summary =
                    first_str(obj, &["message"]).map(|s| sanitize_summary(s, 160));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            _ => None,
        }
    }

    async fn poll_passive_sessions(&self) -> Vec<AgentSession> {
        let now = Utc::now();
        let cutoff = now - Duration::minutes(30);
        let mut sessions = Vec::new();
        for path in self.collect_session_files() {
            let Some(mtime) = file_mtime_utc(&path) else {
                continue;
            };
            if mtime < cutoff {
                continue;
            }
            let Some(parsed) = self.parse_session_file(&path) else {
                continue;
            };
            let e = parsed.entry;
            if e.updated_at < cutoff {
                continue;
            }
            let cwd = if e.cwd.is_empty() { None } else { Some(e.cwd) };
            let mut s = base_session(
                AgentId::GeminiCli,
                e.id,
                SessionState::WaitingUser,
                cwd,
                None,
                e.updated_at,
            );
            s.started_at = e.started_at;
            s.model = e.model;
            s.context = parsed.last_context;
            s.turn_tokens = parsed.last_turn_tokens;
            s.estimated_cost_usd = e.cost_usd;
            s.last_summary = e.snippet.or(Some(e.title));
            s.transcript_path = Some(e.source_path);
            sessions.push(s);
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

        let entries = self.scan_session_history(Some(start_of_today)).await;
        if entries.is_empty() {
            return None;
        }
        let mut tokens_today = TokenTotals::default();
        let mut cost_today_usd = 0.0;
        let mut active_model = None;
        for e in &entries {
            tokens_today += e.tokens;
            cost_today_usd += e.cost_usd.unwrap_or(0.0);
            if active_model.is_none() {
                active_model = e.model.clone();
            }
        }
        if tokens_today.total_tokens() == 0 && cost_today_usd <= 0.0 {
            return None;
        }
        Some(AgentUsageSnapshot {
            agent_id: AgentId::GeminiCli,
            windows: Vec::new(),
            tokens_today,
            cost_today_usd: (cost_today_usd > 0.0).then_some(cost_today_usd),
            cost_basis: CostBasis::ApiEquivalent,
            plan_tier: None,
            active_model,
            source: TelemetrySource::LocalLogs,
            updated_at: now,
        })
    }

    async fn scan_session_history(&self, since: Option<DateTime<Utc>>) -> Vec<SessionHistoryEntry> {
        let mut entries = Vec::new();
        for path in self.collect_session_files() {
            if let Some(cutoff) = since {
                if let Some(mtime) = file_mtime_utc(&path) {
                    if mtime < cutoff {
                        continue;
                    }
                }
            }
            if let Some(parsed) = self.parse_session_file(&path) {
                if since.map_or(true, |cutoff| parsed.entry.updated_at >= cutoff) {
                    entries.push(parsed.entry);
                }
            }
        }
        entries.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        entries
    }

    fn build_resume_command(
        &self,
        entry: &SessionHistoryEntry,
        opts: &ResumeOptions,
    ) -> Option<SpawnSpec> {
        let mut args = vec!["--resume".into(), entry.id.clone()];
        args.extend(opts.extra_args.clone());
        Some(SpawnSpec {
            program: self
                .binary_override
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "gemini".into()),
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
        let installed = self.gemini_home.exists()
            || self.binary_override.is_some()
            || which::which("gemini").is_ok();
        if !installed {
            return Ok(InstallReport {
                agent_id: self.id(),
                status: InstallStatus::SkippedNotFound,
                changes: Vec::new(),
            });
        }

        let settings_path = self.settings_path();
        let (before_raw, mut root) = read_json_object_or_empty(&settings_path)?;
        let root_obj = root
            .as_object_mut()
            .ok_or_else(|| CoreError::InvalidConfig {
                detail: "gemini_settings_not_object".into(),
            })?;

        let hook_bin = quote_cli_arg(&ctx.hook_binary_path.to_string_lossy());
        let hooks_obj = root_obj
            .entry("hooks")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or_else(|| CoreError::InvalidConfig {
                detail: "gemini_hooks_not_object".into(),
            })?;

        for &(event, blocking) in GEMINI_HOOK_EVENTS {
            let cmd = if blocking {
                format!("{hook_bin} hook --agent gemini-cli --event {event} --blocking")
            } else {
                format!("{hook_bin} hook --agent gemini-cli --event {event}")
            };

            let arr = hooks_obj
                .entry(event.to_string())
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
                .ok_or_else(|| CoreError::InvalidConfig {
                    detail: format!("gemini_hook_event_not_array:{event}"),
                })?;

            arr.retain(|entry| !group_contains_toprail(entry));
            arr.push(json!({
                "matcher": "*",
                "hooks": [{
                    "name": format!("toprail-{event}"),
                    "type": "command",
                    "command": cmd,
                    "timeout": if blocking { 300000 } else { 5000 }
                }]
            }));
        }

        let mut changes = Vec::new();
        if let Some(change) =
            write_json_with_backup(&settings_path, &before_raw, &root, ctx.dry_run)?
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
        let settings_path = self.settings_path();
        if !settings_path.exists() {
            return Ok(InstallReport {
                agent_id: self.id(),
                status: InstallStatus::Uninstalled,
                changes: Vec::new(),
            });
        }

        let (before_raw, mut root) = read_json_object_or_empty(&settings_path)?;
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
        if let Some(change) =
            write_json_with_backup(&settings_path, &before_raw, &root, ctx.dry_run)?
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

fn extract_gemini_content(content: Option<&Value>) -> String {
    let Some(val) = content else {
        return String::new();
    };
    if let Some(s) = val.as_str() {
        return s.to_string();
    }
    if let Some(arr) = val.as_array() {
        return arr
            .iter()
            .filter_map(|p| p.as_str().or_else(|| p.get("text").and_then(Value::as_str)))
            .collect::<Vec<_>>()
            .join(" ");
    }
    String::new()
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
    async fn normalizes_gemini_hooks_and_before_tool_responses() {
        let root = temp_root("gemini-hooks");
        let adapter = GeminiCliAdapter::with_paths(root.clone());
        let now = Utc::now();

        // Blocking BeforeTool -> ApprovalRequested
        let appr = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::GeminiCli,
                event_name: "BeforeTool".into(),
                session_id: Some("gem-1".into()),
                pid: Some(777),
                cwd: Some("/work/toprail".into()),
                received_at: now,
                payload: json!({
                    "tool_name": "run_shell_command",
                    "tool_input": { "command": "git status" },
                    "requires_confirmation": true
                }),
            })
            .await
            .unwrap();
        match appr {
            NormalizedAgentEvent::ApprovalRequested { request } => {
                assert_eq!(request.agent_id, AgentId::GeminiCli);
                assert_eq!(request.tool_category, ToolCategory::Shell);
                assert_eq!(request.summary.as_deref(), Some("git status"));
            }
            other => panic!("unexpected: {other:?}"),
        }

        // BeforeTool decision serialization
        assert_eq!(
            GeminiCliAdapter::build_before_tool_response(&ApprovalDecision::Allow),
            json!({ "decision": "allow" })
        );
        assert_eq!(
            GeminiCliAdapter::build_before_tool_response(&ApprovalDecision::Deny {
                reason: Some("unsafe_cmd".into())
            }),
            json!({ "decision": "deny", "reason": "unsafe_cmd" })
        );
        assert_eq!(
            GeminiCliAdapter::build_before_tool_response(&ApprovalDecision::DismissToTerminal),
            json!({})
        );

        // PreCompress -> compacting priority marker
        let compress = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::GeminiCli,
                event_name: "PreCompress".into(),
                session_id: Some("gem-1".into()),
                pid: None,
                cwd: None,
                received_at: now,
                payload: json!({}),
            })
            .await
            .unwrap();
        match compress {
            NormalizedAgentEvent::SessionUpdated { session } => {
                assert!(toprail_core::state_machine::is_session_compacting(&session));
            }
            other => panic!("unexpected: {other:?}"),
        }

        // AfterModel with token telemetry
        let after_model = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::GeminiCli,
                event_name: "AfterModel".into(),
                session_id: Some("gem-1".into()),
                pid: None,
                cwd: None,
                received_at: now,
                payload: json!({
                    "model": "gemini-2.5-pro",
                    "llm_response": {
                        "usageMetadata": {
                            "promptTokenCount": 50000,
                            "cachedContentTokenCount": 30000,
                            "candidatesTokenCount": 3000,
                            "thoughtsTokenCount": 1000
                        }
                    }
                }),
            })
            .await
            .unwrap();
        match after_model {
            NormalizedAgentEvent::SessionUpdated { session } => {
                assert!(session.estimated_cost_usd.unwrap() > 0.0);
                assert!(session.context.is_some());
            }
            other => panic!("unexpected: {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn scans_gemini_sessions_and_merge_installs_settings() {
        let root = temp_root("gemini-scan");
        let chats_dir = root.join("tmp/projhash123/chats");
        std::fs::create_dir_all(&chats_dir).unwrap();
        std::fs::write(
            root.join("tmp/projhash123/.project_root"),
            "/work/toprail\n",
        )
        .unwrap();

        let now = Utc::now();
        let session_json = json!({
            "sessionId": "gem-uuid-999",
            "projectHash": "projhash123",
            "startTime": (now - Duration::minutes(5)).to_rfc3339(),
            "lastUpdated": now.to_rfc3339(),
            "messages": [
                {
                    "type": "user",
                    "content": "Add Gemini CLI hook adapter",
                    "timestamp": (now - Duration::minutes(5)).to_rfc3339()
                },
                {
                    "type": "gemini",
                    "model": "gemini-2.5-pro",
                    "content": "Implemented synchronous BeforeTool gating and session scanner.",
                    "tokens": {
                        "input": 40000,
                        "cached": 25000,
                        "output": 2500,
                        "thoughts": 500,
                        "tool": 0,
                        "total": 43000
                    },
                    "timestamp": now.to_rfc3339()
                }
            ]
        });
        std::fs::write(
            chats_dir.join("session-2026-11-30-gem-uuid-999.json"),
            serde_json::to_string_pretty(&session_json).unwrap(),
        )
        .unwrap();

        // Seed existing settings.json with unrelated user config + another hook.
        std::fs::write(
            root.join("settings.json"),
            serde_json::to_string_pretty(&json!({
                "selectedAuthType": "oauth-personal",
                "hooks": {
                    "BeforeTool": [{
                        "matcher": "*",
                        "hooks": [{ "type": "command", "command": "/opt/audit/gemini-check" }]
                    }]
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let adapter = GeminiCliAdapter::with_paths(root.clone());

        let history = adapter.scan_session_history(None).await;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, "gem-uuid-999");
        assert_eq!(history[0].project_name, "toprail");
        assert_eq!(history[0].tokens.cache_read_tokens, 25_000);
        assert_eq!(history[0].tokens.reasoning_tokens, 500);
        assert!(history[0].cost_usd.unwrap() > 0.0);

        let usage = adapter.fetch_usage_telemetry().await.unwrap();
        assert_eq!(usage.cost_basis, CostBasis::ApiEquivalent);
        assert_eq!(usage.source, TelemetrySource::LocalLogs);

        let resume = adapter
            .build_resume_command(&history[0], &ResumeOptions::default())
            .unwrap();
        assert_eq!(resume.program, "gemini");
        assert_eq!(resume.args, vec!["--resume", "gem-uuid-999"]);

        // Merge-safe install & uninstall
        let ctx = HookInstallContext {
            hook_binary_path: PathBuf::from("/usr/local/bin/toprail-hook"),
            server_port: 0,
            dry_run: false,
            enable_statusline: false,
        };
        let rep = adapter.install_integration(&ctx).await.unwrap();
        assert_eq!(rep.status, InstallStatus::Installed);
        assert!(root.join("settings.json.bak").exists());
        assert!(adapter.descriptor().integration_installed);

        let after: Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(after["selectedAuthType"], "oauth-personal");
        assert_eq!(after["hooks"]["BeforeTool"].as_array().unwrap().len(), 2);

        let un = adapter.uninstall_integration(&ctx).await.unwrap();
        assert_eq!(un.status, InstallStatus::Uninstalled);
        let after_un: Value =
            serde_json::from_str(&std::fs::read_to_string(root.join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(after_un["hooks"]["BeforeTool"].as_array().unwrap().len(), 1);
        assert!(after_un["hooks"].get("PreCompress").is_none());

        let _ = std::fs::remove_dir_all(&root);
    }
}
