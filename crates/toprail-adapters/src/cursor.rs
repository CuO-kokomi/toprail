use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};
use toprail_core::{
    config_dir, ActiveTool, AgentAdapter, AgentCapabilities, AgentDescriptor, AgentId,
    AgentSession, AgentUsageSnapshot, CoreError, CostBasis, HookInstallContext, InstallReport,
    InstallStatus, NormalizedAgentEvent, PricingTable, QuotaWindow, QuotaWindowKind, RawHookEvent,
    ResumeOptions, SessionHistoryEntry, SessionState, SpawnSpec, TelemetrySource, TokenTotals,
};

use crate::common::{
    base_session, clamp_chars, classify_error_code, classify_tool, collect_files_recursive,
    default_magpie_quota_cache_paths, epoch_to_utc, extract_tool_target, file_mtime_utc, first_str,
    is_stale_passive_error, is_toprail_command, json_f64, parse_timestamp, project_name_from_cwd,
    quota_http_client, quote_cli_arg, read_json_object_or_empty, read_magpie_cached_quota,
    sanitize_summary, write_json_with_backup,
};

const CURSOR_HOOK_EVENTS: &[(&str, bool)] = &[
    ("SessionStart", false),
    ("UserPromptSubmit", false),
    ("PreToolUse", false),
    ("PostToolUse", false),
    ("Stop", false),
];

const CURSOR_API_BASE: &str = "https://api2.cursor.sh";
const CURSOR_WEBSITE_BASE: &str = "https://cursor.com";
const CURSOR_CONNECT_UA: &str = "connect-es/1.6.1";

/// First-class adapter for Cursor (IDE + `cursor-agent` CLI).
///
/// Supports:
/// - Cross-platform install detection (`~/.cursor/`, `Cursor` App Support/AppData/config, `Cursor.app`, `cursor`/`cursor-agent`)
/// - Merge-safe `~/.cursor/hooks.json` installation with `.bak` backup & clean uninstall
/// - Read-only session/activity inspection from `~/.cursor/projects/*/agent-transcripts` & `state.vscdb`
/// - Magpie-inspired read-only usage querying (`GetCurrentPeriodUsage` + Enterprise `usage-summary`
///   + optional `~/.config/magpie/quotas.json` fallback), never logging or persisting auth tokens.
#[derive(Debug, Clone)]
pub struct CursorAdapter {
    cursor_dir: PathBuf,
    app_support_dir: PathBuf,
    auth_files: Vec<PathBuf>,
    magpie_cache_paths: Vec<PathBuf>,
    binary_override: Option<PathBuf>,
    allow_network: bool,
    pricing: PricingTable,
}

