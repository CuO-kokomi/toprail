//! Complete Tauri v2 IPC command surface matching `apps/desktop/src/lib/tauriBridge.ts` 1:1.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use tauri::{AppHandle, Emitter, State};
use toprail_core::{
    runtime_file_path, ActiveRect, AgentDescriptor, AgentId, AppSettings, ApprovalDecision,
    ClipboardState, CostSummary, FocusTimerState, GitStatusSnapshot, InstallReport, ListeningPort,
    QuestionAnswer, QuickLaunchSlot, QuickLaunchTarget, ResumeOptions, SessionFleetState,
    SessionHistoryEntry, SessionSearchQuery, SystemStatsSnapshot, TranslationEngineKind,
    TranslationRequest, TranslationResult,
};
use toprail_platform::keyring;
use toprail_platform::launcher::{launch_target, validate_launch_url};
use toprail_platform::terminal::{focus_session_terminal, spawn_resume_in_terminal, TerminalApp};
use toprail_platform::WindowingCapability;
use toprail_widgets::{HttpTranslateEngine, LocalAgentCliEngine, LocalCliKind, PortMonitorService};

use crate::runtime::{
    emit_fleet_snapshot, open_or_toggle_overlay, refresh_history_and_cost,
    trigger_claude_cli_usage_if_needed, EVENT_SETTINGS_UPDATED,
};
use crate::state::{
    resolve_hook_binary_path, save_quick_launch_to_disk, save_settings_to_disk, AppState,
    DockerContainerAction, DoctorCheckItem, DoctorCheckStatus, DoctorReport, FocusTimerCommand,
    OverlayTab,
};

// ============================================================================
// Settings & Windowing
// ============================================================================

#[tauri::command]
pub fn get_app_settings(state: State<'_, Arc<AppState>>) -> Result<AppSettings, String> {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "settings_lock_poisoned".to_string())
}

#[tauri::command]
pub fn update_app_settings(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    {
        let mut guard = state
            .settings
            .lock()
            .map_err(|_| "settings_lock_poisoned".to_string())?;
        *guard = settings.clone();
    }

    if let Ok(mut clip) = state.clipboard.lock() {
        clip.set_enabled(settings.clipboard_opt_in);
    }

    let wm = Arc::clone(&state.window_manager);
    let placement = settings.placement;
    let glass_theme = settings.glass_theme;
    let _ = app.run_on_main_thread(move || {
        if let Err(err) = wm.set_placement(placement) {
            tracing::warn!(error = %err, ?placement, "failed to update HUD placement");
        }
        if let Err(err) = wm.set_glass_theme(glass_theme) {
            tracing::warn!(error = %err, ?glass_theme, "failed to update HUD glass theme");
        }
    });
    save_settings_to_disk(&settings);
    let _ = app.emit(EVENT_SETTINGS_UPDATED, &settings);
    Ok(settings)
}

#[tauri::command]
pub fn get_windowing_capability(state: State<'_, Arc<AppState>>) -> WindowingCapability {
    state.windowing_capability
}

#[tauri::command]
pub fn get_monitor_metrics(
    state: State<'_, Arc<AppState>>,
) -> Option<toprail_platform::windowing::MonitorMetrics> {
    state.window_manager.current_monitor_metrics()
}

