//! Shared pure utilities reused equally across all 8 first-class coding-agent adapters.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{Map, Value};
use toprail_core::{
    ActiveTool, AgentErrorCode, AgentId, AgentSession, AgentUsageSnapshot, CoreError, CostBasis,
    InstallChange, QuotaWindow, QuotaWindowKind, SecretScrubber, SessionState, TelemetrySource,
    TokenTotals, ToolCategory, FRESH_ERROR_PRIORITY_SECS,
};

/// Returns `true` when a passively discovered session ends in [`SessionState::Error`]
/// and its `updated_at` timestamp is older than [`FRESH_ERROR_PRIORITY_SECS`] (3 minutes).
///
/// Stale errored transcripts belong in session history (FTS5) rather than crowding out
/// active live sessions in the HUD rail.
pub fn is_stale_passive_error(
    state: &SessionState,
    updated_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> bool {
    matches!(state, SessionState::Error { .. })
        && (now - updated_at).num_seconds() > FRESH_ERROR_PRIORITY_SECS
}

/// Marker substrings identifying hook commands owned by Toprail so merge-safe
/// installers/uninstallers only ever touch Toprail's own entries.
pub const TOPRAIL_HOOK_MARKERS: [&str; 4] = [
    "toprail-hook",
    "toprail hook",
    "toprail statusline",
    "toprail-bridge",
];

/// Returns `true` if a hook command string belongs to Toprail.
pub fn is_toprail_command(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    TOPRAIL_HOOK_MARKERS.iter().any(|m| lower.contains(m))
}

/// Safely quotes a CLI binary path or argument if it contains whitespace or shell metacharacters.
pub fn quote_cli_arg(s: &str) -> String {
    if s.is_empty() {
        return "\"\"".to_string();
    }
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '\\' | '.' | '_' | '-' | ':'))
    {
        s.to_string()
    } else {
        format!("\"{}\"", s.replace('"', "\\\""))
    }
}

/// Classifies an arbitrary tool name from any coding agent into a normalized [`ToolCategory`].
pub fn classify_tool(name: &str) -> ToolCategory {
    let lower = name.trim().to_ascii_lowercase();
    if lower.starts_with("mcp__") || lower.starts_with("mcp_") || lower.contains("mcp:") {
        return ToolCategory::Mcp;
    }
    match lower.as_str() {
        "bash" | "shell" | "exec_command" | "run_command" | "run_shell_command" | "command"
        | "terminal" | "execute" | "sh" | "zsh" | "powershell" => ToolCategory::Shell,

        "read" | "read_file" | "view_file" | "view_file_outline" | "view_code_item"
        | "list_dir" | "list_directory" | "ls" | "glob" | "find_by_name" | "read_many_files"
        | "cat" => ToolCategory::FileRead,

        "edit"
        | "multi_edit"
        | "multiedit"
        | "replace"
        | "replace_file_content"
        | "multi_replace_file_content"
        | "apply_patch"
        | "patch"
        | "str_replace"
        | "str_replace_editor"
        | "notebook_edit"
        | "notebookedit" => ToolCategory::FileEdit,

        "write" | "write_file" | "write_to_file" | "create_file" | "save_file" => {
            ToolCategory::FileWrite
        }

        "grep" | "grep_search" | "ripgrep" | "search" | "search_files" | "codebase_search"
        | "find_files" => ToolCategory::Search,

        "webfetch" | "web_fetch" | "websearch" | "web_search" | "search_web"
        | "read_url_content" | "fetch" | "browser" | "google_web_search" => ToolCategory::Web,

        "task" | "agent" | "subagent" | "invoke_subagent" | "dispatch_agent" | "run_workflow" => {
            ToolCategory::Subagent
        }

        _ if lower.contains("shell") || lower.contains("bash") || lower.contains("command") => {
            ToolCategory::Shell
        }
        _ if lower.contains("write") => ToolCategory::FileWrite,
        _ if lower.contains("edit") || lower.contains("patch") || lower.contains("replace") => {
            ToolCategory::FileEdit
        }
        _ if lower.contains("read") || lower.contains("view") || lower.contains("list") => {
            ToolCategory::FileRead
        }
        _ if lower.contains("grep") || lower.contains("search") || lower.contains("find") => {
            ToolCategory::Search
        }
        _ if lower.contains("web") || lower.contains("http") || lower.contains("url") => {
            ToolCategory::Web
        }
        _ if lower.contains("agent") => ToolCategory::Subagent,
        _ => ToolCategory::Other,
    }
}

