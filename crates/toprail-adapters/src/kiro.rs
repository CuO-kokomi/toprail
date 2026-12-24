use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use chrono::{DateTime, Duration, Utc};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};
use toprail_core::{
    config_dir, ActiveTool, AgentAdapter, AgentCapabilities, AgentDescriptor, AgentId,
    AgentSession, AgentUsageSnapshot, CoreError, CostBasis, HookInstallContext, InstallReport,
    InstallStatus, NormalizedAgentEvent, QuotaWindow, QuotaWindowKind, RawHookEvent, ResumeOptions,
    SessionHistoryEntry, SessionState, SpawnSpec, TelemetrySource, TokenTotals,
};

use crate::common::{
    base_session, clamp_chars, classify_error_code, classify_tool, collect_files_recursive,
    default_magpie_quota_cache_paths, epoch_to_utc, extract_tool_target, file_mtime_utc, first_str,
    is_stale_passive_error, is_toprail_command, json_f64, parse_timestamp, project_name_from_cwd,
    quota_http_client, quote_cli_arg, read_json_object_or_empty, read_magpie_cached_quota,
    sanitize_summary, write_json_with_backup,
};

const KIRO_HOOK_EVENTS: &[(&str, bool)] = &[
    ("SessionStart", false),
    ("UserPromptSubmit", false),
    ("PreToolUse", false),
    ("PostToolUse", false),
    ("Stop", false),
];

/// Kiro's standard service profile ARN for AWS Builder ID sign-ins (matching `yetone/magpie`).
const KIRO_BUILDER_ID_START: &str = "https://view.awsapps.com/start";
const KIRO_BUILDER_ID_PROFILE: &str =
    "arn:aws:codewhisperer:us-east-1:638616132270:profile/AAAACCCCXXXX";

/// Internal read-only Kiro credentials (never derives `Debug` so tokens can never be logged).
#[derive(Clone)]
struct KiroCreds {
    access_token: String,
    token_type: Option<&'static str>,
    region: String,
    profile_arn: Option<String>,
    builder_id: bool,
}

/// First-class adapter for Kiro (Kiro IDE + `kiro-cli`).
///
/// Supports:
/// - Cross-platform install detection (`~/.kiro/`, `Kiro` App Support/AppData, `kiro-cli` DB,
///   `~/.aws/sso/cache/kiro-auth-token.json`, `Kiro.app`, `kiro-cli`/`kiro`)
/// - Merge-safe `~/.kiro/settings.json` hook installation with `.bak` backup & clean uninstall
/// - Read-only session/history scanning from `~/.kiro/sessions/`
/// - Magpie-inspired read-only credit quota querying (`Get-Usage-Limits` for base monthly credits,
///   active free-trial credits, and active bonus credits + reset timestamps, plus optional
///   `~/.config/magpie/quotas.json` fallback). Never refreshes/mutates auth stores or logs tokens.
#[derive(Debug, Clone)]
pub struct KiroAdapter {
    kiro_dir: PathBuf,
    app_support_dir: PathBuf,
    cli_db_path: PathBuf,
    sso_cache_dir: PathBuf,
    magpie_cache_paths: Vec<PathBuf>,
    binary_override: Option<PathBuf>,
    allow_network: bool,
}

impl Default for KiroAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl KiroAdapter {
    pub fn new() -> Self {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        let kiro_dir = home.join(".kiro");
        let app_support_dir = default_kiro_app_support_dir(&home);
        let cli_db_path = default_kiro_cli_db_path(&home);
        let sso_cache_dir = home.join(".aws").join("sso").join("cache");
        let _ = config_dir();
        Self {
            kiro_dir,
            app_support_dir,
            cli_db_path,
            sso_cache_dir,
            magpie_cache_paths: default_magpie_quota_cache_paths(),
            binary_override: None,
            allow_network: true,
        }
    }

