use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use toprail_core::{AgentId, InstallStatus, SessionIndex, PROTOCOL_VERSION};

use crate::doctor::{collect_doctor_report, run_doctor, DoctorOptions, DoctorReport};
use crate::hook::{run_hook, HookOptions, MAX_STDIN_BYTES};
use crate::installer::{install_for_agent, uninstall_for_agent, InstallOptions};
use crate::statusline::{run_statusline, StatuslineOptions};

#[derive(Debug, Clone)]
struct CapturedRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

struct MockLoopbackServer {
    addr: SocketAddr,
    token: String,
    captured: Arc<Mutex<Vec<CapturedRequest>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockLoopbackServer {
    fn start(
        expected_requests: usize,
        responder: impl Fn(&CapturedRequest) -> (u16, String) + Send + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().unwrap();
        let token = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_clone = Arc::clone(&captured);
        let expected_auth = format!("Bearer {token}");

        let handle = thread::spawn(move || {
            for _ in 0..expected_requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let req = read_http_request(&mut stream);
                assert_eq!(
                    req.headers.get("authorization").map(String::as_str),
                    Some(expected_auth.as_str()),
                    "CLI must send valid Bearer token"
                );
                assert!(
                    !req.headers.contains_key("origin"),
                    "CLI must never send Origin header"
                );
                assert_eq!(
                    req.headers.get("host").map(String::as_str),
                    Some(format!("127.0.0.1:{}", addr.port()).as_str()),
                    "CLI must send exact loopback Host header"
                );

                let (status, body) = responder(&req);
                captured_clone.lock().unwrap().push(req);

                let reason = match status {
                    200 => "OK",
                    202 => "Accepted",
                    204 => "No Content",
                    _ => "Error",
                };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });

        Self {
            addr,
            token,
            captured,
            handle: Some(handle),
        }
    }

    fn write_runtime_json(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let info = json!({
            "port": self.addr.port(),
            "token": self.token,
            "pid": std::process::id(),
            "started_at": "2026-11-30T15:00:00Z",
            "protocol_version": PROTOCOL_VERSION,
        });
        fs::write(path, serde_json::to_vec_pretty(&info).unwrap()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    fn finish(mut self) -> Vec<CapturedRequest> {
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        self.captured.lock().unwrap().clone()
    }
}

fn read_http_request(stream: &mut TcpStream) -> CapturedRequest {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        let n = stream.read(&mut tmp).expect("read request headers");
        assert!(n > 0, "EOF before headers complete");
        buf.extend_from_slice(&tmp[..n]);
    };

    let head = std::str::from_utf8(&buf[..header_end]).unwrap();
    let mut lines = head.split("\r\n");
    let req_line = lines.next().unwrap();
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap().to_string();
    let path = parts.next().unwrap().to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);

    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).expect("read request body");
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_len);

    CapturedRequest {
        method,
        path,
        headers,
        body,
    }
}

