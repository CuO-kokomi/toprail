use tauri::{Manager, State};
use toprail_core::{
    ActiveRect, AgentDescriptor, AppSettings, ApprovalDecision, ClipboardState, CostSummary,
    FocusTimerState, QuestionAnswer, SessionFleetState, SessionHistoryEntry, SessionSearchQuery,
};
use toprail_platform::WindowingCapability;

use crate::AppState;

#[tauri::command]
pub fn get_app_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state
        .settings
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "settings_lock_poisoned".to_string())
}

#[tauri::command]
pub fn update_app_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let mut guard = state
        .settings
        .lock()
        .map_err(|_| "settings_lock_poisoned".to_string())?;
    *guard = settings.clone();
    if let Ok(mut clip) = state.clipboard.lock() {
        clip.set_enabled(settings.clipboard_opt_in);
    }
    Ok(settings)
}

#[tauri::command]
pub fn get_agent_descriptors(state: State<'_, AppState>) -> Vec<AgentDescriptor> {
    state.adapters.descriptors()
}

#[tauri::command]
pub fn get_fleet_state(state: State<'_, AppState>) -> Result<SessionFleetState, String> {
    state
        .fleet
        .lock()
        .map(|f| f.clone())
        .map_err(|_| "fleet_lock_poisoned".to_string())
}

#[tauri::command]
pub fn get_cost_summary(state: State<'_, AppState>) -> Result<CostSummary, String> {
    state
        .cost_summary
        .lock()
        .map(|c| c.clone())
        .map_err(|_| "cost_lock_poisoned".to_string())
}

#[tauri::command]
pub fn get_windowing_capability(state: State<'_, AppState>) -> WindowingCapability {
    state.windowing_capability
}

#[tauri::command]
pub fn update_active_rect(state: State<'_, AppState>, rect: ActiveRect) -> Result<(), String> {
    let mut guard = state
        .interactive_region
        .lock()
        .map_err(|_| "region_lock_poisoned".to_string())?;
    guard.rect = rect;
    Ok(())
}

#[tauri::command]
pub fn resolve_approval(request_id: String, decision: ApprovalDecision) -> Result<bool, String> {
    let _ = (request_id, decision);
    // Stage 2B wires `PendingBroker::resolve_approval`.
    Ok(false)
}

#[tauri::command]
pub fn answer_question(answer: QuestionAnswer) -> Result<bool, String> {
    let _ = answer;
    // Stage 2B wires `PendingBroker::resolve_question`.
    Ok(false)
}

#[tauri::command]
pub fn search_sessions(query: SessionSearchQuery) -> Result<Vec<SessionHistoryEntry>, String> {
    let _ = query;
    // Stage 2B wires persistent SQLite FTS5 `SessionIndex::search`.
    Ok(Vec::new())
}

#[tauri::command]
pub fn get_focus_timer_state(state: State<'_, AppState>) -> Result<FocusTimerState, String> {
    state
        .focus_timer
        .lock()
        .map(|t| t.state().clone())
        .map_err(|_| "timer_lock_poisoned".to_string())
}

#[tauri::command]
pub fn get_clipboard_state(state: State<'_, AppState>) -> Result<ClipboardState, String> {
    state
        .clipboard
        .lock()
        .map(|c| c.state().clone())
        .map_err(|_| "clipboard_lock_poisoned".to_string())
}

#[tauri::command]
pub fn toggle_overlay_window(app: tauri::AppHandle, visible: bool) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("overlay") {
        if visible {
            win.show().map_err(|e| e.to_string())?;
            win.set_focus().map_err(|e| e.to_string())?;
        } else {
            win.hide().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