    /// Creates an isolated offline adapter for deterministic tests.
    pub fn with_paths(kiro_dir: PathBuf, cli_db_path: PathBuf, sso_cache_dir: PathBuf) -> Self {
        Self {
            kiro_dir,
            app_support_dir: PathBuf::new(),
            cli_db_path,
            sso_cache_dir,
            magpie_cache_paths: Vec::new(),
            binary_override: None,
            allow_network: false,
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

    fn settings_path(&self) -> PathBuf {
        self.kiro_dir.join("settings.json")
    }

    fn resolve_binary(&self) -> Option<PathBuf> {
        if let Some(over) = &self.binary_override {
            return Some(over.clone());
        }
        for name in ["kiro-cli", "kiro"] {
            if let Ok(found) = which::which(name) {
                return Some(found);
            }
        }
        if let Some(home) = dirs::home_dir() {
            let local_cli = home.join(".local/bin/kiro-cli");
            if local_cli.is_file() {
                return Some(local_cli);
            }
        }
        #[cfg(target_os = "macos")]
        {
            for path in [
                "/Applications/Kiro.app",
                "/Applications/Kiro CLI.app/Contents/MacOS/kiro-cli",
            ] {
                let p = PathBuf::from(path);
                if p.exists() {
                    return Some(p);
                }
            }
        }
        None
    }

    fn is_installed(&self) -> bool {
        self.kiro_dir.exists()
            || (!self.app_support_dir.as_os_str().is_empty() && self.app_support_dir.exists())
            || self.cli_db_path.is_file()
            || self.sso_cache_dir.join("kiro-auth-token.json").is_file()
            || self.resolve_binary().is_some()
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

    fn read_local_creds(&self, now: DateTime<Utc>) -> Option<KiroCreds> {
        if let Some(creds) = read_kiro_cli_db_creds(&self.cli_db_path, now) {
            return Some(creds);
        }
        read_kiro_ide_sso_creds(&self.sso_cache_dir.join("kiro-auth-token.json"), now)
    }

    async fn fetch_remote_quota(&self, now: DateTime<Utc>) -> Option<AgentUsageSnapshot> {
        if !self.allow_network {
            return None;
        }
        let creds = self.read_local_creds(now)?;
        let client = quota_http_client()?;

        let profile_arn = match creds.profile_arn.clone() {
            Some(arn) if !arn.is_empty() => arn,
            _ if creds.builder_id => KIRO_BUILDER_ID_PROFILE.to_string(),
            _ => resolve_kiro_profile(&client, &creds).await?,
        };
        let api_region = kiro_api_region(&profile_arn, &creds.region);

        let url = format!("https://management.{api_region}.kiro.dev/Get-Usage-Limits");
        let mut req = client
            .get(&url)
            .query(&[
                ("origin", "KIRO_CLI"),
                ("profileArn", profile_arn.as_str()),
                ("resourceType", "CREDIT"),
                ("isEmailRequired", "false"),
            ])
            .header("Authorization", format!("Bearer {}", creds.access_token))
            .header("Accept", "application/json");
        if let Some(tt) = creds.token_type {
            req = req.header("tokentype", tt);
        }

        let resp = req.send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body: Value = resp.json().await.ok()?;
        parse_kiro_usage_limits(&body, now)
    }
}

#[async_trait]
impl AgentAdapter for KiroAdapter {
    fn id(&self) -> AgentId {
        AgentId::Kiro
    }

    fn descriptor(&self) -> AgentDescriptor {
        let binary = self.resolve_binary();
        AgentDescriptor {
            id: AgentId::Kiro,
            icon_key: "kiro".to_string(),
            accent_token: "agent-kiro".to_string(),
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
                first_str(obj, &["session_id", "sessionId", "conversation_id"]).map(str::to_string)
            })
            .unwrap_or_else(|| "kiro-default".to_string());
        let cwd = raw
            .cwd
            .clone()
            .or_else(|| first_str(obj, &["cwd", "workspace", "directory"]).map(str::to_string));
        let now = raw.received_at;

        let make_session = |state: SessionState| {
            let mut s = base_session(
                AgentId::Kiro,
                session_id.clone(),
                state,
                cwd.clone(),
                raw.pid,
                now,
            );
            s.model = first_str(obj, &["model", "model_id"]).map(str::to_string);
            s
        };

        match raw.event_name.trim() {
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
                let err_raw = first_str(obj, &["error", "message"]).unwrap_or("");
                Some(NormalizedAgentEvent::SessionUpdated {
                    session: make_session(SessionState::Error {
                        code: classify_error_code(err_raw),
                    }),
                })
            }
            "Stop" => {
                let mut session = make_session(SessionState::WaitingUser);
                session.last_summary = first_str(obj, &["summary", "last_assistant_message"])
                    .map(|s| sanitize_summary(s, 120));
                Some(NormalizedAgentEvent::SessionUpdated { session })
            }
            "SessionEnd" => Some(NormalizedAgentEvent::SessionEnded {
                agent_id: AgentId::Kiro,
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
                AgentId::Kiro,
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
            AgentId::Kiro,
            &["kiro", "kiro-plugin"],
            &self.magpie_cache_paths,
            now,
        )
    }

    async fn scan_session_history(&self, since: Option<DateTime<Utc>>) -> Vec<SessionHistoryEntry> {
        let mut by_id: HashMap<String, SessionHistoryEntry> = HashMap::new();
        let sessions_dir = self.kiro_dir.join("sessions");
        if sessions_dir.exists() {
            let mut files = Vec::new();
            collect_files_recursive(
                &sessions_dir,
                &|p| {
                    matches!(
                        p.extension().and_then(|e| e.to_str()),
                        Some("json" | "jsonl")
                    )
                },
                &mut files,
            );
            for path in files {
                if let (Some(cutoff), Some(mtime)) = (since, file_mtime_utc(&path)) {
                    if mtime < cutoff {
                        continue;
                    }
                }
                if let Some(entry) = parse_kiro_session_file(&path) {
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
                detail: "kiro_settings_not_object".to_string(),
            })?;

        let hooks_obj = root_obj
            .entry("hooks".to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !hooks_obj.is_object() {
            *hooks_obj = Value::Object(Map::new());
        }
        let hooks_map = hooks_obj.as_object_mut().expect("ensured object");

        let bin = quote_cli_arg(&ctx.hook_binary_path.display().to_string());
        for &(event_name, blocking) in KIRO_HOOK_EVENTS {
            let blocking_flag = if blocking { " --blocking" } else { "" };
            let cmd = format!("{bin} hook --agent kiro --event {event_name}{blocking_flag}");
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
                agent_id: AgentId::Kiro,
                status: if ctx.dry_run {
                    InstallStatus::PreviewOnly
                } else {
                    InstallStatus::Installed
                },
                changes: vec![change],
            }),
            None => Ok(InstallReport {
                agent_id: AgentId::Kiro,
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
                agent_id: AgentId::Kiro,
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
                agent_id: AgentId::Kiro,
                status: if ctx.dry_run {
                    InstallStatus::PreviewOnly
                } else {
                    InstallStatus::Uninstalled
                },
                changes: vec![change],
            }),
            None => Ok(InstallReport {
                agent_id: AgentId::Kiro,
                status: InstallStatus::Uninstalled,
                changes: Vec::new(),
            }),
        }
    }
}

fn default_kiro_app_support_dir(home: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/Kiro")
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var("APPDATA")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
            .join("Kiro")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        home.join(".config/Kiro")
    }
}

fn default_kiro_cli_db_path(home: &Path) -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/kiro-cli/data.sqlite3")
    }
    #[cfg(target_os = "windows")]
    {
        std::env::var("APPDATA")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
            .join("kiro-cli/data.sqlite3")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        home.join(".local/share/kiro-cli/data.sqlite3")
    }
}

