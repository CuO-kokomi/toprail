use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use chrono::{Duration as ChronoDuration, Utc};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use toprail_core::{
    AgentId, ApprovalDecision, HudEvent, QuestionAnswer, RuntimeConnectionInfo, SessionState,
};

use crate::auth::{cleanup_runtime_info, LoopbackAuth};
use crate::{start_server, ServerConfig};

struct RawHttpResponse {
    status: u16,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

async fn send_raw_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> RawHttpResponse {
    let mut stream = TcpStream::connect(addr).await.expect("connect loopback");
    let mut req = format!("{method} {path} HTTP/1.1\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if let Some(b) = body {
        req.push_str(&format!("Content-Length: {}\r\n", b.len()));
    }
    req.push_str("Connection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.expect("write head");
    if let Some(b) = body {
        // An early-rejecting server (e.g., 413 Payload Too Large) may send the response
        // and close the socket before draining the oversized body.
        let _ = stream.write_all(b).await;
    }
    let _ = stream.flush().await;

    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk).await {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            // Windows reports an early server close as WSAECONNABORTED
            // (`ConnectionAborted`) rather than `ConnectionReset`; both are a clean EOF once
            // the response bytes have arrived.
            Err(err)
                if !raw.is_empty()
                    && matches!(
                        err.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                    ) =>
            {
                break;
            }
            Err(err) => panic!("read response to {method} {path}: {err:?}"),
        }
    }

    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("HTTP header separator");
    let head_str = std::str::from_utf8(&raw[..split]).expect("UTF-8 headers");
    let mut lines = head_str.split("\r\n");
    let status_line = lines.next().expect("status line");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse::<u16>()
        .expect("u16 status");

    let mut parsed_headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            parsed_headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let body_raw = &raw[split + 4..];
    let body = if parsed_headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        decode_chunked(body_raw)
    } else {
        body_raw.to_vec()
    };

    RawHttpResponse {
        status,
        headers: parsed_headers,
        body,
    }
}

fn decode_chunked(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(pos) = data.windows(2).position(|w| w == b"\r\n") {
        let len_str = std::str::from_utf8(&data[..pos]).unwrap_or("0").trim();
        let len = usize::from_str_radix(len_str, 16).unwrap_or(0);
        data = &data[pos + 2..];
        if len == 0 {
            break;
        }
        out.extend_from_slice(&data[..len.min(data.len())]);
        data = &data[len.min(data.len())..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    out
}

fn temp_runtime_path(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "toprail-server-test-{}-{}",
        label,
        uuid::Uuid::new_v4()
    ));
    dir.join("runtime.json")
}

#[tokio::test]
async fn generates_256bit_token_writes_0600_runtime_file_and_cleans_up() {
    let auth1 = LoopbackAuth::generate(12345);
    let auth2 = LoopbackAuth::generate(12345);
    assert_eq!(auth1.token().len(), 64);
    assert!(auth1.token().chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(auth1.token(), auth2.token());
    assert!(auth1.verify_token_constant_time(auth1.token()));
    assert!(!auth1.verify_token_constant_time(auth2.token()));
    assert!(!auth1.verify_token_constant_time("short"));
    assert!(format!("{auth1:?}").contains("[REDACTED]"));
    assert!(!format!("{auth1:?}").contains(auth1.token()));

    let rt_path = temp_runtime_path("runtime-perms");
    let (event_tx, _event_rx) = mpsc::channel(16);
    let handle = start_server(ServerConfig::with_runtime_file(rt_path.clone()), event_tx)
        .await
        .expect("start server");

    assert!(rt_path.exists(), "runtime.json must exist while running");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&rt_path)
            .expect("stat runtime.json")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "runtime.json must have strict 0600 perms");
    }

    let persisted: RuntimeConnectionInfo =
        serde_json::from_slice(&std::fs::read(&rt_path).expect("read runtime.json"))
            .expect("valid runtime.json");
    assert_eq!(persisted.port, handle.addr.port());
    assert_eq!(persisted.token, handle.info.token);
    assert_eq!(persisted.pid, std::process::id());

    // Calling cleanup with a mismatched token must NOT delete the active file.
    cleanup_runtime_info(&rt_path, persisted.pid, "different_token_value");
    assert!(rt_path.exists());

    handle.shutdown().await;
    assert!(
        !rt_path.exists(),
        "runtime.json must be cleaned up on shutdown"
    );

    if let Some(parent) = rt_path.parent() {
        let _ = std::fs::remove_dir_all(parent);
    }
}

