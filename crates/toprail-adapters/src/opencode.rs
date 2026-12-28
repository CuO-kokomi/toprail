use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use toprail_core::{
    config_dir, ActiveTool, AgentAdapter, AgentCapabilities, AgentDescriptor, AgentErrorCode,
    AgentId, AgentSession, AgentUsageSnapshot, ApprovalDecision, ApprovalRequest, CoreError,
    CostBasis, HookInstallContext, InstallChange, InstallReport, InstallStatus,
    NormalizedAgentEvent, PricingTable, PromptCacheWindow, QuestionAnswer, QuestionItem,
    QuestionOption, QuestionRequest, RawHookEvent, ResumeOptions, SessionHistoryEntry,
    SessionState, SpawnSpec, TelemetrySource, TokenTotals,
};

use crate::common::{
    base_session, clamp_chars, classify_error_code, classify_tool, epoch_to_utc,
    extract_tool_target, first_str, json_f64, json_u64, parse_timestamp, project_name_from_cwd,
    quote_cli_arg, sanitize_summary, unified_diff_preview, write_text_with_backup,
};

const TOPRAIL_OPENCODE_PLUGIN_NAME: &str = "toprail-bridge.ts";

/// Outbound REST request specification for answering OpenCode permissions and questions.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenCodeRestReply {
    pub method: &'static str,
    pub path: String,
    pub body: Value,
}

/// First-class adapter for OpenCode (native HTTP/SSE event stream, REST `/permission` & `/question`
/// reply builders, and strictly read-only `opencode.db` SQLite scanner across macOS/Win/Linux).
#[derive(Debug, Clone)]
pub struct OpenCodeAdapter {
    db_paths: Vec<PathBuf>,
    config_dir: PathBuf,
    binary_override: Option<PathBuf>,
    pricing: PricingTable,
}

impl Default for OpenCodeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl OpenCodeAdapter {
    pub fn new() -> Self {
        let db_paths = discover_opencode_db_paths();
        let oc_cfg = default_opencode_config_dir();
        let pricing = PricingTable::load_from_dir(&config_dir(), Utc::now());
        Self {
            db_paths,
            config_dir: oc_cfg,
            binary_override: None,
            pricing,
        }
    }

    /// Creates an adapter targeting explicit SQLite DB paths and OpenCode config dir (for tests).
    pub fn with_paths(db_paths: Vec<PathBuf>, config_dir: PathBuf) -> Self {
        Self {
            db_paths,
            config_dir,
            binary_override: None,
            pricing: PricingTable::with_builtin_defaults(),
        }
    }

    pub fn with_binary_override(mut self, binary: Option<PathBuf>) -> Self {
        self.binary_override = binary;
        self
    }

    fn resolve_opencode_binary(&self) -> Option<PathBuf> {
        if let Some(over) = &self.binary_override {
            return Some(over.clone());
        }
        if let Ok(found) = which::which("opencode") {
            return Some(found);
        }
        #[cfg(windows)]
        {
            for name in ["opencode.exe", "opencode.cmd"] {
                if let Ok(found) = which::which(name) {
                    return Some(found);
                }
            }
        }
        let mut candidates = Vec::new();
        if let Some(home) = dirs::home_dir() {
            candidates.push(home.join(".opencode/bin/opencode"));
            candidates.push(home.join(".local/bin/opencode"));
            #[cfg(windows)]
            {
                candidates.push(home.join(".opencode/bin/opencode.exe"));
                candidates.push(home.join(".local/bin/opencode.exe"));
                candidates.push(home.join(".local/bin/opencode.cmd"));
            }
        }
        #[cfg(windows)]
        {
            if let Ok(appdata) = std::env::var("APPDATA") {
                if !appdata.trim().is_empty() {
                    let npm = PathBuf::from(&appdata).join("npm");
                    candidates.push(npm.join("opencode.cmd"));
                    candidates.push(npm.join("opencode.exe"));
                }
            }
            if let Ok(local_appdata) = std::env::var("LOCALAPPDATA") {
                if !local_appdata.trim().is_empty() {
                    let base = PathBuf::from(&local_appdata);
                    candidates.push(base.join("opencode").join("opencode.exe"));
                    candidates.push(base.join("Programs").join("opencode").join("opencode.exe"));
                }
            }
        }
        candidates.into_iter().find(|p| p.is_file())
    }

    fn plugin_path(&self) -> PathBuf {
        self.config_dir
            .join("plugins")
            .join(TOPRAIL_OPENCODE_PLUGIN_NAME)
    }

    fn existing_db_paths(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for p in &self.db_paths {
            if p.is_file() && seen.insert(p.clone()) {
                out.push(p.clone());
            }
        }
        out
    }