fn read_kiro_cli_db_creds(db_path: &Path, now: DateTime<Utc>) -> Option<KiroCreds> {
    if !db_path.is_file() {
        return None;
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(db_path, flags).ok()?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(500));

    for kind in ["social", "odic", "external-idp"] {
        let key = format!("kirocli:{kind}:token");
        let raw: String = match conn.query_row(
            "SELECT value FROM auth_kv WHERE key = ?1",
            rusqlite::params![key],
            |row| row.get(0),
        ) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let Some(obj) = val.as_object() else {
            continue;
        };
        let Some(access) = first_str(obj, &["access_token"]) else {
            continue;
        };
        if let Some(exp) = obj.get("expires_at").and_then(parse_timestamp) {
            if exp <= now {
                continue;
            }
        }
        let region = first_str(obj, &["region"])
            .unwrap_or("us-east-1")
            .to_string();
        let profile_arn = first_str(obj, &["profile_arn"]).map(str::to_string);
        let start_url = first_str(obj, &["start_url"]).unwrap_or("");
        let builder_id =
            kind == "odic" && (start_url.is_empty() || start_url == KIRO_BUILDER_ID_START);
        let token_type = (kind == "external-idp").then_some("EXTERNAL_IDP");

        return Some(KiroCreds {
            access_token: access.to_string(),
            token_type,
            region,
            profile_arn,
            builder_id,
        });
    }
    None
}