#[tokio::test]
async fn rejects_401_auth_403_origin_403_invalid_host_and_413_oversized_body() {
    let (event_tx, _event_rx) = mpsc::channel(16);
    let mut cfg = ServerConfig::in_memory();
    cfg.max_body_bytes = 512 * 1024;
    let handle = start_server(cfg, event_tx).await.expect("start server");
    let host = format!("127.0.0.1:{}", handle.addr.port());
    let bearer = format!("Bearer {}", handle.info.token);

    // 1. Missing Authorization -> 401
    let resp = send_raw_http(handle.addr, "GET", "/v1/health", &[("Host", &host)], None).await;
    assert_eq!(resp.status, 401);

    // 2. Invalid Bearer token -> 401
    let resp = send_raw_http(
        handle.addr,
        "GET",
        "/v1/health",
        &[("Host", &host), ("Authorization", "Bearer deadbeef")],
        None,
    )
    .await;
    assert_eq!(resp.status, 401);

    // 3. Browser CSRF Origin header -> 403 Forbidden (even with valid Bearer!)
    let resp = send_raw_http(
        handle.addr,
        "GET",
        "/v1/health",
        &[
            ("Host", &host),
            ("Authorization", &bearer),
            ("Origin", "http://evil.example"),
        ],
        None,
    )
    .await;
    assert_eq!(resp.status, 403);
    assert!(resp
        .headers
        .get("content-type")
        .is_some_and(|v| v.contains("application/json")));
    let err_json: Value = serde_json::from_slice(&resp.body).expect("json error");
    assert_eq!(err_json["error"], "origin_forbidden");

    // 4. DNS rebinding non-loopback Host -> 403 Forbidden
    let resp = send_raw_http(
        handle.addr,
        "GET",
        "/v1/health",
        &[("Host", "evil.example"), ("Authorization", &bearer)],
        None,
    )
    .await;
    assert_eq!(resp.status, 403);
    let err_json: Value = serde_json::from_slice(&resp.body).expect("json error");
    assert_eq!(err_json["error"], "invalid_host");

    // 5. Wrong loopback port in Host -> 403 Forbidden
    let wrong_port_host = format!("127.0.0.1:{}", handle.addr.port().wrapping_add(1));
    let resp = send_raw_http(
        handle.addr,
        "GET",
        "/v1/health",
        &[("Host", &wrong_port_host), ("Authorization", &bearer)],
        None,
    )
    .await;
    assert_eq!(resp.status, 403);

    // 6. Valid localhost & [::1] Host headers succeed -> 200 OK
    for valid_host in [
        host.clone(),
        format!("localhost:{}", handle.addr.port()),
        format!("[::1]:{}", handle.addr.port()),
        "127.0.0.1".to_string(),
        "localhost".to_string(),
        "[::1]".to_string(),
    ] {
        let resp = send_raw_http(
            handle.addr,
            "GET",
            "/v1/health",
            &[("Host", &valid_host), ("Authorization", &bearer)],
            None,
        )
        .await;
        assert_eq!(resp.status, 200, "expected 200 for host {valid_host}");
        let body: Value = serde_json::from_slice(&resp.body).expect("health json");
        assert_eq!(body["ok"], true);
        assert_eq!(body["pid"], std::process::id());
        assert!(body["uptime_ms"].is_u64());
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    }

    // 7. Body exceeding 512 KiB -> 413 Payload Too Large
    //
    // The cap is enforced from `Content-Length` before the body is read, so only the declared
    // length is sent. Writing the real payload races the server's early close: Windows aborts
    // a connection closed with unread bytes in its receive queue, which can discard the 413
    // response before the client reads it (Linux happens to deliver it first).
    let oversized_len = (512 * 1024 + 64).to_string();
    let resp = send_raw_http(
        handle.addr,
        "POST",
        "/v1/hook/claude-code/PreToolUse",
        &[
            ("Host", &host),
            ("Authorization", &bearer),
            ("Content-Type", "application/json"),
            ("Content-Length", &oversized_len),
        ],
        None,
    )
    .await;
    assert_eq!(resp.status, 413);

    handle.shutdown().await;
}

