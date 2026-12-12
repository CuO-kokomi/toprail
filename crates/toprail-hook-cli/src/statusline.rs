use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use toprail_core::AgentId;

use crate::hook::{encode_path_segment, read_bounded, MAX_STDIN_BYTES};
use crate::http_client::loopback_post_json;
use crate::runtime::{load_runtime_info, resolve_config_dir, resolve_runtime_path};

const STATUSLINE_CONNECT_TIMEOUT: Duration = Duration::from_millis(150);
const STATUSLINE_IO_TIMEOUT: Duration = Duration::from_millis(250);
pub const ORIGINAL_STATUSLINE_FILENAME: &str = "original_statusline.json";

/// Stored backup of a user's original statusline command (e.g., `claude-hud`) so
/// `toprail statusline` can forward telemetry AND pipe exact original stdin bytes through.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SavedStatuslineEntry {
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_config: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct StatuslineOptions {
    pub agent: String,
    pub runtime_path: PathBuf,
    pub config_dir: PathBuf,
    pub passthrough_cmd: Option<String>,
    pub connect_timeout: Duration,
    pub io_timeout: Duration,
}

impl StatuslineOptions {
    pub fn from_env(agent: String, passthrough_cmd: Option<String>) -> Self {
        let env_cmd = std::env::var("TOPRAIL_ORIGINAL_STATUSLINE_CMD")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        Self {
            agent,
            runtime_path: resolve_runtime_path(),
            config_dir: resolve_config_dir(),
            passthrough_cmd: passthrough_cmd.or(env_cmd),
            connect_timeout: STATUSLINE_CONNECT_TIMEOUT,
            io_timeout: STATUSLINE_IO_TIMEOUT,
        }
    }
}

/// Reads stdin **once**, forwards the snapshot quickly (fail-open) to
/// `POST /v1/statusline/{agent}` + writes a local cache fallback, AND pipes the
/// exact original stdin bytes transparently to any backed-up original `statusLine`
/// command so tools like `claude-hud` keep working byte-for-byte intact.
pub fn run_statusline<R: Read, W: Write>(opts: &StatuslineOptions, stdin: R, mut stdout: W) -> i32 {
    let agent_id =
        AgentId::from_str(&opts.agent).unwrap_or_else(|_| AgentId::Custom(opts.agent.clone()));

    let Some(original_bytes) = read_bounded(stdin, MAX_STDIN_BYTES) else {
        return 0;
    };

    // 1. Write local cache fallback (best-effort, atomic) so HUD can recover recent metrics.
    write_local_cache(&opts.config_dir, &agent_id, &original_bytes);

    // 2. Forward quickly to loopback server (short timeout, strictly fail-open).
    if let Some(runtime) = load_runtime_info(&opts.runtime_path) {
        let payload_bytes = if serde_json::from_slice::<Value>(&original_bytes).is_ok() {
            original_bytes.clone()
        } else {
            serde_json::to_vec(&json!({
                "raw_stdin": String::from_utf8_lossy(&original_bytes).into_owned()
            }))
            .unwrap_or_else(|_| b"{}".to_vec())
        };
        let path = format!("/v1/statusline/{}", encode_path_segment(agent_id.as_str()));
        let _ = loopback_post_json(
            runtime.port,
            &runtime.token,
            &path,
            &payload_bytes,
            &[],
            opts.connect_timeout,
            opts.io_timeout,
        );
    }

    // 3. Pipe exact original stdin bytes through to the backed-up original statusLine command.
    let original_cmd = opts
        .passthrough_cmd
        .clone()
        .or_else(|| load_saved_statusline_cmd(&opts.config_dir, &agent_id));

    if let Some(cmd) = original_cmd {
        let trimmed = cmd.trim();
        if !trimmed.is_empty() && !is_self_statusline_command(trimmed) {
            let _ = pipe_to_original_command(trimmed, &original_bytes, &mut stdout);
        }
    }

    0
}

pub fn load_saved_statusline_map(config_dir: &Path) -> HashMap<String, SavedStatuslineEntry> {
    let path = config_dir.join(ORIGINAL_STATUSLINE_FILENAME);
    let Ok(bytes) = fs::read(path) else {
        return HashMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_statusline_map(
    config_dir: &Path,
    map: &HashMap<String, SavedStatuslineEntry>,
) -> std::io::Result<()> {
    fs::create_dir_all(config_dir)?;
    let path = config_dir.join(ORIGINAL_STATUSLINE_FILENAME);
    let tmp = config_dir.join(format!(
        ".{ORIGINAL_STATUSLINE_FILENAME}.{}.tmp",
        std::process::id()
    ));
    let data = serde_json::to_vec_pretty(map)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    fs::write(&tmp, &data)?;
    #[cfg(windows)]
    {
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
    }
    fs::rename(&tmp, &path)?;
    Ok(())
}

fn load_saved_statusline_cmd(config_dir: &Path, agent_id: &AgentId) -> Option<String> {
    let map = load_saved_statusline_map(config_dir);
    map.get(agent_id.as_str()).map(|e| e.command.clone())
}

fn write_local_cache(config_dir: &Path, agent_id: &AgentId, bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let cache_dir = config_dir.join("statusline_cache");
    if fs::create_dir_all(&cache_dir).is_err() {
        return;
    }
    let filename = format!("{}.json", sanitize_filename(agent_id.as_str()));
    let target = cache_dir.join(&filename);
    let tmp = cache_dir.join(format!(".{filename}.{}.tmp", std::process::id()));
    if fs::write(&tmp, bytes).is_ok() {
        #[cfg(windows)]
        {
            if target.exists() {
                let _ = fs::remove_file(&target);
            }
        }
        let _ = fs::rename(&tmp, &target);
    }
}

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn is_self_statusline_command(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    (lower.contains("toprail") || lower.contains("toprail-hook")) && lower.contains("statusline")
}

fn pipe_to_original_command<W: Write>(
    cmd: &str,
    stdin_bytes: &[u8],
    stdout: &mut W,
) -> std::io::Result<()> {
    let mut command = {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            // `args(["/C", cmd])` would backslash-escape the command's own quotes, and
            // `cmd.exe` does not treat `\` as an escape character: `-File "C:\path with space"`
            // would arrive as literal quote characters. `raw_arg` appends the command line
            // untouched, exactly as a user typing `cmd /C <cmd>` would.
            let mut c = Command::new("cmd");
            c.arg("/C").raw_arg(cmd).creation_flags(CREATE_NO_WINDOW);
            c
        }
        #[cfg(not(windows))]
        {
            let mut c = Command::new("/bin/sh");
            c.args(["-c", cmd]);
            c
        }
    };

    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;

    if let Some(mut child_stdin) = child.stdin.take() {
        let _ = child_stdin.write_all(stdin_bytes);
        let _ = child_stdin.flush();
    }

    let output = child.wait_with_output()?;
    if !output.stdout.is_empty() {
        stdout.write_all(&output.stdout)?;
        stdout.flush()?;
    }
    Ok(())
}