fn read_kiro_ide_sso_creds(path: &Path, now: DateTime<Utc>) -> Option<KiroCreds> {
    let raw = std::fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let obj = val.as_object()?;
    let access = first_str(obj, &["accessToken"])?;
    if let Some(exp) = obj.get("expiresAt").and_then(parse_timestamp) {
        if exp <= now {
            return None;
        }
    }
    let region = first_str(obj, &["region"])
        .unwrap_or("us-east-1")
        .to_string();
    let profile_arn = first_str(obj, &["profileArn"]).map(str::to_string);
    let builder_id =
        first_str(obj, &["provider"]).is_some_and(|p| p.eq_ignore_ascii_case("BuilderId"));

    Some(KiroCreds {
        access_token: access.to_string(),
        token_type: None,
        region,
        profile_arn,
        builder_id,
    })
}

async fn resolve_kiro_profile(client: &reqwest::Client, creds: &KiroCreds) -> Option<String> {
    for region in ["us-east-1", "eu-central-1"] {
        let url = format!("https://management.{region}.kiro.dev/List-Available-Profiles");
        let mut req = client
            .post(&url)
            .header("Authorization", format!("Bearer {}", creds.access_token))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .json(&json!({}));
        if let Some(tt) = creds.token_type {
            req = req.header("tokentype", tt);
        }
        if let Ok(resp) = req.send().await {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>().await {
                    if let Some(arn) =
                        val.get("profiles")
                            .and_then(Value::as_array)
                            .and_then(|arr| {
                                arr.iter()
                                    .find_map(|p| p.get("arn").and_then(Value::as_str))
                            })
                    {
                        if !arn.is_empty() {
                            return Some(arn.to_string());
                        }
                    }
                }
            }
        }
    }
    None
}

fn kiro_api_region(profile_arn: &str, signed_in_region: &str) -> String {
    let parts: Vec<&str> = profile_arn.split(':').collect();
    if parts.len() > 4 && !parts[3].is_empty() {
        return parts[3].to_string();
    }
    if signed_in_region.starts_with("eu-") {
        "eu-central-1".to_string()
    } else {
        "us-east-1".to_string()
    }
}