/// Maps raw agent API / runtime error strings to structured [`AgentErrorCode`] variants.
pub fn classify_error_code(raw: &str) -> AgentErrorCode {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return AgentErrorCode::Unknown;
    }
    if lower.contains("rate_limit")
        || lower.contains("rate limit")
        || lower.contains("429")
        || lower.contains("overloaded")
    {
        AgentErrorCode::RateLimit
    } else if lower.contains("quota")
        || lower.contains("billing")
        || lower.contains("insufficient_quota")
        || lower.contains("credit")
    {
        AgentErrorCode::QuotaExhausted
    } else if lower.contains("org_not_allowed")
        || lower.contains("organization")
        || lower.contains("forbidden")
        || lower.contains("account_on_hold")
    {
        AgentErrorCode::OrgNotAllowed
    } else if lower.contains("expired") || lower.contains("token_expired") {
        AgentErrorCode::AuthExpired
    } else if lower.contains("auth")
        || lower.contains("credential")
        || lower.contains("401")
        || lower.contains("unauthorized")
        || lower.contains("verification_required")
    {
        AgentErrorCode::AuthRequired
    } else if lower.contains("context")
        || lower.contains("max_output_tokens")
        || lower.contains("too_long")
        || lower.contains("token_limit")
    {
        AgentErrorCode::ContextOverflow
    } else if lower.contains("network")
        || lower.contains("timeout")
        || lower.contains("connection")
        || lower.contains("dns")
        || lower.contains("econnrefused")
        || lower.contains("server_error")
        || lower.contains("503")
        || lower.contains("502")
    {
        AgentErrorCode::NetworkError
    } else if lower.contains("tool") {
        AgentErrorCode::ToolFailed
    } else if lower.contains("crash") || lower.contains("sigkill") || lower.contains("panic") {
        AgentErrorCode::ProcessCrashed
    } else {
        AgentErrorCode::Unknown
    }
}

/// Extracts a concise, secret-redacted target preview from tool arguments.
pub fn extract_tool_target(tool_name: &str, args: &Value) -> Option<String> {
    let raw = if let Some(obj) = args.as_object() {
        [
            "command",
            "CommandLine",
            "cmd",
            "file_path",
            "filePath",
            "TargetFile",
            "AbsolutePath",
            "Path",
            "path",
            "pattern",
            "query",
            "Query",
            "url",
            "Url",
            "description",
        ]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
        .map(str::to_string)
    } else if let Some(s) = args.as_str() {
        serde_json::from_str::<Value>(s)
            .ok()
            .and_then(|parsed| extract_tool_target(tool_name, &parsed))
            .or_else(|| {
                let t = s.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            })
    } else {
        None
    }?;

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let is_shell = classify_tool(tool_name) == ToolCategory::Shell;
    let display = if !is_shell && (trimmed.starts_with('/') || trimmed.contains('\\')) {
        project_name_from_cwd(trimmed).unwrap_or_else(|| trimmed.to_string())
    } else {
        trimmed.to_string()
    };

    let redacted = SecretScrubber::global().redact(&display);
    let collapsed: String = redacted.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(clamp_chars(&collapsed, 96))
}

