use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use async_trait::async_trait;
use chrono::{
    DateTime, Datelike, Duration, FixedOffset, Local, NaiveDate, NaiveTime, TimeZone, Utc,
};
use serde_json::{json, Map, Value};
use toprail_core::{
    config_dir, load_saved_statusline_entry, remove_saved_statusline_entry, store_saved_statusline,
    ActiveTool, AgentAdapter, AgentCapabilities, AgentDescriptor, AgentErrorCode, AgentId,
    AgentSession, AgentUsageSnapshot, ApprovalRequest, ContextUsage, CoreError, CostBasis,
    HookInstallContext, InstallReport, InstallStatus, NormalizedAgentEvent, PricingTable,
    PromptCacheWindow, QuestionItem, QuestionOption, QuestionRequest, QuotaWindow, QuotaWindowKind,
    RawHookEvent, ResumeOptions, SessionHistoryEntry, SessionState, SpawnSpec, SubagentInfo,
    TelemetrySource, TokenTotals,
};

use crate::common::{
    base_session, clamp_chars, classify_error_code, classify_tool, collect_files_recursive,
    compacting_tool, extract_tool_target, file_mtime_utc, first_str, is_stale_passive_error,
    is_toprail_command, json_f64, json_u64, parse_timestamp, project_name_from_cwd, quote_cli_arg,
    read_json_object_or_empty, read_tail_lines, sanitize_summary, strip_xml_tags,
    write_json_with_backup,
};

const CLAUDE_HOOK_EVENTS: &[(&str, bool)] = &[
    ("SessionStart", false),
    ("UserPromptSubmit", false),
    ("PreToolUse", false),
    ("PostToolUse", false),
    ("PostToolUseFailure", false),
    ("PermissionRequest", true),
    ("Notification", false),
    ("PreCompact", false),
    ("PostCompact", false),
    ("SubagentStart", false),
    ("SubagentStop", false),
    ("StopFailure", false),
    ("Stop", false),
    ("SessionEnd", false),
];

/// Summary extracted from the tail of a Claude Code JSONL transcript.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClaudeTranscriptTail {
    pub api_error: Option<AgentErrorCode>,
    pub api_error_message: Option<String>,
    pub last_assistant_text: Option<String>,
    pub active_tool: Option<ActiveTool>,
    pub inferred_state: Option<SessionState>,
    pub context: Option<ContextUsage>,
    pub model: Option<String>,
    pub cwd: Option<String>,
    pub git_branch: Option<String>,
    pub interrupted_by_user: bool,
    pub last_turn_tokens: Option<TokenTotals>,
    pub last_timestamp: Option<DateTime<Utc>>,
}

/// First-class adapter for Claude Code (`~/.claude/settings.json`, `statusLine`, JSONL transcripts).
///
/// Security invariant: zero Keychain reads and zero OAuth credential scraping. Quota & usage
/// telemetry comes exclusively from Claude Code's official `statusLine` stdin JSON bridge and
/// local JSONL transcripts.
#[derive(Debug, Clone)]
pub struct ClaudeCodeAdapter {
    claude_dir: PathBuf,
    toprail_config_dir: PathBuf,
    legacy_statusline_dir: Option<PathBuf>,
    binary_override: Option<PathBuf>,
    pricing: PricingTable,
}

