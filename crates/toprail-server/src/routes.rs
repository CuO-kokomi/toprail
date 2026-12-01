use std::str::FromStr;

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde_json::{json, Map, Value};
use toprail_core::{
    AgentId, ApprovalDecision, ApprovalRequest, HudEvent, QuestionAnswer, QuestionItem,
    QuestionOption, QuestionRequest, RawHookEvent, SessionState, ToolCategory, PROTOCOL_VERSION,
};
use uuid::Uuid;

use crate::{ServerState, StatuslineEvent};

/// Builds the authenticated Axum router for all Toprail loopback endpoints:
/// - `GET  /v1/health`
/// - `POST /v1/hook/{agent}/{event}`
/// - `POST /v1/approval/{agent}`
/// - `POST /v1/statusline/{agent}`
/// - `GET  /v1/events` (SSE stream handled natively over TCP via [`crate::sse`], with router fallback)
/// - Legacy Stage 2A aliases: `POST /v1/events`, `POST /v1/permission`, `POST /v1/statusline`
pub fn build_router(state: ServerState, max_body_bytes: usize) -> Router {
    Router::new()
        .route("/v1/health", get(health_handler))
        .route("/v1/hook/{agent}/{event}", post(hook_handler))
        .route("/v1/approval/{agent}", post(approval_handler))
        .route("/v1/statusline/{agent}", post(statusline_handler))
        .route(
            "/v1/events",
            get(sse_router_fallback_handler).post(legacy_events_handler),
        )
        .route("/v1/permission", post(legacy_permission_handler))
        .route("/v1/statusline", post(legacy_statusline_handler))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::auth::auth_middleware,
        ))
        .layer(DefaultBodyLimit::max(max_body_bytes))
        .with_state(state)
}

async fn health_handler(State(state): State<ServerState>) -> Json<Value> {
    let (pending_approvals, pending_questions) = state.pending.pending_counts();
    let uptime_ms = state.started_at.elapsed().as_millis() as u64;
    Json(json!({
        "ok": true,
        "status": "ok",
        "pid": std::process::id(),
        "uptime_ms": uptime_ms,
        "version": env!("CARGO_PKG_VERSION"),
        "protocol_version": PROTOCOL_VERSION,
        "pending_approvals": pending_approvals,
        "pending_questions": pending_questions,
    }))
}

async fn hook_handler(
    State(state): State<ServerState>,
    Path((agent, event)): Path<(String, String)>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let agent_id = parse_agent_id(&agent);
    let now = Utc::now();
    let session_id = extract_session_id(&payload);
    let cwd = extract_cwd(&payload, &headers);
    let pid = extract_pid(&payload, &headers);

    if let (Some(sid), Some(inferred_state)) =
        (session_id.as_deref(), infer_post_wait_state(&event))
    {
        state
            .pending
            .dismiss_handled_elsewhere(sid, &inferred_state, now);
    }

    let raw = RawHookEvent {
        agent_id,
        event_name: event,
        session_id,
        pid,
        cwd,
        received_at: now,
        payload,
    };

    let _ = state.event_tx.try_send(raw);
    (StatusCode::ACCEPTED, Json(json!({ "ok": true })))
}

async fn approval_handler(
    State(state): State<ServerState>,
    Path(agent): Path<String>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let agent_id = parse_agent_id(&agent);
    handle_blocking_interaction(state, agent_id, headers, payload).await
}

async fn statusline_handler(
    State(state): State<ServerState>,
    Path(agent): Path<String>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let agent_id = parse_agent_id(&agent);
    ingest_statusline(state, agent_id, headers, payload)
}

async fn legacy_events_handler(
    State(state): State<ServerState>,
    Json(event): Json<RawHookEvent>,
) -> StatusCode {
    if let (Some(sid), Some(inferred_state)) = (
        event.session_id.as_deref(),
        infer_post_wait_state(&event.event_name),
    ) {
        state
            .pending
            .dismiss_handled_elsewhere(sid, &inferred_state, event.received_at);
    }
    let _ = state.event_tx.try_send(event);
    StatusCode::ACCEPTED
}

async fn legacy_permission_handler(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    let agent_id = payload
        .get("agent_id")
        .and_then(Value::as_str)
        .map(parse_agent_id)
        .unwrap_or(AgentId::ClaudeCode);
    handle_blocking_interaction(state, agent_id, headers, payload).await
}