impl Default for CursorAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl CursorAdapter {
    pub fn new() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let cursor_dir = home.join(".cursor");
        let app_support_dir = default_cursor_app_support_dir(&home);
        let auth_files = default_cursor_auth_files(&home, &app_support_dir);
        let pricing = PricingTable::load_from_dir(&config_dir(), Utc::now());
        Self {
            cursor_dir,
            app_support_dir,
            auth_files,
            magpie_cache_paths: default_magpie_quota_cache_paths(),
            binary_override: None,
            allow_network: true,
            pricing,
        }
    }

    /// Creates an isolated offline adapter for deterministic tests.
    pub fn with_paths(cursor_dir: PathBuf, app_support_dir: PathBuf) -> Self {
        let auth_files = vec![cursor_dir.join("auth.json")];
        Self {
            cursor_dir,
            app_support_dir,
            auth_files,
            magpie_cache_paths: Vec::new(),
            binary_override: None,
            allow_network: false,
            pricing: PricingTable::with_builtin_defaults(),
        }
    }

    pub fn with_magpie_cache(mut self, paths: Vec<PathBuf>) -> Self {
        self.magpie_cache_paths = paths;
        self
    }

    pub fn with_binary_override(mut self, binary: Option<PathBuf>) -> Self {
        self.binary_override = binary;
        self
    }

    fn hooks_path(&self) -> PathBuf {
        self.cursor_dir.join("hooks.json")
    }

    fn state_vscdb_path(&self) -> PathBuf {
        self.app_support_dir
            .join("User")
            .join("globalStorage")
            .join("state.vscdb")
    }

    fn resolve_binary(&self) -> Option<PathBuf> {
        if let Some(over) = &self.binary_override {
            return Some(over.clone());
        }
        for name in ["cursor-agent", "cursor"] {
            if let Ok(found) = which::which(name) {
                return Some(found);
            }
        }
        if let Some(home) = dirs::home_dir() {
            let local_agent = home.join(".local/bin/cursor-agent");
            if local_agent.is_file() {
                return Some(local_agent);
            }
        }
        #[cfg(target_os = "macos")]
        {
            let p = PathBuf::from("/Applications/Cursor.app");
            if p.exists() {
                return Some(p);
            }
        }
        None
    }

    fn is_installed(&self) -> bool {
        self.cursor_dir.exists()
            || self.app_support_dir.exists()
            || self.auth_files.iter().any(|p| p.is_file())
            || self.resolve_binary().is_some()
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

    /// Reads Cursor's local access token strictly read-only without OS Keychain popups or logging.
    fn read_local_access_token(&self) -> Option<String> {
        for path in &self.auth_files {
            if let Ok(raw) = std::fs::read_to_string(path) {
                if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                    if let Some(tok) = val.get("accessToken").and_then(Value::as_str) {
                        let trimmed = tok.trim();
                        if !trimmed.is_empty() {
                            return Some(trimmed.to_string());
                        }
                    }
                }
            }
        }
        read_cursor_vscdb_token(&self.state_vscdb_path())
    }

    async fn fetch_remote_quota(&self, now: DateTime<Utc>) -> Option<AgentUsageSnapshot> {
        if !self.allow_network {
            return None;
        }
        let token = self.read_local_access_token()?;
        let client = quota_http_client()?;

        let period_url =
            format!("{CURSOR_API_BASE}/aiserver.v1.DashboardService/GetCurrentPeriodUsage");
        if let Ok(resp) = client
            .post(&period_url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json")
            .header("Connect-Protocol-Version", "1")
            .header("User-Agent", CURSOR_CONNECT_UA)
            .body("{}")
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(data) = resp.json::<Value>().await {
                    if let Some(snap) = parse_cursor_period_usage(&data, now) {
                        return Some(snap);
                    }
                }
            }
        }

        // Enterprise / web summary fallback using JWT subject + WorkosCursorSessionToken.
        let user_id = extract_jwt_user_id(&token)?;
        let cookie_val = format!("WorkosCursorSessionToken={user_id}%3A%3A{token}");
        let summary_url = format!("{CURSOR_WEBSITE_BASE}/api/usage-summary");
        let resp = client
            .get(&summary_url)
            .header("Accept", "application/json")
            .header("Origin", CURSOR_WEBSITE_BASE)
            .header("Cookie", cookie_val)
            .send()
            .await
            .ok()?;

        if !resp.status().is_success() {
            return None;
        }
        let summary_json: Value = resp.json().await.ok()?;
        parse_cursor_usage_summary(&summary_json, now)
    }
}

#[async_trait]
impl AgentAdapter for CursorAdapter {
    fn id(&self) -> AgentId {
        AgentId::Cursor
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary = self.resolve_binary();
        AgentDescriptor {
            id: AgentId::Cursor,
            icon_key: "cursor".to_string(),
            accent_token: "agent-cursor".to_string(),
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
            installed: self.is_installed(),
            integration_installed: self.is_integration_installed(),
            version: None,
            binary_path: binary.map(|p| p.display().to_string()),
        }
    }