impl Default for ClaudeCodeAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl ClaudeCodeAdapter {
    pub fn new() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let claude_dir = home.join(".claude");
        let legacy_statusline_dir = Some(home.join(".claude-code-notch").join("statusline"));
        let toprail_cfg = config_dir();
        let pricing = PricingTable::load_from_dir(&toprail_cfg, Utc::now());
        Self {
            claude_dir,
            toprail_config_dir: toprail_cfg,
            legacy_statusline_dir,
            binary_override: None,
            pricing,
        }
    }

    /// Creates an adapter rooted at custom directories (ideal for isolated tests).
    pub fn with_paths(claude_dir: PathBuf, toprail_config_dir: PathBuf) -> Self {
        let pricing = PricingTable::load_from_dir(&toprail_config_dir, Utc::now());
        Self {
            claude_dir,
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

    fn settings_path(&self) -> PathBuf {
        self.claude_dir.join("settings.json")
    }

    fn projects_dir(&self) -> PathBuf {
        self.claude_dir.join("projects")
    }

    fn statusline_cache_dir(&self) -> PathBuf {
        self.toprail_config_dir
            .join("statusline")
            .join("claude_code")
    }

    fn statusline_cache_file(&self) -> PathBuf {
        self.toprail_config_dir
            .join("statusline_cache")
            .join("claude_code.json")
    }

    fn is_integration_installed(&self) -> bool {
        let Ok((_, root)) = read_json_object_or_empty(&self.settings_path()) else {
            return false;
        };
        let has_hook = root
            .get("hooks")
            .and_then(Value::as_object)
            .is_some_and(|hooks| {
                hooks.values().any(|arr| {
                    arr.as_array()
                        .is_some_and(|groups| groups.iter().any(group_contains_toprail))
                })
            });
        has_hook
    }

    /// Parses Claude Code's official `statusLine` stdin JSON payload into both a quota/usage
    /// snapshot (`rate_limits.five_hour/seven_day`, `cost.total_cost_usd`) and an optional
    /// per-session [`NormalizedAgentEvent::ContextReported`].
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
                        .and_then(|mo| first_str(mo, &["id", "display_name"]))
                })
            })
            .map(str::to_string);

        let session_id = first_str(obj, &["session_id", "sessionId"]).map(str::to_string);

        let cost_usd = obj
            .get("cost")
            .and_then(Value::as_object)
            .and_then(|c| json_f64(c.get("total_cost_usd")));

        // Parse official 5h and 7d rolling rate-limit windows.
        let mut windows = Vec::new();
        if let Some(rl) = obj.get("rate_limits").and_then(Value::as_object) {
            if let Some(five) = rl.get("five_hour").and_then(Value::as_object) {
                if let Some(used) = json_f64(
                    five.get("used_percentage")
                        .or_else(|| five.get("used_percent")),
                ) {
                    windows.push(QuotaWindow {
                        id: "five_hour".to_string(),
                        kind: QuotaWindowKind::RollingHours { hours: 5 },
                        used_percent: used.clamp(0.0, 100.0),
                        resets_at: five.get("resets_at").and_then(parse_timestamp),
                    });
                }
            }
            if let Some(seven) = rl.get("seven_day").and_then(Value::as_object) {
                if let Some(used) = json_f64(
                    seven
                        .get("used_percentage")
                        .or_else(|| seven.get("used_percent")),
                ) {
                    windows.push(QuotaWindow {
                        id: "seven_day".to_string(),
                        kind: QuotaWindowKind::RollingDays { days: 7 },
                        used_percent: used.clamp(0.0, 100.0),
                        resets_at: seven.get("resets_at").and_then(parse_timestamp),
                    });
                }
            }
        }

        // Parse context window utilization & token counters.
        let mut tokens = TokenTotals::default();
        let mut context_event = None;
        if let Some(cw) = obj.get("context_window").and_then(Value::as_object) {
            let window_size = cw
                .get("context_window_size")
                .map(|v| json_u64(Some(v)))
                .filter(|&v| v > 0);

            let current_used = cw.get("current_usage").and_then(Value::as_object).map(|u| {
                let input = json_u64(u.get("input_tokens"));
                let cache_read = json_u64(u.get("cache_read_input_tokens"));
                let cache_write = json_u64(u.get("cache_creation_input_tokens"));
                let output = json_u64(u.get("output_tokens"));
                tokens.input_tokens = input;
                tokens.output_tokens = output;
                tokens.cache_read_tokens = cache_read;
                tokens.cache_write_tokens = cache_write;
                input.saturating_add(cache_read).saturating_add(cache_write)
            });

            if tokens.total_tokens() == 0 {
                tokens.input_tokens = json_u64(cw.get("total_input_tokens"));
                tokens.output_tokens = json_u64(cw.get("total_output_tokens"));
            }

            let used_percent =
                json_f64(cw.get("used_percentage")).or_else(|| match (current_used, window_size) {
                    (Some(used), Some(limit)) if limit > 0 => {
                        Some((used as f64 / limit as f64 * 100.0).clamp(0.0, 100.0))
                    }
                    _ => None,
                });

            if let (Some(sid), Some(pct)) = (session_id, used_percent) {
                context_event = Some(NormalizedAgentEvent::ContextReported {
                    agent_id: AgentId::ClaudeCode,
                    session_id: sid,
                    context: ContextUsage {
                        used_tokens: current_used,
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
            let computed_cost = cost_usd.or_else(|| {
                model
                    .as_deref()
                    .and_then(|m| self.pricing.calculate_cost_usd(m, &tokens))
            });
            Some(AgentUsageSnapshot {
                agent_id: AgentId::ClaudeCode,
                windows,
                tokens_today: tokens,
                cost_today_usd: computed_cost,
                cost_basis,
                plan_tier: obj
                    .get("rate_limits")
                    .and_then(|r| r.get("plan_type"))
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

    /// Resolves the official `claude` binary path without touching credentials or Keychain.
    fn resolve_claude_binary(&self) -> Option<PathBuf> {
        if let Some(over) = &self.binary_override {
            return Some(over.clone());
        }
        if let Ok(found) = which::which("claude") {
            return Some(found);
        }
        #[cfg(windows)]
        {
            for name in ["claude.exe", "claude.cmd"] {
                if let Ok(found) = which::which(name) {
                    return Some(found);
                }
            }
        }
        let mut candidates = vec![
            PathBuf::from("/opt/homebrew/bin/claude"),
            PathBuf::from("/usr/local/bin/claude"),
        ];
        if let Some(home) = dirs::home_dir() {
            candidates.push(home.join(".local/bin/claude"));
            candidates.push(home.join(".claude/local/claude"));
            #[cfg(windows)]
            {
                candidates.push(home.join(".local/bin/claude.exe"));
                candidates.push(home.join(".local/bin/claude.cmd"));
                candidates.push(home.join(".claude/local/claude.exe"));
                candidates.push(home.join(".claude/local/claude.cmd"));
            }
        }
        #[cfg(windows)]
        {
            if let Ok(appdata) = std::env::var("APPDATA") {
                if !appdata.trim().is_empty() {
                    let npm = PathBuf::from(&appdata).join("npm");
                    candidates.push(npm.join("claude.cmd"));
                    candidates.push(npm.join("claude.exe"));
                }
            }
            if let Ok(local_appdata) = std::env::var("LOCALAPPDATA") {
                if !local_appdata.trim().is_empty() {
                    let base = PathBuf::from(&local_appdata);
                    candidates.push(base.join("Programs").join("claude").join("claude.exe"));
                    candidates.push(base.join("AnthropicClaude").join("claude.exe"));
                }
            }
        }
        candidates.into_iter().find(|p| p.is_file())
    }

    /// Invokes the official `claude -p "/usage"` CLI fallback with zero hooks, zero session
    /// persistence, and zero MCP loading. Drains to completion in a background worker — NEVER
    /// SIGKILLs mid-OAuth refresh!
    ///
    /// Security invariant: delegates strictly to the official `claude` executable; zero Keychain
    /// reads and zero OAuth token scraping.
    pub fn fetch_cli_usage_blocking(&self) -> Option<AgentUsageSnapshot> {
        let exe = self.resolve_claude_binary()?;
        let work_dir = self.toprail_config_dir.join("claude-usage");
        let _ = std::fs::create_dir_all(&work_dir);

        let mut cmd = Command::new(&exe);
        cmd.current_dir(&work_dir)
            .args([
                "-p",
                "/usage",
                "--no-session-persistence",
                "--strict-mcp-config",
                "--setting-sources",
                "project",
                "--settings",
                r#"{"disableAllHooks":true}"#,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        // `claude` requires `USER` to recognize subscription login; otherwise `/usage` degrades to `/cost`.
        if std::env::var_os("USER").is_none() {
            if let Some(user) = std::env::var_os("LOGNAME").or_else(|| std::env::var_os("USERNAME"))
            {
                cmd.env("USER", user);
            }
        }

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        // Wait cleanly to exit without force-killing so Claude never aborts mid-token-refresh.
        let output = cmd.output().ok()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let now = Utc::now();
        let windows = Self::parse_claude_usage_cli_output(&stdout, now)?;

        Some(AgentUsageSnapshot {
            agent_id: AgentId::ClaudeCode,
            windows,
            tokens_today: TokenTotals::default(),
            cost_today_usd: None,
            cost_basis: CostBasis::SubscriptionQuota,
            plan_tier: None,
            active_model: None,
            source: TelemetrySource::OfficialCli,
            updated_at: now,
        })
    }

    /// Parses human-readable output from `claude -p "/usage"`, e.g.:
    /// - `Current session: 60% used · resets Oct 22 at 4:29am (Asia/Singapore)`
    /// - `Current week (all models): 11% used · resets Oct 27 at 4:59pm (Asia/Singapore)`
    ///
    /// Returns `None` cleanly for API-key `/cost` output (`Total cost: ...`) or login prompts.
    pub fn parse_claude_usage_cli_output(
        text: &str,
        now: DateTime<Utc>,
    ) -> Option<Vec<QuotaWindow>> {
        let mut five_hour: Option<QuotaWindow> = None;
        let mut seven_day: Option<QuotaWindow> = None;

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.starts_with("Current session") {
                if let Some((used, resets_at)) = parse_claude_usage_line(line, now) {
                    five_hour = Some(QuotaWindow {
                        id: "five_hour".to_string(),
                        kind: QuotaWindowKind::RollingHours { hours: 5 },
                        used_percent: used,
                        resets_at,
                    });
                }
            } else if line.starts_with("Current week (all models)")
                || line.starts_with("Current week:")
            {
                if let Some((used, resets_at)) = parse_claude_usage_line(line, now) {
                    seven_day = Some(QuotaWindow {
                        id: "seven_day".to_string(),
                        kind: QuotaWindowKind::RollingDays { days: 7 },
                        used_percent: used,
                        resets_at,
                    });
                }
            }
        }

        let mut windows = Vec::new();
        if let Some(w) = five_hour {
            windows.push(w);
        }
        if let Some(w) = seven_day {
            windows.push(w);
        }
        (!windows.is_empty()).then_some(windows)
    }

    /// Parses the trailing 256 KiB of a Claude Code JSONL transcript to detect synthetic API errors,
    /// Esc user interrupts, latest assistant reply summary, and context window utilization.
    pub fn parse_transcript_tail(path: &Path, session_id: Option<&str>) -> ClaudeTranscriptTail {
        let lines = read_tail_lines(path, 256 * 1024);
        Self::parse_transcript_lines(&lines, session_id)
    }

    /// Pure parser over JSONL lines (callable directly in unit tests without touching disk).
    pub fn parse_transcript_lines(
        lines: &[String],
        session_id: Option<&str>,
    ) -> ClaudeTranscriptTail {
        let entries: Vec<Value> = lines
            .iter()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .collect();

        if entries.is_empty() {
            return ClaudeTranscriptTail::default();
        }

        let matches_session = |entry: &Value| -> bool {
            let Some(expected) = session_id else {
                return true;
            };
            match entry.get("sessionId").and_then(Value::as_str) {
                Some(sid) => sid == expected,
                None => true,
            }
        };

        let is_subagent = |entry: &Value| -> bool {
            ["isSidechain", "isSubagent", "is_subagent", "subagent"]
                .iter()
                .any(|k| entry.get(*k).and_then(Value::as_bool) == Some(true))
        };

        // 1. Current-turn synthetic API error (`isApiErrorMessage: true` with no subsequent recovery).
        let mut api_error = None;
        let mut api_error_message = None;
        if let Some(err_idx) = entries.iter().rposition(|e| {
            e.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true) && matches_session(e)
        }) {
            let recovered = entries[err_idx + 1..].iter().any(|e| {
                if !matches_session(e) {
                    return false;
                }
                let ty = e.get("type").and_then(Value::as_str).unwrap_or("");
                ty == "user"
                    || ty == "api-request"
                    || (ty == "assistant"
                        && e.get("isApiErrorMessage").and_then(Value::as_bool) != Some(true))
            });
            if !recovered {
                let raw_err = entries[err_idx]
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                api_error = Some(classify_error_code(raw_err));
                let detail = sanitize_summary(&extract_message_text(&entries[err_idx]), 160);
                if !detail.is_empty() {
                    api_error_message = Some(detail);
                } else if !raw_err.eq_ignore_ascii_case("unknown") && !raw_err.trim().is_empty() {
                    api_error_message = Some(sanitize_summary(raw_err, 160));
                }
            }
        }

        // 2. Esc interrupt detection: latest non-sidechain user entry before any newer assistant/request entry.
        let mut interrupted_by_user = false;
        for entry in entries.iter().rev() {
            if !matches_session(entry) || is_subagent(entry) {
                continue;
            }
            let ty = entry.get("type").and_then(Value::as_str).unwrap_or("");
            if ty == "assistant" || ty == "api-request" {
                break;
            }
            if ty == "user" {
                let text = extract_message_text(entry);
                interrupted_by_user = text
                    .trim_start()
                    .starts_with("[Request interrupted by user");
                break;
            }
        }

        // 3. Infer live tail state & active tool from the newest meaningful lifecycle entry,
        //    so active `api-request` / `user` (`tool_result`) / `assistant` (`tool_use` or
        //    thinking-only) tails are never misclassified as `WaitingUser` due to earlier text.
        let mut active_tool: Option<ActiveTool> = None;
        let mut inferred_state: Option<SessionState> = if let Some(code) = api_error {
            Some(SessionState::Error { code })
        } else if interrupted_by_user {
            Some(SessionState::Idle)
        } else {
            None
        };
        if inferred_state.is_none() {
            for entry in entries.iter().rev() {
                if !matches_session(entry) || is_subagent(entry) {
                    continue;
                }
                let ty = entry.get("type").and_then(Value::as_str).unwrap_or("");
                match ty {
                    "system" => {
                        let subtype = entry.get("subtype").and_then(Value::as_str).unwrap_or("");
                        if matches!(
                            subtype,
                            "stop_hook_summary" | "turn_duration" | "away_summary"
                        ) {
                            inferred_state = Some(SessionState::WaitingUser);
                            break;
                        }
                    }
                    "api-request" | "api-request-blob" | "progress" | "user" => {
                        inferred_state = Some(SessionState::Thinking);
                        break;
                    }
                    "assistant" => {
                        if entry.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true) {
                            continue;
                        }
                        if let Some(tool) = extract_last_tool_use(entry) {
                            active_tool = Some(tool);
                            inferred_state = Some(SessionState::RunningTool);
                            break;
                        }
                        let stop_reason = entry
                            .get("message")
                            .and_then(|m| m.get("stop_reason"))
                            .and_then(Value::as_str);
                        if stop_reason == Some("tool_use") {
                            inferred_state = Some(SessionState::RunningTool);
                            break;
                        }
                        let text = sanitize_summary(&extract_message_text(entry), 160);
                        if !text.is_empty() || stop_reason == Some("end_turn") {
                            inferred_state = Some(SessionState::WaitingUser);
                            break;
                        }
                        if has_thinking_block(entry) || stop_reason.is_none() {
                            inferred_state = Some(SessionState::Thinking);
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }

        // 4. Last assistant reply in current turn + context usage + metadata.
        let mut last_assistant_text = None;
        let mut passed_user_boundary = false;
        let mut current_ctx_used: Option<u64> = None;
        let mut ctx_watermark: u64 = 0;
        let mut model_hints_1m = false;
        let mut latest_model: Option<String> = None;
        let mut last_turn_tokens: Option<TokenTotals> = None;
        let mut cwd: Option<String> = None;
        let mut git_branch: Option<String> = None;
        let mut last_timestamp: Option<DateTime<Utc>> = None;

        for entry in entries.iter().rev() {
            if last_timestamp.is_none() {
                last_timestamp = entry.get("timestamp").and_then(parse_timestamp);
            }
            if cwd.is_none() {
                cwd = entry
                    .get("cwd")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
            if git_branch.is_none() {
                git_branch = entry
                    .get("gitBranch")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
            if !matches_session(entry) || is_subagent(entry) {
                continue;
            }
            let ty = entry.get("type").and_then(Value::as_str).unwrap_or("");
            if ty == "user" {
                passed_user_boundary = true;
                continue;
            }
            if ty != "assistant"
                || entry.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true)
            {
                continue;
            }

            if !passed_user_boundary && last_assistant_text.is_none() {
                let text = extract_message_text(entry);
                let cleaned = sanitize_summary(&text, 300);
                if !cleaned.is_empty() {
                    last_assistant_text = Some(cleaned);
                }
            }

            if let Some(msg) = entry.get("message").and_then(Value::as_object) {
                if let Some(m) = msg.get("model").and_then(Value::as_str) {
                    if !m.is_empty() && !m.eq_ignore_ascii_case("<synthetic>") {
                        if latest_model.is_none() {
                            latest_model = Some(m.to_string());
                        }
                        if m.to_ascii_lowercase().contains("1m") {
                            model_hints_1m = true;
                        }
                    }
                }
                if let Some(usage) = msg.get("usage").and_then(Value::as_object) {
                    let input = json_u64(usage.get("input_tokens"));
                    let output = json_u64(usage.get("output_tokens"));
                    let cache_read = json_u64(usage.get("cache_read_input_tokens"));
                    let cache_write = json_u64(usage.get("cache_creation_input_tokens"));
                    let used = input.saturating_add(cache_read).saturating_add(cache_write);
                    if used > 0 {
                        if current_ctx_used.is_none() {
                            current_ctx_used = Some(used);
                            last_turn_tokens = Some(TokenTotals {
                                input_tokens: input,
                                output_tokens: output,
                                cache_read_tokens: cache_read,
                                cache_write_tokens: cache_write,
                                reasoning_tokens: 0,
                            });
                        }
                        ctx_watermark = ctx_watermark.max(used);
                    }
                }
            }
        }

        let context = current_ctx_used.map(|used| {
            let limit = if model_hints_1m || ctx_watermark > 200_000 {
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

        ClaudeTranscriptTail {
            api_error,
            api_error_message,
            last_assistant_text,
            active_tool,
            inferred_state,
            context,
            model: latest_model,
            cwd,
            git_branch,
            interrupted_by_user,
            last_turn_tokens,
            last_timestamp,
        }
    }

    /// Fast 64 KiB tail check detecting whether the user pressed Esc to interrupt Claude Code.
    pub fn ends_with_user_interrupt(path: &Path) -> bool {
        let lines = read_tail_lines(path, 64 * 1024);
        Self::parse_transcript_lines(&lines, None).interrupted_by_user
    }

    /// Scans recent `~/.claude/projects/**/*.jsonl` transcripts at an explicit timestamp `now`.
    ///
    /// Skips stale (>3m) errored sessions so dead API errors do not resurface as active sessions
    /// (they remain searchable in session history), and skips files whose latest transcript
    /// timestamp is older than the 30-minute passive window even if metadata touched `mtime`.
    pub fn poll_passive_sessions_at(&self, now: DateTime<Utc>) -> Vec<AgentSession> {
        let projects = self.projects_dir();
        if !projects.is_dir() {
            return Vec::new();
        }
        let cutoff = now - Duration::minutes(30);
        let mut files = Vec::new();
        collect_files_recursive(
            &projects,
            &|p| {
                p.extension().and_then(|e| e.to_str()) == Some("jsonl")
                    && !p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .starts_with("agent-")
            },
            &mut files,
        );

        let mut sessions = Vec::new();
        for file in files {
            let Some(mtime) = file_mtime_utc(&file) else {
                continue;
            };
            if mtime < cutoff {
                continue;
            }
            let Some(sid) = file.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let tail = Self::parse_transcript_tail(&file, Some(sid));
            let updated_at = tail.last_timestamp.unwrap_or(mtime);
            if updated_at < cutoff {
                continue;
            }
            let state = if let Some(code) = tail.api_error {
                SessionState::Error { code }
            } else if tail.interrupted_by_user {
                SessionState::Idle
            } else if let Some(inferred) = tail.inferred_state {
                inferred
            } else if tail.last_assistant_text.is_some() {
                SessionState::WaitingUser
            } else {
                SessionState::Thinking
            };
            if is_stale_passive_error(&state, updated_at, now) {
                continue;
            }
            let mut session = base_session(
                AgentId::ClaudeCode,
                sid.to_string(),
                state.clone(),
                tail.cwd,
                None,
                updated_at,
            );
            session.active_tool = if state == SessionState::RunningTool {
                tail.active_tool
            } else {
                None
            };
            session.git_branch = tail.git_branch;
            session.model = tail.model;
            session.context = tail.context;
            session.last_summary = if matches!(state, SessionState::Error { .. }) {
                tail.api_error_message.or(tail.last_assistant_text)
            } else {
                tail.last_assistant_text
            };
            session.turn_tokens = tail.last_turn_tokens;
            session.transcript_path = Some(file.display().to_string());
            let cached = tail
                .last_turn_tokens
                .map(|t| t.cache_read_tokens.saturating_add(t.cache_write_tokens))
                .filter(|&c| c > 0);
            session.prompt_cache = Some(PromptCacheWindow::from_turn(
                updated_at,
                PromptCacheWindow::DEFAULT_TTL_SECS,
                cached,
            ));
            sessions.push(session);
        }

        sessions.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        sessions
    }

    /// Parses a full Claude Code JSONL transcript file into a [`SessionHistoryEntry`].
    fn parse_history_file(&self, path: &Path) -> Option<SessionHistoryEntry> {
        let file_name = path.file_stem()?.to_str()?;
        if file_name.starts_with("agent-") {
            return None;
        }

        let file = File::open(path).ok()?;
        let reader = BufReader::new(file);
        let mtime = file_mtime_utc(path).unwrap_or_else(Utc::now);

        let mut session_id = file_name.to_string();
        let mut cwd: Option<String> = None;
        let mut first_user_title: Option<String> = None;
        let mut last_assistant_snippet: Option<String> = None;
        let mut model: Option<String> = None;
        let mut tokens = TokenTotals::default();
        let mut message_count: u32 = 0;
        let mut started_at: Option<DateTime<Utc>> = None;
        let mut updated_at: Option<DateTime<Utc>> = None;
        let mut seen_msg_ids: HashSet<String> = HashSet::new();

        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(entry) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if entry.get("isSidechain").and_then(Value::as_bool) == Some(true) {
                continue;
            }

            if let Some(sid) = entry.get("sessionId").and_then(Value::as_str) {
                if !sid.is_empty() {
                    session_id = sid.to_string();
                }
            }
            if cwd.is_none() {
                cwd = entry
                    .get("cwd")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
            if let Some(ts) = entry.get("timestamp").and_then(parse_timestamp) {
                if started_at.is_none() || Some(ts) < started_at {
                    started_at = Some(ts);
                }
                if updated_at.is_none() || Some(ts) > updated_at {
                    updated_at = Some(ts);
                }
            }

            let ty = entry.get("type").and_then(Value::as_str).unwrap_or("");
            match ty {
                "user" => {
                    message_count = message_count.saturating_add(1);
                    if first_user_title.is_none() {
                        let text = strip_xml_tags(&extract_message_text(&entry));
                        let clean = sanitize_summary(&text, 120);
                        if !clean.is_empty() && !clean.starts_with("[Request interrupted by user") {
                            first_user_title = Some(clean);
                        }
                    }
                }
                "assistant" => {
                    if entry.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true) {
                        continue;
                    }
                    message_count = message_count.saturating_add(1);

                    let text = extract_message_text(&entry);
                    let clean = sanitize_summary(&text, 200);
                    if !clean.is_empty() {
                        last_assistant_snippet = Some(clean);
                    }

                    if let Some(msg) = entry.get("message").and_then(Value::as_object) {
                        if let Some(m) = msg.get("model").and_then(Value::as_str) {
                            if !m.is_empty() && !m.eq_ignore_ascii_case("<synthetic>") {
                                model = Some(m.to_string());
                            }
                        }
                        // Deduplicate repeated streaming assistant chunks sharing the same `message.id`.
                        let msg_id = msg.get("id").and_then(Value::as_str).map(str::to_string);
                        let is_new_msg = match msg_id {
                            Some(id) => seen_msg_ids.insert(id),
                            None => true,
                        };
                        if is_new_msg {
                            if let Some(usage) = msg.get("usage").and_then(Value::as_object) {
                                tokens += TokenTotals {
                                    input_tokens: json_u64(usage.get("input_tokens")),
                                    output_tokens: json_u64(usage.get("output_tokens")),
                                    cache_read_tokens: json_u64(
                                        usage.get("cache_read_input_tokens"),
                                    ),
                                    cache_write_tokens: json_u64(
                                        usage.get("cache_creation_input_tokens"),
                                    ),
                                    reasoning_tokens: 0,
                                };
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if message_count == 0 {
            return None;
        }

        let resolved_cwd = cwd.unwrap_or_default();
        let project_name = project_name_from_cwd(&resolved_cwd)
            .or_else(|| {
                path.parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "unknown".to_string());

        let cost_usd = model
            .as_deref()
            .and_then(|m| self.pricing.calculate_cost_usd(m, &tokens));

        Some(SessionHistoryEntry {
            id: session_id,
            agent_id: AgentId::ClaudeCode,
            cwd: resolved_cwd,
            project_name,
            title: first_user_title
                .clone()
                .unwrap_or_else(|| clamp_chars(file_name, 36)),
            snippet: last_assistant_snippet.or(first_user_title),
            model,
            tokens,
            cost_usd,
            message_count,
            started_at: started_at.unwrap_or(mtime),
            updated_at: updated_at.unwrap_or(mtime),
            source_path: path.display().to_string(),
            resumable: true,
        })
    }

    fn parse_ask_user_question(
        raw: &RawHookEvent,
        session_id: Option<String>,
        tool_input: &Value,
    ) -> Option<QuestionRequest> {
        let questions_val = tool_input.get("questions")?.as_array()?;
        let mut questions = Vec::with_capacity(questions_val.len());
        for q in questions_val {
            let Some(q_obj) = q.as_object() else {
                continue;
            };
            let Some(prompt) = first_str(q_obj, &["question", "prompt", "text"]) else {
                continue;
            };
            let header = first_str(q_obj, &["header", "title"]).map(str::to_string);
            let multi_select = q_obj
                .get("multiSelect")
                .or_else(|| q_obj.get("multi_select"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let options = q_obj
                .get("options")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|opt| {
                            if let Some(label) = opt.as_str() {
                                Some(QuestionOption {
                                    label: label.to_string(),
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

        let request_id = raw
            .payload
            .get("tool_use_id")
            .or_else(|| raw.payload.get("request_id"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("claude-q-{}", raw.received_at.timestamp_millis()));

        Some(QuestionRequest {
            request_id,
            agent_id: AgentId::ClaudeCode,
            session_id,
            questions,
            raw_payload: raw.payload.clone(),
            created_at: raw.received_at,
        })
    }
}

#[async_trait]
impl AgentAdapter for ClaudeCodeAdapter {
    fn id(&self) -> AgentId {
        AgentId::ClaudeCode
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary_path = self
            .binary_override
            .clone()
            .or_else(|| which::which("claude").ok())
            .map(|p| p.to_string_lossy().into_owned());
        let dir_exists = self.claude_dir.exists();
        AgentDescriptor {
            id: self.id(),
            icon_key: "claude_code".into(),
            accent_token: "agent-claude".into(),
            capabilities: AgentCapabilities {
                live_status: true,
                tool_detail: true,
                bidirectional_approval: true,
                interactive_questions: true,
                context_window: true,
                prompt_cache_ttl: true,
                rate_limit_quota: true,
                token_cost_telemetry: true,
                session_history: true,
                session_resume: true,
                terminal_focus: true,
                subagent_tracking: true,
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

        if event_name.eq_ignore_ascii_case("StatusLine") {
            let (snap, ctx_evt) = self.parse_statusline_json(&raw.payload, raw.received_at);
            if let Some(snapshot) = snap {
                return Some(NormalizedAgentEvent::UsageReported { snapshot });
            }
            return ctx_evt;
        }

        let session_id = raw
            .session_id
            .clone()
            .or_else(|| first_str(obj, &["session_id", "sessionId"]).map(str::to_string))
            .unwrap_or_else(|| "default".to_string());

        let cwd = raw
            .cwd
            .clone()
            .or_else(|| first_str(obj, &["cwd", "working_directory"]).map(str::to_string));

        let transcript_path =
            first_str(obj, &["transcript_path", "transcriptPath"]).map(str::to_string);
        let model = first_str(obj, &["model"]).map(str::to_string);

        match event_name {
            "SessionEnd" => Some(NormalizedAgentEvent::SessionEnded {
                agent_id: AgentId::ClaudeCode,
                session_id,
            }),
            "SessionStart" => {
                let mut session = base_session(
                    AgentId::ClaudeCode,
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
            "UserPromptSubmit" => {
                let mut session = base_session(
                    AgentId::ClaudeCode,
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
            "PreToolUse" => {
                let tool_name = first_str(obj, &["tool_name", "toolName"]).unwrap_or("tool");
                let tool_input = obj
                    .get("tool_input")
                    .or_else(|| obj.get("toolInput"))
                    .unwrap_or(&Value::Null);

                if tool_name == "AskUserQuestion" {
                    if let Some(request) =
                        Self::parse_ask_user_question(&raw, Some(session_id.clone()), tool_input)
                    {
                        return Some(NormalizedAgentEvent::QuestionRequested { request });
                    }
                }

                let mut session = base_session(
                    AgentId::ClaudeCode,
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
            "PostToolUse" => {
                let mut session = base_session(
                    AgentId::ClaudeCode,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.model = model;
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "PostToolUseFailure" => {
                let is_interrupt = obj
                    .get("is_interrupt")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let state = if is_interrupt {
                    SessionState::Idle
                } else {
                    SessionState::Error {
                        code: AgentErrorCode::ToolFailed,
                    }
                };
                let mut session = base_session(
                    AgentId::ClaudeCode,
                    session_id,
                    state,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.last_summary =
                    first_str(obj, &["error", "tool_error"]).map(|e| sanitize_summary(e, 160));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "PermissionRequest" => {
                let tool_name = first_str(obj, &["tool_name", "toolName"]).unwrap_or("tool");
                let tool_input = obj
                    .get("tool_input")
                    .or_else(|| obj.get("toolInput"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));

                if tool_name == "AskUserQuestion" {
                    if let Some(request) =
                        Self::parse_ask_user_question(&raw, Some(session_id.clone()), &tool_input)
                    {
                        return Some(NormalizedAgentEvent::QuestionRequested { request });
                    }
                }

                let always_allow_rule = obj
                    .get("permission_suggestions")
                    .or_else(|| obj.get("permissionSuggestions"))
                    .cloned()
                    .filter(|v| !v.is_null());

                let request_id = first_str(obj, &["request_id", "tool_use_id", "id"])
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        format!("claude-perm-{}", raw.received_at.timestamp_millis())
                    });

                Some(NormalizedAgentEvent::ApprovalRequested {
                    request: ApprovalRequest {
                        request_id,
                        agent_id: AgentId::ClaudeCode,
                        session_id: Some(session_id),
                        tool_name: tool_name.to_string(),
                        tool_category: classify_tool(tool_name),
                        summary: extract_tool_target(tool_name, &tool_input),
                        raw_args: tool_input,
                        supports_always_allow: true,
                        always_allow_rule,
                        created_at: raw.received_at,
                    },
                })
            }
            "Notification" => {
                let ntype = first_str(obj, &["notification_type", "notificationType", "type"])
                    .unwrap_or("");
                let state = match ntype {
                    "permission_prompt" => SessionState::WaitingApproval,
                    "elicitation_dialog" => SessionState::WaitingAnswer,
                    "idle_prompt" => SessionState::WaitingUser,
                    _ => return None,
                };
                let mut session = base_session(
                    AgentId::ClaudeCode,
                    session_id,
                    state,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.last_summary =
                    first_str(obj, &["message"]).map(|m| sanitize_summary(m, 160));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "PreCompact" => {
                let mut session = base_session(
                    AgentId::ClaudeCode,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.active_tool = Some(compacting_tool(raw.received_at));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "PostCompact" => {
                let mut session = base_session(
                    AgentId::ClaudeCode,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "SubagentStart" => {
                let sub_id = first_str(obj, &["agent_id", "subagent_id", "id"])
                    .unwrap_or("subagent")
                    .to_string();
                let label = first_str(obj, &["agent_type", "subagent_type", "description"])
                    .map(str::to_string);
                let mut session = base_session(
                    AgentId::ClaudeCode,
                    session_id,
                    SessionState::RunningTool,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.subagents.push(SubagentInfo {
                    id: sub_id,
                    label,
                    state: SessionState::Thinking,
                    active_tool: None,
                    started_at: raw.received_at,
                });
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "SubagentStop" => {
                let mut session = base_session(
                    AgentId::ClaudeCode,
                    session_id,
                    SessionState::Thinking,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "StopFailure" => {
                let raw_err =
                    first_str(obj, &["error", "error_type", "errorType"]).unwrap_or("unknown");
                let mut session = base_session(
                    AgentId::ClaudeCode,
                    session_id,
                    SessionState::Error {
                        code: classify_error_code(raw_err),
                    },
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.last_summary =
                    first_str(obj, &["error_details", "last_assistant_message", "message"])
                        .map(|s| sanitize_summary(s, 160));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "Stop" => {
                let mut state = SessionState::WaitingUser;
                let mut last_summary = first_str(
                    obj,
                    &["last_assistant_message", "lastAssistantMessage", "result"],
                )
                .map(|s| sanitize_summary(s, 160));
                let mut context = None;
                let mut turn_tokens = None;
                let mut resolved_model = model;
                let mut git_branch = None;

                if let Some(tp) = &transcript_path {
                    let parsed = Self::parse_transcript_tail(Path::new(tp), Some(&session_id));
                    if let Some(code) = parsed.api_error {
                        state = SessionState::Error { code };
                        if last_summary.is_none() {
                            last_summary = parsed.api_error_message;
                        }
                    } else if parsed.interrupted_by_user {
                        state = SessionState::Idle;
                    }
                    if last_summary.is_none() {
                        last_summary = parsed.last_assistant_text;
                    }
                    context = parsed.context;
                    turn_tokens = parsed.last_turn_tokens;
                    if resolved_model.is_none() {
                        resolved_model = parsed.model;
                    }
                    git_branch = parsed.git_branch;
                }

                let cached_tokens = turn_tokens
                    .map(|t| t.cache_read_tokens.saturating_add(t.cache_write_tokens))
                    .filter(|&c| c > 0);
                let mut session = base_session(
                    AgentId::ClaudeCode,
                    session_id,
                    state,
                    cwd,
                    raw.pid,
                    raw.received_at,
                );
                session.transcript_path = transcript_path;
                session.model = resolved_model;
                session.git_branch = git_branch;
                session.context = context;
                session.turn_tokens = turn_tokens;
                session.last_summary = last_summary;
                session.prompt_cache = Some(PromptCacheWindow::from_turn(
                    raw.received_at,
                    PromptCacheWindow::DEFAULT_TTL_SECS,
                    cached_tokens,
                ));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            _ => None,
        }
    }

    async fn poll_passive_sessions(&self) -> Vec<AgentSession> {
        self.poll_passive_sessions_at(Utc::now())
    }

    async fn fetch_usage_telemetry(&self) -> Option<AgentUsageSnapshot> {
        let now = Utc::now();

        // 1. Check official `statusLine` snapshots forwarded by `toprail-hook statusline`
        //    (Toprail's `statusline/claude_code/*.json`, `statusline_cache/claude_code.json`,
        //    AND read-only fallback `~/.claude-code-notch/statusline/*.json`).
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

        // Prefer the newest file carrying fresh (non-expired) `rate_limits` windows so a newer
        // session without quota fields never hides an earlier session's valid 5h/7d windows,
        // while expired past-reset files never show fake `100% / resetting soon`.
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

        // 2. Always aggregate today's local JSONL transcripts (zero credential scraping).
        let entries = self.scan_session_history(Some(start_of_today)).await;
        let mut tokens_today = TokenTotals::default();
        let mut total_usd = 0.0;
        let mut active_model = None;
        for e in &entries {
            tokens_today += e.tokens;
            total_usd += e.cost_usd.unwrap_or(0.0);
            if active_model.is_none() {
                active_model = e.model.clone();
            }
        }

        if let Some(mut snap) = statusline_snap {
            if tokens_today.total_tokens() > snap.tokens_today.total_tokens() {
                snap.tokens_today = tokens_today;
            }
            if total_usd > snap.cost_today_usd.unwrap_or(0.0) {
                snap.cost_today_usd = Some(total_usd);
            }
            if snap.active_model.is_none() {
                snap.active_model = active_model;
            }
            return Some(snap);
        }

        if tokens_today.total_tokens() == 0 && total_usd <= 0.0 {
            return None;
        }

        Some(AgentUsageSnapshot {
            agent_id: AgentId::ClaudeCode,
            windows: Vec::new(),
            tokens_today,
            cost_today_usd: (total_usd > 0.0).then_some(total_usd),
            cost_basis: CostBasis::ApiEquivalent,
            plan_tier: None,
            active_model,
            source: TelemetrySource::LocalLogs,
            updated_at: now,
        })
    }

    async fn scan_session_history(&self, since: Option<DateTime<Utc>>) -> Vec<SessionHistoryEntry> {
        let projects = self.projects_dir();
        if !projects.is_dir() {
            return Vec::new();
        }
        let mut files = Vec::new();
        collect_files_recursive(
            &projects,
            &|p| p.extension().and_then(|e| e.to_str()) == Some("jsonl"),
            &mut files,
        );

        let mut results = Vec::new();
        for file in files {
            if let Some(cutoff) = since {
                if let Some(mtime) = file_mtime_utc(&file) {
                    if mtime < cutoff {
                        continue;
                    }
                }
            }
            if let Some(entry) = self.parse_history_file(&file) {
                if since.map_or(true, |cutoff| entry.updated_at >= cutoff) {
                    results.push(entry);
                }
            }
        }
        results.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
        results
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
                .unwrap_or_else(|| "claude".into()),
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
        let settings_path = self.settings_path();
        if !self.claude_dir.exists()
            && self.binary_override.is_none()
            && which::which("claude").is_err()
        {
            return Ok(InstallReport {
                agent_id: self.id(),
                status: InstallStatus::SkippedNotFound,
                changes: Vec::new(),
            });
        }

        let (before_raw, mut root) = read_json_object_or_empty(&settings_path)?;
        let root_obj = root
            .as_object_mut()
            .ok_or_else(|| CoreError::InvalidConfig {
                detail: "claude_settings_not_object".into(),
            })?;

        let hook_bin = quote_cli_arg(&ctx.hook_binary_path.to_string_lossy());
        let hooks_obj = root_obj
            .entry("hooks")
            .or_insert_with(|| Value::Object(Map::new()))
            .as_object_mut()
            .ok_or_else(|| CoreError::InvalidConfig {
                detail: "claude_hooks_not_object".into(),
            })?;

        for &(event, blocking) in CLAUDE_HOOK_EVENTS {
            let cmd = if blocking {
                format!("{hook_bin} hook --agent claude-code --event {event} --blocking")
            } else {
                format!("{hook_bin} hook --agent claude-code --event {event}")
            };

            let arr = hooks_obj
                .entry(event.to_string())
                .or_insert_with(|| Value::Array(Vec::new()))
                .as_array_mut()
                .ok_or_else(|| CoreError::InvalidConfig {
                    detail: format!("claude_hook_event_not_array:{event}"),
                })?;

            // Preserve every non-Toprail tool's hook entries intact.
            arr.retain(|entry| !group_contains_toprail(entry));
            arr.push(json!({
                "hooks": [{
                    "type": "command",
                    "command": cmd,
                    "timeout": if blocking { 300 } else { 5 }
                }]
            }));
        }

        // Optional transparent statusLine bridge preserving the user's original statusLine command.
        if ctx.enable_statusline {
            let bridge_cmd = format!("{hook_bin} statusline --agent claude-code");
            let existing_cmd = root_obj
                .get("statusLine")
                .and_then(|s| s.get("command"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if !is_toprail_command(existing_cmd) {
                if !ctx.dry_run {
                    let original = root_obj.get("statusLine").cloned();
                    store_saved_statusline(&self.toprail_config_dir, "claude_code", original)?;
                }
                let mut sl_obj = root_obj
                    .get("statusLine")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                sl_obj.insert("type".to_string(), Value::String("command".to_string()));
                sl_obj.insert("command".to_string(), Value::String(bridge_cmd));
                root_obj.insert("statusLine".to_string(), Value::Object(sl_obj));
            }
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
        let root_obj = root
            .as_object_mut()
            .ok_or_else(|| CoreError::InvalidConfig {
                detail: "claude_settings_not_object".into(),
            })?;

        if let Some(hooks_obj) = root_obj.get_mut("hooks").and_then(Value::as_object_mut) {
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

        // Restore original `statusLine` if currently bridged by Toprail.
        let is_bridged = root_obj
            .get("statusLine")
            .and_then(|s| s.get("command"))
            .and_then(Value::as_str)
            .is_some_and(is_toprail_command);
        if is_bridged {
            let saved = if ctx.dry_run {
                load_saved_statusline_entry(&self.toprail_config_dir, "claude_code")
            } else {
                remove_saved_statusline_entry(&self.toprail_config_dir, "claude_code")
            };
            match saved.and_then(|entry| entry.restored_config()) {
                Some(restored) => {
                    root_obj.insert("statusLine".to_string(), restored);
                }
                None => {
                    root_obj.remove("statusLine");
                }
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

fn parse_claude_usage_line(line: &str, now: DateTime<Utc>) -> Option<(f64, Option<DateTime<Utc>>)> {
    // Match `<number>% used` anywhere on the line (case-insensitive `used`).
    let lower = line.to_ascii_lowercase();
    let pct_idx = lower.find('%')?;
    let before = &line[..pct_idx];
    let num_start = before
        .rfind(|c: char| !c.is_ascii_digit() && c != '.')
        .map(|i| i + 1)
        .unwrap_or(0);
    let used: f64 = before[num_start..].parse().ok()?;
    let after_pct = lower[pct_idx + 1..].trim_start();
    if !after_pct.starts_with("used") {
        return None;
    }

    let resets_at = line
        .find("resets ")
        .and_then(|idx| parse_claude_reset_datetime(&line[idx + "resets ".len()..], now));

    Some((used.clamp(0.0, 100.0), resets_at))
}

fn parse_claude_reset_datetime(raw: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let mut text = raw.trim();
    let mut offset_secs: Option<i32> = None;

    if let (Some(open), Some(close)) = (text.rfind('('), text.rfind(')')) {
        if open < close {
            let tz_name = text[open + 1..close].trim();
            offset_secs = resolve_common_tz_offset_secs(tz_name);
            text = text[..open].trim();
        }
    }

    let offset = FixedOffset::east_opt(
        offset_secs.unwrap_or_else(|| Local::now().offset().local_minus_utc()),
    )?;
    let now_local = now.with_timezone(&offset);

    let (parsed_month_day, time_part) = if let Some((date_str, time_str)) = text.split_once(" at ")
    {
        (parse_month_day(date_str.trim()), Some(time_str.trim()))
    } else if let Some((date_str, time_str)) = text.split_once(',') {
        (parse_month_day(date_str.trim()), Some(time_str.trim()))
    } else if let Some(md) = parse_month_day(text) {
        (Some(md), None)
    } else {
        (None, Some(text))
    };

    let (has_date, month, day) = match parsed_month_day {
        Some((m, d)) => (true, m, d),
        None => (false, now_local.month(), now_local.day()),
    };

    let time = match time_part {
        Some(ts) => parse_12h_time(ts)?,
        None => NaiveTime::from_hms_opt(0, 0, 0)?,
    };

    let mut year = now_local.year();
    let mut candidate = NaiveDate::from_ymd_opt(year, month, day)
        .and_then(|d| offset.from_local_datetime(&d.and_time(time)).single())?;

    // If the parsed timestamp already passed (>1h ago), roll forward by 1 day (time-only) or 1 year (month+day).
    if candidate < now_local - Duration::hours(1) {
        if has_date {
            year += 1;
            candidate = NaiveDate::from_ymd_opt(year, month, day)
                .and_then(|d| offset.from_local_datetime(&d.and_time(time)).single())?;
        } else {
            candidate += Duration::days(1);
        }
    }

    Some(candidate.with_timezone(&Utc))
}

fn parse_month_day(s: &str) -> Option<(u32, u32)> {
    let mut parts = s.split_whitespace();
    let mon_str = parts.next()?.to_ascii_lowercase();
    let day_str = parts.next()?;
    let month = match mon_str.as_str() {
        "jan" | "january" => 1,
        "feb" | "february" => 2,
        "mar" | "march" => 3,
        "apr" | "april" => 4,
        "may" => 5,
        "jun" | "june" => 6,
        "jul" | "july" => 7,
        "aug" | "august" => 8,
        "sep" | "sept" | "september" => 9,
        "oct" | "october" => 10,
        "nov" | "november" => 11,
        "dec" | "december" => 12,
        _ => return None,
    };
    let day: u32 = day_str.trim_end_matches(',').parse().ok()?;
    (1..=31).contains(&day).then_some((month, day))
}

fn parse_12h_time(raw: &str) -> Option<NaiveTime> {
    let lower = raw.trim().to_ascii_lowercase();
    let (body, is_pm) = if let Some(b) = lower.strip_suffix("am") {
        (b.trim(), false)
    } else {
        let b = lower.strip_suffix("pm")?;
        (b.trim(), true)
    };
    let (h_str, m_str) = body.split_once(':').unwrap_or((body, "0"));
    let mut hour: u32 = h_str.parse().ok()?;
    let min: u32 = m_str.parse().ok()?;
    if !(1..=12).contains(&hour) || min > 59 {
        return None;
    }
    if is_pm && hour != 12 {
        hour += 12;
    } else if !is_pm && hour == 12 {
        hour = 0;
    }
    NaiveTime::from_hms_opt(hour, min, 0)
}

fn resolve_common_tz_offset_secs(tz: &str) -> Option<i32> {
    let hours: f64 = match tz {
        "UTC" | "GMT" | "Etc/UTC" | "Europe/London" => 0.0,
        "Asia/Singapore" | "Asia/Shanghai" | "Asia/Hong_Kong" | "Asia/Taipei"
        | "Asia/Kuala_Lumpur" | "Australia/Perth" | "CST" | "HKT" | "SGT" => 8.0,
        "Asia/Tokyo" | "Asia/Seoul" | "JST" | "KST" => 9.0,
        "Asia/Kolkata" | "IST" => 5.5,
        "Asia/Dubai" => 4.0,
        "Europe/Berlin" | "Europe/Paris" | "Europe/Madrid" | "CET" => 1.0,
        "CEST" => 2.0,
        "Europe/Moscow" => 3.0,
        "America/Los_Angeles" | "PST" => -8.0,
        "PDT" => -7.0,
        "America/Denver" | "MST" => -7.0,
        "America/Chicago" => -6.0,
        "America/New_York" | "EST" => -5.0,
        "EDT" => -4.0,
        "America/Sao_Paulo" => -3.0,
        "Australia/Sydney" => 10.0,
        _ => return None,
    };
    Some((hours * 3600.0) as i32)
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

fn extract_last_tool_use(entry: &Value) -> Option<ActiveTool> {
    let blocks = entry
        .get("message")
        .and_then(|m| m.get("content"))
        .or_else(|| entry.get("content"))
        .and_then(Value::as_array)?;
    let started_at = entry
        .get("timestamp")
        .and_then(parse_timestamp)
        .unwrap_or_else(Utc::now);
    for block in blocks.iter().rev() {
        let Some(obj) = block.as_object() else {
            continue;
        };
        if obj.get("type").and_then(Value::as_str) == Some("tool_use") {
            let name = obj
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("tool");
            let input = obj.get("input").unwrap_or(&Value::Null);
            return Some(ActiveTool {
                name: name.to_string(),
                category: classify_tool(name),
                target: extract_tool_target(name, input),
                started_at,
            });
        }
    }
    None
}

fn has_thinking_block(entry: &Value) -> bool {
    entry
        .get("message")
        .and_then(|m| m.get("content"))
        .or_else(|| entry.get("content"))
        .and_then(Value::as_array)
        .is_some_and(|blocks| {
            blocks.iter().any(|b| {
                b.get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|t| t == "thinking" || t == "redacted_thinking")
            })
        })
}

fn extract_message_text(entry: &Value) -> String {
    let content = entry
        .get("message")
        .and_then(|m| m.get("content"))
        .or_else(|| entry.get("content"));

    let Some(content) = content else {
        return String::new();
    };
    if let Some(s) = content.as_str() {
        return s.to_string();
    }
    if let Some(blocks) = content.as_array() {
        let mut parts = Vec::new();
        for b in blocks {
            if let Some(s) = b.as_str() {
                parts.push(s);
            } else if let Some(obj) = b.as_object() {
                let ty = obj.get("type").and_then(Value::as_str).unwrap_or("");
                if matches!(ty, "text" | "output_text" | "input_text" | "") {
                    if let Some(t) = obj.get("text").and_then(Value::as_str) {
                        parts.push(t);
                    }
                }
            }
        }
        return parts.join("\n");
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
    async fn normalizes_all_claude_hook_events_including_approvals_questions_compact_and_errors() {
        let root = temp_root("claude-hooks");
        let adapter = ClaudeCodeAdapter::with_paths(root.join(".claude"), root.join("cfg"));
        let now = Utc::now();

        // PermissionRequest -> ApprovalRequested
        let perm = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::ClaudeCode,
                event_name: "PermissionRequest".into(),
                session_id: Some("sess-1".into()),
                pid: Some(4242),
                cwd: Some("/repo/toprail".into()),
                received_at: now,
                payload: json!({
                    "tool_name": "Bash",
                    "tool_input": { "command": "cargo test --workspace" },
                    "permission_suggestions": [{ "type": "addRules", "behavior": "allow" }]
                }),
            })
            .await
            .unwrap();
        match perm {
            NormalizedAgentEvent::ApprovalRequested { request } => {
                assert_eq!(request.agent_id, AgentId::ClaudeCode);
                assert_eq!(request.tool_name, "Bash");
                assert_eq!(request.tool_category, ToolCategory::Shell);
                assert_eq!(request.summary.as_deref(), Some("cargo test --workspace"));
                assert!(request.always_allow_rule.is_some());
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // PreToolUse with AskUserQuestion -> QuestionRequested
        let q = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::ClaudeCode,
                event_name: "PreToolUse".into(),
                session_id: Some("sess-1".into()),
                pid: Some(4242),
                cwd: Some("/repo/toprail".into()),
                received_at: now,
                payload: json!({
                    "tool_name": "AskUserQuestion",
                    "tool_use_id": "tu_99",
                    "tool_input": {
                        "questions": [{
                            "question": "Pick database engine",
                            "header": "Storage",
                            "multiSelect": false,
                            "options": [
                                { "label": "SQLite", "description": "Embedded" },
                                { "label": "Postgres", "description": "Server" }
                            ]
                        }]
                    }
                }),
            })
            .await
            .unwrap();
        match q {
            NormalizedAgentEvent::QuestionRequested { request } => {
                assert_eq!(request.request_id, "tu_99");
                assert_eq!(request.questions.len(), 1);
                assert_eq!(request.questions[0].options.len(), 2);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // PreCompact -> compacting marker
        let compact = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::ClaudeCode,
                event_name: "PreCompact".into(),
                session_id: Some("sess-1".into()),
                pid: Some(4242),
                cwd: Some("/repo/toprail".into()),
                received_at: now,
                payload: json!({}),
            })
            .await
            .unwrap();
        match compact {
            NormalizedAgentEvent::SessionUpdated { session } => {
                assert!(toprail_core::state_machine::is_session_compacting(&session));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // StopFailure -> Error { RateLimit }
        let fail = adapter
            .normalize_hook_event(RawHookEvent {
                agent_id: AgentId::ClaudeCode,
                event_name: "StopFailure".into(),
                session_id: Some("sess-1".into()),
                pid: Some(4242),
                cwd: Some("/repo/toprail".into()),
                received_at: now,
                payload: json!({ "error": "rate_limit" }),
            })
            .await
            .unwrap();
        match fail {
            NormalizedAgentEvent::SessionUpdated { session } => {
                assert_eq!(
                    session.state,
                    SessionState::Error {
                        code: AgentErrorCode::RateLimit
                    }
                );
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_statusline_json_and_transcript_interrupt_and_api_error() {
        let root = temp_root("claude-sl");
        let adapter = ClaudeCodeAdapter::with_paths(root.join(".claude"), root.join("cfg"));
        let now = Utc::now();

        let sl = json!({
            "session_id": "s-42",
            "model": { "id": "claude-sonnet-4-6" },
            "cost": { "total_cost_usd": 1.42 },
            "context_window": {
                "context_window_size": 200000,
                "used_percentage": 38.5,
                "current_usage": {
                    "input_tokens": 25000,
                    "cache_read_input_tokens": 50000,
                    "cache_creation_input_tokens": 2000,
                    "output_tokens": 1200
                }
            },
            "rate_limits": {
                "five_hour": { "used_percentage": 28.0, "resets_at": 1796000000 },
                "seven_day": { "used_percentage": 61.5, "resets_at": 1796500000 }
            }
        });
        let (snap, ctx_evt) = adapter.parse_statusline_json(&sl, now);
        let snap = snap.unwrap();
        assert_eq!(snap.cost_basis, CostBasis::SubscriptionQuota);
        assert_eq!(snap.source, TelemetrySource::Statusline);
        assert_eq!(snap.windows.len(), 2);
        assert_eq!(snap.cost_today_usd, Some(1.42));
        assert!(matches!(
            ctx_evt,
            Some(NormalizedAgentEvent::ContextReported { ref session_id, .. }) if session_id == "s-42"
        ));

        // Esc interrupt detection + 1M inference
        let lines = vec![
            json!({
                "type": "assistant",
                "sessionId": "s-42",
                "message": {
                    "model": "claude-opus-4-6",
                    "usage": { "input_tokens": 50000, "cache_read_input_tokens": 210000 },
                    "content": [{ "type": "text", "text": "Working on refactor" }]
                }
            })
            .to_string(),
            json!({
                "type": "user",
                "sessionId": "s-42",
                "message": { "content": "[Request interrupted by user]" }
            })
            .to_string(),
        ];
        let parsed = ClaudeCodeAdapter::parse_transcript_lines(&lines, Some("s-42"));
        assert!(parsed.interrupted_by_user);
        assert_eq!(parsed.context.unwrap().window_size, Some(1_000_000));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn scans_history_and_merge_installs_and_uninstalls_preserving_other_hooks() {
        let root = temp_root("claude-install");
        let claude_dir = root.join(".claude");
        let proj_dir = claude_dir.join("projects").join("-repo-toprail");
        std::fs::create_dir_all(&proj_dir).unwrap();

        // Seed existing settings.json with another tool's hook + custom statusLine.
        let existing_settings = json!({
            "theme": "dark",
            "statusLine": { "type": "command", "command": "claude-hud --compact", "padding": 1 },
            "hooks": {
                "PreToolUse": [{
                    "matcher": "*",
                    "hooks": [{ "type": "command", "command": "/usr/local/bin/other-tool-hook" }]
                }]
            }
        });
        std::fs::write(
            claude_dir.join("settings.json"),
            serde_json::to_string_pretty(&existing_settings).unwrap(),
        )
        .unwrap();

        // Seed a realistic session JSONL transcript.
        let transcript = proj_dir.join("11111111-2222-3333-4444-555555555555.jsonl");
        let jsonl = format!(
            "{}\n{}\n",
            json!({
                "type": "user",
                "sessionId": "11111111-2222-3333-4444-555555555555",
                "cwd": "/repo/toprail",
                "timestamp": "2026-11-30T10:00:00Z",
                "message": { "content": "Implement SQLite FTS5 search" }
            }),
            json!({
                "type": "assistant",
                "sessionId": "11111111-2222-3333-4444-555555555555",
                "cwd": "/repo/toprail",
                "timestamp": "2026-11-30T10:02:00Z",
                "message": {
                    "id": "msg_01",
                    "model": "claude-sonnet-4-6",
                    "usage": { "input_tokens": 10000, "output_tokens": 2000, "cache_read_input_tokens": 40000 },
                    "content": [{ "type": "text", "text": "Implemented BM25 search with unicode61 tokenizer." }]
                }
            })
        );
        std::fs::write(&transcript, jsonl).unwrap();

        let adapter = ClaudeCodeAdapter::with_paths(claude_dir.clone(), root.join("cfg"));

        // History scan + resume spec
        let history = adapter.scan_session_history(None).await;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].title, "Implement SQLite FTS5 search");
        assert!(history[0].cost_usd.unwrap() > 0.0);
        let resume = adapter
            .build_resume_command(&history[0], &ResumeOptions::default())
            .unwrap();
        assert_eq!(
            resume.args,
            vec!["--resume", "11111111-2222-3333-4444-555555555555"]
        );

        // Preview dry-run does not modify disk
        let ctx = HookInstallContext {
            hook_binary_path: PathBuf::from("/usr/local/bin/toprail-hook"),
            server_port: 0,
            dry_run: true,
            enable_statusline: true,
        };
        let preview = adapter.install_integration(&ctx).await.unwrap();
        assert_eq!(preview.status, InstallStatus::PreviewOnly);
        assert!(!preview.changes.is_empty());
        assert!(!claude_dir.join("settings.json.bak").exists());

        // Real install merges cleanly, writes .bak, preserves other tool hook + padding
        let mut real_ctx = ctx.clone();
        real_ctx.dry_run = false;
        let installed = adapter.install_integration(&real_ctx).await.unwrap();
        assert_eq!(installed.status, InstallStatus::Installed);
        assert!(claude_dir.join("settings.json.bak").exists());
        assert!(adapter.descriptor().integration_installed);

        let after_install: Value = serde_json::from_str(
            &std::fs::read_to_string(claude_dir.join("settings.json")).unwrap(),
        )
        .unwrap();
        let pre_tool = after_install["hooks"]["PreToolUse"].as_array().unwrap();
        assert_eq!(pre_tool.len(), 2); // other-tool-hook + toprail-hook
        assert_eq!(after_install["statusLine"]["padding"], 1);
        assert!(after_install["statusLine"]["command"]
            .as_str()
            .unwrap()
            .contains("toprail-hook statusline"));
        // Original statusLine must be stored in the shared map read by `toprail-hook statusline`.
        let saved_map: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("cfg/original_statusline.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(saved_map["claude_code"]["command"], "claude-hud --compact");
        assert_eq!(saved_map["claude_code"]["raw_config"]["padding"], 1);

        // Clean uninstall restores original statusLine and keeps other-tool-hook
        let uninstalled = adapter.uninstall_integration(&real_ctx).await.unwrap();
        assert_eq!(uninstalled.status, InstallStatus::Uninstalled);
        let after_uninstall: Value = serde_json::from_str(
            &std::fs::read_to_string(claude_dir.join("settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            after_uninstall["statusLine"]["command"].as_str(),
            Some("claude-hud --compact")
        );
        assert_eq!(after_uninstall["statusLine"]["padding"], 1);
        let saved_map: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("cfg/original_statusline.json")).unwrap(),
        )
        .unwrap();
        assert!(saved_map.get("claude_code").is_none());
        assert_eq!(
            after_uninstall["hooks"]["PreToolUse"]
                .as_array()
                .unwrap()
                .len(),
            1
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_claude_cli_usage_output_into_5h_and_7d_quota_windows() {
        let now = DateTime::parse_from_rfc3339("2026-10-22T01:00:00+08:00")
            .unwrap()
            .with_timezone(&Utc);
        let sample = "\
Current session: 60% used · resets Oct 22 at 4:29am (Asia/Singapore)\n\
Current week (all models): 11.5% used · resets Oct 27 at 4:59pm (Asia/Singapore)\n";

        let windows = ClaudeCodeAdapter::parse_claude_usage_cli_output(sample, now)
            .expect("should parse both 5h and 7d windows");
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].id, "five_hour");
        assert!((windows[0].used_percent - 60.0).abs() < 0.01);
        assert!(windows[0].resets_at.is_some());
        assert_eq!(windows[1].id, "seven_day");
        assert!((windows[1].used_percent - 11.5).abs() < 0.01);
        assert!(windows[1].resets_at.is_some());

        // API-key fallback (`/cost` output) must return None cleanly.
        let api_fallback = "Total cost: $0.0000\nUsage: 0 input, 0 output\n";
        assert!(ClaudeCodeAdapter::parse_claude_usage_cli_output(api_fallback, now).is_none());
    }

    #[tokio::test]
    async fn reads_legacy_claude_notch_statusline_dir_readonly_for_quota_rings() {
        let root = temp_root("claude-legacy-sl");
        let claude_dir = root.join(".claude");
        let cfg_dir = root.join("toprail");
        let legacy_dir = root.join("legacy-statusline");
        std::fs::create_dir_all(&claude_dir).unwrap();
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::create_dir_all(&legacy_dir).unwrap();

        let reset_5h = (Utc::now() + Duration::hours(3)).timestamp();
        let reset_7d = (Utc::now() + Duration::days(4)).timestamp();
        let legacy_file = legacy_dir.join("session-legacy.json");
        std::fs::write(
            &legacy_file,
            serde_json::to_string(&json!({
                "session_id": "legacy-1",
                "model": { "display_name": "claude-sonnet-4-6" },
                "rate_limits": {
                    "five_hour": { "used_percentage": 24.0, "resets_at": reset_5h },
                    "seven_day": { "used_percentage": 9.0, "resets_at": reset_7d }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let adapter = ClaudeCodeAdapter::with_paths(claude_dir, cfg_dir)
            .with_legacy_statusline_dir(Some(legacy_dir.clone()));
        let usage = adapter
            .fetch_usage_telemetry()
            .await
            .expect("should read legacy statusline quota windows");
        assert_eq!(usage.source, TelemetrySource::Statusline);
        assert_eq!(usage.cost_basis, CostBasis::SubscriptionQuota);
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.windows[0].id, "five_hour");
        assert!((usage.windows[0].used_percent - 24.0).abs() < 0.01);
        assert_eq!(usage.windows[1].id, "seven_day");
        // Strictly read-only: legacy file untouched.
        assert!(legacy_file.is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn passive_poll_skips_stale_errors_keeps_fresh_errors_and_classifies_active_tails() {
        let root = temp_root("claude-passive-errors");
        let claude_dir = root.join(".claude");
        let proj_dir = claude_dir.join("projects").join("-work-vibe");
        std::fs::create_dir_all(&proj_dir).unwrap();

        let now = Utc::now();

        // 1. Stale dead errored session (10m old, `model_not_found`) -> MUST be skipped.
        let stale_err_ts = (now - Duration::minutes(10)).to_rfc3339();
        std::fs::write(
            proj_dir.join("sess-stale-err.jsonl"),
            format!(
                "{}\n{}\n{}\n{}\n",
                json!({
                    "type": "api-request",
                    "sessionId": "sess-stale-err",
                    "cwd": "/work/vibe",
                    "timestamp": stale_err_ts
                }),
                json!({
                    "type": "assistant",
                    "isApiErrorMessage": true,
                    "error": "model_not_found",
                    "sessionId": "sess-stale-err",
                    "cwd": "/work/vibe",
                    "timestamp": stale_err_ts,
                    "message": {
                        "model": "<synthetic>",
                        "content": [{ "type": "text", "text": "There's an issue with the selected model (claude-opus-5-5)." }]
                    }
                }),
                json!({ "type": "last-prompt" }),
                json!({ "type": "cost-state" }),
            ),
        )
        .unwrap();

        // 2. Fresh errored session (60s old) -> MUST be kept with Error state & last_summary.
        let fresh_err_ts = (now - Duration::seconds(60)).to_rfc3339();
        std::fs::write(
            proj_dir.join("sess-fresh-err.jsonl"),
            format!(
                "{}\n{}\n",
                json!({
                    "type": "assistant",
                    "isApiErrorMessage": true,
                    "error": "rate_limit",
                    "sessionId": "sess-fresh-err",
                    "cwd": "/work/vibe",
                    "timestamp": fresh_err_ts,
                    "message": {
                        "model": "<synthetic>",
                        "content": [{ "type": "text", "text": "Rate limit exceeded, retry shortly." }]
                    }
                }),
                json!({ "type": "cost-state" }),
            ),
        )
        .unwrap();

        // 3. Active tool-running session: earlier assistant text + newer assistant tool_use -> RunningTool!
        let active_tool_ts = (now - Duration::seconds(10)).to_rfc3339();
        std::fs::write(
            proj_dir.join("sess-active-tool.jsonl"),
            format!(
                "{}\n{}\n{}\n",
                json!({
                    "type": "user",
                    "sessionId": "sess-active-tool",
                    "cwd": "/work/vibe",
                    "timestamp": (now - Duration::seconds(20)).to_rfc3339(),
                    "message": { "content": "Run cargo test" }
                }),
                json!({
                    "type": "assistant",
                    "sessionId": "sess-active-tool",
                    "cwd": "/work/vibe",
                    "timestamp": (now - Duration::seconds(15)).to_rfc3339(),
                    "message": {
                        "model": "claude-sonnet-4-6",
                        "content": [{ "type": "text", "text": "I'll run the workspace tests now." }]
                    }
                }),
                json!({
                    "type": "assistant",
                    "sessionId": "sess-active-tool",
                    "cwd": "/work/vibe",
                    "timestamp": active_tool_ts,
                    "message": {
                        "model": "claude-sonnet-4-6",
                        "stop_reason": "tool_use",
                        "content": [{
                            "type": "tool_use",
                            "id": "call_1",
                            "name": "Bash",
                            "input": { "command": "cargo test --workspace" }
                        }]
                    }
                }),
            ),
        )
        .unwrap();

        // 4. Active api-request after earlier assistant text + tool_result -> Thinking!
        let active_api_ts = (now - Duration::seconds(5)).to_rfc3339();
        std::fs::write(
            proj_dir.join("sess-active-api.jsonl"),
            format!(
                "{}\n{}\n{}\n",
                json!({
                    "type": "assistant",
                    "sessionId": "sess-active-api",
                    "cwd": "/work/vibe",
                    "timestamp": (now - Duration::seconds(12)).to_rfc3339(),
                    "message": {
                        "model": "claude-sonnet-4-6",
                        "content": [{ "type": "text", "text": "Checking output..." }]
                    }
                }),
                json!({
                    "type": "user",
                    "sessionId": "sess-active-api",
                    "cwd": "/work/vibe",
                    "timestamp": (now - Duration::seconds(8)).to_rfc3339(),
                    "message": {
                        "content": [{ "type": "tool_result", "tool_use_id": "call_1", "content": "ok" }]
                    }
                }),
                json!({
                    "type": "api-request",
                    "sessionId": "sess-active-api",
                    "cwd": "/work/vibe",
                    "timestamp": active_api_ts
                }),
            ),
        )
        .unwrap();

        // 5. Healthy completed turn ending with stop_hook_summary -> WaitingUser!
        let waiting_ts = (now - Duration::seconds(30)).to_rfc3339();
        std::fs::write(
            proj_dir.join("sess-waiting.jsonl"),
            format!(
                "{}\n{}\n",
                json!({
                    "type": "assistant",
                    "sessionId": "sess-waiting",
                    "cwd": "/work/vibe",
                    "timestamp": waiting_ts,
                    "message": {
                        "model": "claude-sonnet-4-6",
                        "stop_reason": "end_turn",
                        "content": [{ "type": "text", "text": "All tests pass." }]
                    }
                }),
                json!({
                    "type": "system",
                    "subtype": "stop_hook_summary",
                    "sessionId": "sess-waiting",
                    "timestamp": waiting_ts
                }),
            ),
        )
        .unwrap();

        // 6. Ancient transcript (2 hours old timestamp, recently touched file mtime) -> skipped!
        let ancient_ts = (now - Duration::hours(2)).to_rfc3339();
        std::fs::write(
            proj_dir.join("sess-ancient.jsonl"),
            format!(
                "{}\n{}\n",
                json!({
                    "type": "assistant",
                    "sessionId": "sess-ancient",
                    "cwd": "/work/vibe",
                    "timestamp": ancient_ts,
                    "message": { "content": [{ "type": "text", "text": "Old reply" }] }
                }),
                json!({ "type": "atis-latch" }),
            ),
        )
        .unwrap();

        let adapter = ClaudeCodeAdapter::with_paths(claude_dir, root.join("cfg"));
        let polled = adapter.poll_passive_sessions().await;

        let by_id: HashMap<&str, &AgentSession> =
            polled.iter().map(|s| (s.id.as_str(), s)).collect();

        // Stale error and ancient session must not appear in live passive sessions.
        assert!(!by_id.contains_key("sess-stale-err"));
        assert!(!by_id.contains_key("sess-ancient"));

        // Fresh error is kept with Error state and descriptive last_summary.
        let fresh_err = by_id
            .get("sess-fresh-err")
            .expect("fresh error should be kept");
        assert_eq!(
            fresh_err.state,
            SessionState::Error {
                code: AgentErrorCode::RateLimit
            }
        );
        assert_eq!(
            fresh_err.last_summary.as_deref(),
            Some("Rate limit exceeded, retry shortly.")
        );

        // Active tool session is RunningTool with Bash active_tool (not WaitingUser!).
        let active_tool = by_id
            .get("sess-active-tool")
            .expect("active tool session should be kept");
        assert_eq!(active_tool.state, SessionState::RunningTool);
        let tool = active_tool
            .active_tool
            .as_ref()
            .expect("active_tool should be populated");
        assert_eq!(tool.name, "Bash");
        assert_eq!(tool.category, ToolCategory::Shell);

        // Active api-request / tool_result session is Thinking (not WaitingUser!).
        let active_api = by_id
            .get("sess-active-api")
            .expect("active api-request session should be kept");
        assert_eq!(active_api.state, SessionState::Thinking);

        // Cleanly finished turn is WaitingUser.
        let waiting = by_id
            .get("sess-waiting")
            .expect("healthy waiting session should be kept");
        assert_eq!(waiting.state, SessionState::WaitingUser);
        assert_eq!(waiting.last_summary.as_deref(), Some("All tests pass."));

        // Also check direct api-request right after assistant text (no intervening user line) -> Thinking.
        let direct_api_tail = ClaudeCodeAdapter::parse_transcript_lines(
            &[
                json!({
                    "type": "assistant",
                    "sessionId": "s-direct",
                    "message": { "content": [{ "type": "text", "text": "Continuing..." }] }
                })
                .to_string(),
                json!({
                    "type": "api-request",
                    "sessionId": "s-direct",
                    "timestamp": now.to_rfc3339()
                })
                .to_string(),
            ],
            Some("s-direct"),
        );
        assert_eq!(direct_api_tail.inferred_state, Some(SessionState::Thinking));

        let _ = std::fs::remove_dir_all(&root);
    }
}