async fn legacy_statusline_handler(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let agent_id = payload
        .get("agent_id")
        .and_then(Value::as_str)
        .map(parse_agent_id)
        .unwrap_or(AgentId::ClaudeCode);
    ingest_statusline(state, agent_id, headers, payload)
}

async fn sse_router_fallback_handler() -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/event-stream"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        ": connected\n\n",
    )
        .into_response()
}

fn ingest_statusline(
    state: ServerState,
    agent_id: AgentId,
    headers: HeaderMap,
    payload: Value,
) -> (StatusCode, Json<Value>) {
    let now = Utc::now();
    let session_id = extract_session_id(&payload);
    let cwd = extract_cwd(&payload, &headers);
    let pid = extract_pid(&payload, &headers);

    if let Some(tx) = &state.statusline_tx {
        let _ = tx.try_send(StatuslineEvent {
            agent_id: agent_id.clone(),
            received_at: now,
            payload: payload.clone(),
        });
    }

    let _ = state.event_tx.try_send(RawHookEvent {
        agent_id,
        event_name: "Statusline".to_string(),
        session_id,
        pid,
        cwd,
        received_at: now,
        payload,
    });

    (StatusCode::ACCEPTED, Json(json!({ "ok": true })))
}

async fn handle_blocking_interaction(
    state: ServerState,
    agent_id: AgentId,
    headers: HeaderMap,
    payload: Value,
) -> Response {
    let now = Utc::now();
    let session_id = extract_session_id(&payload);
    let cwd = extract_cwd(&payload, &headers);
    let pid = extract_pid(&payload, &headers);

    if is_question_payload(&payload) {
        let request = build_question_request(agent_id.clone(), session_id.clone(), &payload, now);
        let request_id = request.request_id.clone();

        let (rx, mut cleanup_guard) = state.pending.enqueue_question_guarded(request);

        let _ = state.event_tx.try_send(RawHookEvent {
            agent_id: agent_id.clone(),
            event_name: extract_event_name(&payload, "AskUserQuestion"),
            session_id: session_id.clone(),
            pid,
            cwd,
            received_at: now,
            payload: payload.clone(),
        });
        let _ = state.hud_tx.send(HudEvent::QuestionRequested {
            agent_id: agent_id.clone(),
            session_id,
            request_id,
        });

        let mut shutdown_rx = state.shutdown_rx.clone();
        let timeout = state.approval_timeout;

        tokio::select! {
            result = rx => {
                cleanup_guard.disarm();
                match result {
                    Ok(Some(answer)) => {
                        let body = format_question_response(&agent_id, &payload, &answer);
                        (StatusCode::OK, Json(body)).into_response()
                    }
                    Ok(None) | Err(_) => StatusCode::NO_CONTENT.into_response(),
                }
            }
            _ = tokio::time::sleep(timeout) => {
                StatusCode::NO_CONTENT.into_response()
            }
            _ = wait_for_shutdown(&mut shutdown_rx) => {
                StatusCode::NO_CONTENT.into_response()
            }
        }
    } else {
        let request = build_approval_request(agent_id.clone(), session_id.clone(), &payload, now);
        let request_id = request.request_id.clone();
        let tool_name = request.tool_name.clone();

        let (rx, mut cleanup_guard) = state.pending.enqueue_approval_guarded(request.clone());

        let _ = state.event_tx.try_send(RawHookEvent {
            agent_id: agent_id.clone(),
            event_name: extract_event_name(&payload, "PermissionRequest"),
            session_id: session_id.clone(),
            pid,
            cwd,
            received_at: now,
            payload: payload.clone(),
        });
        let _ = state.hud_tx.send(HudEvent::ApprovalRequested {
            agent_id,
            session_id,
            request_id,
            tool_name,
        });

        let mut shutdown_rx = state.shutdown_rx.clone();
        let timeout = state.approval_timeout;

        tokio::select! {
            result = rx => {
                cleanup_guard.disarm();
                match result {
                    Ok(ApprovalDecision::DismissToTerminal) | Err(_) => {
                        StatusCode::NO_CONTENT.into_response()
                    }
                    Ok(decision) => {
                        let body = format_approval_response(&request, &payload, &decision);
                        (StatusCode::OK, Json(body)).into_response()
                    }
                }
            }
            _ = tokio::time::sleep(timeout) => {
                StatusCode::NO_CONTENT.into_response()
            }
            _ = wait_for_shutdown(&mut shutdown_rx) => {
                StatusCode::NO_CONTENT.into_response()
            }
        }
    }
}