#[tauri::command]
pub fn update_active_rect(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    rect: ActiveRect,
) -> Result<(), String> {
    let was_expanded = state.hud_was_expanded.swap(rect.expanded, Ordering::SeqCst);
    if rect.expanded && !was_expanded {
        trigger_claude_cli_usage_if_needed(&app, state.inner(), false);
    }
    let wm = Arc::clone(&state.window_manager);
    app.run_on_main_thread(move || {
        if let Err(err) = wm.update_active_rect(rect) {
            tracing::debug!(error = %err, "failed to update HUD active rect on main thread");
        }
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn toggle_overlay_window(
    app: AppHandle,
    visible: bool,
    tab: Option<OverlayTab>,
) -> Result<(), String> {
    open_or_toggle_overlay(&app, visible, tab)
}

// ============================================================================
// Multi-Agent Fleet, Approvals, Questions & Cost
// ============================================================================

#[tauri::command]
pub fn get_agent_descriptors(state: State<'_, Arc<AppState>>) -> Vec<AgentDescriptor> {
    state.adapters.descriptors()
}

#[tauri::command]
pub fn get_fleet_state(state: State<'_, Arc<AppState>>) -> SessionFleetState {
    state.fleet_snapshot()
}

#[tauri::command]
pub fn get_cost_summary(state: State<'_, Arc<AppState>>) -> Result<CostSummary, String> {
    state
        .cost_summary
        .lock()
        .map(|c| c.clone())
        .map_err(|_| "cost_lock_poisoned".to_string())
}

#[tauri::command]
pub async fn refresh_usage_telemetry(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    agent_id: Option<AgentId>,
) -> Result<CostSummary, String> {
    if agent_id.is_none() || agent_id == Some(AgentId::ClaudeCode) {
        trigger_claude_cli_usage_if_needed(&app, state.inner(), true);
    }
    Ok(refresh_history_and_cost(Some(&app), &state, true).await)
}

#[tauri::command]
pub fn resolve_approval(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    request_id: String,
    decision: ApprovalDecision,
) -> Result<bool, String> {
    let resolved = state
        .pending_broker()
        .map(|broker| broker.respond_approval(&request_id, decision))
        .unwrap_or(false);
    if resolved {
        emit_fleet_snapshot(&app, &state);
    }
    Ok(resolved)
}

#[tauri::command]
pub fn answer_question(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    answer: QuestionAnswer,
) -> Result<bool, String> {
    let resolved = state
        .pending_broker()
        .map(|broker| broker.answer_question(answer))
        .unwrap_or(false);
    if resolved {
        emit_fleet_snapshot(&app, &state);
    }
    Ok(resolved)
}

#[tauri::command]
pub fn defer_question_to_terminal(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    request_id: String,
    session_id: Option<String>,
) -> Result<bool, String> {
    let deferred = state
        .pending_broker()
        .map(|broker| broker.defer_to_terminal(&request_id))
        .unwrap_or(false);

    if let Some(sid) = session_id {
        let _ = focus_session_by_id(&state, &sid);
    }

    if deferred {
        emit_fleet_snapshot(&app, &state);
    }
    Ok(deferred)
}

#[tauri::command]
pub fn focus_session(state: State<'_, Arc<AppState>>, session_id: String) -> Result<bool, String> {
    Ok(focus_session_by_id(&state, &session_id))
}

fn focus_session_by_id(state: &AppState, session_id: &str) -> bool {
    let snap = state.fleet_snapshot();
    if let Some(session) = snap.sessions.iter().find(|s| s.id == session_id) {
        return focus_session_terminal(session.pid, session.cwd.as_deref()).is_ok();
    }
    false
}

#[tauri::command]
pub fn search_sessions(
    state: State<'_, Arc<AppState>>,
    query: SessionSearchQuery,
) -> Result<Vec<SessionHistoryEntry>, String> {
    let index = state
        .session_index
        .lock()
        .map_err(|_| "session_index_lock_poisoned".to_string())?;
    index.search(&query).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resume_session(state: State<'_, Arc<AppState>>, entry_id: String) -> Result<bool, String> {
    let entry = {
        let index = state
            .session_index
            .lock()
            .map_err(|_| "session_index_lock_poisoned".to_string())?;
        let all = index
            .search(&SessionSearchQuery {
                text: None,
                agent_id: None,
                project_name: None,
                limit: 500,
                offset: 0,
            })
            .map_err(|e| e.to_string())?;
        all.into_iter().find(|e| e.id == entry_id)
    };

    let Some(entry) = entry else {
        return Ok(false);
    };

    let preferred_terminal = state
        .settings
        .lock()
        .ok()
        .and_then(|s| s.preferred_terminal.clone());

    let opts = ResumeOptions {
        preferred_terminal: preferred_terminal.clone(),
        extra_args: Vec::new(),
    };
    let Some(spec) = state.adapters.build_resume_command(&entry, &opts) else {
        return Ok(false);
    };

    let term = preferred_terminal.as_deref().map(TerminalApp::from_name);
    spawn_resume_in_terminal(term.as_ref(), &spec)
        .map(|()| true)
        .map_err(|e| e.to_string())
}

// ============================================================================
// Widgets: Git, System Stats, Ports, Docker, Focus Timer
// ============================================================================

#[tauri::command]
pub async fn get_git_status(
    state: State<'_, Arc<AppState>>,
    cwd: Option<String>,
) -> Result<GitStatusSnapshot, String> {
    let snap = state.fleet_snapshot();
    let effective_cwd = cwd.or(snap.active_cwd);
    let session_id = snap.dominant_session_id;
    let git_service = {
        let guard = state
            .git
            .lock()
            .map_err(|_| "git_lock_poisoned".to_string())?;
        let mut copy = toprail_widgets::GitWidgetService::new();
        copy.pin_directory(guard.pinned_directory().map(str::to_string));
        copy
    };

    git_service
        .inspect_synced(
            effective_cwd.as_deref().map(Path::new),
            session_id.as_deref(),
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn toggle_git_pin(
    state: State<'_, Arc<AppState>>,
    pinned: bool,
    repo_root: Option<String>,
) -> Result<GitStatusSnapshot, String> {
    let target_pin = if pinned { repo_root } else { None };
    {
        let mut guard = state
            .git
            .lock()
            .map_err(|_| "git_lock_poisoned".to_string())?;
        guard.pin_directory(target_pin);
    }
    get_git_status(state, None).await
}

#[tauri::command]
pub async fn get_system_stats(
    state: State<'_, Arc<AppState>>,
) -> Result<SystemStatsSnapshot, String> {
    let mut svc = state.system_stats.lock().await;
    Ok(svc.sample_async().await)
}

#[tauri::command]
pub async fn get_listening_ports(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<ListeningPort>, String> {
    let svc = state
        .ports
        .lock()
        .map_err(|_| "ports_lock_poisoned".to_string())?
        .clone();
    svc.scan_async().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn kill_port(pid: u32, port: u16) -> Result<bool, String> {
    let _ = port;
    PortMonitorService::kill_listener(pid).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    validate_launch_url(&url).map_err(|e| e.to_string())?;
    launch_target(&QuickLaunchTarget::Url { url }, None).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_docker_snapshot(
    state: State<'_, Arc<AppState>>,
) -> Result<toprail_core::DockerSnapshot, String> {
    state.docker.snapshot().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn control_docker_container(
    state: State<'_, Arc<AppState>>,
    id: String,
    action: DockerContainerAction,
) -> Result<toprail_core::DockerSnapshot, String> {
    match action {
        DockerContainerAction::Start => state
            .docker
            .start_container(&id)
            .await
            .map_err(|e| e.to_string())?,
        DockerContainerAction::Stop => state
            .docker
            .stop_container(&id)
            .await
            .map_err(|e| e.to_string())?,
        DockerContainerAction::Restart => state
            .docker
            .restart_container(&id)
            .await
            .map_err(|e| e.to_string())?,
    }
    state.docker.snapshot().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_focus_timer_state(state: State<'_, Arc<AppState>>) -> Result<FocusTimerState, String> {
    state
        .focus_timer
        .lock()
        .map(|t| t.state().clone())
        .map_err(|_| "timer_lock_poisoned".to_string())
}

#[tauri::command]
pub fn control_focus_timer(
    state: State<'_, Arc<AppState>>,
    command: FocusTimerCommand,
) -> Result<FocusTimerState, String> {
    let mut timer = state
        .focus_timer
        .lock()
        .map_err(|_| "timer_lock_poisoned".to_string())?;
    match command {
        FocusTimerCommand::SetMode { mode } => timer.set_mode(mode),
        FocusTimerCommand::ToggleRunning => timer.toggle(),
        FocusTimerCommand::Reset => timer.reset(),
        FocusTimerCommand::SetCountdownSecs { secs } => timer.set_countdown_duration(secs),
        FocusTimerCommand::AdjustCountdownSecs { delta } => timer.step_seconds(delta),
        FocusTimerCommand::SkipPhase => {
            let _ = timer.skip_phase();
        }
    }
    Ok(timer.state().clone())
}

// ============================================================================
// Widgets: Opt-In Privacy Clipboard, Translator, Quick Launch
// ============================================================================

#[tauri::command]
pub fn get_clipboard_state(state: State<'_, Arc<AppState>>) -> Result<ClipboardState, String> {
    state
        .clipboard
        .lock()
        .map(|c| c.state().clone())
        .map_err(|_| "clipboard_lock_poisoned".to_string())
}

#[tauri::command]
pub fn set_clipboard_paused(
    state: State<'_, Arc<AppState>>,
    paused: bool,
) -> Result<ClipboardState, String> {
    let mut clip = state
        .clipboard
        .lock()
        .map_err(|_| "clipboard_lock_poisoned".to_string())?;
    clip.set_paused(paused);
    Ok(clip.state().clone())
}

#[tauri::command]
pub fn clear_clipboard_history(state: State<'_, Arc<AppState>>) -> Result<ClipboardState, String> {
    let mut clip = state
        .clipboard
        .lock()
        .map_err(|_| "clipboard_lock_poisoned".to_string())?;
    clip.clear_unpinned();
    Ok(clip.state().clone())
}

#[tauri::command]
pub fn toggle_clipboard_pin(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<ClipboardState, String> {
    let mut clip = state
        .clipboard
        .lock()
        .map_err(|_| "clipboard_lock_poisoned".to_string())?;
    let _ = clip.toggle_pin(&id);
    Ok(clip.state().clone())
}

#[tauri::command]
pub async fn get_translation_history(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<TranslationResult>, String> {
    let svc = state.translator.lock().await;
    Ok(svc.history().to_vec())
}

#[tauri::command]
pub async fn translate_text(
    state: State<'_, Arc<AppState>>,
    request: TranslationRequest,
) -> Result<TranslationResult, String> {
    let mut svc = state.translator.lock().await;

    // Register requested engine dynamically using Toprail's own scoped keyring (`dev.toprail.app`).
    match request.engine {
        TranslationEngineKind::LocalAgentCli => {
            let cli_kind = LocalCliKind::from_preset_id(request.preset_id.as_deref())
                .unwrap_or(LocalCliKind::Claude);
            svc.register_engine(Arc::new(LocalAgentCliEngine::new(true, cli_kind)));
        }
        other => {
            let account = format!(
                "translator:{}",
                request.preset_id.as_deref().unwrap_or(match other {
                    TranslationEngineKind::OpenAiCompatible => "openai",
                    TranslationEngineKind::AnthropicApi => "anthropic",
                    TranslationEngineKind::GeminiApi => "gemini",
                    TranslationEngineKind::OllamaLocal => "ollama",
                    TranslationEngineKind::DeepL => "deepl",
                    TranslationEngineKind::LibreTranslate => "libretranslate",
                    TranslationEngineKind::LocalAgentCli => "cli",
                })
            );
            let api_key = keyring::get_secret(&account).ok().flatten();
            let engine = HttpTranslateEngine::new(
                other,
                api_key,
                request.base_url.clone(),
                request.model.clone(),
            )
            .map_err(|e| e.to_string())?;
            svc.register_engine(Arc::new(engine));
        }
    }

    svc.translate(&request).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_translator_api_key(preset_id: String, api_key: String) -> Result<bool, String> {
    let account = format!("translator:{preset_id}");
    keyring::set_secret(&account, &api_key)
        .map(|()| true)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn has_translator_api_key(preset_id: String) -> Result<bool, String> {
    let account = format!("translator:{preset_id}");
    keyring::has_secret(&account).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_quick_launch_slots(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<QuickLaunchSlot>, String> {
    state
        .quick_launch
        .lock()
        .map(|ql| ql.slots().to_vec())
        .map_err(|_| "quick_launch_lock_poisoned".to_string())
}

#[tauri::command]
pub fn save_quick_launch_slots(
    state: State<'_, Arc<AppState>>,
    slots: Vec<QuickLaunchSlot>,
) -> Result<Vec<QuickLaunchSlot>, String> {
    let mut ql = state
        .quick_launch
        .lock()
        .map_err(|_| "quick_launch_lock_poisoned".to_string())?;
    ql.replace_slots(slots).map_err(|e| e.to_string())?;
    let saved = ql.slots().to_vec();
    save_quick_launch_to_disk(&saved);
    Ok(saved)
}

#[tauri::command]
pub fn launch_quick_slot(
    state: State<'_, Arc<AppState>>,
    slot: QuickLaunchSlot,
    active_cwd: Option<String>,
) -> Result<bool, String> {
    let effective_cwd = active_cwd.or_else(|| state.fleet_snapshot().active_cwd);
    launch_target(&slot.target, effective_cwd.as_deref())
        .map(|()| true)
        .map_err(|e| e.to_string())
}

// ============================================================================
// Hook Installer & Doctor Diagnostics
// ============================================================================

#[tauri::command]
pub fn get_doctor_report(state: State<'_, Arc<AppState>>) -> DoctorReport {
    let t0 = Instant::now();
    let mut checks = Vec::new();

    let server_port = state.current_server_port();
    let runtime_path = runtime_file_path();
    let hook_bin = resolve_hook_binary_path();
    let hook_bin_str = hook_bin.to_string_lossy().into_owned();

    checks.push(DoctorCheckItem {
        id: "loopback_server".into(),
        status: if server_port.is_some() {
            DoctorCheckStatus::Pass
        } else {
            DoctorCheckStatus::Fail
        },
        detail_value: server_port.map(|p| format!("127.0.0.1:{p}")),
        latency_ms: Some(t0.elapsed().as_millis() as u64),
    });

    checks.push(DoctorCheckItem {
        id: "runtime_auth_file".into(),
        status: if runtime_path.exists() {
            DoctorCheckStatus::Pass
        } else {
            DoctorCheckStatus::Warn
        },
        detail_value: Some(runtime_path.to_string_lossy().into_owned()),
        latency_ms: None,
    });

    checks.push(DoctorCheckItem {
        id: "hook_binary".into(),
        status: if hook_bin.is_file() {
            DoctorCheckStatus::Pass
        } else {
            DoctorCheckStatus::Warn
        },
        detail_value: Some(hook_bin_str.clone()),
        latency_ms: None,
    });

    let fts_count = state
        .session_index
        .lock()
        .ok()
        .and_then(|idx| idx.total_count().ok())
        .unwrap_or(0);
    checks.push(DoctorCheckItem {
        id: "fts5_session_index".into(),
        status: DoctorCheckStatus::Pass,
        detail_value: Some(fts_count.to_string()),
        latency_ms: None,
    });

    let installed_agents = state.adapters.detect_installed().len();
    checks.push(DoctorCheckItem {
        id: "detected_agents".into(),
        status: if installed_agents > 0 {
            DoctorCheckStatus::Pass
        } else {
            DoctorCheckStatus::Warn
        },
        detail_value: Some(format!("{installed_agents}/5")),
        latency_ms: None,
    });

    DoctorReport {
        checks,
        server_port,
        hook_binary_path: Some(hook_bin_str),
        checked_at: Utc::now(),
    }
}

#[tauri::command]
pub async fn preview_agent_hook(
    state: State<'_, Arc<AppState>>,
    agent_id: AgentId,
) -> Result<InstallReport, String> {
    let ctx = state.hook_install_context(true);
    let adapter = state
        .adapters
        .get(&agent_id)
        .ok_or_else(|| format!("unknown_agent:{agent_id}"))?;
    adapter
        .preview_install(&ctx)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_agent_hook(
    state: State<'_, Arc<AppState>>,
    agent_id: AgentId,
) -> Result<InstallReport, String> {
    let ctx = state.hook_install_context(false);
    state
        .adapters
        .install_for(&agent_id, &ctx)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn uninstall_agent_hook(
    state: State<'_, Arc<AppState>>,
    agent_id: AgentId,
) -> Result<InstallReport, String> {
    let ctx = state.hook_install_context(false);
    state
        .adapters
        .uninstall_for(&agent_id, &ctx)
        .await
        .map_err(|e| e.to_string())
}