    /// Normalizes a native OpenCode SSE event (`GET /global/event`) or TS plugin hook payload.
    ///
    /// Accepts either OpenCode's `{ "type": "...", "properties": { ... } }` envelope or flat
    /// property maps paired with `event_type`.
    pub fn normalize_sse_event(
        &self,
        event_type: &str,
        payload: &Value,
        now: DateTime<Utc>,
    ) -> Option<NormalizedAgentEvent> {
        let resolved_type = if !event_type.trim().is_empty() {
            event_type.trim()
        } else {
            payload.get("type").and_then(Value::as_str)?.trim()
        };

        let props = payload
            .get("properties")
            .and_then(Value::as_object)
            .or_else(|| payload.as_object())?;

        let session_obj = props
            .get("info")
            .or_else(|| props.get("session"))
            .and_then(Value::as_object);

        let session_id = first_str(props, &["sessionID", "sessionId", "session_id"])
            .or_else(|| session_obj.and_then(|s| first_str(s, &["id"])))
            .or_else(|| {
                props
                    .get("part")
                    .and_then(Value::as_object)
                    .and_then(|p| first_str(p, &["sessionID", "sessionId", "session_id"]))
            })
            .unwrap_or("default")
            .to_string();

        let cwd = first_str(props, &["directory", "cwd"])
            .or_else(|| session_obj.and_then(|s| first_str(s, &["directory", "cwd"])))
            .map(str::to_string);

        match resolved_type {
            "session.deleted" => Some(NormalizedAgentEvent::SessionEnded {
                agent_id: AgentId::OpenCode,
                session_id,
            }),
            "session.idle" => {
                let mut session = base_session(
                    AgentId::OpenCode,
                    session_id,
                    SessionState::WaitingUser,
                    cwd,
                    None,
                    now,
                );
                session.prompt_cache = Some(PromptCacheWindow::from_turn(
                    now,
                    PromptCacheWindow::DEFAULT_TTL_SECS,
                    None,
                ));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "session.created" | "session.updated" => {
                let status_str = props
                    .get("status")
                    .and_then(|s| s.as_str().or_else(|| s.get("type").and_then(Value::as_str)))
                    .unwrap_or("idle");
                let state = map_opencode_status(status_str);
                let mut session =
                    base_session(AgentId::OpenCode, session_id, state, cwd, None, now);
                if let Some(title) = session_obj.and_then(|s| first_str(s, &["title"])) {
                    session.last_summary = Some(sanitize_summary(title, 160));
                }
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "session.status" => {
                let status_str = props
                    .get("status")
                    .and_then(|s| s.as_str().or_else(|| s.get("type").and_then(Value::as_str)))
                    .unwrap_or("idle");
                let state = map_opencode_status(status_str);
                let session = base_session(AgentId::OpenCode, session_id, state, cwd, None, now);
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "session.error" => {
                let raw_err = props
                    .get("error")
                    .and_then(|e| {
                        e.as_str().or_else(|| {
                            e.as_object()
                                .and_then(|o| first_str(o, &["name", "code", "message"]))
                        })
                    })
                    .unwrap_or("unknown");
                let mut session = base_session(
                    AgentId::OpenCode,
                    session_id,
                    SessionState::Error {
                        code: classify_error_code(raw_err),
                    },
                    cwd,
                    None,
                    now,
                );
                session.last_summary = Some(sanitize_summary(raw_err, 160));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "tool.execute.before" => {
                let tool_name = first_str(props, &["tool", "tool_name", "name"]).unwrap_or("tool");
                let args = props
                    .get("args")
                    .or_else(|| props.get("input"))
                    .unwrap_or(&Value::Null);
                let mut session = base_session(
                    AgentId::OpenCode,
                    session_id,
                    SessionState::RunningTool,
                    cwd,
                    None,
                    now,
                );
                session.active_tool = Some(ActiveTool {
                    name: tool_name.to_string(),
                    category: classify_tool(tool_name),
                    target: extract_tool_target(tool_name, args),
                    started_at: now,
                });
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "tool.execute.after" => {
                let session = base_session(
                    AgentId::OpenCode,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    None,
                    now,
                );
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "message.part.updated" => {
                let part = props.get("part").and_then(Value::as_object)?;
                let part_type = first_str(part, &["type"]).unwrap_or("");
                if part_type != "tool" {
                    return None;
                }
                let tool_name = first_str(part, &["tool", "name"]).unwrap_or("tool");
                let state_obj = part.get("state").and_then(Value::as_object);
                let status = state_obj
                    .and_then(|s| first_str(s, &["status"]))
                    .unwrap_or("running");
                let input = state_obj
                    .and_then(|s| s.get("input"))
                    .unwrap_or(&Value::Null);

                let (session_state, active_tool) = match status {
                    "running" | "pending" => (
                        SessionState::RunningTool,
                        Some(ActiveTool {
                            name: tool_name.to_string(),
                            category: classify_tool(tool_name),
                            target: extract_tool_target(tool_name, input),
                            started_at: now,
                        }),
                    ),
                    "error" => (
                        SessionState::Error {
                            code: AgentErrorCode::ToolFailed,
                        },
                        None,
                    ),
                    _ => (SessionState::Thinking, None),
                };

                let mut session =
                    base_session(AgentId::OpenCode, session_id, session_state, cwd, None, now);
                session.active_tool = active_tool;
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "permission.asked" | "permission.updated" => {
                let request_id = first_str(props, &["id", "permissionID", "request_id"])
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("opencode-perm-{}", now.timestamp_millis()));
                let tool_name =
                    first_str(props, &["permission", "type", "tool", "title"]).unwrap_or("tool");
                let patterns = props
                    .get("patterns")
                    .or_else(|| props.get("metadata"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let summary = first_str(props, &["title", "pattern"])
                    .map(|s| sanitize_summary(s, 96))
                    .or_else(|| {
                        props
                            .get("patterns")
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                            .map(|s| sanitize_summary(s, 96))
                    })
                    .or_else(|| extract_tool_target(tool_name, &patterns));

                Some(NormalizedAgentEvent::ApprovalRequested {
                    request: ApprovalRequest {
                        request_id,
                        agent_id: AgentId::OpenCode,
                        session_id: Some(session_id),
                        tool_name: tool_name.to_string(),
                        tool_category: classify_tool(tool_name),
                        summary,
                        raw_args: props
                            .get("metadata")
                            .cloned()
                            .unwrap_or_else(|| Value::Object(props.clone())),
                        always_allow_rule: props.get("always").cloned(),
                        supports_always_allow: true,
                        created_at: now,
                    },
                })
            }
            "permission.replied" | "question.replied" | "question.rejected" => {
                let session = base_session(
                    AgentId::OpenCode,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    None,
                    now,
                );
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "question.asked" => {
                let request_id = first_str(props, &["id", "questionID", "request_id"])
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("opencode-q-{}", now.timestamp_millis()));
                let raw_questions = props.get("questions").and_then(Value::as_array)?;
                let mut questions = Vec::with_capacity(raw_questions.len());

                for q in raw_questions {
                    let Some(q_obj) = q.as_object() else {
                        continue;
                    };
                    let Some(prompt) = first_str(q_obj, &["question", "prompt"]) else {
                        continue;
                    };
                    let header = first_str(q_obj, &["header", "title"]).map(str::to_string);
                    let multi_select = q_obj
                        .get("multiple")
                        .or_else(|| q_obj.get("multiSelect"))
                        .or_else(|| q_obj.get("multi_select"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let options = q_obj
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|opt| {
                                    if let Some(s) = opt.as_str() {
                                        Some(QuestionOption {
                                            label: s.to_string(),
                                            description: None,
                                        })
                                    } else if let Some(o) = opt.as_object() {
                                        let label = first_str(o, &["label", "value"])?.to_string();
                                        let description =
                                            first_str(o, &["description"]).map(str::to_string);
                                        Some(QuestionOption { label, description })
                                    } else {
                                        None
                                    }
                                })
                                .collect()
                        })
                        .unwrap_or_default();

                    questions.push(QuestionItem {
                        question: prompt.to_string(),
                        header,
                        options,
                        multi_select,
                    });
                }

                if questions.is_empty() {
                    return None;
                }

                Some(NormalizedAgentEvent::QuestionRequested {
                    request: QuestionRequest {
                        request_id,
                        agent_id: AgentId::OpenCode,
                        session_id: Some(session_id),
                        questions,
                        raw_payload: payload.clone(),
                        created_at: now,
                    },
                })
            }
            _ => None,
        }
    }

    /// Builds an OpenCode REST reply (`POST /permission/{id}/reply`) from a normalized decision.
    ///
    /// Returns `None` for [`ApprovalDecision::DismissToTerminal`] so the user can respond in TUI.
    pub fn build_permission_reply(
        request_id: &str,
        decision: &ApprovalDecision,
    ) -> Option<OpenCodeRestReply> {
        let body = match decision {
            ApprovalDecision::Allow => json!({ "reply": "once" }),
            ApprovalDecision::AlwaysAllow => json!({ "reply": "always" }),
            ApprovalDecision::Deny { reason } => {
                if let Some(msg) = reason.as_deref().filter(|r| !r.trim().is_empty()) {
                    json!({ "reply": "reject", "message": msg })
                } else {
                    json!({ "reply": "reject" })
                }
            }
            ApprovalDecision::DismissToTerminal => return None,
        };
        Some(OpenCodeRestReply {
            method: "POST",
            path: format!("/permission/{request_id}/reply"),
            body,
        })
    }

    /// Builds an OpenCode REST question reply (`POST /question/{id}/reply`) matching
    /// OpenCode's positional `answers: string[][]` wire schema.
    pub fn build_question_reply(
        request_id: &str,
        answer: &QuestionAnswer,
        questions: &[QuestionItem],
    ) -> OpenCodeRestReply {
        let ordered_answers: Vec<Vec<String>> = questions
            .iter()
            .map(|q| answer.answers.get(&q.question).cloned().unwrap_or_default())
            .collect();
        OpenCodeRestReply {
            method: "POST",
            path: format!("/question/{request_id}/reply"),
            body: json!({ "answers": ordered_answers }),
        }
    }

    /// Builds an OpenCode REST question rejection (`POST /question/{id}/reject`).
    pub fn build_question_reject(request_id: &str) -> OpenCodeRestReply {
        OpenCodeRestReply {
            method: "POST",
            path: format!("/question/{request_id}/reject"),
            body: json!({}),
        }
    }

    /// Scans a single OpenCode SQLite database strictly read-only.
    fn scan_db(&self, db_path: &Path, since: Option<DateTime<Utc>>) -> Vec<SessionHistoryEntry> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let Ok(conn) = Connection::open_with_flags(db_path, flags) else {
            return Vec::new();
        };

        let tables = list_tables(&conn);
        let session_table = if tables.contains("session") {
            "session"
        } else if tables.contains("sessions") {
            "sessions"
        } else {
            return Vec::new();
        };

        let session_cols = list_columns(&conn, session_table);
        let cwd_col = if session_cols.contains("directory") {
            "directory"
        } else if session_cols.contains("cwd") {
            "cwd"
        } else {
            "''"
        };
        let title_col = if session_cols.contains("title") {
            "title"
        } else {
            "''"
        };
        let created_col = if session_cols.contains("time_created") {
            "time_created"
        } else if session_cols.contains("created_at") {
            "created_at"
        } else {
            "0"
        };
        let updated_col = if session_cols.contains("time_updated") {
            "time_updated"
        } else if session_cols.contains("updated_at") {
            "updated_at"
        } else {
            created_col
        };

        let sql = format!(
            "SELECT id, COALESCE({cwd_col}, ''), COALESCE({title_col}, ''), {created_col}, {updated_col} FROM {session_table}"
        );
        let Ok(mut stmt) = conn.prepare(&sql) else {
            return Vec::new();
        };

        // Pre-aggregate message metrics per session if `message` table exists.
        let msg_stats = read_opencode_message_stats(&conn, &tables, &self.pricing);

        let now = Utc::now();
        let rows = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let cwd: String = row.get(1)?;
                let title: String = row.get(2)?;
                let created_val: rusqlite::types::Value = row.get(3)?;
                let updated_val: rusqlite::types::Value = row.get(4)?;
                Ok((id, cwd, title, created_val, updated_val))
            })
            .ok();

        let Some(rows) = rows else {
            return Vec::new();
        };

        let mut results = Vec::new();
        for row in rows.flatten() {
            let (id, cwd, raw_title, created_val, updated_val) = row;
            let started_at = sql_value_to_utc(&created_val).unwrap_or(now);
            let updated_at = sql_value_to_utc(&updated_val).unwrap_or(started_at);

            if since.is_some_and(|cutoff| updated_at < cutoff) {
                continue;
            }

            let stats = msg_stats.get(&id);
            let tokens = stats.map(|s| s.tokens).unwrap_or_default();
            let model = stats.and_then(|s| s.model.clone());
            let cost_usd = stats.and_then(|s| {
                if s.reported_cost_usd > 0.0 {
                    Some(s.reported_cost_usd)
                } else {
                    s.model
                        .as_deref()
                        .and_then(|m| self.pricing.calculate_cost_usd(m, &s.tokens))
                }
            });
            let message_count = stats.map(|s| s.message_count).unwrap_or(0);
            let snippet = stats.and_then(|s| s.snippet.clone());

            let project_name = project_name_from_cwd(&cwd).unwrap_or_else(|| "unknown".to_string());
            let title = if raw_title.trim().is_empty() {
                snippet
                    .as_deref()
                    .map(|s| clamp_chars(s, 80))
                    .unwrap_or_else(|| clamp_chars(&id, 36))
            } else {
                sanitize_summary(&raw_title, 120)
            };

            results.push(SessionHistoryEntry {
                id,
                agent_id: AgentId::OpenCode,
                cwd,
                project_name,
                title,
                snippet,
                model,
                tokens,
                cost_usd,
                message_count,
                started_at,
                updated_at,
                source_path: db_path.display().to_string(),
                resumable: true,
            });
        }

        results
    }
}

#[async_trait]
impl AgentAdapter for OpenCodeAdapter {
    fn id(&self) -> AgentId {
        AgentId::OpenCode
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary_path = toprail_core::installation::detected_agent(
            &self.id(),
            self.binary_override.as_deref(),
            self.resolve_opencode_binary(),
        )
        .map(|p| p.to_string_lossy().into_owned());
        AgentDescriptor {
            id: self.id(),
            icon_key: "opencode".into(),
            accent_token: "agent-opencode".into(),
            capabilities: AgentCapabilities {
                live_status: true,
                tool_detail: true,
                bidirectional_approval: true,
                interactive_questions: true,
                context_window: true,
                prompt_cache_ttl: true,
                rate_limit_quota: false,
                token_cost_telemetry: true,
                session_history: true,
                session_resume: true,
                terminal_focus: true,
                subagent_tracking: true,
            },
            installed: binary_path.is_some(),
            integration_installed: self.plugin_path().is_file(),
            version: None,
            binary_path,
        }
    }

    async fn normalize_hook_event(&self, raw: RawHookEvent) -> Option<NormalizedAgentEvent> {
        let mut evt = self.normalize_sse_event(&raw.event_name, &raw.payload, raw.received_at)?;
        if let NormalizedAgentEvent::SessionUpdated { ref mut session } = evt {
            if session.pid.is_none() {
                session.pid = raw.pid;
            }
            if session.cwd.is_none() {
                session.cwd = raw.cwd.clone();
                session.project_name = session.cwd.as_deref().and_then(project_name_from_cwd);
            }
        }
        Some(evt)
    }

    async fn poll_passive_sessions(&self) -> Vec<AgentSession> {
        let cutoff = Utc::now() - Duration::minutes(30);
        let recent = self.scan_session_history(Some(cutoff)).await;
        recent
            .into_iter()
            .map(|e| {
                let cwd = if e.cwd.is_empty() { None } else { Some(e.cwd) };
                let mut s = base_session(
                    AgentId::OpenCode,
                    e.id,
                    SessionState::WaitingUser,
                    cwd,
                    None,
                    e.updated_at,
                );
                s.started_at = e.started_at;
                s.model = e.model;
                s.last_summary = e.snippet.or(Some(e.title));
                s.turn_tokens = Some(e.tokens);
                s.estimated_cost_usd = e.cost_usd;
                s.transcript_path = Some(e.source_path);
                s
            })
            .collect()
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
        let mut cost_today = 0.0;
        let mut active_model = None;
        for entry in &entries {
            tokens_today += entry.tokens;
            cost_today += entry.cost_usd.unwrap_or(0.0);
            if active_model.is_none() {
                active_model = entry.model.clone();
            }
        }

        if tokens_today.total_tokens() == 0 && cost_today <= 0.0 {
            return None;
        }

        Some(AgentUsageSnapshot {
            agent_id: AgentId::OpenCode,
            windows: Vec::new(),
            tokens_today,
            cost_today_usd: (cost_today > 0.0).then_some(cost_today),
            cost_basis: CostBasis::ApiEquivalent,
            plan_tier: None,
            active_model,
            source: TelemetrySource::LocalSqlite,
            updated_at: now,
        })
    }

    async fn scan_session_history(&self, since: Option<DateTime<Utc>>) -> Vec<SessionHistoryEntry> {
        let mut by_id: HashMap<String, SessionHistoryEntry> = HashMap::new();
        for db_path in self.existing_db_paths() {
            for entry in self.scan_db(&db_path, since) {
                let replace = by_id
                    .get(&entry.id)
                    .map_or(true, |prev| entry.updated_at >= prev.updated_at);
                if replace {
                    by_id.insert(entry.id.clone(), entry);
                }
            }
        }
        let mut all: Vec<SessionHistoryEntry> = by_id.into_values().collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        all
    }

    fn build_resume_command(
        &self,
        entry: &SessionHistoryEntry,
        opts: &ResumeOptions,
    ) -> Option<SpawnSpec> {
        let mut args = vec!["-s".into(), entry.id.clone()];
        args.extend(opts.extra_args.clone());
        Some(SpawnSpec {
            program: self
                .binary_override
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "opencode".into()),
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
        let installed = !self.existing_db_paths().is_empty()
            || self.config_dir.exists()
            || self.resolve_opencode_binary().is_some();
        if !installed {
            return Ok(InstallReport {
                agent_id: self.id(),
                status: InstallStatus::SkippedNotFound,
                changes: Vec::new(),
            });
        }

        let plugin_path = self.plugin_path();
        let hook_bin = quote_cli_arg(&ctx.hook_binary_path.to_string_lossy());
        let plugin_source = render_opencode_plugin(&hook_bin);

        let mut changes = Vec::new();
        if let Some(change) = write_text_with_backup(&plugin_path, &plugin_source, ctx.dry_run)? {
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
        let plugin_path = self.plugin_path();
        if !plugin_path.exists() {
            return Ok(InstallReport {
                agent_id: self.id(),
                status: InstallStatus::Uninstalled,
                changes: Vec::new(),
            });
        }

        let before = std::fs::read_to_string(&plugin_path).unwrap_or_default();
        let diff_preview = unified_diff_preview(&plugin_path, &before, "");
        if !ctx.dry_run {
            std::fs::remove_file(&plugin_path)?;
        }

        Ok(InstallReport {
            agent_id: self.id(),
            status: if ctx.dry_run {
                InstallStatus::PreviewOnly
            } else {
                InstallStatus::Uninstalled
            },
            changes: vec![InstallChange {
                file_path: plugin_path.display().to_string(),
                backup_path: None,
                diff_preview,
            }],
        })
    }
}

#[derive(Default)]
struct OpenCodeMessageStats {
    tokens: TokenTotals,
    reported_cost_usd: f64,
    model: Option<String>,
    message_count: u32,
    snippet: Option<String>,
}

fn read_opencode_message_stats(
    conn: &Connection,
    tables: &HashSet<String>,
    _pricing: &PricingTable,
) -> HashMap<String, OpenCodeMessageStats> {
    let mut map: HashMap<String, OpenCodeMessageStats> = HashMap::new();
    let msg_table = if tables.contains("message") {
        "message"
    } else if tables.contains("messages") {
        "messages"
    } else {
        return map;
    };

    let cols = list_columns(conn, msg_table);
    if !cols.contains("session_id") {
        return map;
    }

    // OpenCode stores message JSON in `data` (standard schema).
    if cols.contains("data") {
        let sql = format!("SELECT session_id, data FROM {msg_table}");
        if let Ok(mut stmt) = conn.prepare(&sql) {
            if let Ok(rows) = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            }) {
                for (session_id, data_json) in rows.flatten() {
                    let entry = map.entry(session_id).or_default();
                    entry.message_count = entry.message_count.saturating_add(1);

                    let Ok(val) = serde_json::from_str::<Value>(&data_json) else {
                        continue;
                    };
                    let Some(obj) = val.as_object() else {
                        continue;
                    };

                    if let Some(model_id) = first_str(obj, &["modelID", "model_id", "model"]) {
                        let provider = first_str(obj, &["providerID", "provider_id"]);
                        entry.model = Some(match provider {
                            Some(p) if !model_id.contains('/') => format!("{p}/{model_id}"),
                            _ => model_id.to_string(),
                        });
                    }
                    if let Some(cost) = json_f64(obj.get("cost")) {
                        if cost > 0.0 {
                            entry.reported_cost_usd += cost;
                        }
                    }
                    if let Some(toks) = obj.get("tokens").and_then(Value::as_object) {
                        let cache = toks.get("cache").and_then(Value::as_object);
                        entry.tokens += TokenTotals {
                            input_tokens: json_u64(toks.get("input")),
                            output_tokens: json_u64(toks.get("output")),
                            cache_read_tokens: cache
                                .map(|c| json_u64(c.get("read")))
                                .unwrap_or_else(|| json_u64(toks.get("cache_read"))),
                            cache_write_tokens: cache
                                .map(|c| json_u64(c.get("write")))
                                .unwrap_or_else(|| json_u64(toks.get("cache_write"))),
                            reasoning_tokens: json_u64(toks.get("reasoning")),
                        };
                    }
                    if let Some(summary) = obj.get("summary").and_then(|s| {
                        s.as_str()
                            .or_else(|| s.get("title").and_then(Value::as_str))
                    }) {
                        let clean = sanitize_summary(summary, 200);
                        if !clean.is_empty() {
                            entry.snippet = Some(clean);
                        }
                    }
                }
            }
        }
    }

    // Optional `part` table for richer text snippets when message `summary` wasn't populated.
    if tables.contains("part") {
        let part_cols = list_columns(conn, "part");
        if part_cols.contains("session_id") && part_cols.contains("data") {
            if let Ok(mut stmt) = conn.prepare("SELECT session_id, data FROM part") {
                if let Ok(rows) = stmt.query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                }) {
                    for (session_id, data_json) in rows.flatten() {
                        let Ok(val) = serde_json::from_str::<Value>(&data_json) else {
                            continue;
                        };
                        if val.get("type").and_then(Value::as_str) == Some("text") {
                            if let Some(text) = val.get("text").and_then(Value::as_str) {
                                let clean = sanitize_summary(text, 200);
                                if !clean.is_empty() {
                                    map.entry(session_id).or_default().snippet = Some(clean);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    map
}

fn map_opencode_status(raw: &str) -> SessionState {
    match raw.trim().to_ascii_lowercase().as_str() {
        "busy" | "thinking" | "running" => SessionState::Thinking,
        "retry" => SessionState::Error {
            code: AgentErrorCode::RateLimit,
        },
        "waiting" | "completed" => SessionState::WaitingUser,
        "error" | "failed" => SessionState::Error {
            code: AgentErrorCode::Unknown,
        },
        _ => SessionState::Idle,
    }
}

fn list_tables(conn: &Connection) -> HashSet<String> {
    let mut set = HashSet::new();
    if let Ok(mut stmt) = conn.prepare("SELECT name FROM sqlite_master WHERE type='table'") {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for name in rows.flatten() {
                set.insert(name);
            }
        }
    }
    set
}

fn list_columns(conn: &Connection, table: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    let sql = format!("PRAGMA table_info({table})");
    if let Ok(mut stmt) = conn.prepare(&sql) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(1)) {
            for name in rows.flatten() {
                set.insert(name);
            }
        }
    }
    set
}

fn sql_value_to_utc(val: &rusqlite::types::Value) -> Option<DateTime<Utc>> {
    match val {
        rusqlite::types::Value::Integer(n) => epoch_to_utc(*n as f64),
        rusqlite::types::Value::Real(f) => epoch_to_utc(*f),
        rusqlite::types::Value::Text(s) => parse_timestamp(&Value::String(s.clone())),
        _ => None,
    }
}

fn default_opencode_config_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("opencode");
        }
    }
    #[cfg(windows)]
    {
        if let Some(home) = dirs::home_dir() {
            let dot_cfg = home.join(".config").join("opencode");
            if dot_cfg.exists() {
                return dot_cfg;
            }
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                return PathBuf::from(appdata).join("opencode");
            }
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config")
        .join("opencode")
}

fn discover_opencode_db_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
        if !xdg_data.trim().is_empty() {
            paths.push(PathBuf::from(xdg_data).join("opencode").join("opencode.db"));
        }
    }
    if let Some(home) = dirs::home_dir() {
        let share = home.join(".local").join("share").join("opencode");
        paths.push(share.join("opencode.db"));
        if let Ok(entries) = std::fs::read_dir(share.join("project")) {
            for entry in entries.flatten() {
                let candidate = entry.path().join("data.db");
                if candidate.is_file() {
                    paths.push(candidate);
                }
            }
        }
    }
    if let Some(local_data) = dirs::data_local_dir() {
        let oc_dir = local_data.join("opencode");
        paths.push(oc_dir.join("opencode.db"));
        if let Ok(entries) = std::fs::read_dir(oc_dir.join("project")) {
            for entry in entries.flatten() {
                let candidate = entry.path().join("data.db");
                if candidate.is_file() {
                    paths.push(candidate);
                }
            }
        }
    }
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                let oc_dir = PathBuf::from(appdata).join("opencode");
                paths.push(oc_dir.join("opencode.db"));
                if let Ok(entries) = std::fs::read_dir(oc_dir.join("project")) {
                    for entry in entries.flatten() {
                        let candidate = entry.path().join("data.db");
                        if candidate.is_file() {
                            paths.push(candidate);
                        }
                    }
                }
            }
        }
    }
    paths
}