fn make_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "toprail-cli-test-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn hook_fails_open_exit_0_when_server_down_or_runtime_missing() {
    let tmp = make_temp_dir("fail-open");
    let missing_rt = tmp.join("missing-runtime.json");

    // 1. Missing runtime.json -> Claude outputs empty stdout, exits 0
    let opts = HookOptions {
        agent: "claude-code".to_string(),
        event: "PreToolUse".to_string(),
        blocking: false,
        runtime_path: missing_rt.clone(),
        parent_pid: Some(1234),
        cwd: Some("/tmp".to_string()),
        connect_timeout: Duration::from_millis(100),
        io_timeout: Duration::from_millis(200),
    };
    let mut out = Vec::new();
    let code = run_hook(&opts, br#"{"tool_name":"Bash"}"#.as_slice(), &mut out);
    assert_eq!(code, 0);
    assert!(out.is_empty(), "Claude fail-open output should be empty");

    // 2. Missing runtime.json -> Codex, Gemini, Antigravity output `{}\n`, exit 0
    for agent in ["codex", "gemini-cli", "antigravity"] {
        let opts = HookOptions {
            agent: agent.to_string(),
            event: "PreToolUse".to_string(),
            blocking: true,
            runtime_path: missing_rt.clone(),
            parent_pid: Some(1234),
            cwd: None,
            connect_timeout: Duration::from_millis(100),
            io_timeout: Duration::from_millis(200),
        };
        let mut out = Vec::new();
        let code = run_hook(&opts, br#"{}"#.as_slice(), &mut out);
        assert_eq!(code, 0);
        assert_eq!(String::from_utf8(out).unwrap(), "{}\n");
    }

    // 3. runtime.json exists, but TCP port is closed (refused) -> exit 0 fail-open
    let dead_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_port = dead_listener.local_addr().unwrap().port();
    drop(dead_listener);

    let rt_path = tmp.join("runtime.json");
    let info = json!({
        "port": dead_port,
        "token": "deadbeef".repeat(8),
        "pid": 99999,
        "started_at": "2026-11-30T15:00:00Z",
        "protocol_version": PROTOCOL_VERSION,
    });
    fs::write(&rt_path, serde_json::to_vec(&info).unwrap()).unwrap();

    let opts = HookOptions {
        agent: "codex".to_string(),
        event: "PermissionRequest".to_string(),
        blocking: true,
        runtime_path: rt_path.clone(),
        parent_pid: Some(99),
        cwd: None,
        connect_timeout: Duration::from_millis(100),
        io_timeout: Duration::from_millis(200),
    };
    let mut out = Vec::new();
    let code = run_hook(&opts, br#"{"tool_name":"shell"}"#.as_slice(), &mut out);
    assert_eq!(code, 0);
    assert_eq!(String::from_utf8(out).unwrap(), "{}\n");

    // 4. Oversized stdin (>512 KiB) -> bounded read fails open safely with exit 0
    let huge = vec![b'x'; MAX_STDIN_BYTES + 128];
    let mut out = Vec::new();
    let code = run_hook(&opts, huge.as_slice(), &mut out);
    assert_eq!(code, 0);
    assert_eq!(String::from_utf8(out).unwrap(), "{}\n");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn hook_posts_end_to_end_to_real_local_server() {
    let tmp = make_temp_dir("hook-e2e");
    let rt_path = tmp.join("runtime.json");

    let server = MockLoopbackServer::start(3, |req| {
        if req.path == "/v1/hook/claude_code/PreToolUse" {
            (202, r#"{"ok":true}"#.to_string())
        } else if req.path == "/v1/approval/claude_code" {
            (
                200,
                r#"{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}"#
                    .to_string(),
            )
        } else if req.path == "/v1/approval/gemini_cli" {
            (204, String::new())
        } else {
            (404, String::new())
        }
    });
    server.write_runtime_json(&rt_path);

    // 1. Non-blocking hook POST
    let opts = HookOptions {
        agent: "claude-code".to_string(),
        event: "PreToolUse".to_string(),
        blocking: false,
        runtime_path: rt_path.clone(),
        parent_pid: Some(7777),
        cwd: Some("/work/app".to_string()),
        connect_timeout: Duration::from_millis(500),
        io_timeout: Duration::from_millis(1000),
    };
    let mut out = Vec::new();
    let code = run_hook(
        &opts,
        br#"{"session_id":"s1","tool_name":"Bash"}"#.as_slice(),
        &mut out,
    );
    assert_eq!(code, 0);
    assert!(out.is_empty());

    // 2. Blocking Claude approval -> prints 200 JSON decision
    let opts_block = HookOptions {
        agent: "claude-code".to_string(),
        event: "PermissionRequest".to_string(),
        blocking: true,
        runtime_path: rt_path.clone(),
        parent_pid: Some(7777),
        cwd: Some("/work/app".to_string()),
        connect_timeout: Duration::from_millis(500),
        io_timeout: Duration::from_millis(2000),
    };
    let mut out_block = Vec::new();
    let code = run_hook(
        &opts_block,
        br#"{"tool_name":"Bash","tool_input":{"command":"ls"}}"#.as_slice(),
        &mut out_block,
    );
    assert_eq!(code, 0);
    let parsed: Value = serde_json::from_slice(&out_block).expect("valid approval JSON");
    assert_eq!(
        parsed["hookSpecificOutput"]["decision"]["behavior"],
        "allow"
    );

    // 3. Blocking Gemini approval deferred (204) -> outputs `{}\n` fail-open
    let opts_gemini = HookOptions {
        agent: "gemini-cli".to_string(),
        event: "BeforeTool".to_string(),
        blocking: true,
        runtime_path: rt_path.clone(),
        parent_pid: Some(7777),
        cwd: None,
        connect_timeout: Duration::from_millis(500),
        io_timeout: Duration::from_millis(2000),
    };
    let mut out_gemini = Vec::new();
    let code = run_hook(
        &opts_gemini,
        br#"{"tool_name":"shell"}"#.as_slice(),
        &mut out_gemini,
    );
    assert_eq!(code, 0);
    assert_eq!(String::from_utf8(out_gemini).unwrap(), "{}\n");

    let captured = server.finish();
    assert_eq!(captured.len(), 3);
    assert_eq!(captured[0].method, "POST");
    assert_eq!(captured[0].path, "/v1/hook/claude_code/PreToolUse");
    assert_eq!(
        captured[0]
            .headers
            .get("x-toprail-parent-pid")
            .map(String::as_str),
        Some("7777")
    );
    let body0: Value = serde_json::from_slice(&captured[0].body).unwrap();
    assert_eq!(body0["session_id"], "s1");

    let body1: Value = serde_json::from_slice(&captured[1].body).unwrap();
    assert_eq!(body1["hook_event_name"], "PermissionRequest");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn statusline_forwards_to_server_caches_locally_and_passes_through_byte_for_byte() {
    let tmp = make_temp_dir("statusline");
    let config_dir = tmp.join("config");
    let rt_path = config_dir.join("runtime.json");

    let server = MockLoopbackServer::start(1, |req| {
        assert_eq!(req.path, "/v1/statusline/claude_code");
        (202, r#"{"ok":true}"#.to_string())
    });
    server.write_runtime_json(&rt_path);

    // Exact original stdin bytes including unicode, spaces, and trailing newline
    let original_stdin =
        b"{\"model\":\"claude-sonnet-4-6\",\"cost\":{\"total_cost_usd\":0.42},\"label\":\"\xe2\x9c\xa8 intact\"}\n";

    // Windows line-oriented tools (`findstr`, `sort`, `more`) either normalize line endings or
    // treat LF-only input as no lines at all, so a byte-for-byte passthrough needs a raw stream
    // copy. PowerShell's console streams preserve the exact bytes. The helper lives outside
    // `tmp`: a path containing both "toprail" and "statusline" would match the recursion guard
    // that protects the real statusline wrapper from calling itself.
    #[cfg(not(windows))]
    let passthrough_cmd = "cat".to_string();
    #[cfg(windows)]
    let passthrough_script = {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let script = std::env::temp_dir().join(format!(
            "win-passthrough-{}-{nanos}.ps1",
            std::process::id()
        ));
        fs::write(
            &script,
            "$i=[Console]::OpenStandardInput();$o=[Console]::OpenStandardOutput();\
             $b=New-Object byte[] 4096;while(($n=$i.Read($b,0,4096)) -gt 0){$o.Write($b,0,$n)}",
        )
        .expect("write passthrough script");
        script
    };
    #[cfg(windows)]
    let passthrough_cmd = format!(
        "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{}\"",
        passthrough_script.display()
    );

    let opts = StatuslineOptions {
        agent: "claude-code".to_string(),
        runtime_path: rt_path.clone(),
        config_dir: config_dir.clone(),
        passthrough_cmd: Some(passthrough_cmd.clone()),
        connect_timeout: Duration::from_millis(500),
        io_timeout: Duration::from_millis(1000),
    };

    let mut out = Vec::new();
    let code = run_statusline(&opts, original_stdin.as_slice(), &mut out);
    assert_eq!(code, 0);

    // 1. Byte-for-byte stdout equality from passthrough command
    assert_eq!(out.as_slice(), original_stdin.as_slice());

    // 2. Local cache fallback contains exact original bytes
    let cached = fs::read(config_dir.join("statusline_cache/claude_code.json")).unwrap();
    assert_eq!(cached.as_slice(), original_stdin.as_slice());

    // 3. Server received the statusline POST
    let captured = server.finish();
    assert_eq!(captured.len(), 1);
    assert_eq!(captured[0].body.as_slice(), original_stdin.as_slice());

    // 4. Even when server is down, passthrough STILL preserves exact bytes and exits 0
    let opts_offline = StatuslineOptions {
        agent: "claude-code".to_string(),
        runtime_path: tmp.join("nonexistent-runtime.json"),
        config_dir: config_dir.clone(),
        passthrough_cmd: Some(passthrough_cmd),
        connect_timeout: Duration::from_millis(100),
        io_timeout: Duration::from_millis(200),
    };
    let mut out_offline = Vec::new();
    let code_offline = run_statusline(&opts_offline, original_stdin.as_slice(), &mut out_offline);
    assert_eq!(code_offline, 0);
    assert_eq!(out_offline.as_slice(), original_stdin.as_slice());

    #[cfg(windows)]
    let _ = fs::remove_file(&passthrough_script);
    let _ = fs::remove_dir_all(&tmp);
}

#[cfg(not(windows))]
#[test]
fn statusline_passthrough_falls_back_to_legacy_backup_file() {
    let tmp = make_temp_dir("statusline-legacy");
    let config_dir = tmp.join("config");
    let legacy_dir = config_dir.join("backups");
    fs::create_dir_all(&legacy_dir).unwrap();
    fs::write(
        legacy_dir.join("claude_code-statusline-original.json"),
        serde_json::to_string_pretty(&json!({
            "type": "command",
            "command": "cat"
        }))
        .unwrap(),
    )
    .unwrap();

    let original_stdin = b"{\"model\":\"claude-sonnet-4-6\"}\n";
    let opts = StatuslineOptions {
        agent: "claude-code".to_string(),
        runtime_path: tmp.join("nonexistent-runtime.json"),
        config_dir: config_dir.clone(),
        passthrough_cmd: None,
        connect_timeout: Duration::from_millis(100),
        io_timeout: Duration::from_millis(200),
    };
    let mut out = Vec::new();
    let code = run_statusline(&opts, original_stdin.as_slice(), &mut out);
    assert_eq!(code, 0);
    assert_eq!(out.as_slice(), original_stdin.as_slice());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn doctor_json_reports_health_permissions_agents_and_sqlite_db() {
    let tmp = make_temp_dir("doctor");
    let config_dir = tmp.join("toprail-config");
    let home_dir = tmp.join("home");
    let rt_path = config_dir.join("runtime.json");

    // Set up detected agent directories & a hooked Claude settings.json
    fs::create_dir_all(home_dir.join(".claude")).unwrap();
    fs::write(
        home_dir.join(".claude/settings.json"),
        r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"toprail hook --agent claude_code --event PreToolUse"}]}]}}"#,
    )
    .unwrap();
    fs::create_dir_all(home_dir.join(".codex")).unwrap();
    fs::create_dir_all(home_dir.join(".gemini/antigravity/brain")).unwrap();

    // Initialize a real SQLite FTS5 session DB
    let db_path = config_dir.join("sessions.db");
    let _index = SessionIndex::open(&db_path).expect("create sqlite db");

    let server = MockLoopbackServer::start(2, |req| {
        assert_eq!(req.method, "GET");
        assert_eq!(req.path, "/v1/health");
        (
            200,
            json!({
                "ok": true,
                "pid": std::process::id(),
                "uptime_ms": 1234,
                "version": "0.1.0",
                "pending_approvals": 1,
                "pending_questions": 0
            })
            .to_string(),
        )
    });
    server.write_runtime_json(&rt_path);

    let opts = DoctorOptions {
        json: true,
        runtime_path: rt_path.clone(),
        config_dir: config_dir.clone(),
        home_dir: Some(home_dir.clone()),
        check_path_binaries: false,
    };

    let mut out = Vec::new();
    let code = run_doctor(&opts, &mut out);
    assert_eq!(code, 0);

    let report: DoctorReport = serde_json::from_slice(&out).expect("valid doctor --json");
    assert_eq!(report.overall_status, "healthy");
    assert!(report.runtime.exists);
    assert!(report.runtime.valid);
    assert!(report.runtime.permissions_ok);
    assert!(report.server.reachable);
    assert_eq!(report.server.status_code, Some(200));
    assert!(report.server.latency_ms.is_some());
    assert_eq!(report.server.pending_approvals, Some(1));
    assert!(report.sqlite_db.exists);
    assert!(report.sqlite_db.readable);
    assert_eq!(report.sqlite_db.session_count, Some(0));
    assert_eq!(report.agents.len(), 8);

    let claude = report
        .agents
        .iter()
        .find(|a| a.agent_id == AgentId::ClaudeCode)
        .unwrap();
    assert!(claude.hooks_installed);
    assert_eq!(claude.status, "config_only");

    let codex = report
        .agents
        .iter()
        .find(|a| a.agent_id == AgentId::Codex)
        .unwrap();
    assert!(codex.config_dir_exists);
    assert!(!codex.hooks_installed);
    assert_eq!(codex.status, "not_detected");

    let agy = report
        .agents
        .iter()
        .find(|a| a.agent_id == AgentId::Antigravity)
        .unwrap();
    assert_eq!(agy.status, "config_only");

    // Also test human-readable table rendering
    let human_opts = DoctorOptions {
        json: false,
        ..opts
    };
    let mut table_out = Vec::new();
    assert_eq!(run_doctor(&human_opts, &mut table_out), 0);
    let table_text = String::from_utf8(table_out).unwrap();
    assert!(table_text.contains("Toprail Doctor"));
    assert!(table_text.contains("claude_code"));
    assert!(table_text.contains("SQLite Index"));

    let _ = server.finish();

    // When runtime.json is absent -> daemon_stopped
    let stopped_report = collect_doctor_report(&DoctorOptions {
        json: true,
        runtime_path: tmp.join("missing.json"),
        config_dir,
        home_dir: Some(home_dir),
        check_path_binaries: false,
    });
    assert_eq!(stopped_report.overall_status, "daemon_stopped");
    assert!(!stopped_report.server.reachable);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn explicit_all_only_previews_detected_agents_like_the_default_batch() {
    let tmp = make_temp_dir("installer-batch");
    let preview = |agent: Option<&str>| {
        let opts = InstallOptions {
            agent: agent.map(str::to_owned),
            dry_run: true,
            json: true,
            hook_binary_path: tmp.join("toprail-hook"),
            config_dir: tmp.join("config"),
            home_dir: Some(tmp.join("home")),
        };
        let mut output = Vec::new();
        assert_eq!(crate::installer::run_install(&opts, &mut output), 0);
        serde_json::from_slice::<Vec<Value>>(&output).unwrap()
    };
    let default = preview(None);
    for agent in ["all", "ALL", " All ", ""] {
        assert_eq!(preview(Some(agent)), default);
    }
    assert_eq!(preview(Some("kiro")).len(), 1);
    assert!(!tmp.join("home").exists());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn install_and_uninstall_preserve_existing_user_hooks_and_statusline() {
    let tmp = make_temp_dir("installer");
    let home_dir = tmp.join("home");
    let config_dir = tmp.join("toprail-config");
    fs::create_dir_all(home_dir.join(".claude")).unwrap();

    let claude_settings = home_dir.join(".claude/settings.json");
    let initial = json!({
        "theme": "dark",
        "statusLine": {
            "type": "command",
            "command": "npx claude-hud"
        },
        "hooks": {
            "PreToolUse": [{
                "matcher": "Bash",
                "hooks": [{ "type": "command", "command": "my-custom-audit-hook" }]
            }]
        }
    });
    fs::write(
        &claude_settings,
        serde_json::to_string_pretty(&initial).unwrap(),
    )
    .unwrap();

    let base_opts = InstallOptions {
        agent: Some("claude-code".to_string()),
        dry_run: true,
        json: false,
        hook_binary_path: PathBuf::from("/usr/local/bin/toprail"),
        config_dir: config_dir.clone(),
        home_dir: Some(home_dir.clone()),
    };

    // 1. Dry-run previews without modifying file
    let preview = install_for_agent(&AgentId::ClaudeCode, &base_opts);
    assert_eq!(preview.status, InstallStatus::PreviewOnly);
    let after_dry: Value =
        serde_json::from_str(&fs::read_to_string(&claude_settings).unwrap()).unwrap();
    assert_eq!(after_dry, initial);

    // 2. Real install merges safely, preserves existing hook & theme, backs up statusLine
    let real_opts = InstallOptions {
        dry_run: false,
        ..base_opts.clone()
    };
    let installed = install_for_agent(&AgentId::ClaudeCode, &real_opts);
    assert_eq!(installed.status, InstallStatus::Installed);
    assert!(home_dir.join(".claude/settings.json.toprail.bak").exists());

    let after_install: Value =
        serde_json::from_str(&fs::read_to_string(&claude_settings).unwrap()).unwrap();
    assert_eq!(after_install["theme"], "dark");
    assert_eq!(
        after_install["hooks"]["PreToolUse"]
            .as_array()
            .unwrap()
            .len(),
        2,
        "must preserve user hook alongside Toprail hook"
    );
    assert!(after_install["statusLine"]["command"]
        .as_str()
        .unwrap()
        .contains("statusline --agent claude_code"));

    // 3. Second install is idempotent -> AlreadyInstalled
    let second = install_for_agent(&AgentId::ClaudeCode, &real_opts);
    assert_eq!(second.status, InstallStatus::AlreadyInstalled);

    // 4. Uninstall strips ONLY Toprail hooks and restores original `npx claude-hud` statusLine
    let uninstalled = uninstall_for_agent(&AgentId::ClaudeCode, &real_opts);
    assert_eq!(uninstalled.status, InstallStatus::Uninstalled);

    let after_uninstall: Value =
        serde_json::from_str(&fs::read_to_string(&claude_settings).unwrap()).unwrap();
    assert_eq!(after_uninstall["theme"], "dark");
    assert_eq!(after_uninstall["statusLine"]["command"], "npx claude-hud");
    assert_eq!(
        after_uninstall["hooks"]["PreToolUse"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        after_uninstall["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        "my-custom-audit-hook"
    );

    // 5. Verify Codex, Gemini, OpenCode, Antigravity, WorkBuddy, Cursor, and Kiro install & uninstall cleanly
    fs::create_dir_all(home_dir.join(".codex")).unwrap();
    fs::create_dir_all(home_dir.join(".gemini")).unwrap();
    fs::create_dir_all(home_dir.join(".config/opencode")).unwrap();
    fs::create_dir_all(home_dir.join(".gemini/antigravity/brain")).unwrap();
    fs::create_dir_all(home_dir.join(".workbuddy-ai")).unwrap();
    fs::create_dir_all(home_dir.join(".cursor")).unwrap();
    fs::create_dir_all(home_dir.join(".kiro")).unwrap();

    fs::write(
        home_dir.join(".workbuddy-ai/settings.json"),
        serde_json::to_string_pretty(&json!({
            "theme": "obsidian",
            "hooks": {
                "PreToolUse": [{
                    "matcher": "",
                    "hooks": [{ "type": "command", "command": "user-wb-hook" }]
                }]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    assert_eq!(
        install_for_agent(&AgentId::Codex, &real_opts).status,
        InstallStatus::Installed
    );
    assert_eq!(
        install_for_agent(&AgentId::GeminiCli, &real_opts).status,
        InstallStatus::Installed
    );
    assert_eq!(
        install_for_agent(&AgentId::OpenCode, &real_opts).status,
        InstallStatus::Installed
    );
    assert_eq!(
        install_for_agent(&AgentId::Antigravity, &real_opts).status,
        InstallStatus::AlreadyInstalled
    );
    assert_eq!(
        install_for_agent(&AgentId::WorkBuddy, &real_opts).status,
        InstallStatus::Installed
    );
    assert!(home_dir
        .join(".workbuddy-ai/settings.json.toprail.bak")
        .exists());
    assert_eq!(
        install_for_agent(&AgentId::WorkBuddy, &real_opts).status,
        InstallStatus::AlreadyInstalled
    );
    assert_eq!(
        install_for_agent(&AgentId::Cursor, &real_opts).status,
        InstallStatus::Installed
    );
    assert_eq!(
        install_for_agent(&AgentId::Kiro, &real_opts).status,
        InstallStatus::Installed
    );
    assert!(home_dir
        .join(".config/opencode/plugins/toprail-bridge.js")
        .is_file());

    assert_eq!(
        uninstall_for_agent(&AgentId::WorkBuddy, &real_opts).status,
        InstallStatus::Uninstalled
    );
    let wb_after: Value = serde_json::from_str(
        &fs::read_to_string(home_dir.join(".workbuddy-ai/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(wb_after["theme"], "obsidian");
    assert_eq!(wb_after["hooks"]["PreToolUse"].as_array().unwrap().len(), 1);
    assert_eq!(
        wb_after["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        "user-wb-hook"
    );

    assert_eq!(
        uninstall_for_agent(&AgentId::Cursor, &real_opts).status,
        InstallStatus::Uninstalled
    );
    assert_eq!(
        uninstall_for_agent(&AgentId::Kiro, &real_opts).status,
        InstallStatus::Uninstalled
    );

    assert_eq!(
        uninstall_for_agent(&AgentId::Codex, &real_opts).status,
        InstallStatus::Uninstalled
    );
    assert_eq!(
        uninstall_for_agent(&AgentId::GeminiCli, &real_opts).status,
        InstallStatus::Uninstalled
    );
    assert_eq!(
        uninstall_for_agent(&AgentId::OpenCode, &real_opts).status,
        InstallStatus::Uninstalled
    );
    assert!(!home_dir
        .join(".config/opencode/plugins/toprail-bridge.js")
        .exists());

    let _ = fs::remove_dir_all(&tmp);
}

#[cfg(unix)]
#[test]
fn doctor_flags_insecure_runtime_permissions_as_degraded() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = make_temp_dir("doctor-perms");
    let config_dir = tmp.join("cfg");
    let rt_path = config_dir.join("runtime.json");

    let server = MockLoopbackServer::start(1, |_req| {
        (
            200,
            r#"{"ok":true,"pid":1,"uptime_ms":10,"version":"0.1.0"}"#.to_string(),
        )
    });
    server.write_runtime_json(&rt_path);
    // Loosen permissions to 0644 -> doctor must flag degraded!
    fs::set_permissions(&rt_path, fs::Permissions::from_mode(0o644)).unwrap();

    let report = collect_doctor_report(&DoctorOptions {
        json: true,
        runtime_path: rt_path,
        config_dir,
        home_dir: Some(tmp.join("home")),
        check_path_binaries: false,
    });
    assert!(report.server.reachable);
    assert!(!report.runtime.permissions_ok);
    assert_eq!(report.runtime.permissions_mode.as_deref(), Some("0644"));
    assert_eq!(report.overall_status, "degraded");

    let _ = server.finish();
    let _ = fs::remove_dir_all(&tmp);
}
