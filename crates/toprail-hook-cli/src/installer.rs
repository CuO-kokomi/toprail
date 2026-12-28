use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde_json::{json, Map, Value};
use toprail_core::statusline_backup::{
    load_saved_statusline_entry, remove_saved_statusline_entry, store_saved_statusline,
};
use toprail_core::{AgentId, InstallChange, InstallReport, InstallStatus};

use crate::doctor::agent_paths;
use crate::runtime::{resolve_config_dir, resolve_home_dir};

#[derive(Debug, Clone)]
pub struct InstallOptions {
    pub agent: Option<String>,
    pub dry_run: bool,
    pub json: bool,
    pub hook_binary_path: PathBuf,
    pub config_dir: PathBuf,
    pub home_dir: Option<PathBuf>,
}

impl InstallOptions {
    pub fn from_env(agent: Option<String>, dry_run: bool, json: bool) -> Self {
        let hook_binary_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("toprail"));
        Self {
            agent,
            dry_run,
            json,
            hook_binary_path,
            config_dir: resolve_config_dir(),
            home_dir: resolve_home_dir(),
        }
    }
}

/// Resolves target agents from `--agent <id|all>` (omitted or `"all"` selects all 8 first-class agents).
pub fn resolve_target_agents(agent_arg: Option<&str>) -> Vec<AgentId> {
    match agent_arg.map(str::trim) {
        None | Some("") => AgentId::ALL.to_vec(),
        Some(name) if name.eq_ignore_ascii_case("all") => AgentId::ALL.to_vec(),
        Some(raw) => {
            let id = AgentId::from_str(raw).unwrap_or_else(|_| AgentId::Custom(raw.to_string()));
            vec![id]
        }
    }
}

/// Safely installs merge-preserving Toprail hooks for one or all detected agents.
pub fn run_install<W: Write>(opts: &InstallOptions, mut stdout: W) -> i32 {
    let targets = resolve_target_agents(opts.agent.as_deref());
    let batch = targets.len() > 1;
    let mut reports = Vec::with_capacity(targets.len());

    for agent_id in targets {
        // Only an explicit single agent may have an unconventional installation path.
        // "--agent all" must be as conservative as the default batch.
        if batch && toprail_core::installation::detected_agent(&agent_id, None, None).is_none() {
            continue;
        }
        let report = install_for_agent(&agent_id, opts);
        reports.push(report);
    }

    write_reports("install", opts.dry_run, opts.json, &reports, &mut stdout);
    0
}

/// Cleanly removes Toprail hook entries and restores backed-up statusLine commands
/// without touching any user-defined hooks or unrelated settings.
pub fn run_uninstall<W: Write>(opts: &InstallOptions, mut stdout: W) -> i32 {
    let targets = resolve_target_agents(opts.agent.as_deref());
    let mut reports = Vec::with_capacity(targets.len());

    for agent_id in targets {
        let report = uninstall_for_agent(&agent_id, opts);
        reports.push(report);
    }

    write_reports("uninstall", opts.dry_run, opts.json, &reports, &mut stdout);
    0
}

pub fn install_for_agent(agent_id: &AgentId, opts: &InstallOptions) -> InstallReport {
    let (config_dir, config_file, _) = agent_paths(agent_id, opts.home_dir.as_deref());
    if !config_dir.exists() {
        return InstallReport {
            agent_id: agent_id.clone(),
            status: InstallStatus::SkippedNotFound,
            changes: Vec::new(),
        };
    }

    match agent_id {
        AgentId::ClaudeCode => install_claude_code(&config_file, opts),
        AgentId::Codex => install_json_hooks(
            agent_id,
            &config_file,
            &[
                ("SessionStart", false),
                ("UserPromptSubmit", false),
                ("PreToolUse", false),
                ("PostToolUse", false),
                ("PermissionRequest", true),
                ("Stop", false),
            ],
            opts,
        ),
        AgentId::GeminiCli => install_json_hooks(
            agent_id,
            &config_file,
            &[
                ("SessionStart", false),
                ("SessionEnd", false),
                ("BeforeAgent", false),
                ("AfterAgent", false),
                ("BeforeTool", true),
                ("AfterTool", false),
                ("Notification", false),
            ],
            opts,
        ),
        AgentId::OpenCode => install_opencode_plugin(&config_file, opts),
        AgentId::Antigravity => InstallReport {
            agent_id: agent_id.clone(),
            status: InstallStatus::AlreadyInstalled,
            changes: vec![InstallChange {
                file_path: config_file.display().to_string(),
                backup_path: None,
                diff_preview: "passive_observation_no_hook_mutation_needed".to_string(),
            }],
        },
        AgentId::WorkBuddy | AgentId::Cursor | AgentId::Kiro => install_json_hooks(
            agent_id,
            &config_file,
            &[
                ("SessionStart", false),
                ("UserPromptSubmit", false),
                ("PreToolUse", false),
                ("PostToolUse", false),
                ("Stop", false),
            ],
            opts,
        ),
        _ => InstallReport {
            agent_id: agent_id.clone(),
            status: InstallStatus::SkippedNotFound,
            changes: Vec::new(),
        },
    }
}

