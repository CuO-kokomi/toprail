use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use chrono::{DateTime, Duration, FixedOffset, NaiveDateTime, TimeZone, Utc};
use serde_json::{json, Map, Value};
use toprail_core::{
    config_dir, ActiveTool, AgentAdapter, AgentCapabilities, AgentDescriptor, AgentId,
    AgentSession, AgentUsageSnapshot, CoreError, CostBasis, HookInstallContext, InstallReport,
    InstallStatus, NormalizedAgentEvent, PricingTable, QuotaWindow, QuotaWindowKind, RawHookEvent,
    ResumeOptions, SessionHistoryEntry, SessionState, SpawnSpec, TelemetrySource, TokenTotals,
};

use crate::common::{
    base_session, clamp_chars, classify_error_code, classify_tool, collect_files_recursive,
    default_magpie_quota_cache_paths, extract_tool_target, file_mtime_utc, first_str,
    is_stale_passive_error, is_toprail_command, json_u64, parse_timestamp, project_name_from_cwd,
    quota_http_client, quote_cli_arg, read_json_object_or_empty, read_magpie_cached_quota,
    read_tail_lines, sanitize_summary, write_json_with_backup,
};

const WORKBUDDY_HOOK_EVENTS: &[(&str, bool)] = &[
    ("SessionStart", false),
    ("UserPromptSubmit", false),
    ("PreToolUse", false),
    ("PostToolUse", false),
    ("Stop", false),
];

const WORKBUDDY_CN_ENDPOINT: &str = "https://copilot.tencent.com";
const WORKBUDDY_AI_ENDPOINT: &str = "https://www.workbuddy.ai";
const WORKBUDDY_USER_AGENT: &str = "WorkBuddy/5.5.6";

/// Internal read-only session credentials loaded from WorkBuddy's local auth file.
/// Intentionally does not derive `Debug` to prevent accidental token serialization.
#[derive(Clone)]
struct WorkBuddyCreds {
    uid: String,
    access_token: String,
    domain: String,
    endpoint: &'static str,
    billing_lang: &'static str,
}

/// First-class adapter for WorkBuddy / WorkBuddy AI / CodeBuddy.
///
/// Supports:
/// - Multi-path local install detection (`~/.workbuddy-ai`, `~/.workbuddy`, `~/.codebuddy`,
///   macOS `WorkBuddy.app`/`CodeBuddy.app`, and `workbuddy`/`codebuddy` CLI binaries)
/// - Merge-safe Claude-compatible hooks (`settings.json`) with `.bak` backup & clean uninstall
/// - Read-only session history & passive activity scanning (`projects/**/*.jsonl`, `sessions/**`)
/// - Magpie-inspired read-only billing quota reading (plus optional `~/.config/magpie/quotas.json` fallback)
#[derive(Debug, Clone)]
pub struct WorkBuddyAdapter {
    config_dirs: Vec<PathBuf>,
    auth_files: Vec<(PathBuf, &'static str, &'static str)>,
    magpie_cache_paths: Vec<PathBuf>,
    binary_override: Option<PathBuf>,
    allow_network: bool,
    pricing: PricingTable,
}

impl Default for WorkBuddyAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkBuddyAdapter {
    pub fn new() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let mut config_dirs = Vec::new();
        if let Ok(env_dir) = std::env::var("WORKBUDDY_CONFIG_DIR") {
            let trimmed = env_dir.trim();
            if !trimmed.is_empty() {
                config_dirs.push(PathBuf::from(trimmed));
            }
        }
        config_dirs.push(home.join(".workbuddy-ai"));
        config_dirs.push(home.join(".workbuddy"));
        config_dirs.push(home.join(".codebuddy"));

        let auth_base = default_workbuddy_auth_dir(&home);
        let auth_files = vec![
            (
                auth_base.join("workbuddy-desktop.info"),
                WORKBUDDY_CN_ENDPOINT,
                "zh",
            ),
            (
                auth_base.join("workbuddy-desktop-ai.info"),
                WORKBUDDY_AI_ENDPOINT,
                "en",
            ),
        ];