/// Extracts the final path component cross-platform (handles both `/` and `\`).
pub fn project_name_from_cwd(cwd: &str) -> Option<String> {
    cwd.trim()
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Sanitizes markdown/whitespace noise from short assistant summaries or titles.
pub fn sanitize_summary(text: &str, max_chars: usize) -> String {
    let cleaned = text
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            trimmed.trim_start_matches(['#', '>', '*', '-']).trim()
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let collapsed: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    clamp_chars(&collapsed, max_chars)
}

/// Clamps `text` to at most `max_chars` Unicode scalar values, appending `…` if truncated.
pub fn clamp_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Strips XML-style prompt wrappers like `<system-reminder>...</system-reminder>` or
/// `<command-name>...</command-name>` when deriving clean human session titles.
pub fn strip_xml_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Reads the trailing `max_bytes` of a file and splits into complete non-empty lines,
/// discarding a potentially split leading line when the file exceeds `max_bytes`.
pub fn read_tail_lines(path: &Path, max_bytes: usize) -> Vec<String> {
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let Ok(meta) = file.metadata() else {
        return Vec::new();
    };
    let len = meta.len();
    if len == 0 {
        return Vec::new();
    }

    let read_len = (len as usize).min(max_bytes);
    let truncated = len > read_len as u64;
    if file.seek(SeekFrom::End(-(read_len as i64))).is_err() {
        return Vec::new();
    }

    let mut buf = vec![0u8; read_len];
    if file.read_exact(&mut buf).is_err() {
        return Vec::new();
    }

    let text = String::from_utf8_lossy(&buf);
    let mut lines = text.lines();
    if truncated {
        let _ = lines.next();
    }
    lines
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

/// Returns a file's modification timestamp as UTC [`DateTime`].
pub fn file_mtime_utc(path: &Path) -> Option<DateTime<Utc>> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    Some(DateTime::<Utc>::from(modified))
}

/// Parses ISO-8601 strings or Unix epoch timestamps (seconds or milliseconds).
pub fn parse_timestamp(val: &Value) -> Option<DateTime<Utc>> {
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
            return Some(dt.with_timezone(&Utc));
        }
        if let Ok(num) = trimmed.parse::<f64>() {
            return epoch_to_utc(num);
        }
        return None;
    }
    if let Some(n) = val.as_i64() {
        return epoch_to_utc(n as f64);
    }
    if let Some(n) = val.as_u64() {
        return epoch_to_utc(n as f64);
    }
    if let Some(n) = val.as_f64() {
        return epoch_to_utc(n);
    }
    None
}

pub fn epoch_to_utc(num: f64) -> Option<DateTime<Utc>> {
    if !num.is_finite() || num <= 0.0 {
        return None;
    }
    // Heuristic: values >= 1e12 are Unix milliseconds; smaller values are Unix seconds.
    let (secs, nanos) = if num >= 1_000_000_000_000.0 {
        let ms = num as i64;
        (ms / 1_000, ((ms % 1_000).max(0) as u32) * 1_000_000)
    } else {
        let secs = num.trunc() as i64;
        let frac = ((num.fract().max(0.0)) * 1_000_000_000.0) as u32;
        (secs, frac.min(999_999_999))
    };
    Utc.timestamp_opt(secs, nanos).single()
}

/// Extracts a `u64` from JSON integer or floating-point numbers.
pub fn json_u64(val: Option<&Value>) -> u64 {
    match val {
        Some(Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_i64().map(|v| v.max(0) as u64))
            .or_else(|| n.as_f64().map(|v| v.max(0.0) as u64))
            .unwrap_or(0),
        _ => 0,
    }
}

/// Extracts an `f64` from JSON numbers.
pub fn json_f64(val: Option<&Value>) -> Option<f64> {
    match val {
        Some(Value::Number(n)) => n.as_f64(),
        _ => None,
    }
}

/// Helper to read the first non-empty string field matching any of `keys`.
pub fn first_str<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Builds a baseline [`AgentSession`] pre-populated with common metadata.
pub fn base_session(
    agent_id: AgentId,
    id: String,
    state: SessionState,
    cwd: Option<String>,
    pid: Option<u32>,
    now: DateTime<Utc>,
) -> AgentSession {
    let project_name = cwd.as_deref().and_then(project_name_from_cwd);
    AgentSession {
        id,
        agent_id,
        state,
        active_tool: None,
        cwd,
        project_name,
        git_branch: None,
        model: None,
        pid,
        tty: None,
        transcript_path: None,
        started_at: now,
        updated_at: now,
        context: None,
        prompt_cache: None,
        subagents: Vec::new(),
        last_summary: None,
        turn_tokens: None,
        estimated_cost_usd: None,
    }
}