pub fn uninstall_for_agent(agent_id: &AgentId, opts: &InstallOptions) -> InstallReport {
    let (config_dir, config_file, _) = agent_paths(agent_id, opts.home_dir.as_deref());
    if !config_dir.exists() {
        return InstallReport {
            agent_id: agent_id.clone(),
            status: InstallStatus::SkippedNotFound,
            changes: Vec::new(),
        };
    }

    match agent_id {
        AgentId::ClaudeCode => uninstall_claude_code(&config_file, opts),
        AgentId::Codex
        | AgentId::GeminiCli
        | AgentId::WorkBuddy
        | AgentId::Cursor
        | AgentId::Kiro => uninstall_json_hooks(agent_id, &config_file, opts),
        AgentId::OpenCode => uninstall_opencode_plugin(&config_file, opts),
        AgentId::Antigravity => InstallReport {
            agent_id: agent_id.clone(),
            status: InstallStatus::Uninstalled,
            changes: Vec::new(),
        },
        _ => InstallReport {
            agent_id: agent_id.clone(),
            status: InstallStatus::SkippedNotFound,
            changes: Vec::new(),
        },
    }
}

fn install_claude_code(settings_path: &Path, opts: &InstallOptions) -> InstallReport {
    let mut root = read_json_object_or_empty(settings_path);
    let original = root.clone();

    let events = [
        ("SessionStart", false),
        ("UserPromptSubmit", false),
        ("PreToolUse", false),
        ("PostToolUse", false),
        ("PostToolUseFailure", false),
        ("PermissionRequest", true),
        ("Notification", false),
        ("Stop", false),
        ("SubagentStart", false),
        ("SubagentStop", false),
        ("SessionEnd", false),
    ];

    merge_hooks_into_root(
        &mut root,
        &AgentId::ClaudeCode,
        &events,
        &opts.hook_binary_path,
    );

    // Preserve any existing user statusLine command (e.g., claude-hud) by backing it up
    // into `original_statusline.json` and chaining transparently through `toprail statusline`.
    let statusline_cmd = format!(
        "{} statusline --agent claude_code",
        quote_binary(&opts.hook_binary_path)
    );
    let saved_original_statusline = root.get("statusLine").and_then(|existing| {
        let existing_cmd = existing
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("");
        if is_toprail_command(existing_cmd) || existing_cmd.trim().is_empty() {
            None
        } else {
            Some(existing.clone())
        }
    });

    root.insert(
        "statusLine".to_string(),
        json!({
            "type": "command",
            "command": statusline_cmd,
        }),
    );

    if root == original {
        return InstallReport {
            agent_id: AgentId::ClaudeCode,
            status: InstallStatus::AlreadyInstalled,
            changes: Vec::new(),
        };
    }

    let preview = format!(
        "+ merge {} Claude Code hooks + statusLine bridge in {}",
        events.len(),
        settings_path.display()
    );

    if opts.dry_run {
        return InstallReport {
            agent_id: AgentId::ClaudeCode,
            status: InstallStatus::PreviewOnly,
            changes: vec![InstallChange {
                file_path: settings_path.display().to_string(),
                backup_path: None,
                diff_preview: preview,
            }],
        };
    }

    if let Some(original_statusline) = saved_original_statusline {
        let _ = store_saved_statusline(&opts.config_dir, "claude_code", Some(original_statusline));
    }

    let backup = write_json_with_backup(settings_path, &Value::Object(root));
    InstallReport {
        agent_id: AgentId::ClaudeCode,
        status: InstallStatus::Installed,
        changes: vec![InstallChange {
            file_path: settings_path.display().to_string(),
            backup_path: backup,
            diff_preview: preview,
        }],
    }
}