        let pricing = PricingTable::load_from_dir(&config_dir(), Utc::now());
        Self {
            config_dirs,
            auth_files,
            magpie_cache_paths: default_magpie_quota_cache_paths(),
            binary_override: None,
            allow_network: true,
            pricing,
        }
    }

    /// Creates an isolated adapter rooted at custom paths (offline by default for deterministic tests).
    pub fn with_paths(config_dir_path: PathBuf) -> Self {
        Self {
            config_dirs: vec![config_dir_path],
            auth_files: Vec::new(),
            magpie_cache_paths: Vec::new(),
            binary_override: None,
            allow_network: false,
            pricing: PricingTable::with_builtin_defaults(),
        }
    }

    pub fn with_auth_and_cache(
        mut self,
        auth_files: Vec<(PathBuf, &'static str, &'static str)>,
        magpie_cache_paths: Vec<PathBuf>,
    ) -> Self {
        self.auth_files = auth_files;
        self.magpie_cache_paths = magpie_cache_paths;
        self
    }

    pub fn with_binary_override(mut self, binary: Option<PathBuf>) -> Self {
        self.binary_override = binary;
        self
    }

    fn active_config_dir(&self) -> PathBuf {
        self.config_dirs
            .iter()
            .find(|d| d.exists())
            .cloned()
            .unwrap_or_else(|| {
                self.config_dirs
                    .first()
                    .cloned()
                    .unwrap_or_else(|| PathBuf::from(".workbuddy-ai"))
            })
    }

    fn settings_path(&self) -> PathBuf {
        self.active_config_dir().join("settings.json")
    }

    fn resolve_binary(&self) -> Option<PathBuf> {
        if let Some(over) = &self.binary_override {
            return Some(over.clone());
        }
        for name in ["workbuddy", "codebuddy"] {
            if let Ok(found) = which::which(name) {
                return Some(found);
            }
        }
        #[cfg(windows)]
        {
            for name in [
                "workbuddy.exe",
                "workbuddy.cmd",
                "codebuddy.exe",
                "codebuddy.cmd",
            ] {
                if let Ok(found) = which::which(name) {
                    return Some(found);
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            let mut app_candidates = vec![
                PathBuf::from("/Applications/WorkBuddy.app"),
                PathBuf::from("/Applications/WorkBuddy AI.app"),
                PathBuf::from("/Applications/CodeBuddy.app"),
            ];
            if let Some(home) = dirs::home_dir() {
                app_candidates.push(home.join("Applications/WorkBuddy.app"));
                app_candidates.push(home.join("Applications/WorkBuddy AI.app"));
                app_candidates.push(home.join("Applications/CodeBuddy.app"));
            }
            if let Some(app) = app_candidates.into_iter().find(|p| p.exists()) {
                return Some(app);
            }
        }
        None
    }

    fn is_integration_installed(&self) -> bool {
        self.config_dirs.iter().any(|dir| {
            let path = dir.join("settings.json");
            let Ok((_, root)) = read_json_object_or_empty(&path) else {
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
        })
    }

    fn collect_session_files(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut seen_dirs: HashSet<PathBuf> = HashSet::new();

        for dir in &self.config_dirs {
            let canonical = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
            if !seen_dirs.insert(canonical) {
                continue;
            }
            for sub in ["projects", "sessions"] {
                let root = dir.join(sub);
                if root.exists() {
                    collect_files_recursive(
                        &root,
                        &|p| {
                            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                            (ext == "jsonl" || ext == "json")
                                && !name.ends_with(".meta.json")
                                && name != "models.json"
                                && name != "settings.json"
                        },
                        &mut files,
                    );
                }
            }
        }
        files
    }

    fn read_local_creds(&self, now: DateTime<Utc>) -> Option<WorkBuddyCreds> {
        let now_ms = now.timestamp_millis();
        for (path, endpoint, billing_lang) in &self.auth_files {
            if let Some(creds) = read_workbuddy_auth_file(path, endpoint, billing_lang, now_ms) {
                return Some(creds);
            }
        }
        None
    }

    async fn fetch_remote_quota(&self, now: DateTime<Utc>) -> Option<AgentUsageSnapshot> {
        if !self.allow_network {
            return None;
        }
        let creds = self.read_local_creds(now)?;
        let client = quota_http_client()?;

        let summary_url = format!("{}/billing/meter/get-user-resource-summary", creds.endpoint);
        let resp = client
            .post(&summary_url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .header("User-Agent", WORKBUDDY_USER_AGENT)
            .header("Authorization", format!("Bearer {}", creds.access_token))
            .header("X-User-Id", &creds.uid)
            .header("X-Domain", &creds.domain)
            .header("X-Product", "SaaS")
            .header("X-IDE-Type", "WorkBuddy")
            .header("Accept-Language", creds.billing_lang)
            .json(&json!({}))
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }
        let summary_json: Value = resp.json().await.ok()?;
        parse_workbuddy_resource_summary(&summary_json, now)
    }

    fn compute_local_today_usage(&self, now: DateTime<Utc>) -> Option<AgentUsageSnapshot> {
        let start_of_today = now
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .map(|naive| DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc))
            .unwrap_or(now - Duration::hours(24));

        let mut tokens_today = TokenTotals::default();
        let mut cost_today_usd = 0.0;
        let mut active_model: Option<(DateTime<Utc>, String)> = None;

        for path in self.collect_session_files() {
            if let Some(mtime) = file_mtime_utc(&path) {
                if mtime < start_of_today {
                    continue;
                }
            }
            if let Some(parsed) = parse_workbuddy_session_file(&path, &self.pricing) {
                if parsed.entry.updated_at >= start_of_today {
                    tokens_today += parsed.entry.tokens;
                    cost_today_usd += parsed.entry.cost_usd.unwrap_or(0.0);
                    if let Some(model) = parsed.entry.model {
                        let replace = active_model
                            .as_ref()
                            .map_or(true, |(ts, _)| parsed.entry.updated_at >= *ts);
                        if replace {
                            active_model = Some((parsed.entry.updated_at, model));
                        }
                    }
                }
            }
        }

        if tokens_today.total_tokens() == 0 && cost_today_usd <= 0.0 {
            return None;
        }

        Some(AgentUsageSnapshot {
            agent_id: AgentId::WorkBuddy,
            windows: Vec::new(),
            tokens_today,
            cost_today_usd: (cost_today_usd > 0.0).then_some(cost_today_usd),
            cost_basis: CostBasis::ApiEquivalent,
            plan_tier: None,
            active_model: active_model.map(|(_, m)| m),
            source: TelemetrySource::LocalLogs,
            updated_at: now,
        })
    }
}

#[async_trait]
impl AgentAdapter for WorkBuddyAdapter {
    fn id(&self) -> AgentId {
        AgentId::WorkBuddy
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary_path = toprail_core::installation::detected_agent(
            &self.id(),
            self.binary_override.as_deref(),
            self.resolve_binary(),
        )
        .map(|p| p.to_string_lossy().into_owned());
        AgentDescriptor {
            id: AgentId::WorkBuddy,
            icon_key: "workbuddy".to_string(),
            accent_token: "agent-workbuddy".to_string(),
            capabilities: AgentCapabilities {
                live_status: true,
                tool_detail: true,
                bidirectional_approval: false,
                interactive_questions: false,
                context_window: false,
                prompt_cache_ttl: false,
                rate_limit_quota: true,
                token_cost_telemetry: true,
                session_history: true,
                session_resume: false,
                terminal_focus: false,
                subagent_tracking: false,
            },
            installed: binary_path.is_some(),
            integration_installed: self.is_integration_installed(),
            version: None,
            binary_path,
        }
    }

    async fn normalize_hook_event(&self, raw: RawHookEvent) -> Option<NormalizedAgentEvent> {
        let obj = raw.payload.as_object()?;
        let session_id = raw
            .session_id
            .clone()
            .or_else(|| {
                first_str(obj, &["session_id", "sessionId", "conversation_id"]).map(str::to_string)
            })
            .unwrap_or_else(|| "workbuddy-default".to_string());
        let cwd = raw
            .cwd
            .clone()
            .or_else(|| first_str(obj, &["cwd", "workspace", "project_dir"]).map(str::to_string));
        let now = raw.received_at;

        let event = raw.event_name.trim();
        let make_session = |state: SessionState| {
            let mut s = base_session(
                AgentId::WorkBuddy,
                session_id.clone(),
                state,
                cwd.clone(),
                raw.pid,
                now,
            );
            s.model = first_str(obj, &["model", "model_id"]).map(str::to_string);
            s
        };

        match event {
            "SessionStart" => Some(NormalizedAgentEvent::SessionUpdated {
                session: make_session(SessionState::Idle),
            }),
            "UserPromptSubmit" => Some(NormalizedAgentEvent::SessionUpdated {
                session: make_session(SessionState::Thinking),
            }),
            "PreToolUse" => {
                let tool_name = first_str(obj, &["tool_name", "toolName", "name"])
                    .unwrap_or("tool")
                    .to_string();
                let args = obj
                    .get("tool_input")
                    .or_else(|| obj.get("toolInput"))
                    .or_else(|| obj.get("arguments"))
                    .unwrap_or(&Value::Null);
                let mut session = make_session(SessionState::RunningTool);
                session.active_tool = Some(ActiveTool {
                    category: classify_tool(&tool_name),
                    target: extract_tool_target(&tool_name, args),
                    name: tool_name,
                    started_at: now,
                });
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "PostToolUse" => Some(NormalizedAgentEvent::SessionUpdated {
                session: make_session(SessionState::Thinking),
            }),
            "PostToolUseFailure" => {
                let err_raw = first_str(obj, &["error", "message", "reason"]).unwrap_or("");
                let code = classify_error_code(err_raw);
                Some(NormalizedAgentEvent::SessionUpdated {
                    session: make_session(SessionState::Error { code }),
                })
            }
            "Stop" => {
                let mut session = make_session(SessionState::WaitingUser);
                session.last_summary = first_str(obj, &["last_assistant_message", "summary"])
                    .map(|s| sanitize_summary(s, 120));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "SessionEnd" => Some(NormalizedAgentEvent::SessionEnded {
                agent_id: AgentId::WorkBuddy,
                session_id,
            }),
            _ => None,
        }
    }

    async fn poll_passive_sessions(&self) -> Vec<AgentSession> {
        let now = Utc::now();
        let cutoff = now - Duration::minutes(10);
        let mut sessions = Vec::new();
        let mut seen = HashSet::new();

        for path in self.collect_session_files() {
            let Some(mtime) = file_mtime_utc(&path) else {
                continue;
            };
            if mtime < cutoff {
                continue;
            }
            let Some(parsed) = parse_workbuddy_session_file(&path, &self.pricing) else {
                continue;
            };
            if !seen.insert(parsed.entry.id.clone()) {
                continue;
            }
            if is_stale_passive_error(&parsed.inferred_state, parsed.entry.updated_at, now) {
                continue;
            }

            let mut session = base_session(
                AgentId::WorkBuddy,
                parsed.entry.id,
                parsed.inferred_state,
                (!parsed.entry.cwd.is_empty()).then_some(parsed.entry.cwd),
                None,
                parsed.entry.updated_at,
            );
            session.started_at = parsed.entry.started_at;
            session.model = parsed.entry.model;
            session.active_tool = parsed.active_tool;
            session.transcript_path = Some(parsed.entry.source_path);
            session.last_summary = parsed.entry.snippet;
            session.turn_tokens =
                (parsed.entry.tokens.total_tokens() > 0).then_some(parsed.entry.tokens);
            session.estimated_cost_usd = parsed.entry.cost_usd;
            sessions.push(session);
        }

        sessions
    }

    async fn fetch_usage_telemetry(&self) -> Option<AgentUsageSnapshot> {
        let now = Utc::now();
        let local = self.compute_local_today_usage(now);

        let remote = match self.fetch_remote_quota(now).await {
            Some(snap) => Some(snap),
            None => read_magpie_cached_quota(
                AgentId::WorkBuddy,
                &["workbuddy", "workbuddy-ai", "workbuddy-plugin", "codebuddy"],
                &self.magpie_cache_paths,
                now,
            ),
        };

        match (remote, local) {
            (Some(mut q), Some(l)) => {
                q.tokens_today = l.tokens_today;
                q.cost_today_usd = l.cost_today_usd;
                if q.active_model.is_none() {
                    q.active_model = l.active_model;
                }
                Some(q)
            }
            (Some(q), None) => Some(q),
            (None, Some(l)) => Some(l),
            (None, None) => None,
        }
    }

    async fn scan_session_history(&self, since: Option<DateTime<Utc>>) -> Vec<SessionHistoryEntry> {
        let mut by_id: HashMap<String, SessionHistoryEntry> = HashMap::new();
        for path in self.collect_session_files() {
            if let (Some(cutoff), Some(mtime)) = (since, file_mtime_utc(&path)) {
                if mtime < cutoff {
                    continue;
                }
            }
            let Some(parsed) = parse_workbuddy_session_file(&path, &self.pricing) else {
                continue;
            };
            if let Some(cutoff) = since {
                if parsed.entry.updated_at < cutoff {
                    continue;
                }
            }
            let replace = by_id.get(&parsed.entry.id).map_or(true, |existing| {
                parsed.entry.updated_at > existing.updated_at
            });
            if replace {
                by_id.insert(parsed.entry.id.clone(), parsed.entry);
            }
        }
        let mut entries: Vec<SessionHistoryEntry> = by_id.into_values().collect();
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
        let settings_path = self.settings_path();
        let (before_raw, mut root) = read_json_object_or_empty(&settings_path)?;
        let root_obj = root
            .as_object_mut()
            .ok_or_else(|| CoreError::InvalidConfig {
                detail: "workbuddy_settings_not_object".to_string(),
            })?;

        let hooks_obj = root_obj
            .entry("hooks".to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !hooks_obj.is_object() {
            *hooks_obj = Value::Object(Map::new());
        }
        let hooks_map = hooks_obj.as_object_mut().expect("ensured object");

        let bin = quote_cli_arg(&ctx.hook_binary_path.display().to_string());
        for &(event_name, blocking) in WORKBUDDY_HOOK_EVENTS {
            let blocking_flag = if blocking { " --blocking" } else { "" };
            let cmd = format!("{bin} hook --agent workbuddy --event {event_name}{blocking_flag}");
            let desired = json!({
                "matcher": "",
                "hooks": [{
                    "type": "command",
                    "command": cmd,
                }]
            });
            let arr = hooks_map
                .entry(event_name.to_string())
                .or_insert_with(|| Value::Array(Vec::new()));
            if !arr.is_array() {
                *arr = Value::Array(Vec::new());
            }
            let groups = arr.as_array_mut().expect("ensured array");
            if let Some(pos) = groups.iter().position(group_contains_toprail) {
                groups[pos] = desired;
            } else {
                groups.push(desired);
            }
        }

        match write_json_with_backup(&settings_path, &before_raw, &root, ctx.dry_run)? {
            Some(change) => Ok(InstallReport {
                agent_id: AgentId::WorkBuddy,
                status: if ctx.dry_run {
                    InstallStatus::PreviewOnly
                } else {
                    InstallStatus::Installed
                },
                changes: vec![change],
            }),
            None => Ok(InstallReport {
                agent_id: AgentId::WorkBuddy,
                status: InstallStatus::AlreadyInstalled,
                changes: Vec::new(),
            }),
        }
    }

    async fn uninstall_integration(
        &self,
        ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError> {
        let settings_path = self.settings_path();
        if !settings_path.exists() {
            return Ok(InstallReport {
                agent_id: AgentId::WorkBuddy,
                status: InstallStatus::Uninstalled,
                changes: Vec::new(),
            });
        }

        let (before_raw, mut root) = read_json_object_or_empty(&settings_path)?;
        if let Some(hooks_map) = root.get_mut("hooks").and_then(Value::as_object_mut) {
            let mut empty_keys = Vec::new();
            for (k, v) in hooks_map.iter_mut() {
                if let Some(arr) = v.as_array_mut() {
                    arr.retain(|entry| !group_contains_toprail(entry));
                    if arr.is_empty() {
                        empty_keys.push(k.clone());
                    }
                }
            }
            for k in empty_keys {
                hooks_map.remove(&k);
            }
        }

        match write_json_with_backup(&settings_path, &before_raw, &root, ctx.dry_run)? {
            Some(change) => Ok(InstallReport {
                agent_id: AgentId::WorkBuddy,
                status: if ctx.dry_run {
                    InstallStatus::PreviewOnly
                } else {
                    InstallStatus::Uninstalled
                },
                changes: vec![change],
            }),
            None => Ok(InstallReport {
                agent_id: AgentId::WorkBuddy,
                status: InstallStatus::Uninstalled,
                changes: Vec::new(),
            }),
        }
    }
}

fn default_workbuddy_auth_dir(home: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    let base = home.join("Library/Application Support/CodeBuddyExtension");
    #[cfg(target_os = "windows")]
    let base = std::env::var("LOCALAPPDATA")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("AppData/Local"))
        .join("CodeBuddyExtension");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let base = home.join(".local/share/CodeBuddyExtension");

    base.join("Data").join("Public").join("auth")
}

fn read_workbuddy_auth_file(
    path: &Path,
    endpoint: &'static str,
    billing_lang: &'static str,
    now_ms: i64,
) -> Option<WorkBuddyCreds> {
    let raw = std::fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let uid = val
        .get("account")
        .and_then(|a| a.get("uid"))
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    // Plain-string accessToken only; encrypted credential-protection objects are skipped cleanly.
    let access_token = val
        .get("auth")
        .and_then(|a| a.get("accessToken"))
        .and_then(Value::as_str)?
        .trim()
        .to_string();
    if uid.is_empty() || access_token.is_empty() {
        return None;
    }

    let expires_at = val
        .get("auth")
        .and_then(|a| a.get("expiresAt"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if expires_at > 0 && expires_at <= now_ms {
        return None;
    }

    let domain = val
        .get("auth")
        .and_then(|a| a.get("domain"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    Some(WorkBuddyCreds {
        uid,
        access_token,
        domain,
        endpoint,
        billing_lang,
    })
}

/// Pure parser for WorkBuddy `/billing/meter/get-user-resource-summary` responses.
pub fn parse_workbuddy_resource_summary(
    root: &Value,
    now: DateTime<Utc>,
) -> Option<AgentUsageSnapshot> {
    if let Some(code) = root.get("code").and_then(Value::as_i64) {
        if code != 0 {
            return None;
        }
    }
    let data = root.get("data").unwrap_or(root);
    let obj = data.as_object()?;

    let is_paid = obj
        .get("IsPaidUser")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let plan_tier = first_str(obj, &["PlanName", "SubscriptionName"])
        .map(str::to_string)
        .or_else(|| Some(if is_paid { "Pro" } else { "Free" }.to_string()));

    let mut plan_used = 0.0f64;
    let mut plan_total = 0.0f64;
    let mut extra_used = 0.0f64;
    let mut extra_total = 0.0f64;
    let mut daily_used = 0.0f64;
    let mut daily_total = 0.0f64;
    let mut plan_resets_at: Option<DateTime<Utc>> = None;

    let sub_code = first_str(obj, &["SubscriptionPackageCode"]);

    if let Some(groups) = obj.get("CreditGroups").and_then(Value::as_array) {
        for g in groups {
            let total = parse_capacity(g.get("CycleTotalCapacity"));
            if total <= 0.0 {
                continue;
            }
            let used = parse_capacity(g.get("CycleUsedCapacity"));
            let kind = g.get("Kind").and_then(Value::as_str).unwrap_or("");
            if kind == "plan_base" {
                plan_total += total;
                plan_used += used;
            } else if kind.contains("daily") {
                daily_total += total;
                daily_used += used;
            } else {
                extra_total += total;
                extra_used += used;
            }
        }
    }

    if let Some(packages) = obj.get("Packages").and_then(Value::as_array) {
        let had_groups = plan_total > 0.0 || extra_total > 0.0 || daily_total > 0.0;
        for pkg in packages {
            let pkg_code = pkg.get("PackageCode").and_then(Value::as_str).unwrap_or("");
            if plan_resets_at.is_none()
                && (sub_code.is_some_and(|c| c == pkg_code) || sub_code.is_none())
            {
                plan_resets_at = parse_workbuddy_reset_time(pkg);
            }
            if had_groups {
                continue;
            }
            let total = parse_capacity(pkg.get("CycleTotalCapacity"));
            if total <= 0.0 {
                continue;
            }
            let used = parse_capacity(pkg.get("CycleUsedCapacity"));
            let cap_type = pkg
                .get("CapacityType")
                .and_then(Value::as_str)
                .unwrap_or("");
            if cap_type.eq_ignore_ascii_case("SLICE") || pkg_code.contains("daily") {
                daily_total += total;
                daily_used += used;
            } else if sub_code.is_some_and(|c| c == pkg_code) || plan_total == 0.0 {
                plan_total += total;
                plan_used += used;
            } else {
                extra_total += total;
                extra_used += used;
            }
        }
    }

    let mut windows = Vec::new();
    if plan_total > 0.0 {
        windows.push(QuotaWindow {
            id: "monthly_credits".to_string(),
            kind: QuotaWindowKind::Monthly,
            used_percent: ((plan_used / plan_total) * 100.0).clamp(0.0, 100.0),
            resets_at: plan_resets_at,
        });
    }
    if daily_total > 0.0 {
        windows.push(QuotaWindow {
            id: "daily_credits".to_string(),
            kind: QuotaWindowKind::Daily,
            used_percent: ((daily_used / daily_total) * 100.0).clamp(0.0, 100.0),
            resets_at: None,
        });
    }
    if extra_total > 0.0 {
        windows.push(QuotaWindow {
            id: "extra_credits".to_string(),
            kind: QuotaWindowKind::ModelPool {
                pool_key: "extra_credits".to_string(),
            },
            used_percent: ((extra_used / extra_total) * 100.0).clamp(0.0, 100.0),
            resets_at: None,
        });
    }

    if windows.is_empty() {
        return None;
    }

    Some(AgentUsageSnapshot {
        agent_id: AgentId::WorkBuddy,
        windows,
        tokens_today: TokenTotals::default(),
        cost_today_usd: None,
        cost_basis: CostBasis::SubscriptionQuota,
        plan_tier,
        active_model: None,
        source: TelemetrySource::OfficialCli,
        updated_at: now,
    })
}

fn parse_capacity(val: Option<&Value>) -> f64 {
    match val {
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(0.0),
        Some(Value::String(s)) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(0.0),
        _ => 0.0,
    }
}

fn parse_workbuddy_reset_time(pkg: &Value) -> Option<DateTime<Utc>> {
    if let Some(end_ms) = pkg.get("DeductionEndTime").and_then(parse_timestamp) {
        return Some(end_ms);
    }
    for key in ["CycleEndTime", "ExpiredTime"] {
        if let Some(s) = pkg.get(key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
                return Some(dt.with_timezone(&Utc));
            }
            if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S") {
                if let Some(tz) = FixedOffset::east_opt(8 * 3600) {
                    if let Some(dt) = tz.from_local_datetime(&naive).single() {
                        return Some(dt.with_timezone(&Utc));
                    }
                }
            }
        }
    }
    None
}

struct ParsedWorkBuddySession {
    entry: SessionHistoryEntry,
    inferred_state: SessionState,
    active_tool: Option<ActiveTool>,
}

fn parse_workbuddy_session_file(
    path: &Path,
    pricing: &PricingTable,
) -> Option<ParsedWorkBuddySession> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let stem = path.file_stem().and_then(|s| s.to_str())?.to_string();
    let mtime = file_mtime_utc(path).unwrap_or_else(Utc::now);

    let mut session_id = stem.clone();
    let mut cwd = read_sibling_meta_cwd(path).unwrap_or_default();
    let mut title: Option<String> = None;
    let mut first_user: Option<String> = None;
    let mut last_assistant: Option<String> = None;
    let mut model: Option<String> = None;
    let mut tokens = TokenTotals::default();
    let mut message_count = 0u32;
    let mut started_at: Option<DateTime<Utc>> = None;
    let mut updated_at: Option<DateTime<Utc>> = None;
    let mut inferred_state = SessionState::Idle;
    let mut active_tool: Option<ActiveTool> = None;
    let mut seen_msg_ids: HashSet<String> = HashSet::new();

    if ext == "json" {
        let raw = std::fs::read_to_string(path).ok()?;
        let val: Value = serde_json::from_str(&raw).ok()?;
        let obj = val.as_object()?;
        if let Some(id) = first_str(obj, &["sessionId", "session_id", "id"]) {
            session_id = id.to_string();
        }
        if cwd.is_empty() {
            if let Some(c) = first_str(obj, &["cwd", "workspace", "directory"]) {
                cwd = c.to_string();
            }
        }
        title = first_str(obj, &["title", "name"]).map(|s| sanitize_summary(s, 96));
        model = first_str(obj, &["model", "modelId"]).map(str::to_string);
        started_at = obj
            .get("createdAt")
            .or_else(|| obj.get("startedAt"))
            .and_then(parse_timestamp);
        updated_at = obj
            .get("updatedAt")
            .or_else(|| obj.get("lastUpdated"))
            .and_then(parse_timestamp);

        if let Some(msgs) = obj.get("messages").and_then(Value::as_array) {
            for msg in msgs {
                if let Some(mobj) = msg.as_object() {
                    message_count = message_count.saturating_add(1);
                    let role = first_str(mobj, &["role", "type"]).unwrap_or("");
                    if let Some(text) = extract_text_content(mobj.get("content")) {
                        if role == "user" && first_user.is_none() {
                            first_user = Some(sanitize_summary(&text, 96));
                        } else if role == "assistant" {
                            last_assistant = Some(sanitize_summary(&text, 120));
                            inferred_state = SessionState::WaitingUser;
                        }
                    }
                    if let Some(u) = mobj.get("usage") {
                        add_workbuddy_usage(u, &mut tokens);
                    }
                }
            }
        }
    } else {
        let file = File::open(path).ok()?;
        let reader = BufReader::new(file);
        for line in reader.lines().map_while(Result::ok) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            let Some(obj) = val.as_object() else {
                continue;
            };

            if let Some(sid) = first_str(obj, &["sessionId", "session_id"]) {
                session_id = sid.to_string();
            }
            if cwd.is_empty() {
                if let Some(c) = first_str(obj, &["cwd", "workspace"]) {
                    cwd = c.to_string();
                }
            }
            if let Some(ts) = obj
                .get("timestamp")
                .or_else(|| obj.get("createdAt"))
                .and_then(parse_timestamp)
            {
                if started_at.map_or(true, |s| ts < s) {
                    started_at = Some(ts);
                }
                if updated_at.map_or(true, |u| ts > u) {
                    updated_at = Some(ts);
                }
            }

            let kind = first_str(obj, &["type"]).unwrap_or("");
            match kind {
                "ai-title" | "custom-title" => {
                    if let Some(t) = first_str(obj, &["title", "text", "name"]) {
                        title = Some(sanitize_summary(t, 96));
                    }
                }
                "function_call" => {
                    let tname = first_str(obj, &["name", "tool_name"]).unwrap_or("tool");
                    let args = obj.get("arguments").unwrap_or(&Value::Null);
                    inferred_state = SessionState::RunningTool;
                    active_tool = Some(ActiveTool {
                        category: classify_tool(tname),
                        target: extract_tool_target(tname, args),
                        name: tname.to_string(),
                        started_at: updated_at.unwrap_or(mtime),
                    });
                }
                "function_call_result" => {
                    inferred_state = SessionState::Thinking;
                    active_tool = None;
                }
                "reasoning" => {
                    inferred_state = SessionState::Thinking;
                }
                _ => {
                    let role = first_str(obj, &["role"]).unwrap_or(kind);
                    let content_val = obj
                        .get("content")
                        .or_else(|| obj.get("message").and_then(|m| m.get("content")));
                    if let Some(text) = extract_text_content(content_val) {
                        if role == "user" {
                            message_count = message_count.saturating_add(1);
                            if first_user.is_none() {
                                first_user = Some(sanitize_summary(&text, 96));
                            }
                            inferred_state = SessionState::Thinking;
                            active_tool = None;
                        } else if role == "assistant" {
                            message_count = message_count.saturating_add(1);
                            last_assistant = Some(sanitize_summary(&text, 120));
                            inferred_state = SessionState::WaitingUser;
                            active_tool = None;
                        }
                    }
                }
            }

            if let Some(m) = first_str(obj, &["model"]).or_else(|| {
                obj.get("providerData")
                    .and_then(Value::as_object)
                    .and_then(|pd| first_str(pd, &["model", "modelId"]))
            }) {
                model = Some(m.to_string());
            }

            // Deduplicate usage by providerData.messageId when present.
            let pd = obj.get("providerData").and_then(Value::as_object);
            let msg_id = pd.and_then(|p| first_str(p, &["messageId", "id"]));
            let usage_val = pd
                .and_then(|p| p.get("usage"))
                .or_else(|| obj.get("usage"))
                .or_else(|| obj.get("message").and_then(|m| m.get("usage")));
            if let Some(u) = usage_val {
                let should_add = match msg_id {
                    Some(id) => seen_msg_ids.insert(id.to_string()),
                    None => true,
                };
                if should_add {
                    add_workbuddy_usage(u, &mut tokens);
                }
            }
        }
        // Fallback tail scan if file was huge and missed state: already handled in streaming pass above.
        let _ = read_tail_lines;
    }

    if message_count == 0 && tokens.total_tokens() == 0 && title.is_none() {
        return None;
    }

    let final_started = started_at.unwrap_or(mtime);
    let final_updated = updated_at.unwrap_or(mtime);
    let project_name = project_name_from_cwd(&cwd).unwrap_or_else(|| "WorkBuddy".to_string());
    let final_title = title
        .or(first_user)
        .unwrap_or_else(|| clamp_chars(&session_id, 48));
    let cost_usd = model
        .as_deref()
        .and_then(|m| pricing.calculate_cost_usd(m, &tokens));

    Some(ParsedWorkBuddySession {
        entry: SessionHistoryEntry {
            id: session_id,
            agent_id: AgentId::WorkBuddy,
            cwd,
            project_name,
            title: final_title,
            snippet: last_assistant,
            model,
            tokens,
            cost_usd,
            message_count,
            started_at: final_started,
            updated_at: final_updated,
            source_path: path.display().to_string(),
            resumable: false,
        },
        inferred_state,
        active_tool,
    })
}

fn read_sibling_meta_cwd(jsonl_path: &Path) -> Option<String> {
    let stem = jsonl_path.file_stem()?.to_str()?;
    let meta_path = jsonl_path.with_file_name(format!("{stem}.meta.json"));
    let raw = std::fs::read_to_string(meta_path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    first_str(val.as_object()?, &["cwd", "workspace", "directory"]).map(str::to_string)
}

fn extract_text_content(val: Option<&Value>) -> Option<String> {
    let val = val?;
    if let Some(s) = val.as_str() {
        let t = s.trim();
        return (!t.is_empty()).then_some(t.to_string());
    }
    if let Some(arr) = val.as_array() {
        let mut parts = Vec::new();
        for item in arr {
            if let Some(s) = item.as_str() {
                parts.push(s.trim());
            } else if let Some(obj) = item.as_object() {
                if let Some(t) = first_str(obj, &["text", "content", "input_text", "output_text"]) {
                    parts.push(t);
                }
            }
        }
        let joined = parts.join(" ");
        return (!joined.trim().is_empty()).then_some(joined);
    }
    None
}

fn add_workbuddy_usage(u: &Value, totals: &mut TokenTotals) {
    let Some(obj) = u.as_object() else {
        return;
    };
    let mut input = json_u64(
        obj.get("inputTokens")
            .or_else(|| obj.get("input_tokens"))
            .or_else(|| obj.get("prompt_tokens")),
    );
    let output = json_u64(
        obj.get("outputTokens")
            .or_else(|| obj.get("output_tokens"))
            .or_else(|| obj.get("completion_tokens")),
    );
    let mut cached = json_u64(
        obj.get("cache_read_input_tokens")
            .or_else(|| obj.get("cached_tokens")),
    );
    if cached == 0 {
        if let Some(details) = obj
            .get("inputTokensDetails")
            .or_else(|| obj.get("prompt_tokens_details"))
        {
            if let Some(arr) = details.as_array() {
                for d in arr {
                    cached = cached.saturating_add(json_u64(d.get("cached_tokens")));
                }
            } else if let Some(dobj) = details.as_object() {
                cached = json_u64(dobj.get("cached_tokens"));
            }
        }
    }
    if cached > 0 && input >= cached {
        input = input.saturating_sub(cached);
    }
    let cache_write = json_u64(obj.get("cache_creation_input_tokens"));
    let reasoning = json_u64(obj.get("reasoning_tokens")).max(
        obj.get("outputTokensDetails")
            .and_then(|v| {
                if let Some(arr) = v.as_array() {
                    arr.iter()
                        .map(|d| json_u64(d.get("reasoning_tokens")))
                        .max()
                } else {
                    Some(json_u64(v.get("reasoning_tokens")))
                }
            })
            .unwrap_or(0),
    );

    *totals += TokenTotals {
        input_tokens: input,
        output_tokens: output,
        cache_read_tokens: cached,
        cache_write_tokens: cache_write,
        reasoning_tokens: reasoning,
    };
}

fn group_contains_toprail(group: &Value) -> bool {
    if let Some(cmd) = group.get("command").and_then(Value::as_str) {
        if is_toprail_command(cmd) {
            return true;
        }
    }
    group
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|hooks| {
            hooks.iter().any(|h| {
                h.get("command")
                    .and_then(Value::as_str)
                    .is_some_and(is_toprail_command)
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(prefix: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "toprail-wb-{prefix}-{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn parses_workbuddy_resource_summary_monthly_and_extra_credits() {
        let now = DateTime::parse_from_rfc3339("2026-12-24T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let payload = json!({
            "code": 0,
            "data": {
                "IsPaidUser": true,
                "SubscriptionPackageCode": "pkg_pro",
                "CreditGroups": [
                    { "Kind": "plan_base", "CycleTotalCapacity": "1000", "CycleUsedCapacity": "420" },
                    { "Kind": "extra", "CycleTotalCapacity": "500", "CycleUsedCapacity": "100" }
                ],
                "Packages": [
                    { "PackageCode": "pkg_pro", "CycleEndTime": "2027-01-01 00:00:00" }
                ]
            }
        });

        let snap = parse_workbuddy_resource_summary(&payload, now).unwrap();
        assert_eq!(snap.agent_id, AgentId::WorkBuddy);
        assert_eq!(snap.cost_basis, CostBasis::SubscriptionQuota);
        assert_eq!(snap.plan_tier.as_deref(), Some("Pro"));
        assert_eq!(snap.windows.len(), 2);
        assert_eq!(snap.windows[0].id, "monthly_credits");
        assert!((snap.windows[0].used_percent - 42.0).abs() < 1e-6);
        assert!(snap.windows[0].resets_at.is_some());
        assert_eq!(snap.windows[1].id, "extra_credits");
        assert!((snap.windows[1].used_percent - 20.0).abs() < 1e-6);
    }

    #[tokio::test]
    async fn workbuddy_adapter_installs_hooks_scans_sessions_and_reads_magpie_cache() {
        let root = temp_dir("e2e");
        let wb_dir = root.join(".workbuddy-ai");
        let proj = wb_dir.join("projects/demo");
        std::fs::create_dir_all(&proj).unwrap();

        let now = Utc::now();
        let jsonl = format!(
            "{}\n{}\n{}\n",
            json!({
                "type": "message",
                "role": "user",
                "sessionId": "wb-s1",
                "cwd": "/work/demo",
                "timestamp": (now - Duration::minutes(2)).timestamp_millis(),
                "content": "Add WorkBuddy adapter"
            }),
            json!({
                "type": "message",
                "role": "assistant",
                "sessionId": "wb-s1",
                "timestamp": (now - Duration::minutes(1)).timestamp_millis(),
                "content": "Implemented WorkBuddy adapter cleanly.",
                "providerData": {
                    "messageId": "m-1",
                    "model": "deepseek-v4",
                    "usage": {
                        "inputTokens": 20000,
                        "outputTokens": 4000,
                        "inputTokensDetails": [{ "cached_tokens": 5000 }]
                    }
                }
            }),
            json!({ "type": "ai-title", "title": "WorkBuddy Integration" })
        );
        std::fs::write(proj.join("wb-s1.jsonl"), jsonl).unwrap();

        // Seed magpie cached quota fallback
        let magpie_cache = root.join("magpie-quotas.json");
        std::fs::write(
            &magpie_cache,
            serde_json::to_string(&json!({
                "workbuddy/demo-user": {
                    "at": now.to_rfc3339(),
                    "quota": {
                        "provider": "workbuddy",
                        "plan": "WorkBuddy Pro",
                        "windows": [{
                            "name": "Total credits",
                            "used": 35.5,
                            "resetsAt": (now + Duration::days(10)).to_rfc3339(),
                            "span": 2592000
                        }]
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let adapter = WorkBuddyAdapter::with_paths(wb_dir.clone())
            .with_auth_and_cache(Vec::new(), vec![magpie_cache])
            .with_binary_override(Some(std::env::current_exe().unwrap()));

        assert!(adapter.descriptor().installed);
        assert!(!adapter.descriptor().integration_installed);

        // History scan
        let history = adapter.scan_session_history(None).await;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, "wb-s1");
        assert_eq!(history[0].title, "WorkBuddy Integration");
        assert_eq!(history[0].tokens.input_tokens, 15_000);
        assert_eq!(history[0].tokens.cache_read_tokens, 5_000);
        assert_eq!(history[0].tokens.output_tokens, 4_000);

        // Quota fallback merges magpie cache + local today tokens
        let usage = adapter.fetch_usage_telemetry().await.unwrap();
        assert_eq!(usage.cost_basis, CostBasis::SubscriptionQuota);
        assert_eq!(usage.windows.len(), 1);
        assert!((usage.windows[0].used_percent - 35.5).abs() < 1e-6);
        assert_eq!(usage.tokens_today.total_tokens(), 24_000);

        // Hook install / idempotency / uninstall preserving existing settings
        std::fs::write(wb_dir.join("settings.json"), r#"{"theme":"light"}"#).unwrap();
        let ctx = HookInstallContext {
            hook_binary_path: PathBuf::from("/usr/local/bin/toprail-hook"),
            server_port: 0,
            dry_run: false,
            enable_statusline: false,
        };
        assert_eq!(
            adapter.install_integration(&ctx).await.unwrap().status,
            InstallStatus::Installed
        );
        assert!(adapter.descriptor().integration_installed);
        assert_eq!(
            adapter.install_integration(&ctx).await.unwrap().status,
            InstallStatus::AlreadyInstalled
        );
        assert_eq!(
            adapter.uninstall_integration(&ctx).await.unwrap().status,
            InstallStatus::Uninstalled
        );
        let after: Value =
            serde_json::from_str(&std::fs::read_to_string(wb_dir.join("settings.json")).unwrap())
                .unwrap();
        assert_eq!(after["theme"], "light");

        // Graceful Unavailable (`None`) when no auth, no cache, no logs
        let empty = WorkBuddyAdapter::with_paths(root.join("missing"));
        assert!(empty.fetch_usage_telemetry().await.is_none());

        let _ = std::fs::remove_dir_all(&root);
    }
}