#[tokio::test]
async fn ingests_hook_and_statusline_events() {
    let (event_tx, mut event_rx) = mpsc::channel(32);
    let mut handle = start_server(ServerConfig::in_memory(), event_tx)
        .await
        .expect("start server");
    let mut statusline_rx = handle.take_statusline_rx().expect("statusline rx");

    let host = format!("127.0.0.1:{}", handle.addr.port());
    let bearer = format!("Bearer {}", handle.info.token);

    let hook_body = serde_json::to_vec(&json!({
        "session_id": "sess-1",
        "cwd": "/tmp/my-repo",
        "tool_name": "Bash",
        "tool_input": { "command": "cargo test" }
    }))
    .unwrap();

    let resp = send_raw_http(
        handle.addr,
        "POST",
        "/v1/hook/claude-code/PreToolUse",
        &[
            ("Host", &host),
            ("Authorization", &bearer),
            ("Content-Type", "application/json"),
            ("X-Toprail-Parent-Pid", "4242"),
        ],
        Some(&hook_body),
    )
    .await;
    assert_eq!(resp.status, 202);

    let received = tokio::time::timeout(Duration::from_secs(2), event_rx.recv())
        .await
        .expect("timeout")
        .expect("event");
    assert_eq!(received.agent_id, AgentId::ClaudeCode);
    assert_eq!(received.event_name, "PreToolUse");
    assert_eq!(received.session_id.as_deref(), Some("sess-1"));
    assert_eq!(received.pid, Some(4242));
    assert_eq!(received.cwd.as_deref(), Some("/tmp/my-repo"));

    let sl_body = serde_json::to_vec(&json!({
        "cost": { "total_cost_usd": 1.25 },
        "context_window": { "used_percentage": 48.5 }
    }))
    .unwrap();
    let resp = send_raw_http(
        handle.addr,
        "POST",
        "/v1/statusline/claude_code",
        &[
            ("Host", &host),
            ("Authorization", &bearer),
            ("Content-Type", "application/json"),
        ],
        Some(&sl_body),
    )
    .await;
    assert_eq!(resp.status, 202);

    let sl = tokio::time::timeout(Duration::from_secs(2), statusline_rx.recv())
        .await
        .expect("timeout")
        .expect("statusline event");
    assert_eq!(sl.agent_id, AgentId::ClaudeCode);
    assert_eq!(sl.payload["cost"]["total_cost_usd"], 1.25);

    handle.shutdown().await;
}