async fn wait_for_shutdown(shutdown_rx: &mut tokio::sync::watch::Receiver<bool>) {
    if *shutdown_rx.borrow() {
        return;
    }
    loop {
        if shutdown_rx.changed().await.is_err() || *shutdown_rx.borrow() {
            return;
        }
    }
}

fn parse_agent_id(raw: &str) -> AgentId {
    AgentId::from_str(raw).unwrap_or_else(|_| AgentId::Custom(raw.to_string()))
}

fn extract_event_name(payload: &Value, default_name: &str) -> String {
    payload
        .get("hook_event_name")
        .or_else(|| payload.get("event_name"))
        .or_else(|| payload.get("event"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_name)
        .to_string()
}

fn extract_session_id(payload: &Value) -> Option<String> {
    for key in ["session_id", "sessionId", "thread_id", "conversation_id"] {
        if let Some(val) = payload.get(key).and_then(Value::as_str) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn extract_cwd(payload: &Value, headers: &HeaderMap) -> Option<String> {
    for key in ["cwd", "working_directory", "workspace_dir"] {
        if let Some(val) = payload.get(key).and_then(Value::as_str) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    if let Some(val) = payload
        .get("workspace")
        .and_then(|w| w.get("current_dir").or_else(|| w.get("project_dir")))
        .and_then(Value::as_str)
    {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    headers
        .get("x-toprail-cwd")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn extract_pid(payload: &Value, headers: &HeaderMap) -> Option<u32> {
    if let Some(pid) = headers
        .get("x-toprail-parent-pid")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u32>().ok())
    {
        return Some(pid);
    }
    payload
        .get("pid")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

fn infer_post_wait_state(event_name: &str) -> Option<SessionState> {
    match event_name.trim().to_ascii_lowercase().as_str() {
        "posttooluse" | "post_tool_use" | "aftertool" | "after_tool" => {
            Some(SessionState::RunningTool)
        }
        "posttoolusefailure" | "post_tool_use_failure" => Some(SessionState::Thinking),
        "userpromptsubmit" | "user_prompt_submit" | "beforeagent" | "before_agent" => {
            Some(SessionState::Thinking)
        }
        "stop" | "afteragent" | "after_agent" | "taskcomplete" | "task_complete" => {
            Some(SessionState::Completed)
        }
        "sessionend" | "session_end" => Some(SessionState::Disconnected),
        _ => None,
    }
}

fn is_question_payload(payload: &Value) -> bool {
    let tool_name = payload
        .get("tool_name")
        .or_else(|| payload.get("tool"))
        .or_else(|| payload.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if tool_name.eq_ignore_ascii_case("AskUserQuestion") {
        return true;
    }
    extract_questions_value(payload)
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty())
}

fn extract_questions_value(payload: &Value) -> Option<&Value> {
    payload
        .get("questions")
        .or_else(|| payload.get("tool_input").and_then(|v| v.get("questions")))
        .or_else(|| payload.get("input").and_then(|v| v.get("questions")))
}

fn build_question_request(
    agent_id: AgentId,
    session_id: Option<String>,
    payload: &Value,
    created_at: chrono::DateTime<Utc>,
) -> QuestionRequest {
    let request_id = payload
        .get("request_id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let questions = extract_questions_value(payload)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let question = item
                        .get("question")
                        .or_else(|| item.get("prompt"))
                        .and_then(Value::as_str)?
                        .to_string();
                    let header = item
                        .get("header")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned);
                    let multi_select = item
                        .get("multiSelect")
                        .or_else(|| item.get("multi_select"))
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let options = item
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|opts| {
                            opts.iter()
                                .filter_map(|opt| {
                                    if let Some(label) = opt.as_str() {
                                        return Some(QuestionOption {
                                            label: label.to_string(),
                                            description: None,
                                        });
                                    }
                                    let label = opt.get("label").and_then(Value::as_str)?;
                                    let description = opt
                                        .get("description")
                                        .and_then(Value::as_str)
                                        .map(ToOwned::to_owned);
                                    Some(QuestionOption {
                                        label: label.to_string(),
                                        description,
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    Some(QuestionItem {
                        question,
                        header,
                        options,
                        multi_select,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    QuestionRequest {
        request_id,
        agent_id,
        session_id,
        questions,
        raw_payload: payload.clone(),
        created_at,
    }
}

fn build_approval_request(
    agent_id: AgentId,
    session_id: Option<String>,
    payload: &Value,
    created_at: chrono::DateTime<Utc>,
) -> ApprovalRequest {
    let request_id = payload
        .get("request_id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let tool_name = payload
        .get("tool_name")
        .or_else(|| payload.get("tool"))
        .or_else(|| payload.get("name"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("unknown_tool")
        .to_string();

    let raw_args = payload
        .get("tool_input")
        .or_else(|| payload.get("input"))
        .or_else(|| payload.get("arguments"))
        .cloned()
        .unwrap_or_else(|| payload.clone());

    let summary = extract_tool_summary(&raw_args);
    let always_allow_rule = payload
        .get("permission_suggestions")
        .or_else(|| payload.get("always_allow_rule"))
        .cloned()
        .filter(|v| !v.is_null());

    let supports_always_allow =
        always_allow_rule.is_some() || matches!(agent_id, AgentId::ClaudeCode | AgentId::OpenCode);

    ApprovalRequest {
        request_id,
        agent_id,
        session_id,
        tool_category: classify_tool_category(&tool_name),
        tool_name,
        summary,
        raw_args,
        always_allow_rule,
        supports_always_allow,
        created_at,
    }
}

fn classify_tool_category(tool_name: &str) -> ToolCategory {
    let lower = tool_name.to_ascii_lowercase();
    if lower.starts_with("mcp__") || lower.contains("mcp") {
        ToolCategory::Mcp
    } else if matches!(
        lower.as_str(),
        "bash" | "shell" | "run_command" | "exec_command" | "terminal"
    ) || lower.contains("shell")
        || lower.contains("command")
    {
        ToolCategory::Shell
    } else if matches!(lower.as_str(), "read" | "read_file" | "view_file") {
        ToolCategory::FileRead
    } else if matches!(
        lower.as_str(),
        "edit" | "multiedit" | "notebookedit" | "edit_file" | "apply_patch"
    ) {
        ToolCategory::FileEdit
    } else if matches!(lower.as_str(), "write" | "write_file" | "create_file") {
        ToolCategory::FileWrite
    } else if matches!(
        lower.as_str(),
        "grep" | "glob" | "search" | "find_by_name" | "ripgrep"
    ) {
        ToolCategory::Search
    } else if matches!(lower.as_str(), "webfetch" | "websearch" | "fetch_url") {
        ToolCategory::Web
    } else if matches!(lower.as_str(), "task" | "agent" | "subagent") {
        ToolCategory::Subagent
    } else {
        ToolCategory::Other
    }
}

fn extract_tool_summary(args: &Value) -> Option<String> {
    for key in [
        "command",
        "cmd",
        "file_path",
        "path",
        "url",
        "pattern",
        "query",
        "description",
    ] {
        if let Some(text) = args.get(key).and_then(Value::as_str) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(truncate_summary(trimmed, 240));
            }
        }
    }
    None
}

fn truncate_summary(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

/// Formats an [`ApprovalDecision`] into the native hook response JSON expected by the agent.
pub fn format_approval_response(
    request: &ApprovalRequest,
    raw_payload: &Value,
    decision: &ApprovalDecision,
) -> Value {
    match &request.agent_id {
        AgentId::ClaudeCode => format_claude_approval(request, raw_payload, decision),
        AgentId::Codex => format_codex_approval(decision),
        AgentId::GeminiCli => format_gemini_approval(decision),
        AgentId::OpenCode => format_opencode_approval(decision),
        _ => format_generic_approval(decision),
    }
}

fn format_claude_approval(
    request: &ApprovalRequest,
    raw_payload: &Value,
    decision: &ApprovalDecision,
) -> Value {
    let hook_event_name = extract_event_name(raw_payload, "PermissionRequest");
    let decision_obj = match decision {
        ApprovalDecision::Allow => json!({ "behavior": "allow" }),
        ApprovalDecision::AlwaysAllow => {
            let updated_permissions = match &request.always_allow_rule {
                Some(Value::Array(arr)) => Value::Array(arr.clone()),
                Some(rule) => json!([rule]),
                None => json!([
                    {
                        "type": "addRules",
                        "behavior": "allow",
                        "rules": [{ "toolName": request.tool_name }]
                    }
                ]),
            };
            json!({
                "behavior": "allow",
                "updatedPermissions": updated_permissions
            })
        }
        ApprovalDecision::Deny { reason } => json!({
            "behavior": "deny",
            "message": reason.as_deref().unwrap_or("denied_by_user")
        }),
        ApprovalDecision::DismissToTerminal => json!({}),
    };

    json!({
        "hookSpecificOutput": {
            "hookEventName": hook_event_name,
            "decision": decision_obj
        }
    })
}

fn format_codex_approval(decision: &ApprovalDecision) -> Value {
    match decision {
        ApprovalDecision::Allow | ApprovalDecision::AlwaysAllow => json!({
            "decision": {
                "behavior": "allow"
            }
        }),
        ApprovalDecision::Deny { reason } => {
            let mut inner = Map::new();
            inner.insert("behavior".to_string(), Value::String("deny".to_string()));
            if let Some(reason_text) = reason {
                inner.insert("reason".to_string(), Value::String(reason_text.clone()));
            }
            json!({ "decision": Value::Object(inner) })
        }
        ApprovalDecision::DismissToTerminal => json!({}),
    }
}

fn format_gemini_approval(decision: &ApprovalDecision) -> Value {
    match decision {
        ApprovalDecision::Allow | ApprovalDecision::AlwaysAllow => json!({
            "decision": "allow"
        }),
        ApprovalDecision::Deny { reason } => {
            let mut obj = Map::new();
            obj.insert("decision".to_string(), Value::String("deny".to_string()));
            if let Some(reason_text) = reason {
                obj.insert("reason".to_string(), Value::String(reason_text.clone()));
            }
            Value::Object(obj)
        }
        ApprovalDecision::DismissToTerminal => json!({}),
    }
}

fn format_opencode_approval(decision: &ApprovalDecision) -> Value {
    match decision {
        ApprovalDecision::Allow => json!({
            "decision": "allow",
            "reply": "once"
        }),
        ApprovalDecision::AlwaysAllow => json!({
            "decision": "allow",
            "reply": "always"
        }),
        ApprovalDecision::Deny { reason } => {
            let mut obj = Map::new();
            obj.insert("decision".to_string(), Value::String("deny".to_string()));
            obj.insert("reply".to_string(), Value::String("reject".to_string()));
            if let Some(reason_text) = reason {
                obj.insert("reason".to_string(), Value::String(reason_text.clone()));
            }
            Value::Object(obj)
        }
        ApprovalDecision::DismissToTerminal => json!({}),
    }
}

fn format_generic_approval(decision: &ApprovalDecision) -> Value {
    match decision {
        ApprovalDecision::Allow => json!({
            "decision": "allow",
            "always": false
        }),
        ApprovalDecision::AlwaysAllow => json!({
            "decision": "allow",
            "always": true
        }),
        ApprovalDecision::Deny { reason } => {
            let mut obj = Map::new();
            obj.insert("decision".to_string(), Value::String("deny".to_string()));
            if let Some(reason_text) = reason {
                obj.insert("reason".to_string(), Value::String(reason_text.clone()));
            }
            Value::Object(obj)
        }
        ApprovalDecision::DismissToTerminal => json!({}),
    }
}

/// Formats a [`QuestionAnswer`] into the native hook response JSON expected by the agent.
pub fn format_question_response(
    agent_id: &AgentId,
    raw_payload: &Value,
    answer: &QuestionAnswer,
) -> Value {
    match agent_id {
        AgentId::ClaudeCode => {
            let hook_event_name = extract_event_name(raw_payload, "PermissionRequest");
            let mut updated_input = raw_payload
                .get("tool_input")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();

            let mut answers_map = Map::new();
            for (q, selected) in &answer.answers {
                answers_map.insert(q.clone(), Value::String(selected.join(", ")));
            }
            updated_input.insert("answers".to_string(), Value::Object(answers_map));

            json!({
                "hookSpecificOutput": {
                    "hookEventName": hook_event_name,
                    "decision": {
                        "behavior": "allow",
                        "updatedInput": Value::Object(updated_input)
                    }
                }
            })
        }
        _ => json!({
            "request_id": answer.request_id,
            "answers": answer.answers
        }),
    }
}
