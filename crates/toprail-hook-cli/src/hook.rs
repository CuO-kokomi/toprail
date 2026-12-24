use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use serde_json::{json, Value};
use toprail_core::AgentId;

use crate::http_client::loopback_post_json;
use crate::runtime::{detect_parent_pid, load_runtime_info, resolve_runtime_path};

/// Maximum stdin payload read from a host agent hook (512 KiB, matching `toprail-server`).
pub const MAX_STDIN_BYTES: usize = 512 * 1024;
const FAST_CONNECT_TIMEOUT: Duration = Duration::from_millis(200);
const FAST_IO_TIMEOUT: Duration = Duration::from_millis(500);
const BLOCKING_CONNECT_TIMEOUT: Duration = Duration::from_millis(250);
const BLOCKING_IO_TIMEOUT: Duration = Duration::from_secs(305);

/// Options controlling `toprail hook` execution (injectable for deterministic tests).
#[derive(Debug, Clone)]
pub struct HookOptions {
    pub agent: String,
    pub event: String,
    pub blocking: bool,
    pub runtime_path: PathBuf,
    pub parent_pid: Option<u32>,
    pub cwd: Option<String>,
    pub connect_timeout: Duration,
    pub io_timeout: Duration,
}

impl HookOptions {
    pub fn from_env(agent: String, event: String, blocking: bool) -> Self {
        let (connect_timeout, io_timeout) = if blocking {
            (BLOCKING_CONNECT_TIMEOUT, BLOCKING_IO_TIMEOUT)
        } else {
            (FAST_CONNECT_TIMEOUT, FAST_IO_TIMEOUT)
        };
        let cwd = std::env::current_dir()
            .ok()
            .and_then(|p| p.to_str().map(ToOwned::to_owned));
        Self {
            agent,
            event,
            blocking,
            runtime_path: resolve_runtime_path(),
            parent_pid: detect_parent_pid(),
            cwd,
            connect_timeout,
            io_timeout,
        }
    }
}

/// Returns the fail-open stdout response for the given agent so a stopped/unreachable
/// Toprail server never breaks or blocks the host AI coding agent.
pub fn fail_open_output(agent_id: &AgentId) -> &'static str {
    match agent_id {
        AgentId::ClaudeCode => "",
        AgentId::Codex
        | AgentId::GeminiCli
        | AgentId::Antigravity
        | AgentId::WorkBuddy
        | AgentId::Cursor
        | AgentId::Kiro => "{}\n",
        _ => "{}\n",
    }
}

/// Executes the `hook` command using arbitrary `stdin` / `stdout` streams.
///
/// **Fail-open invariant**: Always returns exit code `0`, even if `runtime.json` is
/// missing, the Toprail server is down, stdin is malformed/oversized, or the request times out.
pub fn run_hook<R: Read, W: Write>(opts: &HookOptions, stdin: R, mut stdout: W) -> i32 {
    let agent_id =
        AgentId::from_str(&opts.agent).unwrap_or_else(|_| AgentId::Custom(opts.agent.clone()));

    let Some(raw_bytes) = read_bounded(stdin, MAX_STDIN_BYTES) else {
        write_fail_open(&agent_id, &mut stdout);
        return 0;
    };

    let Some(runtime) = load_runtime_info(&opts.runtime_path) else {
        write_fail_open(&agent_id, &mut stdout);
        return 0;
    };

    let payload_bytes = prepare_payload(&raw_bytes, &opts.event, opts.blocking);
    let agent_segment = encode_path_segment(agent_id.as_str());
    let path = if opts.blocking {
        format!("/v1/approval/{agent_segment}")
    } else {
        let event_segment = encode_path_segment(&opts.event);
        format!("/v1/hook/{agent_segment}/{event_segment}")
    };

    let pid_string = opts.parent_pid.map(|p| p.to_string());
    let mut headers: Vec<(&str, &str)> = Vec::with_capacity(2);
    if let Some(pid_str) = pid_string.as_deref() {
        headers.push(("X-Toprail-Parent-Pid", pid_str));
    }
    if let Some(cwd_str) = opts.cwd.as_deref() {
        headers.push(("X-Toprail-Cwd", cwd_str));
    }

    match loopback_post_json(
        runtime.port,
        &runtime.token,
        &path,
        &payload_bytes,
        &headers,
        opts.connect_timeout,
        opts.io_timeout,
    ) {
        Ok(resp) if opts.blocking && resp.status == 200 && !resp.body.is_empty() => {
            let _ = stdout.write_all(&resp.body);
            if !resp.body.ends_with(b"\n") {
                let _ = stdout.write_all(b"\n");
            }
            let _ = stdout.flush();
        }
        _ => {
            write_fail_open(&agent_id, &mut stdout);
        }
    }

    0
}

fn write_fail_open<W: Write>(agent_id: &AgentId, stdout: &mut W) {
    let text = fail_open_output(agent_id);
    if !text.is_empty() {
        let _ = stdout.write_all(text.as_bytes());
        let _ = stdout.flush();
    }
}

/// Reads up to `limit` bytes from `reader`. Returns `None` on I/O error or if input exceeds `limit`.
pub(crate) fn read_bounded<R: Read>(reader: R, limit: usize) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let mut limited = reader.take((limit + 1) as u64);
    limited.read_to_end(&mut buf).ok()?;
    if buf.len() > limit {
        return None;
    }
    Some(buf)
}

fn prepare_payload(raw_bytes: &[u8], event: &str, blocking: bool) -> Vec<u8> {
    let trimmed = trim_ascii_whitespace(raw_bytes);
    let mut value = if trimmed.is_empty() {
        json!({})
    } else if let Ok(parsed) = serde_json::from_slice::<Value>(trimmed) {
        parsed
    } else {
        json!({ "raw_stdin": String::from_utf8_lossy(trimmed).into_owned() })
    };

    if blocking {
        if let Value::Object(ref mut map) = value {
            if !map.contains_key("hook_event_name") && !event.trim().is_empty() {
                map.insert(
                    "hook_event_name".to_string(),
                    Value::String(event.to_string()),
                );
            }
        }
    }

    serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec())
}

fn trim_ascii_whitespace(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())
        .map(|idx| idx + 1)
        .unwrap_or(start);
    &bytes[start..end]
}

/// Percent-encodes a single URL path segment safely without external crates.
pub(crate) fn encode_path_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        let safe = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[allow(dead_code)]
fn _assert_io_error_unused(_: io::Error) {}