fn uninstall_claude_code(settings_path: &Path, opts: &InstallOptions) -> InstallReport {
    if !settings_path.exists() {
        return InstallReport {
            agent_id: AgentId::ClaudeCode,
            status: InstallStatus::Uninstalled,
            changes: Vec::new(),
        };
    }

    let mut root = read_json_object_or_empty(settings_path);
    let original = root.clone();

    strip_toprail_hooks(&mut root);

    // Restore original backed-up statusLine if current statusLine belongs to Toprail.
    let current_is_toprail = root
        .get("statusLine")
        .and_then(|v| v.get("command"))
        .and_then(Value::as_str)
        .is_some_and(is_toprail_command);

    if current_is_toprail {
        let saved = if opts.dry_run {
            load_saved_statusline_entry(&opts.config_dir, "claude_code")
        } else {
            remove_saved_statusline_entry(&opts.config_dir, "claude_code")
        };
        match saved.and_then(|entry| entry.restored_config()) {
            Some(restored) => {
                root.insert("statusLine".to_string(), restored);
            }
            None => {
                root.remove("statusLine");
            }
        }
    }

    if root == original {
        return InstallReport {
            agent_id: AgentId::ClaudeCode,
            status: InstallStatus::Uninstalled,
            changes: Vec::new(),
        };
    }

    let preview = format!(
        "- remove Toprail hooks & restore statusLine in {}",
        settings_path.display()
    );
    if !opts.dry_run {
        let _ = write_json_with_backup(settings_path, &Value::Object(root));
    }

    InstallReport {
        agent_id: AgentId::ClaudeCode,
        status: if opts.dry_run {
            InstallStatus::PreviewOnly
        } else {
            InstallStatus::Uninstalled
        },
        changes: vec![InstallChange {
            file_path: settings_path.display().to_string(),
            backup_path: None,
            diff_preview: preview,
        }],
    }
}

fn install_json_hooks(
    agent_id: &AgentId,
    config_path: &Path,
    events: &[(&str, bool)],
    opts: &InstallOptions,
) -> InstallReport {
    let mut root = read_json_object_or_empty(config_path);
    let original = root.clone();

    merge_hooks_into_root(&mut root, agent_id, events, &opts.hook_binary_path);

    if root == original {
        return InstallReport {
            agent_id: agent_id.clone(),
            status: InstallStatus::AlreadyInstalled,
            changes: Vec::new(),
        };
    }

    let preview = format!(
        "+ merge {} {} hooks into {}",
        events.len(),
        agent_id.as_str(),
        config_path.display()
    );

    if opts.dry_run {
        return InstallReport {
            agent_id: agent_id.clone(),
            status: InstallStatus::PreviewOnly,
            changes: vec![InstallChange {
                file_path: config_path.display().to_string(),
                backup_path: None,
                diff_preview: preview,
            }],
        };
    }

    let backup = write_json_with_backup(config_path, &Value::Object(root));
    InstallReport {
        agent_id: agent_id.clone(),
        status: InstallStatus::Installed,
        changes: vec![InstallChange {
            file_path: config_path.display().to_string(),
            backup_path: backup,
            diff_preview: preview,
        }],
    }
}