/// Creates a standard compacting [`ActiveTool`] marker recognized by `FleetAggregator`.
pub fn compacting_tool(started_at: DateTime<Utc>) -> ActiveTool {
    ActiveTool {
        name: "compact".to_string(),
        category: ToolCategory::Other,
        target: None,
        started_at,
    }
}

/// Loads an existing JSON object from `path`, returning an empty `{}` if absent.
pub fn read_json_object_or_empty(path: &Path) -> Result<(String, Value), CoreError> {
    if !path.exists() {
        return Ok((String::new(), Value::Object(Map::new())));
    }
    let raw = std::fs::read_to_string(path)?;
    if raw.trim().is_empty() {
        return Ok((raw, Value::Object(Map::new())));
    }
    let parsed: Value = serde_json::from_str(&raw)?;
    if !parsed.is_object() {
        return Err(CoreError::InvalidConfig {
            detail: format!("expected_json_object:{}", path.display()),
        });
    }
    Ok((raw, parsed))
}

/// Computes a concise unified-style line diff preview between `before` and `after`.
pub fn unified_diff_preview(path: &Path, before: &str, after: &str) -> String {
    let name = path.display();
    let mut out = format!("--- a/{name}\n+++ b/{name}\n");
    let before_lines: Vec<&str> = before.lines().collect();
    let after_lines: Vec<&str> = after.lines().collect();

    // Find shared prefix and suffix to keep the preview crisp and readable.
    let prefix = before_lines
        .iter()
        .zip(after_lines.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = before_lines[prefix..]
        .iter()
        .rev()
        .zip(after_lines[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();

    let b_end = before_lines.len().saturating_sub(suffix);
    let a_end = after_lines.len().saturating_sub(suffix);

    let ctx_start = prefix.saturating_sub(2);
    let ctx_end_b = (b_end + 2).min(before_lines.len());
    let ctx_end_a = (a_end + 2).min(after_lines.len());

    out.push_str(&format!(
        "@@ -{},{} +{},{} @@\n",
        ctx_start + 1,
        ctx_end_b.saturating_sub(ctx_start),
        ctx_start + 1,
        ctx_end_a.saturating_sub(ctx_start)
    ));

    for line in &before_lines[ctx_start..prefix] {
        out.push_str(&format!(" {line}\n"));
    }
    for line in &before_lines[prefix..b_end] {
        out.push_str(&format!("-{line}\n"));
    }
    for line in &after_lines[prefix..a_end] {
        out.push_str(&format!("+{line}\n"));
    }
    for line in &before_lines[b_end..ctx_end_b] {
        out.push_str(&format!(" {line}\n"));
    }
    out
}

/// Writes `new_value` as pretty JSON with `.bak` backup and atomic rename,
/// or returns a dry-run diff preview without touching disk.
pub fn write_json_with_backup(
    path: &Path,
    before_raw: &str,
    new_value: &Value,
    dry_run: bool,
) -> Result<Option<InstallChange>, CoreError> {
    let mut after_raw = serde_json::to_string_pretty(new_value)?;
    after_raw.push('\n');

    if before_raw.trim() == after_raw.trim() {
        return Ok(None);
    }

    let diff_preview = unified_diff_preview(path, before_raw, &after_raw);
    if dry_run {
        return Ok(Some(InstallChange {
            file_path: path.display().to_string(),
            backup_path: None,
            diff_preview,
        }));
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let backup_path = if path.exists() {
        let bak = backup_path_for(path);
        std::fs::copy(path, &bak)?;
        Some(bak.display().to_string())
    } else {
        None
    };

    atomic_write(path, after_raw.as_bytes())?;

    Ok(Some(InstallChange {
        file_path: path.display().to_string(),
        backup_path,
        diff_preview,
    }))
}

/// Writes a plain text file with `.bak` backup and atomic rename (or dry-run diff).
pub fn write_text_with_backup(
    path: &Path,
    new_content: &str,
    dry_run: bool,
) -> Result<Option<InstallChange>, CoreError> {
    let before_raw = if path.exists() {
        std::fs::read_to_string(path)?
    } else {
        String::new()
    };

    if before_raw == new_content {
        return Ok(None);
    }

    let diff_preview = unified_diff_preview(path, &before_raw, new_content);
    if dry_run {
        return Ok(Some(InstallChange {
            file_path: path.display().to_string(),
            backup_path: None,
            diff_preview,
        }));
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let backup_path = if path.exists() {
        let bak = backup_path_for(path);
        std::fs::copy(path, &bak)?;
        Some(bak.display().to_string())
    } else {
        None
    };

    atomic_write(path, new_content.as_bytes())?;

    Ok(Some(InstallChange {
        file_path: path.display().to_string(),
        backup_path,
        diff_preview,
    }))
}

pub fn backup_path_for(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("toprail");
    let tmp_path = parent.join(format!(".{file_name}.toprail-tmp-{}", std::process::id()));
    std::fs::write(&tmp_path, bytes)?;
    std::fs::rename(&tmp_path, path)?;
    Ok(())
}

/// Recursively collects files matching `predicate` under `root`.
pub fn collect_files_recursive<F>(root: &Path, predicate: &F, out: &mut Vec<PathBuf>)
where
    F: Fn(&Path) -> bool,
{
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files_recursive(&path, predicate, out);
        } else if predicate(&path) {
            out.push(path);
        }
    }
}

/// Builds a short-timeout read-only HTTPS client for official provider quota queries.
/// Redirects are disabled to prevent bearer tokens or session cookies from leaking across hosts.
pub fn quota_http_client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(StdDuration::from_secs(5))
        .connect_timeout(StdDuration::from_secs(3))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()
}

/// Candidate locations for `yetone/magpie`'s local cached quota file (`quotas.json`).
/// Strictly read-only — never touches `logins.json` or any credential stores.
pub fn default_magpie_quota_cache_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            paths.push(PathBuf::from(trimmed).join("magpie").join("quotas.json"));
        }
    }
    if let Some(home) = dirs::home_dir() {
        paths.push(home.join(".config").join("magpie").join("quotas.json"));
        paths.push(home.join(".magpie").join("quotas.json"));
    }
    if let Some(cfg) = dirs::config_dir() {
        let candidate = cfg.join("magpie").join("quotas.json");
        if !paths.contains(&candidate) {
            paths.push(candidate);
        }
    }
    paths
}