fn render_opencode_plugin(hook_bin: &str) -> String {
    format!(
        r#"// Managed by Toprail (fail-open OpenCode bridge plugin)
import {{ spawn }} from "node:child_process";

const HOOK_BIN = {hook_bin_json};

function forward(event: string, payload: unknown): void {{
  try {{
    const child = spawn(HOOK_BIN, ["hook", "--agent", "opencode", "--event", event], {{
      stdio: ["pipe", "ignore", "ignore"],
      windowsHide: true,
    }});
    child.on("error", () => {{}});
    child.stdin.write(JSON.stringify(payload ?? {{}}));
    child.stdin.end();
  }} catch {{
    // Fail-open: never disrupt OpenCode.
  }}
}}

export const ToprailBridgePlugin = async () => ({{
  event: async ({{ event }}: {{ event: {{ type?: string; properties?: unknown }} }}) => {{
    if (event?.type) {{
      forward(event.type, event);
    }}
  }},
  "tool.execute.before": async (input: unknown) => {{
    forward("tool.execute.before", input);
  }},
  "tool.execute.after": async (input: unknown) => {{
    forward("tool.execute.after", input);
  }},
}});
"#,
        hook_bin_json = serde_json::to_string(hook_bin.trim_matches('"'))
            .unwrap_or_else(|_| "\"toprail-hook\"".into())
    )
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

    #[test]
    fn normalizes_sse_events_and_builds_rest_replies() {
        let adapter = OpenCodeAdapter::with_paths(Vec::new(), PathBuf::from("/tmp/oc-none"));
        let now = Utc::now();

        // permission.asked
        let perm = adapter
            .normalize_sse_event(
                "permission.asked",
                &json!({
                    "type": "permission.asked",
                    "properties": {
                        "id": "per_123",
                        "sessionID": "ses_1",
                        "permission": "bash",
                        "patterns": ["cargo clippy --workspace"],
                        "always": ["cargo clippy *"]
                    }
                }),
                now,
            )
            .unwrap();
        match perm {
            NormalizedAgentEvent::ApprovalRequested { request } => {
                assert_eq!(request.request_id, "per_123");
                assert_eq!(request.tool_category, ToolCategory::Shell);
                assert_eq!(request.summary.as_deref(), Some("cargo clippy --workspace"));
            }
            other => panic!("unexpected: {other:?}"),
        }

        // REST permission reply payloads
        let allow_reply =
            OpenCodeAdapter::build_permission_reply("per_123", &ApprovalDecision::Allow).unwrap();
        assert_eq!(allow_reply.path, "/permission/per_123/reply");
        assert_eq!(allow_reply.body, json!({ "reply": "once" }));

        let always_reply =
            OpenCodeAdapter::build_permission_reply("per_123", &ApprovalDecision::AlwaysAllow)
                .unwrap();
        assert_eq!(always_reply.body, json!({ "reply": "always" }));

        let deny_reply = OpenCodeAdapter::build_permission_reply(
            "per_123",
            &ApprovalDecision::Deny {
                reason: Some("blocked_by_policy".into()),
            },
        )
        .unwrap();
        assert_eq!(
            deny_reply.body,
            json!({ "reply": "reject", "message": "blocked_by_policy" })
        );
        assert!(OpenCodeAdapter::build_permission_reply(
            "per_123",
            &ApprovalDecision::DismissToTerminal
        )
        .is_none());

        // question.asked + ordered REST answer builder
        let q_evt = adapter
            .normalize_sse_event(
                "question.asked",
                &json!({
                    "type": "question.asked",
                    "properties": {
                        "id": "que_77",
                        "sessionID": "ses_1",
                        "questions": [{
                            "question": "Select target platforms",
                            "header": "Targets",
                            "multiple": true,
                            "options": [
                                { "label": "macOS" },
                                { "label": "Windows" },
                                { "label": "Linux" }
                            ]
                        }]
                    }
                }),
                now,
            )
            .unwrap();
        let questions = match q_evt {
            NormalizedAgentEvent::QuestionRequested { request } => {
                assert_eq!(request.request_id, "que_77");
                assert!(request.questions[0].multi_select);
                request.questions
            }
            other => panic!("unexpected: {other:?}"),
        };

        let mut ans_map = HashMap::new();
        ans_map.insert(
            "Select target platforms".to_string(),
            vec!["macOS".to_string(), "Linux".to_string()],
        );
        let q_reply = OpenCodeAdapter::build_question_reply(
            "que_77",
            &QuestionAnswer {
                request_id: "que_77".into(),
                answers: ans_map,
            },
            &questions,
        );
        assert_eq!(q_reply.path, "/question/que_77/reply");
        assert_eq!(q_reply.body, json!({ "answers": [["macOS", "Linux"]] }));

        // message.part.updated (tool running) + session.idle
        let tool_evt = adapter
            .normalize_sse_event(
                "message.part.updated",
                &json!({
                    "properties": {
                        "part": {
                            "type": "tool",
                            "sessionID": "ses_1",
                            "tool": "edit",
                            "state": { "status": "running", "input": { "filePath": "/repo/src/lib.rs" } }
                        }
                    }
                }),
                now,
            )
            .unwrap();
        assert!(matches!(
            tool_evt,
            NormalizedAgentEvent::SessionUpdated { ref session }
                if session.state == SessionState::RunningTool
                    && session.active_tool.as_ref().unwrap().target.as_deref() == Some("lib.rs")
        ));

        let idle_evt = adapter
            .normalize_sse_event("session.idle", &json!({ "sessionID": "ses_1" }), now)
            .unwrap();
        assert!(matches!(
            idle_evt,
            NormalizedAgentEvent::SessionUpdated { ref session }
                if session.state == SessionState::WaitingUser
        ));
    }

    #[tokio::test]
    async fn scans_readonly_opencode_sqlite_and_installs_plugin() {
        let root = temp_root("opencode-db");
        let db_path = root.join("opencode.db");
        let cfg_dir = root.join("config");
        std::fs::create_dir_all(&cfg_dir).unwrap();

        let now_ms = Utc::now().timestamp_millis();
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "
                CREATE TABLE session (
                    id TEXT PRIMARY KEY,
                    directory TEXT,
                    title TEXT,
                    time_created INTEGER,
                    time_updated INTEGER
                );
                CREATE TABLE message (
                    id TEXT PRIMARY KEY,
                    session_id TEXT,
                    data TEXT
                );
                CREATE TABLE part (
                    id TEXT PRIMARY KEY,
                    session_id TEXT,
                    data TEXT
                );
                ",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO session VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    "ses_abc123",
                    "/work/toprail",
                    "Wire OpenCode SSE observer",
                    now_ms - 60_000,
                    now_ms
                ],
            )
            .unwrap();
            let msg_data = json!({
                "role": "assistant",
                "providerID": "anthropic",
                "modelID": "claude-sonnet-4-6",
                "cost": 0.0,
                "tokens": {
                    "input": 20000,
                    "output": 4000,
                    "reasoning": 0,
                    "cache": { "read": 50000, "write": 5000 }
                }
            })
            .to_string();
            conn.execute(
                "INSERT INTO message VALUES ('msg_1', 'ses_abc123', ?1)",
                rusqlite::params![msg_data],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO part VALUES ('prt_1', 'ses_abc123', ?1)",
                rusqlite::params![
                    json!({ "type": "text", "text": "Connected SSE and REST reply handlers." })
                        .to_string()
                ],
            )
            .unwrap();
        }

        let adapter = OpenCodeAdapter::with_paths(vec![db_path.clone()], cfg_dir.clone());

        let history = adapter.scan_session_history(None).await;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, "ses_abc123");
        assert_eq!(history[0].tokens.cache_read_tokens, 50_000);
        // Cost computed via PricingTable (API-equivalent) because stored cost was 0.0.
        assert!(history[0].cost_usd.unwrap() > 0.0);
        assert_eq!(
            history[0].snippet.as_deref(),
            Some("Connected SSE and REST reply handlers.")
        );

        let usage = adapter.fetch_usage_telemetry().await.unwrap();
        assert_eq!(usage.cost_basis, CostBasis::ApiEquivalent);
        assert_eq!(usage.source, TelemetrySource::LocalSqlite);
        assert!(usage.cost_today_usd.unwrap() > 0.0);

        let resume = adapter
            .build_resume_command(&history[0], &ResumeOptions::default())
            .unwrap();
        assert_eq!(resume.program, "opencode");
        assert_eq!(resume.args, vec!["-s", "ses_abc123"]);

        // Install & uninstall plugin bridge
        let ctx = HookInstallContext {
            hook_binary_path: PathBuf::from("/usr/local/bin/toprail-hook"),
            server_port: 0,
            dry_run: false,
            enable_statusline: false,
        };
        let rep = adapter.install_integration(&ctx).await.unwrap();
        assert_eq!(rep.status, InstallStatus::Installed);
        assert!(adapter.descriptor().integration_installed);
        let plugin_src =
            std::fs::read_to_string(cfg_dir.join("plugins/toprail-bridge.ts")).unwrap();
        assert!(plugin_src.contains("windowsHide: true"));

        let un = adapter.uninstall_integration(&ctx).await.unwrap();
        assert_eq!(un.status, InstallStatus::Uninstalled);
        assert!(!adapter.descriptor().integration_installed);

        let _ = std::fs::remove_dir_all(&root);
    }
}