fn uninstall_json_hooks(
    agent_id: &AgentId,
    config_path: &Path,
    opts: &InstallOptions,
) -> InstallReport {
    if !config_path.exists() {
        return InstallReport {
            agent_id: agent_id.clone(),
            status: InstallStatus::Uninstalled,
            changes: Vec::new(),
        };
    }

    let mut root = read_json_object_or_empty(config_path);
    let original = root.clone();
    strip_toprail_hooks(&mut root);

    if root == original {
        return InstallReport {
            agent_id: agent_id.clone(),
            status: InstallStatus::Uninstalled,
            changes: Vec::new(),
        };
    }

    let preview = format!("- remove Toprail hooks from {}", config_path.display());
    if !opts.dry_run {
        let _ = write_json_with_backup(config_path, &Value::Object(root));
    }

    InstallReport {
        agent_id: agent_id.clone(),
        status: if opts.dry_run {
            InstallStatus::PreviewOnly
        } else {
            InstallStatus::Uninstalled
        },
        changes: vec![InstallChange {
            file_path: config_path.display().to_string(),
            backup_path: None,
            diff_preview: preview,
        }],
    }
}

fn install_opencode_plugin(plugin_path: &Path, opts: &InstallOptions) -> InstallReport {
    let bin_escaped = opts
        .hook_binary_path
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let script = format!(
        "// Managed by Toprail (safe to uninstall with `toprail uninstall --agent opencode`)\n\
         import {{ spawn }} from \"node:child_process\";\n\
         const TOPRAIL_BIN = \"{bin_escaped}\";\n\
         function forward(event, payload) {{\n\
           try {{\n\
             const child = spawn(TOPRAIL_BIN, [\"hook\", \"--agent\", \"opencode\", \"--event\", event], {{ stdio: [\"pipe\", \"ignore\", \"ignore\"] }});\n\
             child.stdin.end(JSON.stringify(payload ?? {{}}));\n\
           }} catch {{}}\n\
         }}\n\
         export default async function ToprailBridge() {{\n\
           return {{\n\
             \"tool.execute.before\": async (input) => forward(\"PreToolUse\", input),\n\
             \"tool.execute.after\": async (input) => forward(\"PostToolUse\", input),\n\
             \"session.idle\": async (input) => forward(\"Stop\", input),\n\
           }};\n\
         }}\n"
    );

    if let Ok(existing) = fs::read_to_string(plugin_path) {
        if existing == script {
            return InstallReport {
                agent_id: AgentId::OpenCode,
                status: InstallStatus::AlreadyInstalled,
                changes: Vec::new(),
            };
        }
    }

    let preview = format!("+ write OpenCode bridge plugin {}", plugin_path.display());
    if opts.dry_run {
        return InstallReport {
            agent_id: AgentId::OpenCode,
            status: InstallStatus::PreviewOnly,
            changes: vec![InstallChange {
                file_path: plugin_path.display().to_string(),
                backup_path: None,
                diff_preview: preview,
            }],
        };
    }

    if let Some(parent) = plugin_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(plugin_path, script);

    InstallReport {
        agent_id: AgentId::OpenCode,
        status: InstallStatus::Installed,
        changes: vec![InstallChange {
            file_path: plugin_path.display().to_string(),
            backup_path: None,
            diff_preview: preview,
        }],
    }
}

fn uninstall_opencode_plugin(plugin_path: &Path, opts: &InstallOptions) -> InstallReport {
    if !plugin_path.exists() {
        return InstallReport {
            agent_id: AgentId::OpenCode,
            status: InstallStatus::Uninstalled,
            changes: Vec::new(),
        };
    }

    let preview = format!("- remove OpenCode bridge plugin {}", plugin_path.display());
    if !opts.dry_run {
        let _ = fs::remove_file(plugin_path);
    }

    InstallReport {
        agent_id: AgentId::OpenCode,
        status: if opts.dry_run {
            InstallStatus::PreviewOnly
        } else {
            InstallStatus::Uninstalled
        },
        changes: vec![InstallChange {
            file_path: plugin_path.display().to_string(),
            backup_path: None,
            diff_preview: preview,
        }],
    }
}

