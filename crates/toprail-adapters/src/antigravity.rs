use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Map, Value};
use toprail_core::{
    config_dir, ActiveTool, AgentAdapter, AgentCapabilities, AgentDescriptor, AgentId,
    AgentSession, AgentUsageSnapshot, ContextUsage, CoreError, CostBasis, HookInstallContext,
    InstallReport, InstallStatus, NormalizedAgentEvent, PricingTable, QuotaWindow, QuotaWindowKind,
    RawHookEvent, ResumeOptions, SessionHistoryEntry, SessionState, SpawnSpec, TelemetrySource,
    TokenTotals,
};

use crate::common::{
    base_session, clamp_chars, classify_error_code, classify_tool, extract_tool_target,
    file_mtime_utc, first_str, is_toprail_command, json_f64, json_u64, parse_timestamp,
    project_name_from_cwd, quote_cli_arg, read_json_object_or_empty, read_tail_lines,
    sanitize_summary, write_json_with_backup,
};

const TOPRAIL_AGY_HOOK_GROUP: &str = "toprail";

/// Parsed metrics & summary from a local Antigravity `transcript.jsonl` brain log.
#[derive(Debug, Clone, PartialEq)]
pub struct AntigravityTranscriptInfo {
    pub conversation_id: String,
    pub cwd: Option<String>,
    pub model: Option<String>,
    pub context: Option<ContextUsage>,
    pub total_tokens: TokenTotals,
    pub last_turn_tokens: Option<TokenTotals>,
    pub first_user_message: Option<String>,
    pub last_assistant_message: Option<String>,
    pub message_count: u32,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// First-class adapter for Antigravity (`~/.gemini/config/hooks.json` fail-open `"toprail"` group,
/// `agy` CLI `statusLine` bridge, and local `~/.gemini/antigravity/brain/<id>/.system_generated/logs/transcript.jsonl`).
///
/// Strict security invariant:
/// - ZERO Keychain access (`security` / `SecItemCopyMatching`)
/// - ZERO `state.vscdb` scraping
/// - ZERO hardcoded OAuth client IDs or client secrets
#[derive(Debug, Clone)]
pub struct AntigravityAdapter {
    gemini_dir: PathBuf,
    toprail_config_dir: PathBuf,
    legacy_statusline_dir: Option<PathBuf>,
    binary_override: Option<PathBuf>,
    pricing: PricingTable,
}

impl Default for AntigravityAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl AntigravityAdapter {
    pub fn new() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let gemini_dir = home.join(".gemini");
        let legacy_statusline_dir = Some(home.join(".claude-code-notch").join("agy-statusline"));
        let toprail_cfg = config_dir();
        let pricing = PricingTable::load_from_dir(&toprail_cfg, Utc::now());
        Self {
            gemini_dir,
            toprail_config_dir: toprail_cfg,
            legacy_statusline_dir,
            binary_override: None,
            pricing,
        }
    }

    /// Creates an adapter rooted at custom `.gemini` & toprail config directories (for tests).
    pub fn with_paths(gemini_dir: PathBuf, toprail_config_dir: PathBuf) -> Self {
        let pricing = PricingTable::load_from_dir(&toprail_config_dir, Utc::now());
        Self {
            gemini_dir,
            toprail_config_dir,
            legacy_statusline_dir: None,
            binary_override: None,
            pricing,
        }
    }