#[tokio::test]
async fn blocking_approval_allow_always_allow_deny_and_question_round_trips() {
    let (event_tx, _event_rx) = mpsc::channel(64);
    let handle = start_server(ServerConfig::in_memory(), event_tx)
        .await
        .expect("start server");
    let addr = handle.addr;
    let host = format!("127.0.0.1:{}", addr.port());
    let bearer = format!("Bearer {}", handle.info.token);

    // 1. Claude Code Allow
    let req_body = serde_json::to_vec(&json!({
        "request_id": "req-claude-allow",
        "session_id": "s-claude",
        "tool_name": "Bash",
        "tool_input": { "command": "ls -la" }
    }))
    .unwrap();
    let client_task = tokio::spawn({
        let host = host.clone();
        let bearer = bearer.clone();
        async move {
            send_raw_http(
                addr,
                "POST",
                "/v1/approval/claude-code",
                &[
                    ("Host", &host),
                    ("Authorization", &bearer),
                    ("Content-Type", "application/json"),
                ],
                Some(&req_body),
            )
            .await
        }
    });
    wait_for_approval(&handle, "req-claude-allow").await;
    assert!(handle
        .pending
        .respond_approval("req-claude-allow", ApprovalDecision::Allow));
    let resp = client_task.await.unwrap();
    assert_eq!(resp.status, 200);
    let json_resp: Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(
        json_resp["hookSpecificOutput"]["decision"]["behavior"],
        "allow"
    );

    // 2. Claude Code AlwaysAllow echoes updatedPermissions
    let suggestion =
        json!([{ "type": "addRules", "behavior": "allow", "rules": [{ "toolName": "Bash" }] }]);
    let req_body = serde_json::to_vec(&json!({
        "request_id": "req-claude-always",
        "session_id": "s-claude",
        "tool_name": "Bash",
        "permission_suggestions": suggestion
    }))
    .unwrap();
    let client_task = tokio::spawn({
        let host = host.clone();
        let bearer = bearer.clone();
        async move {
            send_raw_http(
                addr,
                "POST",
                "/v1/approval/claude-code",
                &[
                    ("Host", &host),
                    ("Authorization", &bearer),
                    ("Content-Type", "application/json"),
                ],
                Some(&req_body),
            )
            .await
        }
    });
    wait_for_approval(&handle, "req-claude-always").await;
    assert!(handle
        .pending
        .respond_approval("req-claude-always", ApprovalDecision::AlwaysAllow));
    let resp = client_task.await.unwrap();
    assert_eq!(resp.status, 200);
    let json_resp: Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(
        json_resp["hookSpecificOutput"]["decision"]["behavior"],
        "allow"
    );
    assert_eq!(
        json_resp["hookSpecificOutput"]["decision"]["updatedPermissions"][0]["type"],
        "addRules"
    );

    // 3. Claude Code Deny
    let req_body = serde_json::to_vec(&json!({
        "request_id": "req-claude-deny",
        "session_id": "s-claude",
        "tool_name": "Bash",
        "tool_input": { "command": "rm -rf /" }
    }))
    .unwrap();
    let client_task = tokio::spawn({
        let host = host.clone();
        let bearer = bearer.clone();
        async move {
            send_raw_http(
                addr,
                "POST",
                "/v1/approval/claude-code",
                &[
                    ("Host", &host),
                    ("Authorization", &bearer),
                    ("Content-Type", "application/json"),
                ],
                Some(&req_body),
            )
            .await
        }
    });
    wait_for_approval(&handle, "req-claude-deny").await;
    assert!(handle.pending.respond_approval(
        "req-claude-deny",
        ApprovalDecision::Deny {
            reason: Some("blocked_dangerous_rm".to_string())
        }
    ));
    let resp = client_task.await.unwrap();
    assert_eq!(resp.status, 200);
    let json_resp: Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(
        json_resp["hookSpecificOutput"]["decision"]["behavior"],
        "deny"
    );
    assert_eq!(
        json_resp["hookSpecificOutput"]["decision"]["message"],
        "blocked_dangerous_rm"
    );

    // 4. Claude Code AskUserQuestion round-trip
    let q_body = serde_json::to_vec(&json!({
        "request_id": "req-q-1",
        "session_id": "s-claude",
        "tool_name": "AskUserQuestion",
        "tool_input": {
            "questions": [{
                "question": "Pick database?",
                "header": "DB",
                "options": [
                    { "label": "SQLite", "description": "Local" },
                    { "label": "Postgres", "description": "Server" }
                ],
                "multiSelect": false
            }]
        }
    }))
    .unwrap();
    let client_task = tokio::spawn({
        let host = host.clone();
        let bearer = bearer.clone();
        async move {
            send_raw_http(
                addr,
                "POST",
                "/v1/approval/claude-code",
                &[
                    ("Host", &host),
                    ("Authorization", &bearer),
                    ("Content-Type", "application/json"),
                ],
                Some(&q_body),
            )
            .await
        }
    });
    wait_for_question(&handle, "req-q-1").await;
    let mut answers = HashMap::new();
    answers.insert("Pick database?".to_string(), vec!["SQLite".to_string()]);
    assert!(handle.pending.answer_question(QuestionAnswer {
        request_id: "req-q-1".to_string(),
        answers,
    }));
    let resp = client_task.await.unwrap();
    assert_eq!(resp.status, 200);
    let json_resp: Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(
        json_resp["hookSpecificOutput"]["decision"]["updatedInput"]["answers"]["Pick database?"],
        "SQLite"
    );

    // 5. Codex Allow -> decision.behavior == "allow"
    let codex_body = serde_json::to_vec(&json!({
        "request_id": "req-codex",
        "tool_name": "shell"
    }))
    .unwrap();
    let client_task = tokio::spawn({
        let host = host.clone();
        let bearer = bearer.clone();
        async move {
            send_raw_http(
                addr,
                "POST",
                "/v1/approval/codex",
                &[
                    ("Host", &host),
                    ("Authorization", &bearer),
                    ("Content-Type", "application/json"),
                ],
                Some(&codex_body),
            )
            .await
        }
    });
    wait_for_approval(&handle, "req-codex").await;
    handle
        .pending
        .respond_approval("req-codex", ApprovalDecision::Allow);
    let resp = client_task.await.unwrap();
    assert_eq!(resp.status, 200);
    let json_resp: Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(json_resp["decision"]["behavior"], "allow");

    // 6. Gemini CLI Deny -> {"decision": "deny", "reason": "..."}
    let gemini_body = serde_json::to_vec(&json!({
        "request_id": "req-gemini",
        "tool_name": "run_command"
    }))
    .unwrap();
    let client_task = tokio::spawn({
        let host = host.clone();
        let bearer = bearer.clone();
        async move {
            send_raw_http(
                addr,
                "POST",
                "/v1/approval/gemini-cli",
                &[
                    ("Host", &host),
                    ("Authorization", &bearer),
                    ("Content-Type", "application/json"),
                ],
                Some(&gemini_body),
            )
            .await
        }
    });
    wait_for_approval(&handle, "req-gemini").await;
    handle.pending.respond_approval(
        "req-gemini",
        ApprovalDecision::Deny {
            reason: Some("no_network".to_string()),
        },
    );
    let resp = client_task.await.unwrap();
    assert_eq!(resp.status, 200);
    let json_resp: Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(json_resp["decision"], "deny");
    assert_eq!(json_resp["reason"], "no_network");

    handle.shutdown().await;
}