fn merge_hooks_into_root(
    root: &mut Map<String, Value>,
    agent_id: &AgentId,
    events: &[(&str, bool)],
    hook_bin: &Path,
) {
    let hooks_entry = root
        .entry("hooks".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !hooks_entry.is_object() {
        *hooks_entry = Value::Object(Map::new());
    }
    let hooks_map = hooks_entry.as_object_mut().expect("ensured object above");

    let quoted_bin = quote_binary(hook_bin);
    for &(event, blocking) in events {
        let blocking_flag = if blocking { " --blocking" } else { "" };
        let cmd = format!(
            "{quoted_bin} hook --agent {} --event {event}{blocking_flag}",
            agent_id.as_str()
        );
        let desired_entry = json!({
            "matcher": "",
            "hooks": [{
                "type": "command",
                "command": cmd
            }]
        });

        let arr_val = hooks_map
            .entry(event.to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        if !arr_val.is_array() {
            *arr_val = Value::Array(Vec::new());
        }
        let arr = arr_val.as_array_mut().expect("ensured array above");

        // Replace existing Toprail entry in-place if found; otherwise append without touching user hooks.
        if let Some(pos) = arr.iter().position(entry_is_toprail_hook) {
            arr[pos] = desired_entry;
        } else {
            arr.push(desired_entry);
        }
    }
}

fn strip_toprail_hooks(root: &mut Map<String, Value>) {
    let Some(Value::Object(hooks_map)) = root.get_mut("hooks") else {
        return;
    };

    let mut empty_events = Vec::new();
    for (event, val) in hooks_map.iter_mut() {
        if let Value::Array(arr) = val {
            arr.retain(|entry| !entry_is_toprail_hook(entry));
            if arr.is_empty() {
                empty_events.push(event.clone());
            }
        }
    }
    for event in empty_events {
        hooks_map.remove(&event);
    }
}

fn entry_is_toprail_hook(entry: &Value) -> bool {
    if let Some(cmd) = entry.get("command").and_then(Value::as_str) {
        if is_toprail_command(cmd) {
            return true;
        }
    }
    if let Some(inner) = entry.get("hooks").and_then(Value::as_array) {
        if !inner.is_empty()
            && inner.iter().all(|h| {
                h.get("command")
                    .and_then(Value::as_str)
                    .is_some_and(is_toprail_command)
            })
        {
            return true;
        }
    }
    false
}

fn is_toprail_command(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    lower.contains("toprail")
        && (lower.contains(" hook ")
            || lower.contains(" statusline ")
            || lower.contains("toprail-hook"))
}

fn quote_binary(path: &Path) -> String {
    let raw = path.display().to_string();
    if raw.contains(' ') {
        format!("\"{raw}\"")
    } else {
        raw
    }
}

fn read_json_object_or_empty(path: &Path) -> Map<String, Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

fn write_json_with_backup(path: &Path, value: &Value) -> Option<String> {
    let mut backup_created = None;
    if path.exists() {
        let backup_path = PathBuf::from(format!("{}.toprail.bak", path.display()));
        if !backup_path.exists() && fs::copy(path, &backup_path).is_ok() {
            backup_created = Some(backup_path.display().to_string());
        }
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(value) {
        let tmp = PathBuf::from(format!("{}.{}.tmp", path.display(), std::process::id()));
        if fs::write(&tmp, format!("{serialized}\n")).is_ok() {
            #[cfg(windows)]
            {
                if path.exists() {
                    let _ = fs::remove_file(path);
                }
            }
            let _ = fs::rename(&tmp, path);
        }
    }
    backup_created
}

fn write_reports<W: Write>(
    action: &str,
    dry_run: bool,
    as_json: bool,
    reports: &[InstallReport],
    out: &mut W,
) {
    if as_json {
        if let Ok(text) = serde_json::to_string_pretty(reports) {
            let _ = writeln!(out, "{text}");
        }
    } else {
        let mode = if dry_run { " (dry-run)" } else { "" };
        let _ = writeln!(out, "Toprail {action}{mode}:");
        for report in reports {
            let _ = writeln!(
                out,
                "  {:<14} -> {:?}",
                report.agent_id.as_str(),
                report.status
            );
            for change in &report.changes {
                let _ = writeln!(out, "    {}", change.diff_preview);
                if let Some(bak) = &change.backup_path {
                    let _ = writeln!(out, "    backup: {bak}");
                }
            }
        }
    }
    let _ = out.flush();
}