    pub fn with_legacy_statusline_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.legacy_statusline_dir = dir;
        self
    }

    pub fn with_binary_override(mut self, binary: Option<PathBuf>) -> Self {
        self.binary_override = binary;
        self
    }

    fn hooks_path(&self) -> PathBuf {
        self.gemini_dir.join("config").join("hooks.json")
    }

    fn cli_settings_path(&self) -> PathBuf {
        self.gemini_dir
            .join("antigravity-cli")
            .join("settings.json")
    }

    fn brain_dir(&self) -> PathBuf {
        self.gemini_dir.join("antigravity").join("brain")
    }

    fn statusline_cache_dir(&self) -> PathBuf {
        self.toprail_config_dir
            .join("statusline")
            .join("antigravity")
    }

    fn statusline_cache_file(&self) -> PathBuf {
        self.toprail_config_dir
            .join("statusline_cache")
            .join("antigravity.json")
    }

    fn statusline_backup_path(&self) -> PathBuf {
        self.toprail_config_dir
            .join("backups")
            .join("antigravity-statusline-original.json")
    }

    fn is_integration_installed(&self) -> bool {
        let Ok((_, root)) = read_json_object_or_empty(&self.hooks_path()) else {
            return false;
        };
        root.get(TOPRAIL_AGY_HOOK_GROUP)
            .and_then(Value::as_object)
            .is_some()
    }

    /// Prefers compact `transcript.jsonl` over larger `transcript_full.jsonl` in the same directory.
    pub fn preferred_transcript_path(path: &Path) -> PathBuf {
        if path.file_name().and_then(|n| n.to_str()) == Some("transcript_full.jsonl") {
            let compact = path.with_file_name("transcript.jsonl");
            if compact.is_file() {
                return compact;
            }
        }
        path.to_path_buf()
    }

    /// Parses official `agy` CLI `statusLine` stdin JSON into a usage snapshot and/or context event.
    pub fn parse_statusline_json(
        &self,
        value: &Value,
        now: DateTime<Utc>,
    ) -> (Option<AgentUsageSnapshot>, Option<NormalizedAgentEvent>) {
        let Some(obj) = value.as_object() else {
            return (None, None);
        };

        let model = obj
            .get("model")
            .and_then(|m| {
                m.as_str().or_else(|| {
                    m.as_object()
                        .and_then(|mo| first_str(mo, &["id", "name", "display_name"]))
                })
            })
            .map(str::to_string);

        let conversation_id = first_str(
            obj,
            &[
                "conversationId",
                "conversation_id",
                "session_id",
                "sessionId",
            ],
        )
        .map(str::to_string);

        let cost_usd = obj
            .get("cost")
            .and_then(Value::as_object)
            .and_then(|c| json_f64(c.get("total_cost_usd")))
            .or_else(|| json_f64(obj.get("total_cost_usd")));

        let mut windows = Vec::new();
        if let Some(rl) = obj.get("rate_limits").and_then(Value::as_object) {
            for (pool_key, bucket_val) in rl {
                let Some(bucket) = bucket_val.as_object() else {
                    continue;
                };
                if let Some(w) = parse_agy_quota_bucket(pool_key, bucket, now) {
                    windows.push(w);
                }
            }
        }
        // Official `agy` CLI `statusLine` emits a `"quota"` map with `gemini-5h`, `gemini-weekly`,
        // `3p-5h`, `3p-weekly` and `remaining_fraction` + `reset_time`.
        if windows.is_empty() {
            if let Some(quota) = obj.get("quota").and_then(Value::as_object) {
                for (pool_key, bucket_val) in quota {
                    let Some(bucket) = bucket_val.as_object() else {
                        continue;
                    };
                    if let Some(w) = parse_agy_quota_bucket(pool_key, bucket, now) {
                        windows.push(w);
                    }
                }
            }
        }
        // Keep deterministic pool order (5h before 7d, Gemini before Claude).
        windows.sort_by(|a, b| agy_window_sort_key(&a.id).cmp(&agy_window_sort_key(&b.id)));

        let mut tokens = TokenTotals::default();
        let mut context_event = None;
        if let Some(cw) = obj.get("context_window").and_then(Value::as_object) {
            let window_size = cw
                .get("context_window_size")
                .or_else(|| cw.get("limit"))
                .map(|v| json_u64(Some(v)))
                .filter(|&w| w > 0);
            let used_tokens = cw
                .get("used_tokens")
                .map(|v| json_u64(Some(v)))
                .filter(|&u| u > 0);
            let used_percent = json_f64(
                cw.get("used_percentage").or_else(|| cw.get("used_percent")),
            )
            .or_else(|| match (used_tokens, window_size) {
                (Some(u), Some(l)) if l > 0 => {
                    Some((u as f64 / l as f64 * 100.0).clamp(0.0, 100.0))
                }
                _ => None,
            });
            if let Some(u) = cw.get("current_usage").and_then(Value::as_object) {
                tokens = TokenTotals {
                    input_tokens: json_u64(u.get("input_tokens")),
                    output_tokens: json_u64(u.get("output_tokens")),
                    cache_read_tokens: json_u64(
                        u.get("cache_read_tokens")
                            .or_else(|| u.get("cache_read_input_tokens")),
                    ),
                    cache_write_tokens: json_u64(
                        u.get("cache_write_tokens")
                            .or_else(|| u.get("cache_creation_input_tokens")),
                    ),
                    reasoning_tokens: json_u64(u.get("reasoning_tokens")),
                };
            }
            if tokens.total_tokens() == 0 {
                tokens.input_tokens = json_u64(cw.get("total_input_tokens"));
                tokens.output_tokens = json_u64(cw.get("total_output_tokens"));
            }
            if let (Some(cid), Some(pct)) = (conversation_id, used_percent) {
                context_event = Some(NormalizedAgentEvent::ContextReported {
                    agent_id: AgentId::Antigravity,
                    session_id: cid,
                    context: ContextUsage {
                        used_tokens,
                        window_size,
                        used_percent: pct.clamp(0.0, 100.0),
                        model: model.clone(),
                    },
                    cost_usd,
                });
            }
        }

        let has_usage = !windows.is_empty() || cost_usd.is_some() || tokens.total_tokens() > 0;
        let snapshot = if has_usage {
            let cost_basis = if !windows.is_empty() {
                CostBasis::SubscriptionQuota
            } else if cost_usd.is_some() {
                CostBasis::ReportedByAgent
            } else {
                CostBasis::ApiEquivalent
            };
            Some(AgentUsageSnapshot {
                agent_id: AgentId::Antigravity,
                windows,
                tokens_today: tokens,
                cost_today_usd: cost_usd.or_else(|| {
                    model
                        .as_deref()
                        .and_then(|m| self.pricing.calculate_cost_usd(m, &tokens))
                }),
                cost_basis,
                plan_tier: obj
                    .get("plan_tier")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                active_model: model,
                source: TelemetrySource::Statusline,
                updated_at: now,
            })
        } else {
            None
        };

        (snapshot, context_event)
    }

    /// Parses local Antigravity `transcript.jsonl` lines into token/context/cost/history info.
    pub fn parse_transcript_lines(
        lines: &[String],
        conversation_id: &str,
        mtime: DateTime<Utc>,
    ) -> Option<AntigravityTranscriptInfo> {
        Self::parse_transcript_iter(lines.iter().map(String::as_str), conversation_id, mtime)
    }

    fn parse_transcript_stream(
        path: &Path,
        conversation_id: &str,
        mtime: DateTime<Utc>,
    ) -> Option<AntigravityTranscriptInfo> {
        let file = File::open(path).ok()?;
        let reader = BufReader::new(file);
        Self::parse_transcript_iter(reader.lines().map_while(Result::ok), conversation_id, mtime)
    }

    fn parse_transcript_iter<I, S>(
        lines: I,
        conversation_id: &str,
        mtime: DateTime<Utc>,
    ) -> Option<AntigravityTranscriptInfo>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut cwd: Option<String> = None;
        let mut latest_model: Option<String> = None;
        let mut total_tokens = TokenTotals::default();
        let mut last_turn_tokens: Option<TokenTotals> = None;
        let mut current_used: Option<u64> = None;
        let mut watermark: u64 = 0;
        let mut first_user: Option<String> = None;
        let mut last_assistant: Option<String> = None;
        let mut message_count: u32 = 0;
        let mut started_at: Option<DateTime<Utc>> = None;
        let mut updated_at: Option<DateTime<Utc>> = None;
        let mut saw_any = false;

        for raw in lines {
            let trimmed = raw.as_ref().trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            let Some(obj) = val.as_object() else {
                continue;
            };
            saw_any = true;

            if let Some(ts) = obj
                .get("timestamp")
                .or_else(|| obj.get("created_at"))
                .and_then(parse_timestamp)
            {
                if started_at.is_none() || Some(ts) < started_at {
                    started_at = Some(ts);
                }
                if updated_at.is_none() || Some(ts) > updated_at {
                    updated_at = Some(ts);
                }
            }

            if cwd.is_none() {
                cwd = first_str(obj, &["cwd", "workspace", "workspacePath"])
                    .or_else(|| {
                        obj.get("workspacePaths")
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                    })
                    .map(str::to_string);
            }

            if let Some(m) = first_str(obj, &["model", "modelName", "model_name"]) {
                latest_model = Some(m.to_string());
            }

            let entry_type = first_str(obj, &["type", "kind", "role"]).unwrap_or("");
            let lower_type = entry_type.to_ascii_lowercase();
            if lower_type.contains("user") {
                message_count = message_count.saturating_add(1);
                if first_user.is_none() {
                    if let Some(text) = extract_agy_text(obj) {
                        let clean = sanitize_summary(&text, 120);
                        if !clean.is_empty() {
                            first_user = Some(clean);
                        }
                    }
                }
            } else if lower_type.contains("planner")
                || lower_type.contains("assistant")
                || lower_type.contains("model")
            {
                message_count = message_count.saturating_add(1);
                if let Some(text) = extract_agy_text(obj) {
                    let clean = sanitize_summary(&text, 200);
                    if !clean.is_empty() {
                        last_assistant = Some(clean);
                    }
                }
            }

            // Token extraction (supports flat fields and nested `usage` / `tokenUsage`).
            let tok_obj = obj
                .get("usage")
                .or_else(|| obj.get("tokenUsage"))
                .and_then(Value::as_object)
                .unwrap_or(obj);

            let input = json_u64(
                tok_obj
                    .get("input_tokens")
                    .or_else(|| tok_obj.get("inputTokens")),
            );
            let cache_read = json_u64(
                tok_obj
                    .get("cache_read_tokens")
                    .or_else(|| tok_obj.get("cacheReadTokens")),
            );
            let cache_write = json_u64(
                tok_obj
                    .get("cache_write_tokens")
                    .or_else(|| tok_obj.get("cacheWriteTokens")),
            );
            let output = json_u64(
                tok_obj
                    .get("output_tokens")
                    .or_else(|| tok_obj.get("outputTokens")),
            );
            let reasoning = json_u64(
                tok_obj
                    .get("reasoning_tokens")
                    .or_else(|| tok_obj.get("thinkingTokens")),
            );

            let prompt_used = input.saturating_add(cache_read);
            if prompt_used > 0 || output > 0 {
                let turn = TokenTotals {
                    input_tokens: input,
                    output_tokens: output,
                    cache_read_tokens: cache_read,
                    cache_write_tokens: cache_write,
                    reasoning_tokens: reasoning,
                };
                total_tokens += turn;
                last_turn_tokens = Some(turn);
                if prompt_used > 0 {
                    let used_after_turn = prompt_used.saturating_add(output);
                    current_used = Some(used_after_turn);
                    watermark = watermark.max(used_after_turn);
                }
            }
        }

        if !saw_any {
            return None;
        }

        let context = current_used.map(|used| {
            let lower_model = latest_model.as_deref().unwrap_or("").to_ascii_lowercase();
            let limit: u64 = if lower_model.contains("gemini") {
                if watermark > 524_288 {
                    1_048_576
                } else {
                    524_288
                }
            } else if lower_model.contains("1m") || watermark > 200_000 {
                1_000_000
            } else {
                200_000
            };
            ContextUsage {
                used_tokens: Some(used),
                window_size: Some(limit),
                used_percent: ((used as f64 / limit as f64) * 100.0).clamp(0.0, 100.0),
                model: latest_model.clone(),
            }
        });

        Some(AntigravityTranscriptInfo {
            conversation_id: conversation_id.to_string(),
            cwd,
            model: latest_model,
            context,
            total_tokens,
            last_turn_tokens,
            first_user_message: first_user,
            last_assistant_message: last_assistant,
            message_count,
            started_at: started_at.unwrap_or(mtime),
            updated_at: updated_at.unwrap_or(mtime),
        })
    }

    /// Reads and parses a local brain `transcript.jsonl` (preferring compact over full).
    pub fn parse_transcript_file(
        path: &Path,
        conversation_id: &str,
    ) -> Option<AntigravityTranscriptInfo> {
        let preferred = Self::preferred_transcript_path(path);
        let mtime = file_mtime_utc(&preferred).unwrap_or_else(Utc::now);
        let max_bytes = if preferred != path {
            64 * 1024
        } else {
            256 * 1024
        };
        let lines = read_tail_lines(&preferred, max_bytes);
        if let Some(info) = Self::parse_transcript_lines(&lines, conversation_id, mtime) {
            return Some(info);
        }
        if preferred != path {
            let fallback_lines = read_tail_lines(path, 256 * 1024);
            return Self::parse_transcript_lines(&fallback_lines, conversation_id, mtime);
        }
        None
    }

    fn collect_brain_transcripts(&self) -> Vec<(String, PathBuf)> {
        let brain = self.brain_dir();
        if !brain.is_dir() {
            return Vec::new();
        }
        let mut results = Vec::new();
        let Ok(dirs) = std::fs::read_dir(&brain) else {
            return results;
        };
        for entry in dirs.flatten() {
            let conv_dir = entry.path();
            if !conv_dir.is_dir() {
                continue;
            }
            let Some(conv_id) = conv_dir.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let logs_dir = conv_dir.join(".system_generated").join("logs");
            let compact = logs_dir.join("transcript.jsonl");
            let full = logs_dir.join("transcript_full.jsonl");
            if compact.is_file() {
                results.push((conv_id.to_string(), compact));
            } else if full.is_file() {
                results.push((conv_id.to_string(), full));
            }
        }
        results
    }
}