/// Pure parser for Kiro `Get-Usage-Limits` JSON response (monthly base credits + free trial + bonuses).
pub fn parse_kiro_usage_limits(data: &Value, now: DateTime<Utc>) -> Option<AgentUsageSnapshot> {
    let list = data.get("usageBreakdownList").and_then(Value::as_array)?;
    let top_reset = data
        .get("nextDateReset")
        .and_then(Value::as_f64)
        .and_then(epoch_to_utc);

    let mut windows = Vec::new();
    let now_secs = now.timestamp() as f64;

    for item in list {
        let Some(obj) = item.as_object() else {
            continue;
        };

        // 1. Base monthly plan credits
        if let (Some(used), Some(limit)) = (
            json_f64(obj.get("currentUsageWithPrecision")),
            json_f64(obj.get("usageLimitWithPrecision")),
        ) {
            if limit > 0.0 && used >= 0.0 {
                let resets_at = obj
                    .get("nextDateReset")
                    .and_then(Value::as_f64)
                    .and_then(epoch_to_utc)
                    .or(top_reset);
                windows.push(QuotaWindow {
                    id: "monthly_credits".to_string(),
                    kind: QuotaWindowKind::Monthly,
                    used_percent: ((used / limit) * 100.0).clamp(0.0, 100.0),
                    resets_at,
                });
            }
        }

        // 2. Active Free Trial credits
        if let Some(trial) = obj.get("freeTrialInfo").and_then(Value::as_object) {
            let active = first_str(trial, &["freeTrialStatus"])
                .is_some_and(|s| s.eq_ignore_ascii_case("ACTIVE"));
            if active {
                if let (Some(used), Some(limit)) = (
                    json_f64(trial.get("currentUsageWithPrecision")),
                    json_f64(trial.get("usageLimitWithPrecision")),
                ) {
                    if limit > 0.0 && used >= 0.0 {
                        let resets_at = trial
                            .get("freeTrialExpiry")
                            .and_then(Value::as_f64)
                            .and_then(epoch_to_utc);
                        windows.push(QuotaWindow {
                            id: "free_trial".to_string(),
                            kind: QuotaWindowKind::ModelPool {
                                pool_key: "free_trial".to_string(),
                            },
                            used_percent: ((used / limit) * 100.0).clamp(0.0, 100.0),
                            resets_at,
                        });
                    }
                }
            }
        }

        // 3. Active Bonus credits (ignore EXPIRED/REVOKED/CANCELLED)
        if let Some(bonuses) = obj.get("bonuses").and_then(Value::as_array) {
            let mut bonus_used = 0.0;
            let mut bonus_limit = 0.0;
            let mut soonest_expiry: Option<DateTime<Utc>> = None;

            for b in bonuses {
                let Some(bobj) = b.as_object() else {
                    continue;
                };
                let status = first_str(bobj, &["status"])
                    .unwrap_or("")
                    .to_ascii_uppercase();
                if status != "ACTIVE" && status != "EXHAUSTED" {
                    continue;
                }
                let exp_secs = json_f64(bobj.get("expiresAt")).unwrap_or(0.0);
                if exp_secs > 0.0 && exp_secs <= now_secs {
                    continue;
                }
                let used = json_f64(bobj.get("currentUsage")).unwrap_or(0.0);
                let limit = json_f64(bobj.get("usageLimit")).unwrap_or(0.0);
                if limit <= 0.0 {
                    continue;
                }
                bonus_used += used.max(0.0);
                bonus_limit += limit;
                if let Some(exp_dt) = epoch_to_utc(exp_secs) {
                    if soonest_expiry.map_or(true, |cur| exp_dt < cur) {
                        soonest_expiry = Some(exp_dt);
                    }
                }
            }

            if bonus_limit > 0.0 {
                windows.push(QuotaWindow {
                    id: "bonus_credits".to_string(),
                    kind: QuotaWindowKind::ModelPool {
                        pool_key: "bonus_credits".to_string(),
                    },
                    used_percent: ((bonus_used / bonus_limit) * 100.0).clamp(0.0, 100.0),
                    resets_at: soonest_expiry,
                });
            }
        }
    }

    if windows.is_empty() {
        return None;
    }

    let plan_tier = data
        .get("subscriptionInfo")
        .and_then(|s| s.get("subscriptionTitle"))
        .and_then(Value::as_str)
        .map(format_kiro_plan_title)
        .filter(|s| !s.is_empty());

    Some(AgentUsageSnapshot {
        agent_id: AgentId::Kiro,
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

fn format_kiro_plan_title(raw: &str) -> String {
    raw.split_whitespace()
        .map(|w| {
            let lower = w.to_ascii_lowercase();
            let mut chars = lower.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_kiro_session_file(path: &Path) -> Option<SessionHistoryEntry> {
    let raw = std::fs::read_to_string(path).ok()?;
    if raw.trim().is_empty() {
        return None;
    }
    let mtime = file_mtime_utc(path).unwrap_or_else(Utc::now);
    let stem = path.file_stem()?.to_str()?.to_string();

    let mut id = stem.clone();
    let mut cwd = String::new();
    let mut title = None;
    let mut snippet = None;
    let mut model = None;
    let mut started_at = None;
    let mut updated_at = None;
    let mut message_count = 0u32;

    if path.extension().and_then(|e| e.to_str()) == Some("json") {
        let val: Value = serde_json::from_str(&raw).ok()?;
        let obj = val.as_object()?;
        if let Some(s) = first_str(obj, &["id", "session_id", "sessionId"]) {
            id = s.to_string();
        }
        cwd = first_str(obj, &["cwd", "workspace", "directory"])
            .unwrap_or("")
            .to_string();
        title = first_str(obj, &["title", "name"]).map(|s| sanitize_summary(s, 96));
        model = first_str(obj, &["model"]).map(str::to_string);
        started_at = obj
            .get("createdAt")
            .or_else(|| obj.get("started_at"))
            .and_then(parse_timestamp);
        updated_at = obj
            .get("updatedAt")
            .or_else(|| obj.get("updated_at"))
            .and_then(parse_timestamp);
        if let Some(msgs) = obj.get("messages").and_then(Value::as_array) {
            message_count = msgs.len() as u32;
        }
    } else {
        for line in raw.lines() {
            let Ok(val) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let Some(obj) = val.as_object() else {
                continue;
            };
            if let Some(s) = first_str(obj, &["session_id", "sessionId"]) {
                id = s.to_string();
            }
            if cwd.is_empty() {
                if let Some(c) = first_str(obj, &["cwd", "workspace"]) {
                    cwd = c.to_string();
                }
            }
            if let Some(ts) = obj.get("timestamp").and_then(parse_timestamp) {
                if started_at.map_or(true, |s| ts < s) {
                    started_at = Some(ts);
                }
                if updated_at.map_or(true, |u| ts > u) {
                    updated_at = Some(ts);
                }
            }
            if let Some(t) = first_str(obj, &["title"]) {
                title = Some(sanitize_summary(t, 96));
            }
            if let Some(m) = first_str(obj, &["model"]) {
                model = Some(m.to_string());
            }
            let role = first_str(obj, &["role", "type"]).unwrap_or("");
            if let Some(text) = first_str(obj, &["content", "text"]) {
                message_count = message_count.saturating_add(1);
                if role == "user" && title.is_none() {
                    title = Some(sanitize_summary(text, 96));
                } else if role == "assistant" {
                    snippet = Some(sanitize_summary(text, 120));
                }
            }
        }
    }

    if message_count == 0 && title.is_none() {
        return None;
    }

    let project_name = project_name_from_cwd(&cwd).unwrap_or_else(|| "Kiro".to_string());
    Some(SessionHistoryEntry {
        id: id.clone(),
        agent_id: AgentId::Kiro,
        cwd,
        project_name,
        title: title.unwrap_or_else(|| clamp_chars(&id, 48)),
        snippet,
        model,
        tokens: TokenTotals::default(),
        cost_usd: None,
        message_count,
        started_at: started_at.unwrap_or(mtime),
        updated_at: updated_at.unwrap_or(mtime),
        source_path: path.display().to_string(),
        resumable: false,
    })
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
            "toprail-kiro-{prefix}-{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn parses_kiro_usage_limits_base_trial_and_active_bonuses() {
        let now = DateTime::parse_from_rfc3339("2026-12-24T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let reset_ts = (now + Duration::days(7)).timestamp() as f64;
        let bonus_exp = (now + Duration::days(30)).timestamp() as f64;
        let expired_ts = (now - Duration::days(1)).timestamp() as f64;

        let payload = json!({
            "subscriptionInfo": { "subscriptionTitle": "KIRO PRO" },
            "nextDateReset": reset_ts,
            "usageBreakdownList": [{
                "displayNamePlural": "Credits",
                "currentUsageWithPrecision": 250.0,
                "usageLimitWithPrecision": 1000.0,
                "freeTrialInfo": {
                    "freeTrialStatus": "ACTIVE",
                    "currentUsageWithPrecision": 10.0,
                    "usageLimitWithPrecision": 50.0,
                    "freeTrialExpiry": bonus_exp
                },
                "bonuses": [
                    {
                        "displayName": "Promo Credits",
                        "status": "ACTIVE",
                        "currentUsage": 25.0,
                        "usageLimit": 100.0,
                        "expiresAt": bonus_exp
                    },
                    {
                        "displayName": "Old Expired",
                        "status": "EXPIRED",
                        "currentUsage": 50.0,
                        "usageLimit": 50.0,
                        "expiresAt": expired_ts
                    }
                ]
            }]
        });

        let snap = parse_kiro_usage_limits(&payload, now).unwrap();
        assert_eq!(snap.agent_id, AgentId::Kiro);
        assert_eq!(snap.plan_tier.as_deref(), Some("Kiro Pro"));
        assert_eq!(snap.windows.len(), 3);
        assert_eq!(snap.windows[0].id, "monthly_credits");
        assert!((snap.windows[0].used_percent - 25.0).abs() < 1e-6);
        assert_eq!(snap.windows[1].id, "free_trial");
        assert!((snap.windows[1].used_percent - 20.0).abs() < 1e-6);
        assert_eq!(snap.windows[2].id, "bonus_credits");
        assert!((snap.windows[2].used_percent - 25.0).abs() < 1e-6);
    }

    #[tokio::test]
    async fn kiro_adapter_scans_sessions_installs_hooks_and_reads_magpie_cache() {
        let root = temp_dir("e2e");
        let kiro_dir = root.join(".kiro");
        let sessions_dir = kiro_dir.join("sessions");
        let sso_dir = root.join("sso");
        std::fs::create_dir_all(&sessions_dir).unwrap();
        std::fs::create_dir_all(&sso_dir).unwrap();

        let now = Utc::now();
        std::fs::write(
            sessions_dir.join("k-1.jsonl"),
            format!(
                "{}\n{}\n",
                json!({
                    "session_id": "k-1",
                    "cwd": "/work/kiro-app",
                    "role": "user",
                    "timestamp": (now - Duration::minutes(3)).to_rfc3339(),
                    "content": "Generate Kiro spec"
                }),
                json!({
                    "session_id": "k-1",
                    "role": "assistant",
                    "model": "claude-sonnet-4-6",
                    "timestamp": (now - Duration::minutes(1)).to_rfc3339(),
                    "content": "Spec generated successfully."
                })
            ),
        )
        .unwrap();

        let magpie_cache = root.join("quotas.json");
        std::fs::write(
            &magpie_cache,
            serde_json::to_string(&json!({
                "kiro/dev@example.com": {
                    "at": now.to_rfc3339(),
                    "quota": {
                        "provider": "kiro",
                        "plan": "Kiro Free",
                        "windows": [{
                            "name": "Credits",
                            "used": 62.5,
                            "resetsAt": (now + Duration::days(15)).to_rfc3339(),
                            "span": 2592000
                        }]
                    }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let adapter = KiroAdapter::with_paths(kiro_dir.clone(), root.join("cli.db"), sso_dir)
            .with_magpie_cache(vec![magpie_cache]);
        assert!(adapter.descriptor().installed);

        let history = adapter.scan_session_history(None).await;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, "k-1");
        assert_eq!(history[0].title, "Generate Kiro spec");

        let usage = adapter.fetch_usage_telemetry().await.unwrap();
        assert_eq!(usage.plan_tier.as_deref(), Some("Kiro Free"));
        assert!((usage.windows[0].used_percent - 62.5).abs() < 1e-6);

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

        let empty = KiroAdapter::with_paths(root.join("m1"), root.join("m2"), root.join("m3"));
        assert!(empty.fetch_usage_telemetry().await.is_none());

        let _ = std::fs::remove_dir_all(&root);
    }
}