#[tokio::test]
async fn defer_timeout_and_handled_elsewhere_fail_open_with_204() {
    let (event_tx, _event_rx) = mpsc::channel(32);
    let mut cfg = ServerConfig::in_memory();
    cfg.approval_timeout = Duration::from_millis(120);
    let handle = start_server(cfg, event_tx).await.expect("start server");
    let addr = handle.addr;
    let host = format!("127.0.0.1:{}", addr.port());
    let bearer = format!("Bearer {}", handle.info.token);

    // 1. Defer to terminal -> 204
    let body = serde_json::to_vec(&json!({
        "request_id": "req-defer",
        "session_id": "sess-defer",
        "tool_name": "Edit"
    }))
    .unwrap();
    let task = tokio::spawn({
        let host = host.clone();
        let bearer = bearer.clone();
        async move {
            send_raw_http(
                addr,
                "POST",
                "/v1/approval/claude-code",
                &[
                    ("Host", &host),
                    ("Authorization", &bearer),
                    ("Content-Type", "application/json"),
                ],
                Some(&body),
            )
            .await
        }
    });
    wait_for_approval(&handle, "req-defer").await;
    assert!(handle.pending.defer_to_terminal("req-defer"));
    let resp = task.await.unwrap();
    assert_eq!(resp.status, 204);

    // 2. Timeout -> 204 and auto-cleaned from PendingBroker
    let body = serde_json::to_vec(&json!({
        "request_id": "req-timeout",
        "session_id": "sess-timeout",
        "tool_name": "Write"
    }))
    .unwrap();
    let resp = send_raw_http(
        addr,
        "POST",
        "/v1/approval/codex",
        &[
            ("Host", &host),
            ("Authorization", &bearer),
            ("Content-Type", "application/json"),
        ],
        Some(&body),
    )
    .await;
    assert_eq!(resp.status, 204);
    assert_eq!(handle.pending.pending_counts(), (0, 0));

    handle.shutdown().await;

    // 3. Handled-elsewhere auto-dismiss (with longer timeout so we prove dismiss caused 204)
    let (event_tx2, _event_rx2) = mpsc::channel(32);
    let handle2 = start_server(ServerConfig::in_memory(), event_tx2)
        .await
        .expect("start server 2");
    let addr2 = handle2.addr;
    let host2 = format!("127.0.0.1:{}", addr2.port());
    let bearer2 = format!("Bearer {}", handle2.info.token);

    let body = serde_json::to_vec(&json!({
        "request_id": "req-elsewhere",
        "session_id": "sess-42",
        "tool_name": "Bash"
    }))
    .unwrap();
    let task = tokio::spawn({
        let host2 = host2.clone();
        let bearer2 = bearer2.clone();
        async move {
            send_raw_http(
                addr2,
                "POST",
                "/v1/approval/claude-code",
                &[
                    ("Host", &host2),
                    ("Authorization", &bearer2),
                    ("Content-Type", "application/json"),
                ],
                Some(&body),
            )
            .await
        }
    });
    wait_for_approval(&handle2, "req-elsewhere").await;

    // Older timestamp must NOT dismiss.
    let stale_time = Utc::now() - ChronoDuration::seconds(30);
    assert_eq!(
        handle2.pending.dismiss_handled_elsewhere(
            "sess-42",
            &SessionState::RunningTool,
            stale_time
        ),
        0
    );
    // WaitingApproval state must NOT dismiss a pending approval.
    assert_eq!(
        handle2.pending.dismiss_handled_elsewhere(
            "sess-42",
            &SessionState::WaitingApproval,
            Utc::now() + ChronoDuration::seconds(1),
        ),
        0
    );
    // Real subsequent PostToolUse hook auto-dismisses it!
    let post_tool =
        serde_json::to_vec(&json!({ "session_id": "sess-42", "tool_name": "Bash" })).unwrap();
    let hook_resp = send_raw_http(
        addr2,
        "POST",
        "/v1/hook/claude-code/PostToolUse",
        &[
            ("Host", &host2),
            ("Authorization", &bearer2),
            ("Content-Type", "application/json"),
        ],
        Some(&post_tool),
    )
    .await;
    assert_eq!(hook_resp.status, 202);

    let approval_resp = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("dismiss should immediately release approval")
        .unwrap();
    assert_eq!(approval_resp.status, 204);
    assert_eq!(handle2.pending.pending_counts(), (0, 0));

    handle2.shutdown().await;
}