/// Reads cached quota windows from `yetone/magpie`'s local `quotas.json` (read-only fallback)
/// for any entry whose provider key matches one of `provider_prefixes` (e.g. `"workbuddy"`, `"cursor"`, `"kiro"`).
pub fn read_magpie_cached_quota(
    agent_id: AgentId,
    provider_prefixes: &[&str],
    cache_paths: &[PathBuf],
    now: DateTime<Utc>,
) -> Option<AgentUsageSnapshot> {
    for path in cache_paths {
        let Ok(raw) = std::fs::read_to_string(path) else {
            continue;
        };
        if let Some(snapshot) =
            parse_magpie_quotas_json(&raw, agent_id.clone(), provider_prefixes, now)
        {
            return Some(snapshot);
        }
    }
    None
}

/// Pure parser for `yetone/magpie`'s `quotas.json` cache schema (`map[provider/user]lastQuota`).
pub fn parse_magpie_quotas_json(
    raw: &str,
    agent_id: AgentId,
    provider_prefixes: &[&str],
    now: DateTime<Utc>,
) -> Option<AgentUsageSnapshot> {
    let root: Value = serde_json::from_str(raw).ok()?;
    let obj = root.as_object()?;

    let mut best: Option<(DateTime<Utc>, AgentUsageSnapshot)> = None;

    for (key, entry) in obj {
        let key_lower = key.to_ascii_lowercase();
        let entry_provider = entry
            .get("quota")
            .and_then(|q| q.get("provider"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();

        let matches_provider = provider_prefixes.iter().any(|pref| {
            let p = pref.to_ascii_lowercase();
            entry_provider == p || key_lower.starts_with(&format!("{p}/"))
        });
        if !matches_provider {
            continue;
        }

        let captured_at = entry.get("at").and_then(parse_timestamp).unwrap_or(now);
        // Ignore stale cache entries older than 24 hours.
        if (now - captured_at) > Duration::hours(24) {
            continue;
        }

        let Some(quota) = entry.get("quota").and_then(Value::as_object) else {
            continue;
        };
        let Some(raw_windows) = quota.get("windows").and_then(Value::as_array) else {
            continue;
        };

        let mut windows = Vec::new();
        for (idx, w) in raw_windows.iter().enumerate() {
            let Some(wobj) = w.as_object() else {
                continue;
            };
            // Skip display-only text rows without numeric usage.
            if wobj.get("text").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(used) = json_f64(wobj.get("used")) else {
                continue;
            };
            if !used.is_finite() {
                continue;
            }
            let name = first_str(wobj, &["name"]).unwrap_or("quota");
            let id = sanitize_window_id(name, idx);
            let resets_at = wobj
                .get("resetsAt")
                .or_else(|| wobj.get("runsOutAt"))
                .and_then(parse_timestamp);

            let span_secs = json_u64(wobj.get("span"));
            let kind = infer_quota_window_kind(name, span_secs);

            windows.push(QuotaWindow {
                id,
                kind,
                used_percent: used.clamp(0.0, 100.0),
                resets_at,
            });
        }

        let plan_tier = first_str(quota, &["plan"]).map(str::to_string);
        let mut snap = AgentUsageSnapshot {
            agent_id: agent_id.clone(),
            windows,
            tokens_today: TokenTotals::default(),
            cost_today_usd: None,
            cost_basis: CostBasis::SubscriptionQuota,
            plan_tier,
            active_model: None,
            source: TelemetrySource::LocalLogs,
            updated_at: captured_at,
        };
        snap.prune_stale_windows(now);
        if snap.windows.is_empty() {
            continue;
        }

        let is_newer = best
            .as_ref()
            .map_or(true, |(best_ts, _)| captured_at > *best_ts);
        if is_newer {
            best = Some((captured_at, snap));
        }
    }

    best.map(|(_, snap)| snap)
}

fn sanitize_window_id(name: &str, idx: usize) -> String {
    let mut out = String::new();
    let mut prev_us = false;
    for ch in name.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        format!("window_{idx}")
    } else {
        out
    }
}

fn infer_quota_window_kind(name: &str, span_secs: u64) -> QuotaWindowKind {
    let lower = name.to_ascii_lowercase();
    if lower.contains("extra") {
        QuotaWindowKind::ModelPool {
            pool_key: "extra_credits".to_string(),
        }
    } else if lower.contains("bonus") {
        QuotaWindowKind::ModelPool {
            pool_key: "bonus_credits".to_string(),
        }
    } else if lower.contains("trial") {
        QuotaWindowKind::ModelPool {
            pool_key: "free_trial".to_string(),
        }
    } else if lower.contains("on-demand") || lower.contains("on_demand") {
        QuotaWindowKind::ModelPool {
            pool_key: "on_demand".to_string(),
        }
    } else if lower.contains("total") {
        QuotaWindowKind::ModelPool {
            pool_key: "total_credits".to_string(),
        }
    } else if lower.contains("daily") || span_secs == 86_400 {
        QuotaWindowKind::Daily
    } else if lower.contains("weekly") || span_secs == 7 * 86_400 {
        QuotaWindowKind::RollingDays { days: 7 }
    } else if lower.contains("month")
        || lower.contains("credit")
        || lower.contains("included")
        || span_secs >= 25 * 86_400
    {
        QuotaWindowKind::Monthly
    } else if span_secs > 0 && span_secs % 3600 == 0 && span_secs <= 48 * 3600 {
        QuotaWindowKind::RollingHours {
            hours: (span_secs / 3600) as u32,
        }
    } else if span_secs > 0 {
        QuotaWindowKind::Custom {
            duration_secs: span_secs,
        }
    } else {
        QuotaWindowKind::ModelPool {
            pool_key: sanitize_window_id(name, 0),
        }
    }
}