#[async_trait]
impl AgentAdapter for AntigravityAdapter {
    fn id(&self) -> AgentId {
        AgentId::Antigravity
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary_path = self
            .binary_override
            .clone()
            .or_else(|| which::which("agy").ok())
            .map(|p| p.to_string_lossy().into_owned());
        let brain_exists = self.brain_dir().is_dir();
        let hooks_dir_exists = self.gemini_dir.join("config").is_dir();
        AgentDescriptor {
            id: self.id(),
            icon_key: "antigravity".into(),
            accent_token: "agent-antigravity".into(),
            capabilities: AgentCapabilities {
                live_status: true,
                tool_detail: true,
                bidirectional_approval: false,
                interactive_questions: false,
                context_window: true,
                prompt_cache_ttl: false,
                rate_limit_quota: true,
                token_cost_telemetry: true,
                session_history: true,
                session_resume: false,
                terminal_focus: true,
                subagent_tracking: true,
            },
            installed: binary_path.is_some() || brain_exists || hooks_dir_exists,
            integration_installed: self.is_integration_installed(),
            version: None,
            binary_path,
        }
    }

    async fn normalize_hook_event(&self, raw: RawHookEvent) -> Option<NormalizedAgentEvent> {
        let obj = raw.payload.as_object()?;
        let event_name = if raw.event_name.trim().is_empty() {
            first_str(obj, &["hookEventName", "hook_event_name", "event"])?
        } else {
            raw.event_name.trim()
        };

        if event_name.eq_ignore_ascii_case("StatusLine") {
            let (snap, ctx_evt) = self.parse_statusline_json(&raw.payload, raw.received_at);
            if let Some(snapshot) = snap {
                return Some(NormalizedAgentEvent::UsageReported { snapshot });
            }
            return ctx_evt;
        }

        let transcript_path =
            first_str(obj, &["transcriptPath", "transcript_path"]).map(str::to_string);

        let conversation_id = raw
            .session_id
            .clone()
            .or_else(|| {
                first_str(
                    obj,
                    &[
                        "conversationId",
                        "conversation_id",
                        "session_id",
                        "sessionId",
                    ],
                )
                .map(str::to_string)
            })
            .or_else(|| {
                transcript_path.as_deref().and_then(|tp| {
                    // `.../brain/<conv-id>/.system_generated/logs/transcript.jsonl` -> `<conv-id>`
                    let p = Path::new(tp);
                    p.ancestors()
                        .find(|a| {
                            a.parent()
                                .and_then(|d| d.file_name())
                                .and_then(|n| n.to_str())
                                == Some("brain")
                        })
                        .and_then(|a| a.file_name())
                        .and_then(|n| n.to_str())
                        .map(str::to_string)
                })
            })
            .unwrap_or_else(|| "default".to_string());

        let cwd = raw
            .cwd
            .clone()
            .or_else(|| {
                obj.get("toolCall")
                    .and_then(|tc| tc.get("args"))
                    .and_then(Value::as_object)
                    .and_then(|a| first_str(a, &["Cwd", "cwd"]))
                    .map(str::to_string)
            })
            .or_else(|| {
                obj.get("workspacePaths")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .or_else(|| first_str(obj, &["cwd"]).map(str::to_string));

        let err_text = obj.get("error").and_then(|e| match e {
            Value::Null | Value::Bool(false) => None,
            Value::String(s) if s.trim().is_empty() => None,
            Value::String(s) => Some(s.clone()),
            other => Some(other.to_string()),
        });

        let mut session = match event_name {
            "PreInvocation" => base_session(
                AgentId::Antigravity,
                conversation_id.clone(),
                SessionState::Thinking,
                cwd,
                raw.pid,
                raw.received_at,
            ),
            "PostToolUse" => {
                let tool_call = obj.get("toolCall").and_then(Value::as_object);
                let tool_name = tool_call
                    .and_then(|tc| first_str(tc, &["name", "toolName"]))
                    .or_else(|| first_str(obj, &["toolName", "tool_name"]))
                    .unwrap_or("tool");
                let tool_args = tool_call
                    .and_then(|tc| tc.get("args"))
                    .or_else(|| obj.get("toolInput"))
                    .or_else(|| obj.get("tool_input"))
                    .unwrap_or(&Value::Null);

                if let Some(err) = &err_text {
                    let mut s = base_session(
                        AgentId::Antigravity,
                        conversation_id.clone(),
                        SessionState::Error {
                            code: classify_error_code(err),
                        },
                        cwd,
                        raw.pid,
                        raw.received_at,
                    );
                    s.last_summary = Some(sanitize_summary(err, 160));
                    s
                } else {
                    let mut s = base_session(
                        AgentId::Antigravity,
                        conversation_id.clone(),
                        SessionState::RunningTool,
                        cwd,
                        raw.pid,
                        raw.received_at,
                    );
                    s.active_tool = Some(ActiveTool {
                        name: tool_name.to_string(),
                        category: classify_tool(tool_name),
                        target: extract_tool_target(tool_name, tool_args),
                        started_at: raw.received_at,
                    });
                    s
                }
            }
            "PostInvocation" => base_session(
                AgentId::Antigravity,
                conversation_id.clone(),
                SessionState::Idle,
                cwd,
                raw.pid,
                raw.received_at,
            ),
            "Stop" => {
                let term_reason = first_str(obj, &["terminationReason", "termination_reason"])
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let fully_idle = obj
                    .get("fullyIdle")
                    .or_else(|| obj.get("fully_idle"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true);

                let (state, summary) = if let Some(err) = &err_text {
                    (
                        SessionState::Error {
                            code: classify_error_code(err),
                        },
                        Some(sanitize_summary(err, 160)),
                    )
                } else if term_reason.contains("error") || term_reason.contains("fail") {
                    (
                        SessionState::Error {
                            code: classify_error_code(&term_reason),
                        },
                        Some(sanitize_summary(&term_reason, 160)),
                    )
                } else if !fully_idle {
                    (SessionState::RunningTool, None)
                } else {
                    (SessionState::WaitingUser, None)
                };

                let mut s = base_session(
                    AgentId::Antigravity,
                    conversation_id.clone(),
                    state,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                s.last_summary = summary;
                s
            }
            _ => return None,
        };

        if let Some(tp) = transcript_path {
            if let Some(info) = Self::parse_transcript_file(Path::new(&tp), &conversation_id) {
                session.context = info.context;
                if session.model.is_none() {
                    session.model = info.model.clone();
                }
                if session.cwd.is_none() {
                    session.cwd = info.cwd;
                    session.project_name = session.cwd.as_deref().and_then(project_name_from_cwd);
                }
                session.turn_tokens = info.last_turn_tokens;
                if let Some(m) = &info.model {
                    session.estimated_cost_usd =
                        self.pricing.calculate_cost_usd(m, &info.total_tokens);
                }
            }
            session.transcript_path = Some(tp);
        }

        Some(NormalizedAgentEvent::SessionUpdated { session })
    }

    async fn poll_passive_sessions(&self) -> Vec<AgentSession> {
        let now = Utc::now();
        let cutoff = now - Duration::minutes(30);
        let mut sessions = Vec::new();

        for (conv_id, path) in self.collect_brain_transcripts() {
            let Some(mtime) = file_mtime_utc(&path) else {
                continue;
            };
            if mtime < cutoff {
                continue;
            }
            let Some(info) = Self::parse_transcript_file(&path, &conv_id) else {
                continue;
            };
            if info.updated_at < cutoff {
                continue;
            }
            let mut s = base_session(
                AgentId::Antigravity,
                info.conversation_id,
                SessionState::WaitingUser,
                info.cwd,
                None,
                info.updated_at,
            );
            s.started_at = info.started_at;
            s.model = info.model.clone();
            s.context = info.context;
            s.turn_tokens = info.last_turn_tokens;
            s.last_summary = info.last_assistant_message.or(info.first_user_message);
            if let Some(m) = &info.model {
                s.estimated_cost_usd = self.pricing.calculate_cost_usd(m, &info.total_tokens);
            }
            s.transcript_path = Some(path.display().to_string());
            sessions.push(s);
        }

        sessions.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        sessions
    }

    async fn fetch_usage_telemetry(&self) -> Option<AgentUsageSnapshot> {
        let now = Utc::now();

        // 1. Check official `agy` CLI `statusLine` snapshots (Toprail's `statusline/antigravity/*.json`,
        //    `statusline_cache/antigravity.json`, AND read-only fallback `~/.claude-code-notch/agy-statusline/*.json`).
        //    Strictly zero Keychain or `state.vscdb` scraping!
        let mut candidate_files: Vec<(DateTime<Utc>, PathBuf)> = Vec::new();
        for dir in [
            Some(self.statusline_cache_dir()),
            self.legacy_statusline_dir.clone(),
        ]
        .into_iter()
        .flatten()
        {
            if dir.is_dir() {
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let path = entry.path();
                        if path.extension().and_then(|e| e.to_str()) == Some("json") {
                            let mtime = file_mtime_utc(&path).unwrap_or(now);
                            candidate_files.push((mtime, path));
                        }
                    }
                }
            }
        }
        let single_cache = self.statusline_cache_file();
        if single_cache.is_file() {
            let mtime = file_mtime_utc(&single_cache).unwrap_or(now);
            candidate_files.push((mtime, single_cache));
        }
        candidate_files.sort_by_key(|a| std::cmp::Reverse(a.0));

        let start_of_today = now
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .map(|naive| DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc))
            .unwrap_or(now - Duration::hours(24));

        // Prefer the newest file that actually contains fresh (non-expired) quota windows,
        // falling back to today's statusline metadata only if it is from today.
        let mut statusline_with_windows: Option<AgentUsageSnapshot> = None;
        let mut statusline_fallback: Option<AgentUsageSnapshot> = None;
        for (mtime, path) in candidate_files {
            let Ok(raw) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(val) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            if let (Some(mut snap), _) = self.parse_statusline_json(&val, mtime) {
                snap.prune_stale_windows(now);
                if !snap.windows.is_empty() {
                    if mtime < start_of_today {
                        snap.tokens_today = TokenTotals::default();
                        snap.cost_today_usd = None;
                    }
                    statusline_with_windows = Some(snap);
                    break;
                }
                if mtime >= start_of_today && statusline_fallback.is_none() {
                    statusline_fallback = Some(snap);
                }
            }
        }
        let statusline_snap = statusline_with_windows.or(statusline_fallback);

        // 2. Always aggregate today's local brain `transcript.jsonl` files so daily tokens & cost
        //    are accurate both as a fallback AND alongside statusLine quota rings.
        let entries = self.scan_session_history(Some(start_of_today)).await;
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

        if let Some(mut snap) = statusline_snap {
            if tokens_today.total_tokens() > snap.tokens_today.total_tokens() {
                snap.tokens_today = tokens_today;
            }
            if cost_today_usd > 0.0 && snap.cost_today_usd.unwrap_or(0.0) <= 0.0 {
                snap.cost_today_usd = Some(cost_today_usd);
            }
            if snap.active_model.is_none() {
                snap.active_model = active_model;
            }
            return Some(snap);
        }

        if tokens_today.total_tokens() == 0 && cost_today_usd <= 0.0 {
            return None;
        }

        Some(AgentUsageSnapshot {
            agent_id: AgentId::Antigravity,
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
        for (conv_id, path) in self.collect_brain_transcripts() {
            if let Some(cutoff) = since {
                if let Some(mtime) = file_mtime_utc(&path) {
                    if mtime < cutoff {
                        continue;
                    }
                }
            }
            let mtime = file_mtime_utc(&path).unwrap_or_else(Utc::now);
            let Some(info) = Self::parse_transcript_stream(&path, &conv_id, mtime) else {
                continue;
            };
            if since.is_some_and(|cutoff| info.updated_at < cutoff) {
                continue;
            }
            let cwd = info.cwd.unwrap_or_default();
            let project_name = project_name_from_cwd(&cwd).unwrap_or_else(|| "antigravity".into());
            let cost_usd = info
                .model
                .as_deref()
                .and_then(|m| self.pricing.calculate_cost_usd(m, &info.total_tokens));

            entries.push(SessionHistoryEntry {
                id: info.conversation_id.clone(),
                agent_id: AgentId::Antigravity,
                cwd,
                project_name,
                title: info
                    .first_user_message
                    .clone()
                    .unwrap_or_else(|| clamp_chars(&info.conversation_id, 36)),
                snippet: info.last_assistant_message.or(info.first_user_message),
                model: info.model,
                tokens: info.total_tokens,
                cost_usd,
                message_count: info.message_count.max(1),
                started_at: info.started_at,
                updated_at: info.updated_at,
                source_path: path.display().to_string(),
                resumable: false,
            });
        }
        entries.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        entries
    }

    fn build_resume_command(
        &self,
        _entry: &SessionHistoryEntry,
        _opts: &ResumeOptions,
    ) -> Option<SpawnSpec> {
        None
    }

    async fn install_integration(
        &self,
        ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError> {
        let installed = self.gemini_dir.exists()
            || self.binary_override.is_some()
            || which::which("agy").is_ok();
        if !installed {
            return Ok(InstallReport {
                agent_id: self.id(),
                status: InstallStatus::SkippedNotFound,
                changes: Vec::new(),
            });
        }

        let mut changes = Vec::new();
        let hook_bin = quote_cli_arg(&ctx.hook_binary_path.to_string_lossy());

        // 1. Merge named `"toprail"` group into `~/.gemini/config/hooks.json`
        //    preserving every other group (e.g., `"clawd"` or user-defined groups).
        let hooks_path = self.hooks_path();
        let (before_hooks, mut hooks_root) = read_json_object_or_empty(&hooks_path)?;
        let hooks_obj = hooks_root
            .as_object_mut()
            .ok_or_else(|| CoreError::InvalidConfig {
                detail: "antigravity_hooks_not_object".into(),
            })?;

        hooks_obj.insert(
            TOPRAIL_AGY_HOOK_GROUP.to_string(),
            json!({
                "PreInvocation": [
                    {
                        "type": "command",
                        "command": format!("{hook_bin} hook --agent antigravity --event PreInvocation"),
                        "timeout": 5
                    }
                ],
                "PostToolUse": [
                    {
                        "matcher": "*",
                        "hooks": [{
                            "type": "command",
                            "command": format!("{hook_bin} hook --agent antigravity --event PostToolUse"),
                            "timeout": 5
                        }]
                    }
                ],
                "PostInvocation": [
                    {
                        "type": "command",
                        "command": format!("{hook_bin} hook --agent antigravity --event PostInvocation"),
                        "timeout": 5
                    }
                ],
                "Stop": [
                    {
                        "type": "command",
                        "command": format!("{hook_bin} hook --agent antigravity --event Stop"),
                        "timeout": 5
                    }
                ]
            }),
        );

        if let Some(change) =
            write_json_with_backup(&hooks_path, &before_hooks, &hooks_root, ctx.dry_run)?
        {
            changes.push(change);
        }

        // 2. Optional `agy` CLI statusLine bridge (`~/.gemini/antigravity-cli/settings.json`),
        //    backing up & preserving any original statusLine command.
        let cli_settings_path = self.cli_settings_path();
        let should_bridge_cli = ctx.enable_statusline
            && (cli_settings_path.parent().is_some_and(Path::exists)
                || self.binary_override.is_some()
                || which::which("agy").is_ok());

        if should_bridge_cli {
            let (before_cli, mut cli_root) = read_json_object_or_empty(&cli_settings_path)?;
            let cli_obj = cli_root
                .as_object_mut()
                .ok_or_else(|| CoreError::InvalidConfig {
                    detail: "antigravity_cli_settings_not_object".into(),
                })?;

            let bridge_cmd = format!("{hook_bin} statusline --agent antigravity");
            let existing_cmd = cli_obj
                .get("statusLine")
                .and_then(|s| s.get("command"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if !is_toprail_command(existing_cmd) {
                if !ctx.dry_run {
                    let backup_path = self.statusline_backup_path();
                    if let Some(parent) = backup_path.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    let orig = cli_obj.get("statusLine").cloned().unwrap_or(Value::Null);
                    std::fs::write(&backup_path, serde_json::to_string_pretty(&orig)?)?;
                }
                let mut sl_obj = cli_obj
                    .get("statusLine")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                sl_obj.insert("type".to_string(), Value::String("command".to_string()));
                sl_obj.insert("command".to_string(), Value::String(bridge_cmd));
                cli_obj.insert("statusLine".to_string(), Value::Object(sl_obj));
            }

            if let Some(change) =
                write_json_with_backup(&cli_settings_path, &before_cli, &cli_root, ctx.dry_run)?
            {
                changes.push(change);
            }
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
        let mut changes = Vec::new();

        // 1. Remove ONLY the `"toprail"` group from `~/.gemini/config/hooks.json`.
        let hooks_path = self.hooks_path();
        if hooks_path.exists() {
            let (before_hooks, mut hooks_root) = read_json_object_or_empty(&hooks_path)?;
            if let Some(obj) = hooks_root.as_object_mut() {
                obj.remove(TOPRAIL_AGY_HOOK_GROUP);
            }
            if let Some(change) =
                write_json_with_backup(&hooks_path, &before_hooks, &hooks_root, ctx.dry_run)?
            {
                changes.push(change);
            }
        }

        // 2. Restore original `agy` CLI `statusLine` if currently bridged by Toprail.
        let cli_settings_path = self.cli_settings_path();
        if cli_settings_path.exists() {
            let (before_cli, mut cli_root) = read_json_object_or_empty(&cli_settings_path)?;
            if let Some(cli_obj) = cli_root.as_object_mut() {
                let is_bridged = cli_obj
                    .get("statusLine")
                    .and_then(|s| s.get("command"))
                    .and_then(Value::as_str)
                    .is_some_and(is_toprail_command);
                if is_bridged {
                    let backup_path = self.statusline_backup_path();
                    if backup_path.is_file() {
                        if let Ok(raw_orig) = std::fs::read_to_string(&backup_path) {
                            if let Ok(orig_val) = serde_json::from_str::<Value>(&raw_orig) {
                                if orig_val.is_null() {
                                    cli_obj.remove("statusLine");
                                } else {
                                    cli_obj.insert("statusLine".to_string(), orig_val);
                                }
                            } else {
                                cli_obj.remove("statusLine");
                            }
                        }
                        if !ctx.dry_run {
                            let _ = std::fs::remove_file(&backup_path);
                        }
                    } else {
                        cli_obj.remove("statusLine");
                    }
                }
            }
            if let Some(change) =
                write_json_with_backup(&cli_settings_path, &before_cli, &cli_root, ctx.dry_run)?
            {
                changes.push(change);
            }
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

fn parse_agy_quota_bucket(
    pool_key: &str,
    bucket: &Map<String, Value>,
    base_ts: DateTime<Utc>,
) -> Option<QuotaWindow> {
    let used = json_f64(
        bucket
            .get("used_percentage")
            .or_else(|| bucket.get("used_percent")),
    )
    .or_else(|| {
        json_f64(
            bucket
                .get("remaining_fraction")
                .or_else(|| bucket.get("remainingFraction")),
        )
        .map(|rem| ((1.0 - rem.clamp(0.0, 1.0)) * 100.0).clamp(0.0, 100.0))
    })
    .or_else(|| {
        json_f64(
            bucket
                .get("remaining_percentage")
                .or_else(|| bucket.get("remaining_percent")),
        )
        .map(|rem| (100.0 - rem.clamp(0.0, 100.0)).clamp(0.0, 100.0))
    })?;

    let lower = pool_key.trim().to_ascii_lowercase();
    let (id, kind) = match lower.as_str() {
        "five_hour" | "primary" => (
            "five_hour".to_string(),
            QuotaWindowKind::RollingHours { hours: 5 },
        ),
        "seven_day" | "secondary" => (
            "seven_day".to_string(),
            QuotaWindowKind::RollingDays { days: 7 },
        ),
        "gemini-5h" | "gemini_5h" => (
            "gemini_5h".to_string(),
            QuotaWindowKind::ModelPool {
                pool_key: "gemini_5h".to_string(),
            },
        ),
        "gemini-weekly" | "gemini_weekly" | "gemini-7d" | "gemini_7d" => (
            "gemini_7d".to_string(),
            QuotaWindowKind::ModelPool {
                pool_key: "gemini_7d".to_string(),
            },
        ),
        "3p-5h" | "3p_5h" | "claude-5h" | "claude_5h" => (
            "claude_5h".to_string(),
            QuotaWindowKind::ModelPool {
                pool_key: "claude_5h".to_string(),
            },
        ),
        "3p-weekly" | "3p_weekly" | "3p-7d" | "3p_7d" | "claude-weekly" | "claude_weekly"
        | "claude-7d" | "claude_7d" => (
            "claude_7d".to_string(),
            QuotaWindowKind::ModelPool {
                pool_key: "claude_7d".to_string(),
            },
        ),
        _ => (
            pool_key.to_string(),
            QuotaWindowKind::ModelPool {
                pool_key: pool_key.to_string(),
            },
        ),
    };

    let reset_in_secs = bucket.get("reset_in_seconds").and_then(Value::as_i64);
    let resets_at = if reset_in_secs.is_some_and(|s| s <= 0) {
        None
    } else {
        bucket
            .get("resets_at")
            .or_else(|| bucket.get("reset_at"))
            .or_else(|| bucket.get("reset_time"))
            .or_else(|| bucket.get("resetTime"))
            .and_then(parse_timestamp)
            .filter(|dt| dt.timestamp() > 0)
            .or_else(|| {
                reset_in_secs
                    .filter(|&s| s > 0)
                    .map(|s| base_ts + Duration::seconds(s))
            })
    };

    Some(QuotaWindow {
        id,
        kind,
        used_percent: used.clamp(0.0, 100.0),
        resets_at,
    })
}

fn agy_window_sort_key(id: &str) -> (u8, &str) {
    match id {
        "gemini_5h" | "five_hour" => (0, id),
        "gemini_7d" | "seven_day" => (1, id),
        "claude_5h" => (2, id),
        "claude_7d" => (3, id),
        _ => (4, id),
    }
}

fn extract_agy_text(obj: &Map<String, Value>) -> Option<String> {
    if let Some(s) = first_str(obj, &["text", "message", "summary", "response", "prompt"]) {
        return Some(s.to_string());
    }
    if let Some(content) = obj.get("content") {
        if let Some(s) = content.as_str() {
            if !s.trim().is_empty() {
                return Some(s.to_string());
            }
        } else if let Some(arr) = content.as_array() {
            let joined = arr
                .iter()
                .filter_map(|p| p.as_str().or_else(|| p.get("text").and_then(Value::as_str)))
                .collect::<Vec<_>>()
                .join(" ");
            if !joined.trim().is_empty() {
                return Some(joined);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use toprail_core::{AgentErrorCode, ToolCategory};

    fn temp_root(prefix: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "toprail-{prefix}-{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[tokio::test]
    async fn normalizes_antigravity_hooks_and_parses_local_brain_transcript() {
        let root = temp_root("agy-hooks");
        let gemini_dir = root.join(".gemini");
        let logs_dir = gemini_dir.join("antigravity/brain/conv-42/.system_generated/logs");
        std::fs::create_dir_all(&logs_dir).unwrap();

        let now = Utc::now();
        let ts = now.to_rfc3339();
        let compact_path = logs_dir.join("transcript.jsonl");
        let lines = [
            json!({
                "timestamp": ts,
                "type": "USER_INPUT",
                "cwd": "/work/toprail",
                "text": "Build cross-platform adapter registry"
            })
            .to_string(),
            json!({
                "timestamp": ts,
                "type": "PLANNER_RESPONSE",
                "model": "gemini-4-pro",
                "input_tokens": 100000,
                "cache_read_tokens": 150000,
                "output_tokens": 12000,
                "text": "Implemented all 5 first-class adapters."
            })
            .to_string(),
        ];
        std::fs::write(&compact_path, lines.join("\n") + "\n").unwrap();
        // Also create a transcript_full.jsonl to prove compact preference works.
        std::fs::write(logs_dir.join("transcript_full.jsonl"), "{}\n").unwrap();

        let adapter = AntigravityAdapter::with_paths(gemini_dir.clone(), root.join("cfg"));

        // PostToolUse hook normalization + transcript context enrichment
        let tool_evt = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::Antigravity,
                event_name: "PostToolUse".into(),
                session_id: None,
                pid: Some(5555),
                cwd: None,
                received_at: now,
                payload: json!({
                    "conversationId": "conv-42",
                    "transcriptPath": logs_dir.join("transcript_full.jsonl").to_string_lossy(),
                    "toolCall": {
                        "name": "run_command",
                        "args": { "CommandLine": "cargo test", "Cwd": "/work/toprail" }
                    }
                }),
            })
            .await
            .unwrap();
        match tool_evt {
            NormalizedAgentEvent::SessionUpdated { session } => {
                assert_eq!(session.id, "conv-42");
                assert_eq!(session.state, SessionState::RunningTool);
                assert_eq!(
                    session.active_tool.as_ref().unwrap().category,
                    ToolCategory::Shell
                );
                // Gemini 512K window: (100k + 150k + 12k) / 524,288 ≈ 49.97%
                let ctx = session.context.as_ref().unwrap();
                assert_eq!(ctx.window_size, Some(524_288));
                assert!((ctx.used_percent - 49.97).abs() < 0.2);
                assert!(session.estimated_cost_usd.unwrap() > 0.0);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // Stop with fullyIdle: false keeps session active (RunningTool)
        let bg = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::Antigravity,
                event_name: "Stop".into(),
                session_id: Some("conv-42".into()),
                pid: None,
                cwd: None,
                received_at: now,
                payload: json!({ "fullyIdle": false }),
            })
            .await
            .unwrap();
        assert!(matches!(
            bg,
            NormalizedAgentEvent::SessionUpdated { ref session }
                if session.state == SessionState::RunningTool
        ));

        // Stop with error terminationReason -> Error
        let stop_err = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::Antigravity,
                event_name: "Stop".into(),
                session_id: Some("conv-42".into()),
                pid: None,
                cwd: None,
                received_at: now,
                payload: json!({ "terminationReason": "RATE_LIMIT_ERROR" }),
            })
            .await
            .unwrap();
        assert!(matches!(
            stop_err,
            NormalizedAgentEvent::SessionUpdated { ref session }
                if session.state == SessionState::Error { code: AgentErrorCode::RateLimit }
        ));

        // Local brain history scan & telemetry (zero Keychain, zero vscdb!)
        let history = adapter.scan_session_history(None).await;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, "conv-42");
        assert_eq!(history[0].title, "Build cross-platform adapter registry");

        let usage = adapter.fetch_usage_telemetry().await.unwrap();
        assert_eq!(usage.source, TelemetrySource::LocalLogs);
        assert_eq!(usage.cost_basis, CostBasis::ApiEquivalent);
        assert!(usage.cost_today_usd.unwrap() > 0.0);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn merge_installs_and_uninstalls_named_toprail_group_and_agy_statusline() {
        let root = temp_root("agy-install");
        let gemini_dir = root.join(".gemini");
        std::fs::create_dir_all(gemini_dir.join("config")).unwrap();
        std::fs::create_dir_all(gemini_dir.join("antigravity-cli")).unwrap();

        // Seed existing hooks.json with another group ("clawd") that MUST be preserved.
        std::fs::write(
            gemini_dir.join("config/hooks.json"),
            serde_json::to_string_pretty(&json!({
                "clawd": { "PreInvocation": [{ "type": "command", "command": "/opt/clawd/hook" }] }
            }))
            .unwrap(),
        )
        .unwrap();

        // Seed existing agy CLI settings.json with original statusLine.
        std::fs::write(
            gemini_dir.join("antigravity-cli/settings.json"),
            serde_json::to_string_pretty(&json!({
                "statusLine": { "type": "command", "command": "my-agy-statusline" }
            }))
            .unwrap(),
        )
        .unwrap();

        let adapter = AntigravityAdapter::with_paths(gemini_dir.clone(), root.join("cfg"));
        let ctx = HookInstallContext {
            hook_binary_path: PathBuf::from("/usr/local/bin/toprail-hook"),
            server_port: 0,
            dry_run: false,
            enable_statusline: true,
        };

        let rep = adapter.install_integration(&ctx).await.unwrap();
        assert_eq!(rep.status, InstallStatus::Installed);
        assert_eq!(rep.changes.len(), 2);
        assert!(adapter.descriptor().integration_installed);

        let hooks_after: Value = serde_json::from_str(
            &std::fs::read_to_string(gemini_dir.join("config/hooks.json")).unwrap(),
        )
        .unwrap();
        assert!(hooks_after.get("clawd").is_some());
        assert!(hooks_after.get("toprail").is_some());

        let cli_after: Value = serde_json::from_str(
            &std::fs::read_to_string(gemini_dir.join("antigravity-cli/settings.json")).unwrap(),
        )
        .unwrap();
        assert!(cli_after["statusLine"]["command"]
            .as_str()
            .unwrap()
            .contains("toprail-hook statusline --agent antigravity"));

        // Clean uninstall removes ONLY "toprail" and restores original agy statusLine.
        let un = adapter.uninstall_integration(&ctx).await.unwrap();
        assert_eq!(un.status, InstallStatus::Uninstalled);
        let hooks_un: Value = serde_json::from_str(
            &std::fs::read_to_string(gemini_dir.join("config/hooks.json")).unwrap(),
        )
        .unwrap();
        assert!(hooks_un.get("clawd").is_some());
        assert!(hooks_un.get("toprail").is_none());

        let cli_un: Value = serde_json::from_str(
            &std::fs::read_to_string(gemini_dir.join("antigravity-cli/settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            cli_un["statusLine"]["command"].as_str(),
            Some("my-agy-statusline")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn parses_real_agy_statusline_quota_schema_and_merges_local_brain_cost() {
        let root = temp_root("agy-quota-real");
        let gemini_dir = root.join(".gemini");
        let cfg_dir = root.join("cfg");
        let logs_dir = gemini_dir.join("antigravity/brain/conv-neon/.system_generated/logs");
        let cache_dir = cfg_dir.join("statusline_cache");
        std::fs::create_dir_all(&logs_dir).unwrap();
        std::fs::create_dir_all(&cache_dir).unwrap();

        let now = Utc::now();
        let ts = now.to_rfc3339();
        let future_reset = (now + Duration::hours(4)).to_rfc3339();
        let weekly_reset = (now + Duration::days(3)).to_rfc3339();

        // Write a real-world `gemini-4-neon-high` brain transcript.
        std::fs::write(
            logs_dir.join("transcript.jsonl"),
            format!(
                "{}\n{}\n",
                json!({ "created_at": ts, "type": "USER_INPUT", "text": "Fix usage cost" }),
                json!({
                    "created_at": ts,
                    "type": "PLANNER_RESPONSE",
                    "model": "gemini-4-neon-high",
                    "input_tokens": 500_000,
                    "cache_read_tokens": 1_500_000,
                    "output_tokens": 25_000
                })
            ),
        )
        .unwrap();

        // Write a real `agy` CLI statusline JSON to `statusline_cache/antigravity.json`.
        std::fs::write(
            cache_dir.join("antigravity.json"),
            serde_json::to_string(&json!({
                "conversation_id": "conv-neon",
                "model": { "id": "Gemini 4 Neon (Medium)", "display_name": "Gemini 4 Neon (Medium)" },
                "plan_tier": "Google AI Pro",
                "quota": {
                    "3p-5h": { "remaining_fraction": 1.0, "reset_time": "1970-01-01T00:00:00Z", "reset_in_seconds": 0 },
                    "3p-weekly": { "remaining_fraction": 0.80, "reset_time": weekly_reset, "reset_in_seconds": 259200 },
                    "gemini-5h": { "remaining_fraction": 0.28, "reset_time": future_reset, "reset_in_seconds": 14400 },
                    "gemini-weekly": { "remaining_fraction": 0.78, "reset_time": weekly_reset, "reset_in_seconds": 259200 }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let adapter = AntigravityAdapter::with_paths(gemini_dir, cfg_dir);
        let usage = adapter.fetch_usage_telemetry().await.unwrap();
        assert_eq!(usage.source, TelemetrySource::Statusline);
        assert_eq!(usage.cost_basis, CostBasis::SubscriptionQuota);
        assert_eq!(usage.plan_tier.as_deref(), Some("Google AI Pro"));
        assert_eq!(usage.windows.len(), 4);
        assert_eq!(usage.windows[0].id, "gemini_5h");
        assert!((usage.windows[0].used_percent - 72.0).abs() < 0.01);
        assert_eq!(usage.windows[1].id, "gemini_7d");
        assert_eq!(usage.windows[2].id, "claude_5h");
        assert!(usage.windows[2].resets_at.is_none());
        assert_eq!(usage.windows[3].id, "claude_7d");
        // Merged daily local transcript tokens & non-zero API-equiv USD!
        assert_eq!(usage.tokens_today.total_tokens(), 2_025_000);
        assert!(usage.cost_today_usd.unwrap() > 1.0);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn reads_legacy_agy_statusline_dir_readonly_with_zero_keychain_scraping() {
        let root = temp_root("agy-legacy-sl");
        let gemini_dir = root.join(".gemini");
        let cfg_dir = root.join("toprail");
        let legacy_dir = root.join("legacy-agy-statusline");
        std::fs::create_dir_all(&gemini_dir).unwrap();
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::create_dir_all(&legacy_dir).unwrap();

        let weekly_reset = (Utc::now() + Duration::days(3)).to_rfc3339();
        let legacy_file = legacy_dir.join("92e7981e.json");
        std::fs::write(
            &legacy_file,
            serde_json::to_string(&json!({
                "conversation_id": "92e7981e",
                "plan_tier": "Google AI Pro",
                "quota": {
                    "gemini-5h": { "remaining_fraction": 0.35, "reset_in_seconds": 7200 },
                    "gemini-weekly": { "remaining_fraction": 0.82, "reset_time": weekly_reset, "reset_in_seconds": 259200 },
                    "3p-5h": { "remaining_fraction": 1.0, "reset_time": "1970-01-01T00:00:00Z", "reset_in_seconds": 0 },
                    "3p-weekly": { "remaining_fraction": 0.90, "reset_time": weekly_reset, "reset_in_seconds": 259200 }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let adapter = AntigravityAdapter::with_paths(gemini_dir, cfg_dir)
            .with_legacy_statusline_dir(Some(legacy_dir));
        let usage = adapter
            .fetch_usage_telemetry()
            .await
            .expect("should read legacy agy statusline quota windows");
        assert_eq!(usage.source, TelemetrySource::Statusline);
        assert_eq!(usage.cost_basis, CostBasis::SubscriptionQuota);
        assert_eq!(usage.windows.len(), 4);
        assert_eq!(usage.windows[0].id, "gemini_5h");
        assert!((usage.windows[0].used_percent - 65.0).abs() < 0.01);
        assert!(usage.windows[0].resets_at.is_some());
        assert!(legacy_file.is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn drops_expired_agy_statusline_windows_and_falls_back_to_today_local_brain() {
        let root = temp_root("agy-stale-sl");
        let gemini_dir = root.join(".gemini");
        let cfg_dir = root.join("toprail");
        let legacy_dir = root.join("legacy-agy-statusline");
        let logs_dir = gemini_dir.join("antigravity/brain/conv-today/.system_generated/logs");
        std::fs::create_dir_all(&logs_dir).unwrap();
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::create_dir_all(&legacy_dir).unwrap();

        let now = Utc::now();
        let ts = now.to_rfc3339();
        let expired_5h = (now - Duration::days(6)).to_rfc3339();
        let expired_7d = (now - Duration::hours(2)).to_rfc3339();

        // Stale legacy statusline file whose reset times have all elapsed.
        std::fs::write(
            legacy_dir.join("stale.json"),
            serde_json::to_string(&json!({
                "conversation_id": "stale",
                "plan_tier": "Google AI Pro",
                "quota": {
                    "gemini-5h": { "remaining_fraction": 0.28, "reset_time": expired_5h, "reset_in_seconds": 8005 },
                    "gemini-weekly": { "remaining_fraction": 0.78, "reset_time": expired_7d, "reset_in_seconds": 576805 },
                    "3p-5h": { "remaining_fraction": 1.0, "reset_time": "1970-01-01T00:00:00Z", "reset_in_seconds": 0 },
                    "3p-weekly": { "remaining_fraction": 0.80, "reset_time": expired_7d, "reset_in_seconds": 576923 }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        // Fresh today's Desktop brain transcript.
        std::fs::write(
            logs_dir.join("transcript.jsonl"),
            format!(
                "{}\n{}\n",
                json!({ "created_at": ts, "type": "USER_INPUT", "text": "Fix stale AGY quota" }),
                json!({
                    "created_at": ts,
                    "type": "PLANNER_RESPONSE",
                    "model": "gemini-4-neon-high",
                    "input_tokens": 200_000,
                    "cache_read_tokens": 600_000,
                    "output_tokens": 10_000
                })
            ),
        )
        .unwrap();

        let adapter = AntigravityAdapter::with_paths(gemini_dir, cfg_dir)
            .with_legacy_statusline_dir(Some(legacy_dir));
        let usage = adapter
            .fetch_usage_telemetry()
            .await
            .expect("should fall back to today's local brain telemetry");
        // Expired windows MUST be dropped — never fake 100% / resetting soon!
        assert!(usage.windows.is_empty());
        assert_eq!(usage.cost_basis, CostBasis::ApiEquivalent);
        assert_eq!(usage.tokens_today.total_tokens(), 810_000);
        assert!(usage.cost_today_usd.unwrap() > 0.0);

        let _ = std::fs::remove_dir_all(&root);
    }
}