#[tokio::test]
async fn sse_enforces_auth_and_delivers_live_hud_events() {
    let (event_tx, _event_rx) = mpsc::channel(16);
    let handle = start_server(ServerConfig::in_memory(), event_tx)
        .await
        .expect("start server");
    let addr = handle.addr;
    let host = format!("127.0.0.1:{}", addr.port());
    let bearer = format!("Bearer {}", handle.info.token);

    // 1. Unauthenticated SSE -> 401
    let resp = send_raw_http(addr, "GET", "/v1/events", &[("Host", &host)], None).await;
    assert_eq!(resp.status, 401);

    // 2. Origin header on SSE -> 403
    let resp = send_raw_http(
        addr,
        "GET",
        "/v1/events",
        &[
            ("Host", &host),
            ("Authorization", &bearer),
            ("Origin", "https://attacker.tld"),
        ],
        None,
    )
    .await;
    assert_eq!(resp.status, 403);

    // 3. Authenticated SSE receives `: connected` and live broadcast HudEvents!
    let mut stream = TcpStream::connect(addr).await.expect("connect sse");
    let req = format!(
        "GET /v1/events HTTP/1.1\r\nHost: {host}\r\nAuthorization: {bearer}\r\nAccept: text/event-stream\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();

    // Read until we see `: connected\n\n`
    let mut acc = String::new();
    let mut buf = [0u8; 1024];
    while !acc.contains(": connected") {
        let n = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buf))
            .await
            .expect("sse preamble timeout")
            .expect("sse read");
        assert!(n > 0, "unexpected EOF waiting for SSE preamble");
        acc.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
    assert!(acc.contains("200 OK"));
    assert!(acc.to_ascii_lowercase().contains("text/event-stream"));

    // Broadcast a HudEvent and assert delivery on the live SSE connection.
    let _ = handle.hud_tx.send(HudEvent::SessionCompleted {
        agent_id: AgentId::Codex,
        session_id: "codex-99".to_string(),
        elapsed_secs: 17,
    });

    while !acc.contains("codex-99") {
        let n = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buf))
            .await
            .expect("sse event timeout")
            .expect("sse read");
        assert!(n > 0, "unexpected EOF waiting for SSE event");
        acc.push_str(&String::from_utf8_lossy(&buf[..n]));
    }
    assert!(acc.contains("event: session_completed"));
    assert!(acc.contains(r#""elapsed_secs":17"#));

    drop(stream);
    handle.shutdown().await;
}

#[tokio::test]
async fn client_disconnect_and_shutdown_cleanup_pending_entries() {
    let (event_tx, _event_rx) = mpsc::channel(16);
    let handle = start_server(ServerConfig::in_memory(), event_tx)
        .await
        .expect("start server");
    let addr = handle.addr;
    let host = format!("127.0.0.1:{}", addr.port());
    let bearer = format!("Bearer {}", handle.info.token);

    // 1. Open a blocking approval request then abruptly drop TCP client -> PendingCleanupGuard clears broker
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let body = serde_json::to_vec(&json!({
        "request_id": "req-drop-client",
        "session_id": "sess-drop",
        "tool_name": "Bash"
    }))
    .unwrap();
    let req = format!(
        "POST /v1/approval/claude-code HTTP/1.1\r\nHost: {host}\r\nAuthorization: {bearer}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    stream.write_all(&body).await.unwrap();
    stream.flush().await.unwrap();

    wait_for_approval(&handle, "req-drop-client").await;
    drop(stream);

    // Wait briefly for Hyper/Axum to observe client EOF and drop the handler future.
    let mut cleaned = false;
    for _ in 0..100 {
        if handle.pending.pending_counts() == (0, 0) {
            cleaned = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        cleaned,
        "client disconnect must clean up PendingBroker entry"
    );

    // 2. Server shutdown while approval is blocked immediately returns fail-open 204
    let body2 = serde_json::to_vec(&json!({
        "request_id": "req-shutdown-204",
        "tool_name": "shell"
    }))
    .unwrap();
    let task = tokio::spawn({
        let host = host.clone();
        let bearer = bearer.clone();
        async move {
            send_raw_http(
                addr,
                "POST",
                "/v1/approval/opencode",
                &[
                    ("Host", &host),
                    ("Authorization", &bearer),
                    ("Content-Type", "application/json"),
                ],
                Some(&body2),
            )
            .await
        }
    });
    wait_for_approval(&handle, "req-shutdown-204").await;
    handle.shutdown().await;

    let resp = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("shutdown should unblock client immediately")
        .unwrap();
    assert_eq!(resp.status, 204);
}

async fn wait_for_approval(handle: &crate::ServerHandle, request_id: &str) {
    for _ in 0..100 {
        if handle
            .pending
            .list_approvals()
            .iter()
            .any(|r| r.request_id == request_id)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for approval {request_id}");
}

async fn wait_for_question(handle: &crate::ServerHandle, request_id: &str) {
    for _ in 0..100 {
        if handle
            .pending
            .list_questions()
            .iter()
            .any(|r| r.request_id == request_id)
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for question {request_id}");
}