    async fn normalize_hook_event(&self, raw: RawHookEvent) -> Option<NormalizedAgentEvent> {
        let obj = raw.payload.as_object()?;
        let session_id = raw
            .session_id
            .clone()
            .or_else(|| {
                first_str(
                    obj,
                    &[
                        "conversation_id",
                        "session_id",
                        "sessionId",
                        "generation_id",
                    ],
                )
                .map(str::to_string)
            })
            .unwrap_or_else(|| "cursor-default".to_string());
        let cwd = raw.cwd.clone().or_else(|| {
            first_str(obj, &["cwd", "workspace_root", "workspace"])
                .map(str::to_string)
                .or_else(|| {
                    obj.get("workspace_roots")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.first())
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
        });
        let now = raw.received_at;

        let make_session = |state: SessionState| {
            let mut s = base_session(
                AgentId::Cursor,
                session_id.clone(),
                state,
                cwd.clone(),
                raw.pid,
                now,
            );
            s.model = first_str(obj, &["model", "model_name"]).map(str::to_string);
            s
        };

        let event_lower = raw.event_name.trim().to_ascii_lowercase();
        match event_lower.as_str() {
            "sessionstart" | "session_start" => Some(NormalizedAgentEvent::SessionUpdated {
                session: make_session(SessionState::Idle),
            }),
            "userpromptsubmit" | "beforesubmitprompt" | "before_submit_prompt" => {
                Some(NormalizedAgentEvent::SessionUpdated {
                    session: make_session(SessionState::Thinking),
                })
            }
            "pretooluse"
            | "pre_tool_use"
            | "beforeshellexecution"
            | "beforemcpexecution"
            | "beforereadfile" => {
                let tool_name = first_str(obj, &["tool_name", "toolName", "name"])
                    .unwrap_or(if event_lower.contains("shell") {
                        "shell"
                    } else if event_lower.contains("mcp") {
                        "mcp"
                    } else if event_lower.contains("read") {
                        "read_file"
                    } else {
                        "tool"
                    })
                    .to_string();
                let args = obj
                    .get("tool_input")
                    .or_else(|| obj.get("arguments"))
                    .unwrap_or(&raw.payload);
                let mut session = make_session(SessionState::RunningTool);
                session.active_tool = Some(ActiveTool {
                    category: classify_tool(&tool_name),
                    target: extract_tool_target(&tool_name, args),
                    name: tool_name,
                    started_at: now,
                });
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "posttooluse" | "post_tool_use" | "afterfileedit" | "aftershellexecution" => {
                Some(NormalizedAgentEvent::SessionUpdated {
                    session: make_session(SessionState::Thinking),
                })
            }
            "posttoolusefailure" | "error" => {
                let err_raw = first_str(obj, &["error", "message"]).unwrap_or("");
                Some(NormalizedAgentEvent::SessionUpdated {
                    session: make_session(SessionState::Error {
                        code: classify_error_code(err_raw),
                    }),
                })
            }
            "stop" | "afteragentresponse" => {
                let mut session = make_session(SessionState::WaitingUser);
                session.last_summary =
                    first_str(obj, &["summary", "text", "last_assistant_message"])
                        .map(|s| sanitize_summary(s, 120));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "sessionend" | "session_end" => Some(NormalizedAgentEvent::SessionEnded {
                agent_id: AgentId::Cursor,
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

        for entry in self.scan_session_history(Some(cutoff)).await {
            if !seen.insert(entry.id.clone()) {
                continue;
            }
            let state = if (now - entry.updated_at).num_seconds() <= 90 {
                SessionState::Thinking
            } else {
                SessionState::WaitingUser
            };
            if is_stale_passive_error(&state, entry.updated_at, now) {
                continue;
            }
            let mut s = base_session(
                AgentId::Cursor,
                entry.id,
                state,
                (!entry.cwd.is_empty()).then_some(entry.cwd),
                None,
                entry.updated_at,
            );
            s.started_at = entry.started_at;
            s.model = entry.model;
            s.last_summary = entry.snippet.or(Some(entry.title));
            s.transcript_path = Some(entry.source_path);
            sessions.push(s);
        }
        sessions
    }

    async fn fetch_usage_telemetry(&self) -> Option<AgentUsageSnapshot> {
        let now = Utc::now();
        if let Some(remote) = self.fetch_remote_quota(now).await {
            return Some(remote);
        }
        read_magpie_cached_quota(
            AgentId::Cursor,
            &["cursor", "cursor-plugin"],
            &self.magpie_cache_paths,
            now,
        )
    }

    async fn scan_session_history(&self, since: Option<DateTime<Utc>>) -> Vec<SessionHistoryEntry> {
        let mut by_id: HashMap<String, SessionHistoryEntry> = HashMap::new();

        // 1. Scan ~/.cursor/projects/**/meta.json and agent-transcripts
        let projects_dir = self.cursor_dir.join("projects");
        if projects_dir.exists() {
            let mut meta_files = Vec::new();
            collect_files_recursive(
                &projects_dir,
                &|p| p.file_name().and_then(|n| n.to_str()) == Some("meta.json"),
                &mut meta_files,
            );
            for meta_path in meta_files {
                if let Some(entry) = parse_cursor_meta_json(&meta_path) {
                    if since.map_or(true, |c| entry.updated_at >= c) {
                        by_id.insert(entry.id.clone(), entry);
                    }
                }
            }

            let mut transcript_files = Vec::new();
            collect_files_recursive(
                &projects_dir,
                &|p| {
                    p.parent()
                        .and_then(|d| d.file_name())
                        .and_then(|n| n.to_str())
                        == Some("agent-transcripts")
                        && matches!(
                            p.extension().and_then(|e| e.to_str()),
                            Some("jsonl" | "txt")
                        )
                },
                &mut transcript_files,
            );
            for path in transcript_files {
                if let (Some(cutoff), Some(mtime)) = (since, file_mtime_utc(&path)) {
                    if mtime < cutoff {
                        continue;
                    }
                }
                if let Some(entry) = parse_cursor_transcript(&path, &self.pricing) {
                    if since.map_or(true, |c| entry.updated_at >= c) {
                        let replace = by_id
                            .get(&entry.id)
                            .map_or(true, |e| entry.updated_at > e.updated_at);
                        if replace {
                            by_id.insert(entry.id.clone(), entry);
                        }
                    }
                }
            }
        }

        // 2. Read-only Cursor state.vscdb composer metadata (when present)
        for entry in scan_cursor_vscdb_sessions(&self.state_vscdb_path(), since) {
            let replace = by_id
                .get(&entry.id)
                .map_or(true, |e| entry.updated_at > e.updated_at);
            if replace {
                by_id.insert(entry.id.clone(), entry);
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
        let hooks_path = self.hooks_path();
        let (before_raw, mut root) = read_json_object_or_empty(&hooks_path)?;
        let root_obj = root
            .as_object_mut()
            .ok_or_else(|| CoreError::InvalidConfig {
                detail: "cursor_hooks_not_object".to_string(),
            })?;

        let hooks_obj = root_obj
            .entry("hooks".to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !hooks_obj.is_object() {
            *hooks_obj = Value::Object(Map::new());
        }
        let hooks_map = hooks_obj.as_object_mut().expect("ensured object");

        let bin = quote_cli_arg(&ctx.hook_binary_path.display().to_string());
        for &(event_name, blocking) in CURSOR_HOOK_EVENTS {
            let blocking_flag = if blocking { " --blocking" } else { "" };
            let cmd = format!("{bin} hook --agent cursor --event {event_name}{blocking_flag}");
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

        match write_json_with_backup(&hooks_path, &before_raw, &root, ctx.dry_run)? {
            Some(change) => Ok(InstallReport {
                agent_id: AgentId::Cursor,
                status: if ctx.dry_run {
                    InstallStatus::PreviewOnly
                } else {
                    InstallStatus::Installed
                },
                changes: vec![change],
            }),
            None => Ok(InstallReport {
                agent_id: AgentId::Cursor,
                status: InstallStatus::AlreadyInstalled,
                changes: Vec::new(),
            }),
        }
    }

    async fn uninstall_integration(
        &self,
        ctx: &HookInstallContext,
    ) -> Result<InstallReport, CoreError> {
        let hooks_path = self.hooks_path();
        if !hooks_path.exists() {
            return Ok(InstallReport {
                agent_id: AgentId::Cursor,
                status: InstallStatus::Uninstalled,
                changes: Vec::new(),
            });
        }

        let (before_raw, mut root) = read_json_object_or_empty(&hooks_path)?;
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

        match write_json_with_backup(&hooks_path, &before_raw, &root, ctx.dry_run)? {
            Some(change) => Ok(InstallReport {
                agent_id: AgentId::Cursor,
                status: if ctx.dry_run {
                    InstallStatus::PreviewOnly
                } else {
                    InstallStatus::Uninstalled
                },
                changes: vec![change],
            }),
            None => Ok(InstallReport {
                agent_id: AgentId::Cursor,
                status: InstallStatus::Uninstalled,
                changes: Vec::new(),
            }),
        }
    }
}

fn default_cursor_app_support_dir(home: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/Cursor")
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var("APPDATA")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
            .join("Cursor")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        home.join(".config/Cursor")
    }
}

fn default_cursor_auth_files(home: &Path, app_support_dir: &Path) -> Vec<PathBuf> {
    let mut files = vec![
        home.join(".cursor/auth.json"),
        app_support_dir.join("auth.json"),
    ];
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            files.push(PathBuf::from(trimmed).join("cursor/auth.json"));
        }
    }
    files.push(home.join(".config/cursor/auth.json"));
    files
}

fn open_sqlite_readonly(path: &Path) -> Option<Connection> {
    if !path.is_file() {
        return None;
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags).ok()?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(500));
    Some(conn)
}

fn read_cursor_vscdb_token(vscdb_path: &Path) -> Option<String> {
    let conn = open_sqlite_readonly(vscdb_path)?;
    let val: String = conn
        .query_row(
            "SELECT value FROM ItemTable WHERE key = 'cursorAuth/accessToken'",
            [],
            |row| row.get(0),
        )
        .ok()?;
    let trimmed = val.trim().trim_matches('"');
    (!trimmed.is_empty()).then_some(trimmed.to_string())
}

/// Decodes a JWT payload's `sub` claim (e.g. `auth0|user_123` -> `user_123`) without external deps.
fn extract_jwt_user_id(jwt: &str) -> Option<String> {
    let payload_b64 = jwt.split('.').nth(1)?;
    let decoded = base64url_decode(payload_b64)?;
    let val: Value = serde_json::from_slice(&decoded).ok()?;
    let sub = val.get("sub").and_then(Value::as_str)?;
    let user = sub.split('|').rfind(|part| !part.is_empty())?.trim();
    if user.is_empty()
        || !user
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return None;
    }
    Some(user.to_string())
}

fn base64url_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

/// Pure parser for Cursor `GetCurrentPeriodUsage` JSON response.
pub fn parse_cursor_period_usage(data: &Value, now: DateTime<Utc>) -> Option<AgentUsageSnapshot> {
    let plan_usage = data.get("planUsage")?.as_object()?;
    let resets_at = data
        .get("billingCycleEnd")
        .and_then(parse_timestamp)
        .or_else(|| {
            data.get("billingCycleEnd")
                .and_then(Value::as_str)
                .and_then(|s| s.parse::<f64>().ok())
                .and_then(epoch_to_utc)
        });

    let total_pct = json_f64(plan_usage.get("totalPercentUsed"));
    let auto_pct = json_f64(plan_usage.get("autoPercentUsed"));
    let api_pct = json_f64(plan_usage.get("apiPercentUsed"));

    let mut windows = Vec::new();
    match (auto_pct, api_pct, total_pct) {
        (Some(auto), Some(api), _) if api > 0.0 || (auto != total_pct.unwrap_or(auto)) => {
            windows.push(QuotaWindow {
                id: "cursor_models".to_string(),
                kind: QuotaWindowKind::ModelPool {
                    pool_key: "cursor_models".to_string(),
                },
                used_percent: auto.clamp(0.0, 100.0),
                resets_at,
            });
            windows.push(QuotaWindow {
                id: "api_models".to_string(),
                kind: QuotaWindowKind::ModelPool {
                    pool_key: "api_models".to_string(),
                },
                used_percent: api.clamp(0.0, 100.0),
                resets_at,
            });
        }
        (_, _, Some(total)) => {
            windows.push(QuotaWindow {
                id: "monthly_included".to_string(),
                kind: QuotaWindowKind::Monthly,
                used_percent: total.clamp(0.0, 100.0),
                resets_at,
            });
        }
        (Some(auto), None, None) => {
            windows.push(QuotaWindow {
                id: "monthly_included".to_string(),
                kind: QuotaWindowKind::Monthly,
                used_percent: auto.clamp(0.0, 100.0),
                resets_at,
            });
        }
        _ => {}
    }

    if windows.is_empty() {
        return None;
    }

    let plan_tier = data
        .get("membershipType")
        .and_then(Value::as_str)
        .map(format_cursor_plan)
        .or_else(|| Some("Pro".to_string()));

    Some(AgentUsageSnapshot {
        agent_id: AgentId::Cursor,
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

/// Pure parser for Cursor `/api/usage-summary` (Enterprise / dashboard usage summary).
pub fn parse_cursor_usage_summary(data: &Value, now: DateTime<Utc>) -> Option<AgentUsageSnapshot> {
    let overall = data
        .get("individualUsage")
        .and_then(|u| u.get("overall"))
        .and_then(Value::as_object)?;
    if overall.get("enabled").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let used = json_f64(overall.get("used"))?;
    let limit = json_f64(overall.get("limit"))?;
    if !used.is_finite() || !limit.is_finite() || limit <= 0.0 || used < 0.0 {
        return None;
    }

    let resets_at = data.get("billingCycleEnd").and_then(parse_timestamp);
    let mut windows = vec![QuotaWindow {
        id: "monthly_included".to_string(),
        kind: QuotaWindowKind::Monthly,
        used_percent: ((used / limit) * 100.0).clamp(0.0, 100.0),
        resets_at,
    }];

    if let Some(od) = data
        .get("teamUsage")
        .and_then(|t| t.get("onDemand"))
        .and_then(Value::as_object)
    {
        if od.get("enabled").and_then(Value::as_bool) == Some(true) {
            if let (Some(od_used), Some(od_limit)) =
                (json_f64(od.get("used")), json_f64(od.get("limit")))
            {
                if od_limit > 0.0 && od_used >= 0.0 {
                    windows.push(QuotaWindow {
                        id: "on_demand".to_string(),
                        kind: QuotaWindowKind::ModelPool {
                            pool_key: "on_demand".to_string(),
                        },
                        used_percent: ((od_used / od_limit) * 100.0).clamp(0.0, 100.0),
                        resets_at,
                    });
                }
            }
        }
    }

    let plan_tier = data
        .get("membershipType")
        .and_then(Value::as_str)
        .map(format_cursor_plan);

    Some(AgentUsageSnapshot {
        agent_id: AgentId::Cursor,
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

fn format_cursor_plan(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Pro".to_string();
    }
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => "Pro".to_string(),
    }
}

fn parse_cursor_meta_json(path: &Path) -> Option<SessionHistoryEntry> {
    let raw = std::fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let obj = val.as_object()?;
    if obj.get("isSubagent").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let id = path
        .parent()
        .and_then(|d| d.file_name())
        .and_then(|n| n.to_str())?
        .to_string();
    let mtime = file_mtime_utc(path).unwrap_or_else(Utc::now);
    let started_at = obj
        .get("createdAtMs")
        .or_else(|| obj.get("createdAt"))
        .and_then(parse_timestamp)
        .unwrap_or(mtime);
    let updated_at = obj
        .get("updatedAtMs")
        .or_else(|| obj.get("updatedAt"))
        .and_then(parse_timestamp)
        .unwrap_or(mtime);
    let cwd = first_str(obj, &["cwd", "workspace"])
        .unwrap_or("")
        .to_string();
    let project_name = project_name_from_cwd(&cwd).unwrap_or_else(|| "Cursor".to_string());
    let title = first_str(obj, &["title", "name"])
        .map(|s| sanitize_summary(s, 96))
        .unwrap_or_else(|| clamp_chars(&id, 48));

    Some(SessionHistoryEntry {
        id,
        agent_id: AgentId::Cursor,
        cwd,
        project_name,
        title,
        snippet: None,
        model: first_str(obj, &["lastUsedModel", "model"]).map(str::to_string),
        tokens: TokenTotals::default(),
        cost_usd: None,
        message_count: 1,
        started_at,
        updated_at,
        source_path: path.display().to_string(),
        resumable: false,
    })
}

fn parse_cursor_transcript(path: &Path, _pricing: &PricingTable) -> Option<SessionHistoryEntry> {
    let raw = std::fs::read_to_string(path).ok()?;
    if raw.trim().is_empty() {
        return None;
    }
    let id = path.file_stem()?.to_str()?.to_string();
    let mtime = file_mtime_utc(path).unwrap_or_else(Utc::now);

    let mut title = None;
    let mut snippet = None;
    let mut message_count = 0u32;

    if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
        for line in raw.lines() {
            let Ok(val) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let Some(obj) = val.as_object() else {
                continue;
            };
            let role = first_str(obj, &["role", "type"]).unwrap_or("");
            let text = first_str(obj, &["content", "text"]).or_else(|| {
                obj.get("message")
                    .and_then(Value::as_object)
                    .and_then(|m| first_str(m, &["content", "text"]))
            });
            if let Some(t) = text {
                message_count = message_count.saturating_add(1);
                if role == "user" && title.is_none() {
                    title = Some(sanitize_summary(t, 96));
                } else if role == "assistant" {
                    snippet = Some(sanitize_summary(t, 120));
                }
            }
        }
    } else {
        message_count = 1;
        title = raw
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(|l| sanitize_summary(l, 96));
    }

    Some(SessionHistoryEntry {
        id: id.clone(),
        agent_id: AgentId::Cursor,
        cwd: String::new(),
        project_name: "Cursor".to_string(),
        title: title.unwrap_or_else(|| clamp_chars(&id, 48)),
        snippet,
        model: None,
        tokens: TokenTotals::default(),
        cost_usd: None,
        message_count,
        started_at: mtime,
        updated_at: mtime,
        source_path: path.display().to_string(),
        resumable: false,
    })
}

fn scan_cursor_vscdb_sessions(
    vscdb_path: &Path,
    since: Option<DateTime<Utc>>,
) -> Vec<SessionHistoryEntry> {
    let Some(conn) = open_sqlite_readonly(vscdb_path) else {
        return Vec::new();
    };
    let raw: String = match conn.query_row(
        "SELECT value FROM ItemTable WHERE key = 'composer.composerData'",
        [],
        |row| row.get(0),
    ) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };

    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(composers) = val.get("allComposers").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in composers {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(id) = first_str(obj, &["composerId", "id"]) else {
            continue;
        };
        let updated_at = obj
            .get("lastUpdatedAt")
            .or_else(|| obj.get("createdAt"))
            .and_then(parse_timestamp)
            .unwrap_or_else(Utc::now);
        if since.is_some_and(|c| updated_at < c) {
            continue;
        }
        let started_at = obj
            .get("createdAt")
            .and_then(parse_timestamp)
            .unwrap_or(updated_at);
        let title = first_str(obj, &["name", "title"])
            .map(|s| sanitize_summary(s, 96))
            .unwrap_or_else(|| clamp_chars(id, 48));

        out.push(SessionHistoryEntry {
            id: id.to_string(),
            agent_id: AgentId::Cursor,
            cwd: String::new(),
            project_name: "Cursor".to_string(),
            title,
            snippet: None,
            model: None,
            tokens: TokenTotals::default(),
            cost_usd: None,
            message_count: 1,
            started_at,
            updated_at,
            source_path: vscdb_path.display().to_string(),
            resumable: false,
        });
    }
    out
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
            "toprail-cursor-{prefix}-{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn parses_cursor_period_usage_and_enterprise_summary() {
        let now = Utc::now();
        let reset_ms = (now + Duration::days(14)).timestamp_millis().to_string();

        let period = json!({
            "membershipType": "pro",
            "billingCycleEnd": reset_ms,
            "planUsage": {
                "totalPercentUsed": 52.0,
                "autoPercentUsed": 60.0,
                "apiPercentUsed": 25.0
            }
        });
        let snap = parse_cursor_period_usage(&period, now).unwrap();
        assert_eq!(snap.agent_id, AgentId::Cursor);
        assert_eq!(snap.plan_tier.as_deref(), Some("Pro"));
        assert_eq!(snap.windows.len(), 2);
        assert_eq!(snap.windows[0].id, "cursor_models");
        assert!((snap.windows[0].used_percent - 60.0).abs() < 1e-6);
        assert_eq!(snap.windows[1].id, "api_models");
        assert!((snap.windows[1].used_percent - 25.0).abs() < 1e-6);

        let enterprise = json!({
            "membershipType": "enterprise",
            "billingCycleEnd": (now + Duration::days(10)).to_rfc3339(),
            "individualUsage": {
                "overall": { "enabled": true, "used": 2500, "limit": 10000 }
            },
            "teamUsage": {
                "onDemand": { "enabled": true, "used": 1000, "limit": 5000 }
            }
        });
        let ent_snap = parse_cursor_usage_summary(&enterprise, now).unwrap();
        assert_eq!(ent_snap.plan_tier.as_deref(), Some("Enterprise"));
        assert_eq!(ent_snap.windows.len(), 2);
        assert!((ent_snap.windows[0].used_percent - 25.0).abs() < 1e-6);
        assert!((ent_snap.windows[1].used_percent - 20.0).abs() < 1e-6);
    }

    #[tokio::test]
    async fn cursor_adapter_reads_vscdb_sessions_hooks_and_magpie_cache() {
        let root = temp_dir("e2e");
        let cursor_dir = root.join(".cursor");
        let app_dir = root.join("CursorApp");
        let storage_dir = app_dir.join("User/globalStorage");
        std::fs::create_dir_all(&cursor_dir).unwrap();
        std::fs::create_dir_all(&storage_dir).unwrap();

        let now = Utc::now();
        // Seed read-only state.vscdb with composerData
        let vscdb = storage_dir.join("state.vscdb");
        {
            let conn = Connection::open(&vscdb).unwrap();
            conn.execute_batch("CREATE TABLE ItemTable (key TEXT PRIMARY KEY, value TEXT);")
                .unwrap();
            let composer_json = json!({
                "allComposers": [{
                    "composerId": "comp-1",
                    "name": "Build Cursor adapter",
                    "createdAt": (now - Duration::minutes(5)).timestamp_millis(),
                    "lastUpdatedAt": (now - Duration::minutes(1)).timestamp_millis()
                }]
            })
            .to_string();
            conn.execute(
                "INSERT INTO ItemTable (key, value) VALUES ('composer.composerData', ?1)",
                rusqlite::params![composer_json],
            )
            .unwrap();
        }

        // Seed Magpie cached quota fallback
        let magpie_cache = root.join("quotas.json");
        std::fs::write(
            &magpie_cache,
            serde_json::to_string(&json!({
                "cursor/dev@example.com": {
                    "at": now.to_rfc3339(),
                    "quota": {
                        "provider": "cursor",
                        "plan": "Pro",
                        "windows": [{
                            "name": "Included",
                            "used": 48.0,
                            "resetsAt": (now + Duration::days(12)).to_rfc3339(),
                            "span": 2592000
                        }]
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let adapter = CursorAdapter::with_paths(cursor_dir.clone(), app_dir)
            .with_magpie_cache(vec![magpie_cache]);
        assert!(adapter.descriptor().installed);

        let history = adapter.scan_session_history(None).await;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, "comp-1");
        assert_eq!(history[0].title, "Build Cursor adapter");

        let usage = adapter.fetch_usage_telemetry().await.unwrap();
        assert_eq!(usage.windows.len(), 1);
        assert!((usage.windows[0].used_percent - 48.0).abs() < 1e-6);

        // Hook install / uninstall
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
            adapter.uninstall_integration(&ctx).await.unwrap().status,
            InstallStatus::Uninstalled
        );
        assert!(!adapter.descriptor().integration_installed);

        // Clean Unavailable when empty
        let empty = CursorAdapter::with_paths(root.join("none1"), root.join("none2"));
        assert!(empty.fetch_usage_telemetry().await.is_none());

        let _ = std::fs::remove_dir_all(&root);
    }
}
