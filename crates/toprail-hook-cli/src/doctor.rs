use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use toprail_core::{AgentId, SessionIndex};

use crate::http_client::loopback_get;
use crate::runtime::{
    find_binary_in_path, inspect_runtime_permissions, load_runtime_info, resolve_config_dir,
    resolve_home_dir, resolve_runtime_path,
};

const HEALTH_CONNECT_TIMEOUT: Duration = Duration::from_millis(300);
const HEALTH_IO_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Debug, Clone)]
pub struct DoctorOptions {
    pub json: bool,
    pub runtime_path: PathBuf,
    pub config_dir: PathBuf,
    pub home_dir: Option<PathBuf>,
    pub check_path_binaries: bool,
}

impl DoctorOptions {
    pub fn from_env(json: bool) -> Self {
        Self {
            json,
            runtime_path: resolve_runtime_path(),
            config_dir: resolve_config_dir(),
            home_dir: resolve_home_dir(),
            check_path_binaries: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct DoctorReport {
    pub overall_status: String,
    pub runtime: RuntimeDiagnostic,
    pub server: ServerHealthDiagnostic,
    pub agents: Vec<AgentDiagnostic>,
    pub sqlite_db: SqliteDiagnostic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RuntimeDiagnostic {
    pub path: String,
    pub exists: bool,
    pub valid: bool,
    pub permissions_mode: Option<String>,
    pub permissions_ok: bool,
    pub port: Option<u16>,
    pub pid: Option<u32>,
    pub protocol_version: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ServerHealthDiagnostic {
    pub reachable: bool,
    pub status_code: Option<u16>,
    pub latency_ms: Option<f64>,
    pub version: Option<String>,
    pub uptime_ms: Option<u64>,
    pub pending_approvals: Option<u64>,
    pub pending_questions: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct AgentDiagnostic {
    pub agent_id: AgentId,
    pub binary_found: bool,
    pub config_dir: String,
    pub config_dir_exists: bool,
    pub config_file: String,
    pub hooks_installed: bool,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SqliteDiagnostic {
    pub path: String,
    pub exists: bool,
    pub readable: bool,
    pub size_bytes: Option<u64>,
    pub session_count: Option<usize>,
    pub error: Option<String>,
}

/// Collects the full diagnostic report across runtime file, loopback server,
/// all 8 first-class AI coding agents, and the local SQLite FTS5 index.
pub fn collect_doctor_report(opts: &DoctorOptions) -> DoctorReport {
    let runtime_exists = opts.runtime_path.exists();
    let (permissions_mode, permissions_ok) = if runtime_exists {
        inspect_runtime_permissions(&opts.runtime_path)
    } else {
        (None, false)
    };

    let runtime_info = if runtime_exists {
        load_runtime_info(&opts.runtime_path)
    } else {
        None
    };

    let runtime = RuntimeDiagnostic {
        path: opts.runtime_path.display().to_string(),
        exists: runtime_exists,
        valid: runtime_info.is_some(),
        permissions_mode,
        permissions_ok,
        port: runtime_info.as_ref().map(|r| r.port),
        pid: runtime_info.as_ref().map(|r| r.pid),
        protocol_version: runtime_info.as_ref().map(|r| r.protocol_version),
    };

    let server = match &runtime_info {
        Some(info) => check_server_health(info.port, &info.token),
        None => ServerHealthDiagnostic {
            reachable: false,
            status_code: None,
            latency_ms: None,
            version: None,
            uptime_ms: None,
            pending_approvals: None,
            pending_questions: None,
            error: Some(if runtime_exists {
                "invalid_runtime_json".to_string()
            } else {
                "runtime_file_missing".to_string()
            }),
        },
    };

    let agents = AgentId::ALL
        .iter()
        .map(|agent_id| inspect_agent(agent_id, opts.home_dir.as_deref(), opts.check_path_binaries))
        .collect();

    let sqlite_db = inspect_sqlite_db(&opts.config_dir);

    let overall_status = if !server.reachable {
        "daemon_stopped"
    } else if !runtime.permissions_ok || (sqlite_db.exists && !sqlite_db.readable) {
        "degraded"
    } else {
        "healthy"
    }
    .to_string();

    DoctorReport {
        overall_status,
        runtime,
        server,
        agents,
        sqlite_db,
    }
}

/// Runs `toprail doctor [--json]` writing either JSON or a formatted diagnostic table.
pub fn run_doctor<W: Write>(opts: &DoctorOptions, mut stdout: W) -> i32 {
    let report = collect_doctor_report(opts);
    if opts.json {
        if let Ok(text) = serde_json::to_string_pretty(&report) {
            let _ = writeln!(stdout, "{text}");
        }
    } else {
        let _ = write_human_table(&report, &mut stdout);
    }
    let _ = stdout.flush();
    0
}

fn check_server_health(port: u16, token: &str) -> ServerHealthDiagnostic {
    match loopback_get(
        port,
        token,
        "/v1/health",
        HEALTH_CONNECT_TIMEOUT,
        HEALTH_IO_TIMEOUT,
    ) {
        Ok(resp) => {
            let body_json = serde_json::from_slice::<Value>(&resp.body).ok();
            let ok = resp.status == 200
                && body_json
                    .as_ref()
                    .and_then(|v| v.get("ok").and_then(Value::as_bool))
                    .unwrap_or(true);
            ServerHealthDiagnostic {
                reachable: ok,
                status_code: Some(resp.status),
                latency_ms: Some((resp.elapsed_ms * 100.0).round() / 100.0),
                version: body_json
                    .as_ref()
                    .and_then(|v| v.get("version").and_then(Value::as_str))
                    .map(ToOwned::to_owned),
                uptime_ms: body_json
                    .as_ref()
                    .and_then(|v| v.get("uptime_ms").and_then(Value::as_u64)),
                pending_approvals: body_json
                    .as_ref()
                    .and_then(|v| v.get("pending_approvals").and_then(Value::as_u64)),
                pending_questions: body_json
                    .as_ref()
                    .and_then(|v| v.get("pending_questions").and_then(Value::as_u64)),
                error: if ok {
                    None
                } else {
                    Some(format!("http_status_{}", resp.status))
                },
            }
        }
        Err(err) => ServerHealthDiagnostic {
            reachable: false,
            status_code: None,
            latency_ms: None,
            version: None,
            uptime_ms: None,
            pending_approvals: None,
            pending_questions: None,
            error: Some(err.to_string()),
        },
    }
}

pub(crate) fn agent_paths(
    agent_id: &AgentId,
    home: Option<&Path>,
) -> (PathBuf, PathBuf, &'static str) {
    let base = home
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    match agent_id {
        AgentId::ClaudeCode => {
            let dir = base.join(".claude");
            let file = dir.join("settings.json");
            (dir, file, "claude")
        }
        AgentId::Codex => {
            let dir = base.join(".codex");
            let file = dir.join("hooks.json");
            (dir, file, "codex")
        }
        AgentId::OpenCode => {
            let dir = base.join(".config").join("opencode");
            let file = dir.join("plugins").join("toprail-bridge.js");
            (dir, file, "opencode")
        }
        AgentId::GeminiCli => {
            let dir = base.join(".gemini");
            let file = dir.join("settings.json");
            (dir, file, "gemini")
        }
        AgentId::Antigravity => {
            let dir = base.join(".gemini").join("antigravity");
            let file = dir.join("brain");
            (dir, file, "agy")
        }
        AgentId::WorkBuddy => {
            let candidates = [
                base.join(".workbuddy-ai"),
                base.join(".workbuddy"),
                base.join(".codebuddy"),
            ];
            let dir = candidates
                .into_iter()
                .find(|p| p.exists())
                .unwrap_or_else(|| base.join(".workbuddy-ai"));
            let file = dir.join("settings.json");
            (dir, file, "workbuddy")
        }
        AgentId::Cursor => {
            let dir = base.join(".cursor");
            let file = dir.join("hooks.json");
            (dir, file, "cursor")
        }
        AgentId::Kiro => {
            let dir = base.join(".kiro");
            let file = dir.join("settings.json");
            (dir, file, "kiro-cli")
        }
        _ => (base.clone(), base, ""),
    }
}

fn inspect_agent(
    agent_id: &AgentId,
    home: Option<&Path>,
    check_path_binaries: bool,
) -> AgentDiagnostic {
    let (config_dir, config_file, binary_name) = agent_paths(agent_id, home);
    let binary_found = if check_path_binaries && !binary_name.is_empty() {
        find_binary_in_path(binary_name).is_some()
            || match agent_id {
                AgentId::WorkBuddy => find_binary_in_path("codebuddy").is_some(),
                AgentId::Cursor => find_binary_in_path("cursor-agent").is_some(),
                AgentId::Kiro => find_binary_in_path("kiro").is_some(),
                _ => false,
            }
    } else {
        false
    };

    let secondary_installed = has_secondary_install(agent_id, home);
    let config_dir_exists = config_dir.exists() || secondary_installed;
    let hooks_installed = match agent_id {
        AgentId::Antigravity => config_file.exists(),
        AgentId::OpenCode => config_file.is_file(),
        _ => file_contains_toprail_hook(&config_file),
    };

    let status = match (agent_id, config_dir_exists || binary_found, hooks_installed) {
        (AgentId::Antigravity, true, _) => "passive_ready",
        (_, _, true) => "ready",
        (_, true, false) => "detected_not_hooked",
        (_, false, false) => "not_detected",
    }
    .to_string();

    AgentDiagnostic {
        agent_id: agent_id.clone(),
        binary_found,
        config_dir: config_dir.display().to_string(),
        config_dir_exists,
        config_file: config_file.display().to_string(),
        hooks_installed,
        status,
    }
}

pub(crate) fn file_contains_toprail_hook(path: &Path) -> bool {
    let Ok(content) = fs::read_to_string(path) else {
        return false;
    };
    let lower = content.to_ascii_lowercase();
    lower.contains("toprail") && (lower.contains(" hook ") || lower.contains("toprail-hook"))
}

fn has_secondary_install(agent_id: &AgentId, home: Option<&Path>) -> bool {
    let Some(base) = home else {
        return false;
    };
    match agent_id {
        AgentId::WorkBuddy => {
            base.join("Library/Application Support/CodeBuddyExtension")
                .exists()
                || base.join("AppData/Local/CodeBuddyExtension").exists()
                || base.join(".local/share/CodeBuddyExtension").exists()
        }
        AgentId::Cursor => {
            base.join("Library/Application Support/Cursor").exists()
                || base.join("AppData/Roaming/Cursor").exists()
                || base.join(".config/Cursor").exists()
                || base.join(".config/cursor/auth.json").exists()
        }
        AgentId::Kiro => {
            base.join("Library/Application Support/Kiro").exists()
                || base.join("Library/Application Support/kiro-cli").exists()
                || base.join("AppData/Roaming/Kiro").exists()
                || base.join(".aws/sso/cache/kiro-auth-token.json").exists()
        }
        _ => false,
    }
}

fn inspect_sqlite_db(config_dir: &Path) -> SqliteDiagnostic {
    let primary = config_dir.join("sessions.db");
    let path = if primary.exists() {
        primary
    } else {
        let alt = config_dir.join("toprail.db");
        if alt.exists() {
            alt
        } else {
            primary
        }
    };

    if !path.exists() {
        return SqliteDiagnostic {
            path: path.display().to_string(),
            exists: false,
            readable: false,
            size_bytes: None,
            session_count: None,
            error: None,
        };
    }

    let size_bytes = fs::metadata(&path).ok().map(|m| m.len());
    match SessionIndex::open(&path) {
        Ok(index) => match index.total_count() {
            Ok(count) => SqliteDiagnostic {
                path: path.display().to_string(),
                exists: true,
                readable: true,
                size_bytes,
                session_count: Some(count),
                error: None,
            },
            Err(err) => SqliteDiagnostic {
                path: path.display().to_string(),
                exists: true,
                readable: false,
                size_bytes,
                session_count: None,
                error: Some(err.to_string()),
            },
        },
        Err(err) => SqliteDiagnostic {
            path: path.display().to_string(),
            exists: true,
            readable: false,
            size_bytes,
            session_count: None,
            error: Some(err.to_string()),
        },
    }
}

fn write_human_table<W: Write>(report: &DoctorReport, out: &mut W) -> std::io::Result<()> {
    writeln!(out, "Toprail Doctor  [status: {}]", report.overall_status)?;
    writeln!(
        out,
        "------------------------------------------------------------------------"
    )?;

    let rt_badge = if report.runtime.exists && report.runtime.valid && report.runtime.permissions_ok
    {
        "OK"
    } else if report.runtime.exists {
        "WARN"
    } else {
        "MISS"
    };
    writeln!(
        out,
        "[{rt_badge:4}] Runtime file   : {} (mode: {}, port: {}, pid: {})",
        report.runtime.path,
        report.runtime.permissions_mode.as_deref().unwrap_or("n/a"),
        report
            .runtime
            .port
            .map(|p| p.to_string())
            .unwrap_or_else(|| "-".to_string()),
        report
            .runtime
            .pid
            .map(|p| p.to_string())
            .unwrap_or_else(|| "-".to_string()),
    )?;

    let srv_badge = if report.server.reachable {
        "OK"
    } else {
        "DOWN"
    };
    let latency = report
        .server
        .latency_ms
        .map(|ms| format!("{ms:.2}ms"))
        .unwrap_or_else(|| "-".to_string());
    let detail = if report.server.reachable {
        format!(
            "v{}, latency {}, uptime {}ms",
            report.server.version.as_deref().unwrap_or("?"),
            latency,
            report.server.uptime_ms.unwrap_or(0)
        )
    } else {
        report
            .server
            .error
            .as_deref()
            .unwrap_or("unreachable")
            .to_string()
    };
    writeln!(out, "[{srv_badge:4}] Loopback HTTP  : {detail}")?;

    let db_badge = if report.sqlite_db.readable {
        "OK"
    } else if report.sqlite_db.exists {
        "ERR"
    } else {
        "INIT"
    };
    let db_detail = if report.sqlite_db.readable {
        format!(
            "{} ({} sessions, {} bytes)",
            report.sqlite_db.path,
            report.sqlite_db.session_count.unwrap_or(0),
            report.sqlite_db.size_bytes.unwrap_or(0)
        )
    } else if report.sqlite_db.exists {
        format!(
            "{} (error: {})",
            report.sqlite_db.path,
            report.sqlite_db.error.as_deref().unwrap_or("unreadable")
        )
    } else {
        format!("{} (not initialized yet)", report.sqlite_db.path)
    };
    writeln!(out, "[{db_badge:4}] SQLite Index   : {db_detail}")?;

    writeln!(out)?;
    writeln!(
        out,
        "{:<14} {:<10} {:<8} {:<20} CONFIG",
        "AGENT", "DETECTED", "HOOKS", "STATUS"
    )?;
    writeln!(
        out,
        "{:<14} {:<10} {:<8} {:<20} ------",
        "-----", "--------", "-----", "------"
    )?;
    for agent in &report.agents {
        let detected = if agent.config_dir_exists || agent.binary_found {
            "yes"
        } else {
            "no"
        };
        let hooks = if agent.hooks_installed { "yes" } else { "no" };
        writeln!(
            out,
            "{:<14} {:<10} {:<8} {:<20} {}",
            agent.agent_id.as_str(),
            detected,
            hooks,
            agent.status,
            agent.config_file
        )?;
    }

    Ok(())
}
