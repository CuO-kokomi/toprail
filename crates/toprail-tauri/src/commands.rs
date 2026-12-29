//! Complete Tauri v2 IPC command surface matching `apps/desktop/src/lib/tauriBridge.ts` 1:1.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use serde::Deserialize;
use tauri::menu::{
    CheckMenuItemBuilder, MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder,
};
use tauri::{AppHandle, Emitter, Manager, State};
use toprail_adapters::speed::{SpeedRange, SpeedReport};
use toprail_core::{
    runtime_file_path, ActiveRect, AgentDescriptor, AgentId, AppSettings, ApprovalDecision,
    ClipboardState, CollapsedGlassStyle, CostSummary, FocusTimerState, GitStatusSnapshot,
    GlassTheme, InstallReport, ListeningPort, OllamaModelInfo, PlacementMode, QuestionAnswer,
    QuickLaunchSlot, QuickLaunchTarget, ResumeOptions, SessionFleetState, SessionHistoryEntry,
    SessionSearchQuery, SystemStatsSnapshot, TranslationEngineKind, TranslationRequest,
    TranslationResult,
};
use toprail_platform::clipboard_guard;
use toprail_platform::keyring;
use toprail_platform::launcher::{launch_target, validate_launch_url};
use toprail_platform::terminal::{focus_session_terminal, spawn_resume_in_terminal, TerminalApp};
use toprail_platform::WindowingCapability;
use toprail_widgets::{
    fetch_ollama_models, HttpTranslateEngine, LocalAgentCliEngine, LocalCliKind, PortMonitorService,
};

use crate::runtime::{
    emit_fleet_snapshot, open_or_toggle_overlay, open_or_toggle_overlay_with_payload,
    quit_app_cleanly, refresh_history_and_cost, refresh_system_tray_menu, snapshot_clipboard_once,
    sync_global_shortcuts, trigger_agy_cli_usage_if_needed, trigger_claude_cli_usage_if_needed,
    EVENT_CLIPBOARD_UPDATED, EVENT_HUD_MENU_CLOSED, EVENT_SETTINGS_UPDATED,
};
use crate::state::{
    resolve_hook_binary_path, save_quick_launch_to_disk, save_settings_to_disk, AppState,
    DockerContainerAction, DoctorCheckItem, DoctorCheckStatus, DoctorReport, FocusTimerCommand,
    OpenOverlayTabPayload, OverlayTab, UsageFocus,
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
    mut settings: AppSettings,
) -> Result<AppSettings, String> {
    settings.global_shortcuts_opt_in = settings.global_shortcuts_enabled;
    let (prev_clipboard_opt_in, prev_launch_at_login, locale_changed, shortcuts_changed) = {
        let mut guard = state
            .settings
            .lock()
            .map_err(|_| "settings_lock_poisoned".to_string())?;
        let prev_clip = guard.clipboard_opt_in;
        let prev_autostart = guard.launch_at_login;
        let loc_changed = guard.locale != settings.locale;
        let sc_changed = guard.global_shortcuts_enabled != settings.global_shortcuts_enabled
            || guard.translator_shortcut != settings.translator_shortcut
            || guard.selection_translate_shortcut != settings.selection_translate_shortcut
            || guard.screenshot_translate_shortcut != settings.screenshot_translate_shortcut
            || guard.palette_shortcut != settings.palette_shortcut;
        *guard = settings.clone();
        (prev_clip, prev_autostart, loc_changed, sc_changed)
    };

    if settings.launch_at_login != prev_launch_at_login {
        use tauri_plugin_autostart::ManagerExt;
        let autolaunch = app.autolaunch();
        let res = if settings.launch_at_login {
            autolaunch.enable()
        } else {
            autolaunch.disable()
        };
        if let Err(err) = res {
            tracing::warn!(
                error = %err,
                enabled = settings.launch_at_login,
                "failed to update launch_at_login via tauri-plugin-autostart"
            );
        }
    }

    if let Ok(mut clip) = state.clipboard.lock() {
        clip.set_enabled(settings.clipboard_opt_in);
    }

    if settings.clipboard_opt_in && !prev_clipboard_opt_in {
        // Offload initial clipboard snapshot so Win32 OpenClipboard retries never block the UI thread.
        let app_clip = app.clone();
        let state_clip = Arc::clone(state.inner());
        tauri::async_runtime::spawn_blocking(move || {
            let _ = snapshot_clipboard_once(&app_clip, &state_clip);
        });
    }
    if settings.clipboard_opt_in != prev_clipboard_opt_in {
        if let Ok(clip) = state.clipboard.lock() {
            let _ = app.emit(EVENT_CLIPBOARD_UPDATED, clip.state());
        }
    }

    if shortcuts_changed {
        sync_global_shortcuts(&app, &state);
    }

    if locale_changed {
        refresh_system_tray_menu(&app, &settings.locale);
    }

    let wm = Arc::clone(&state.window_manager);
    let placement = settings.placement;
    let glass_theme = settings.glass_theme;
    let floating_offset = match (settings.floating_offset_x, settings.floating_offset_y) {
        (Some(x), Some(y)) => Some((x, y)),
        (Some(x), None) => Some((x, 0.0)),
        (None, Some(y)) => Some((0.0, y)),
        (None, None) => None,
    };
    let _ = app.run_on_main_thread(move || {
        if let Err(err) = wm.set_floating_offset(floating_offset) {
            tracing::warn!(error = %err, ?floating_offset, "failed to update HUD floating offset");
        }
        if let Err(err) = wm.set_placement(placement) {
            tracing::warn!(error = %err, ?placement, "failed to update HUD placement");
        }
        if let Err(err) = wm.set_glass_theme(glass_theme) {
            tracing::warn!(error = %err, ?glass_theme, "failed to update HUD glass theme");
        }
    });
    let settings_for_disk = settings.clone();
    tauri::async_runtime::spawn_blocking(move || {
        save_settings_to_disk(&settings_for_disk);
    });
    let _ = app.emit(EVENT_SETTINGS_UPDATED, &settings);
    Ok(settings)
}

#[tauri::command]
pub fn get_windowing_capability(state: State<'_, Arc<AppState>>) -> WindowingCapability {
    state.window_manager.capability()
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
        trigger_agy_cli_usage_if_needed(&app, state.inner(), false);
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
pub fn set_hud_floating_offset(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    offset_x: Option<f64>,
    offset_y: Option<f64>,
    persist: bool,
) -> Result<(), String> {
    let offset = match (offset_x, offset_y) {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Some((x, y)),
        (Some(x), None) if x.is_finite() => Some((x, 0.0)),
        (None, Some(y)) if y.is_finite() => Some((0.0, y)),
        _ => None,
    };

    let wm = Arc::clone(&state.window_manager);
    app.run_on_main_thread(move || {
        if let Err(err) = wm.set_floating_offset(offset) {
            tracing::debug!(error = %err, ?offset, "failed to set HUD floating offset");
        }
    })
    .map_err(|e| e.to_string())?;

    if persist {
        let updated = {
            let mut guard = state
                .settings
                .lock()
                .map_err(|_| "settings_lock_poisoned".to_string())?;
            guard.floating_offset_x = offset.map(|(x, _)| x);
            guard.floating_offset_y = offset.map(|(_, y)| y);
            guard.clone()
        };
        let settings_for_disk = updated.clone();
        tauri::async_runtime::spawn_blocking(move || {
            save_settings_to_disk(&settings_for_disk);
        });
        let _ = app.emit(EVENT_SETTINGS_UPDATED, &updated);
    }
    Ok(())
}

#[tauri::command]
pub fn toggle_overlay_window(
    app: AppHandle,
    visible: bool,
    tab: Option<OverlayTab>,
    draft_text: Option<String>,
    auto_run: Option<bool>,
    focus_input: Option<bool>,
    quota_focus: Option<UsageFocus>,
) -> Result<(), String> {
    if draft_text.is_some() || auto_run.is_some() || focus_input.is_some() || quota_focus.is_some()
    {
        let target_tab = tab.unwrap_or(OverlayTab::Translator);
        open_or_toggle_overlay_with_payload(
            &app,
            visible,
            Some(OpenOverlayTabPayload {
                tab: target_tab,
                quota_focus,
                draft_text,
                auto_run: auto_run.unwrap_or(false),
                focus_input: focus_input.unwrap_or(target_tab == OverlayTab::Translator),
            }),
        )
    } else {
        open_or_toggle_overlay(&app, visible, tab)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ContextMenuLocaleOption {
    pub code: String,
    pub label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ContextMenuLabels {
    pub sessions: String,
    pub cost: String,
    pub translator: String,
    pub doctor: String,
    pub settings: String,
    pub glass_theme_menu: String,
    pub collapsed_glass_menu: String,
    pub collapsed_glass_auto: String,
    pub placement_flush_top: String,
    pub placement_floating_top: String,
    pub glass_obsidian: String,
    pub glass_frosted: String,
    pub glass_ice: String,
    pub glass_light: String,
    pub glass_pure_black: String,
    pub glass_clear: String,
    pub flush_corners_rounded: String,
    pub compact_collapsed_pill: String,
    pub reset_floating_position: String,
    pub peek_on_status_change: String,
    pub language: String,
    pub guide: String,
    pub about: String,
    pub quit: String,
    pub locales: Vec<ContextMenuLocaleOption>,
}

/// Pops up a native OS context menu at the exact current mouse cursor position using the
/// frontend's active localized labels (supporting all 10 locales, checkmarks, and Quit Toprail).
#[tauri::command]
pub fn show_hud_context_menu(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    labels: ContextMenuLabels,
) -> Result<(), String> {
    let (
        placement,
        glass_theme,
        collapsed_glass_style,
        flush_corners_rounded,
        compact_collapsed_pill,
        peek_on_status_change,
        current_locale,
    ) = state
        .settings
        .lock()
        .map(|s| {
            (
                s.placement,
                s.glass_theme,
                s.collapsed_glass_style,
                s.flush_collapsed_top_rounded,
                s.compact_collapsed_pill,
                s.peek_on_status_change,
                s.locale.clone(),
            )
        })
        .unwrap_or((
            PlacementMode::FlushTop,
            GlassTheme::Obsidian,
            CollapsedGlassStyle::Auto,
            false,
            false,
            true,
            "en".into(),
        ));

    let app_for_menu = app.clone();
    app.run_on_main_thread(move || {
        let Some(win) = app_for_menu.get_webview_window("hud") else {
            let _ = app_for_menu.emit(EVENT_HUD_MENU_CLOSED, ());
            return;
        };

        let build_result: Result<tauri::menu::Menu<tauri::Wry>, tauri::Error> = (|| {
            // Section 1: Quick Open
            let sessions =
                MenuItemBuilder::with_id("ctx_sessions", &labels.sessions).build(&app_for_menu)?;
            let cost = MenuItemBuilder::with_id("ctx_cost", &labels.cost).build(&app_for_menu)?;
            let translator = MenuItemBuilder::with_id("ctx_translator", &labels.translator)
                .build(&app_for_menu)?;
            let doctor =
                MenuItemBuilder::with_id("ctx_doctor", &labels.doctor).build(&app_for_menu)?;
            let settings =
                MenuItemBuilder::with_id("ctx_settings", &labels.settings).build(&app_for_menu)?;

            // Section 2: Appearance (flat direct 1-level submenus + conditional rounded corners)
            let obsidian =
                CheckMenuItemBuilder::with_id("ctx_glass_obsidian", &labels.glass_obsidian)
                    .checked(glass_theme == GlassTheme::Obsidian)
                    .build(&app_for_menu)?;
            let frosted = CheckMenuItemBuilder::with_id("ctx_glass_frosted", &labels.glass_frosted)
                .checked(glass_theme == GlassTheme::Frosted)
                .build(&app_for_menu)?;
            let ice = CheckMenuItemBuilder::with_id("ctx_glass_ice", &labels.glass_ice)
                .checked(glass_theme == GlassTheme::Ice)
                .build(&app_for_menu)?;
            let light = CheckMenuItemBuilder::with_id("ctx_glass_light", &labels.glass_light)
                .checked(glass_theme == GlassTheme::Light)
                .build(&app_for_menu)?;
            let pure_black =
                CheckMenuItemBuilder::with_id("ctx_glass_pure_black", &labels.glass_pure_black)
                    .checked(glass_theme == GlassTheme::PureBlack)
                    .build(&app_for_menu)?;
            let clear_theme = CheckMenuItemBuilder::with_id("ctx_glass_clear", &labels.glass_clear)
                .checked(glass_theme == GlassTheme::Clear)
                .build(&app_for_menu)?;
            let glass_theme_submenu = SubmenuBuilder::with_id(
                &app_for_menu,
                "ctx_glass_theme_submenu",
                &labels.glass_theme_menu,
            )
            .items(&[&obsidian, &frosted, &ice, &light, &pure_black, &clear_theme])
            .build()?;

            let collapsed_auto = CheckMenuItemBuilder::with_id(
                "ctx_collapsed_glass_auto",
                &labels.collapsed_glass_auto,
            )
            .checked(collapsed_glass_style == CollapsedGlassStyle::Auto)
            .build(&app_for_menu)?;
            let pill_item = |id: &str, label: &str, style| {
                CheckMenuItemBuilder::with_id(id, label)
                    .checked(collapsed_glass_style == style)
                    .build(&app_for_menu)
            };
            let pill_obsidian = pill_item(
                "ctx_collapsed_glass_obsidian",
                &labels.glass_obsidian,
                CollapsedGlassStyle::Obsidian,
            )?;
            let pill_frosted = pill_item(
                "ctx_collapsed_glass_frosted",
                &labels.glass_frosted,
                CollapsedGlassStyle::Frosted,
            )?;
            let pill_ice = pill_item(
                "ctx_collapsed_glass_ice",
                &labels.glass_ice,
                CollapsedGlassStyle::Ice,
            )?;
            let pill_light = pill_item(
                "ctx_collapsed_glass_light",
                &labels.glass_light,
                CollapsedGlassStyle::Light,
            )?;
            let pill_pure_black = pill_item(
                "ctx_collapsed_glass_pure_black",
                &labels.glass_pure_black,
                CollapsedGlassStyle::PureBlack,
            )?;
            let pill_clear = pill_item(
                "ctx_collapsed_glass_clear",
                &labels.glass_clear,
                CollapsedGlassStyle::Clear,
            )?;
            let collapsed_glass_submenu = SubmenuBuilder::with_id(
                &app_for_menu,
                "ctx_collapsed_glass_submenu",
                &labels.collapsed_glass_menu,
            )
            .items(&[
                &collapsed_auto,
                &pill_obsidian,
                &pill_frosted,
                &pill_ice,
                &pill_light,
                &pill_pure_black,
                &pill_clear,
            ])
            .build()?;

            // Section 3: Capsule & Position (flat direct check items)
            let flush =
                CheckMenuItemBuilder::with_id("ctx_placement_flush", &labels.placement_flush_top)
                    .checked(placement == PlacementMode::FlushTop)
                    .build(&app_for_menu)?;
            let floating = CheckMenuItemBuilder::with_id(
                "ctx_placement_floating",
                &labels.placement_floating_top,
            )
            .checked(placement == PlacementMode::FloatingTop)
            .build(&app_for_menu)?;
            let compact_pill = CheckMenuItemBuilder::with_id(
                "ctx_toggle_compact_pill",
                &labels.compact_collapsed_pill,
            )
            .checked(compact_collapsed_pill)
            .build(&app_for_menu)?;
            let peek_item =
                CheckMenuItemBuilder::with_id("ctx_toggle_peek", &labels.peek_on_status_change)
                    .checked(peek_on_status_change)
                    .build(&app_for_menu)?;

            // Section 4: Language, About, Quit
            let mut lang_builder =
                SubmenuBuilder::with_id(&app_for_menu, "ctx_language_submenu", &labels.language);
            for opt in &labels.locales {
                let item =
                    CheckMenuItemBuilder::with_id(format!("ctx_lang:{}", opt.code), &opt.label)
                        .checked(opt.code == current_locale)
                        .build(&app_for_menu)?;
                lang_builder = lang_builder.item(&item);
            }
            let lang_submenu = lang_builder.build()?;

            let guide =
                MenuItemBuilder::with_id("ctx_guide", &labels.guide).build(&app_for_menu)?;
            let about =
                MenuItemBuilder::with_id("ctx_about", &labels.about).build(&app_for_menu)?;
            let quit = MenuItemBuilder::with_id("ctx_quit", &labels.quit).build(&app_for_menu)?;

            let sep1 = PredefinedMenuItem::separator(&app_for_menu)?;
            let sep2 = PredefinedMenuItem::separator(&app_for_menu)?;
            let sep3 = PredefinedMenuItem::separator(&app_for_menu)?;

            let mut menu_builder = MenuBuilder::new(&app_for_menu).items(&[
                &sessions,
                &cost,
                &translator,
                &doctor,
                &settings,
                &sep1,
                &glass_theme_submenu,
                &collapsed_glass_submenu,
            ]);

            if placement == PlacementMode::FlushTop {
                let rounded_corners = CheckMenuItemBuilder::with_id(
                    "ctx_flush_corners_rounded",
                    &labels.flush_corners_rounded,
                )
                .checked(flush_corners_rounded)
                .build(&app_for_menu)?;
                menu_builder = menu_builder.item(&rounded_corners);
            }

            menu_builder =
                menu_builder.items(&[&sep2, &flush, &floating, &compact_pill, &peek_item]);

            if placement == PlacementMode::FloatingTop {
                let reset_pos = MenuItemBuilder::with_id(
                    "ctx_reset_floating_position",
                    &labels.reset_floating_position,
                )
                .build(&app_for_menu)?;
                menu_builder = menu_builder.item(&reset_pos);
            }

            menu_builder
                .items(&[&sep3, &lang_submenu, &guide, &about, &quit])
                .build()
        })();

        match build_result {
            Ok(menu) => {
                if let Err(err) = win.popup_menu(&menu) {
                    tracing::warn!(error = %err, "failed to pop up native HUD context menu");
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "failed to build native HUD context menu");
            }
        }
        // popup_menu blocks until the menu is dismissed; tell the HUD so it can resume its
        // hover/collapse logic with the correct pointer state.
        let _ = app_for_menu.emit(EVENT_HUD_MENU_CLOSED, ());
    })
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_update_status(
    state: State<'_, Arc<AppState>>,
) -> Result<crate::updater::UpdateStatus, String> {
    state
        .update_status
        .lock()
        .map(|s| s.clone())
        .map_err(|_| "update_status_lock_poisoned".to_string())
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<crate::updater::UpdateStatus, String> {
    Ok(crate::updater::check_for_updates(&app, &state).await)
}

#[tauri::command]
pub async fn install_available_update(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<crate::updater::UpdateStatus, String> {
    crate::updater::install_available_update(&app, &state).await
}

#[tauri::command]
pub fn quit_app(app: AppHandle, state: State<'_, Arc<AppState>>) {
    quit_app_cleanly(&app, &state);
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
pub async fn session_rate(
    state: State<'_, Arc<AppState>>,
    agent_id: AgentId,
    session_id: String,
) -> Result<Option<f64>, String> {
    let session = state
        .fleet
        .lock()
        .map_err(|_| "fleet_unavailable")?
        .get_session(&agent_id, &session_id)
        .cloned();
    tokio::task::spawn_blocking(move || {
        session
            .as_ref()
            .and_then(toprail_adapters::speed::session_rate)
    })
    .await
    .map_err(|_| "session_rate_failed".into())
}

#[tauri::command]
pub async fn get_token_speeds(
    state: State<'_, Arc<AppState>>,
    range: SpeedRange,
) -> Result<SpeedReport, String> {
    // Log parsing must not block UI, cost refresh, hooks or the runtime pool.
    // The dedicated lock serializes overlapping scans from both WebViews.
    let state = Arc::clone(state.inner());
    tokio::task::spawn_blocking(move || {
        state
            .speed_cache
            .lock()
            .map_err(|_| "speed_cache_unavailable".to_string())?
            .read(range)
            .map_err(|_| "speed_read_failed".to_string())
    })
    .await
    .map_err(|_| "speed_worker_failed".to_string())?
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
    if agent_id.is_none() || agent_id == Some(AgentId::Antigravity) {
        trigger_agy_cli_usage_if_needed(&app, state.inner(), true);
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
        let _ = focus_session_by_id(&state, &sid, None);
    }

    if deferred {
        emit_fleet_snapshot(&app, &state);
    }
    Ok(deferred)
}

#[tauri::command]
pub fn focus_session(
    state: State<'_, Arc<AppState>>,
    session_id: String,
    agent_id: Option<AgentId>,
) -> Result<bool, String> {
    Ok(focus_session_by_id(&state, &session_id, agent_id.as_ref()))
}

fn focus_session_by_id(state: &AppState, id: &str, agent: Option<&AgentId>) -> bool {
    let snap = state.fleet_snapshot();
    let mut matches = snap
        .sessions
        .iter()
        .filter(|s| s.id == id && agent.map_or(true, |a| a == &s.agent_id));
    let Some(s) = matches.next() else {
        return false;
    };
    if matches.next().is_some() || !s.pid.is_some_and(toprail_core::state_machine::is_pid_alive) {
        return false;
    }
    focus_session_terminal(s.pid, s.cwd.as_deref()).is_ok()
}

#[derive(serde::Serialize)]
pub struct ReviewPage {
    rows: Vec<toprail_core::activity::Review>,
    persistent: bool,
}

#[tauri::command]
pub async fn get_reviews(state: State<'_, Arc<AppState>>) -> Result<ReviewPage, String> {
    let state = Arc::clone(state.inner());
    tokio::task::spawn_blocking(move || {
        let journal = state.journal.lock().map_err(|_| "journal_unavailable")?;
        Ok(ReviewPage {
            rows: journal.reviews().map_err(|_| "reviews_failed")?,
            persistent: journal.persistent(),
        })
    })
    .await
    .map_err(|_| "review_worker_failed".to_string())?
}

#[tauri::command]
pub fn mark_review(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: i64,
    handled: bool,
) -> Result<bool, String> {
    let updated = state
        .journal
        .lock()
        .map_err(|_| "journal_unavailable")?
        .set_handled(id, handled)
        .map_err(|_| "review_update_failed")?;
    if updated {
        let _ = app.emit("toprail://reviews-updated", ());
    }
    Ok(updated)
}

#[tauri::command]
pub fn quota_history(
    state: State<'_, Arc<AppState>>,
    agent_id: AgentId,
    window_id: String,
) -> Result<Vec<toprail_core::activity::QuotaPoint>, String> {
    state
        .journal
        .lock()
        .map_err(|_| "journal_unavailable")?
        .quota(agent_id.as_str(), &window_id)
        .map_err(|_| "quota_history_failed".into())
}

#[tauri::command]
pub async fn indexed_session(
    state: State<'_, Arc<AppState>>,
    agent_id: AgentId,
    entry_id: String,
) -> Result<Option<SessionHistoryEntry>, String> {
    let app = Arc::clone(state.inner());
    tokio::task::spawn_blocking(move || {
        app.session_index
            .lock()
            .map_err(|_| "index_unavailable")?
            .by_id(&entry_id, Some(&agent_id))
            .map_err(|_| "index_lookup_failed".to_string())
    })
    .await
    .map_err(|_| "index_unavailable")?
}

#[tauri::command]
pub async fn search_sessions(
    state: State<'_, Arc<AppState>>,
    query: SessionSearchQuery,
) -> Result<Vec<SessionHistoryEntry>, String> {
    let state_bg = Arc::clone(state.inner());
    tokio::task::spawn_blocking(move || {
        let index = state_bg
            .session_index
            .lock()
            .map_err(|_| "session_index_lock_poisoned".to_string())?;
        index.search(&query).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn resume_session(
    state: State<'_, Arc<AppState>>,
    entry_id: String,
    agent_id: Option<AgentId>,
) -> Result<bool, String> {
    let entry = {
        let index = state
            .session_index
            .lock()
            .map_err(|_| "session_index_lock_poisoned".to_string())?;
        index
            .by_id(&entry_id, agent_id.as_ref())
            .map_err(|e| e.to_string())?
    };
    let Some(entry) = entry.filter(|e| e.resumable) else {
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
pub fn delete_clipboard_entry(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> Result<ClipboardState, String> {
    let mut clip = state
        .clipboard
        .lock()
        .map_err(|_| "clipboard_lock_poisoned".to_string())?;
    let _ = clip.remove(&id);
    Ok(clip.state().clone())
}

#[tauri::command]
pub fn reveal_local_path(path: String) -> Result<(), String> {
    let trimmed = path.trim().trim_matches(|c| c == '"' || c == '\'');
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        dirs::home_dir()
            .map(|h| h.join(rest))
            .unwrap_or_else(|| std::path::PathBuf::from(trimmed))
    } else {
        std::path::PathBuf::from(trimmed)
    };
    if !expanded.exists() {
        return Err("path_not_found".to_string());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(&expanded)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", expanded.display()))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let target = expanded.parent().unwrap_or(&expanded);
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn simulate_test_approval(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<(), String> {
    let Some(broker) = state.pending_broker() else {
        return Err("loopback_server_not_ready".to_string());
    };
    let req_id = format!("test-approval-{}", chrono::Utc::now().timestamp_millis());
    let approval = toprail_core::ApprovalRequest {
        request_id: req_id,
        session_id: Some("toprail-test-session".to_string()),
        agent_id: AgentId::ClaudeCode,
        tool_name: "Bash".to_string(),
        tool_category: toprail_core::ToolCategory::Shell,
        summary: Some("git status && echo \"Toprail approval test\"".to_string()),
        raw_args: serde_json::json!({ "command": "git status && echo \"Toprail approval test\"" }),
        supports_always_allow: true,
        always_allow_rule: Some(serde_json::Value::String("Bash(git status*)".to_string())),
        created_at: Utc::now(),
    };
    let (rx, guard) = broker.enqueue_approval_guarded(approval);
    emit_fleet_snapshot(&app, &state);
    let app_cleanup = app.clone();
    let state_cleanup = Arc::clone(&state);
    tauri::async_runtime::spawn(async move {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(60), rx).await;
        drop(guard);
        emit_fleet_snapshot(&app_cleanup, &state_cleanup);
    });
    Ok(())
}

#[tauri::command]
pub fn read_clipboard_text() -> Result<String, String> {
    clipboard_guard::read_clipboard_text()
        .map(|opt| opt.unwrap_or_default())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn write_clipboard_text(state: State<'_, Arc<AppState>>, text: String) -> Result<bool, String> {
    state.begin_clipboard_self_write(&text);
    match clipboard_guard::write_clipboard_text(&text) {
        Ok(()) => {
            let post_count = clipboard_guard::clipboard_change_count();
            state.finish_clipboard_self_write(text, post_count);
            Ok(true)
        }
        Err(err) => {
            state.clear_clipboard_self_write();
            Err(err.to_string())
        }
    }
}

#[tauri::command]
pub async fn capture_screenshot_ocr(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<String>, String> {
    if state
        .screenshot_ocr_in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(None);
    }

    let result = tokio::task::spawn_blocking(toprail_platform::capture_screen_ocr_text)
        .await
        .map_err(|e| e.to_string());
    state
        .screenshot_ocr_in_flight
        .store(false, Ordering::SeqCst);

    if let Some(win) = app.get_webview_window("overlay") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.set_focus();
        }
    }

    result?.map_err(|e| e.to_string())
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
    mut request: TranslationRequest,
) -> Result<TranslationResult, String> {
    let (ui_locale, saved_preset) = state
        .settings
        .lock()
        .map(|s| (s.locale.clone(), s.translator_preset.clone()))
        .unwrap_or_else(|_| ("en".to_string(), "instant_free".to_string()));

    let fallback_target = if ui_locale.eq_ignore_ascii_case("en") || ui_locale.trim().is_empty() {
        "zh-CN".to_string()
    } else {
        ui_locale
    };

    let mut svc = state.translator.lock().await;
    svc.set_fallback_target_lang(fallback_target);

    // Seamless backward-compat upgrade: if request targets legacy default "openai" with no custom
    // base_url and no saved OpenAI key while saved preset is "instant_free", route to FreeInstant.
    if request.engine == TranslationEngineKind::OpenAiCompatible
        && request
            .preset_id
            .as_deref()
            .unwrap_or("openai")
            .eq_ignore_ascii_case("openai")
        && request
            .base_url
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
        && saved_preset.eq_ignore_ascii_case("instant_free")
        && !keyring::has_secret("translator:openai").unwrap_or(false)
    {
        request.engine = TranslationEngineKind::FreeInstant;
        request.preset_id = Some("instant_free".to_string());
    }

    // Register requested engine dynamically using Toprail's own scoped keyring (`dev.toprail.app`).
    match request.engine {
        TranslationEngineKind::FreeInstant => {
            let engine =
                HttpTranslateEngine::new(TranslationEngineKind::FreeInstant, None, None, None)
                    .map_err(|e| e.to_string())?;
            svc.register_engine(Arc::new(engine));
        }
        TranslationEngineKind::LocalAgentCli => {
            let cli_kind = LocalCliKind::from_preset_id(request.preset_id.as_deref())
                .unwrap_or(LocalCliKind::Claude);
            svc.register_engine(Arc::new(LocalAgentCliEngine::new(true, cli_kind)));
        }
        other => {
            let account = format!(
                "translator:{}",
                request.preset_id.as_deref().unwrap_or(match other {
                    TranslationEngineKind::FreeInstant => "instant_free",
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
pub async fn list_ollama_models(base_url: Option<String>) -> Result<Vec<OllamaModelInfo>, String> {
    fetch_ollama_models(base_url.as_deref())
        .await
        .map_err(|e| e.to_string())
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

/// Opens a native OS file/folder picker for Quick Launch (`kind = "app" | "folder"`).
/// Returns `Ok(None)` if the user cancels the dialog.
#[tauri::command]
pub async fn pick_quick_launch_target(kind: String) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || pick_target_native(&kind))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(target_os = "macos")]
fn pick_target_native(kind: &str) -> Result<Option<String>, String> {
    let script = if kind == "folder" {
        r#"POSIX path of (choose folder)"#
    } else {
        r#"POSIX path of (choose file of type {"com.apple.application-bundle"} default location (POSIX file "/Applications"))"#
    };
    let output = std::process::Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Ok(None);
    }
    let path = String::from_utf8_lossy(&output.stdout)
        .trim()
        .trim_end_matches('/')
        .to_string();
    if path.is_empty() {
        Ok(None)
    } else {
        Ok(Some(path))
    }
}

#[cfg(target_os = "windows")]
fn pick_target_native(kind: &str) -> Result<Option<String>, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let ps = if kind == "folder" {
        r#"Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; if ($d.ShowDialog() -eq 'OK') { [Console]::Out.Write($d.SelectedPath) }"#
    } else {
        r#"Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Filter = 'Applications (*.exe;*.lnk)|*.exe;*.lnk|All Files (*.*)|*.*'; if ($d.ShowDialog() -eq 'OK') { [Console]::Out.Write($d.FileName) }"#
    };
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Ok(None);
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        Ok(None)
    } else {
        Ok(Some(path))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn pick_target_native(kind: &str) -> Result<Option<String>, String> {
    let mut cmd = std::process::Command::new("zenity");
    cmd.arg("--file-selection");
    if kind == "folder" {
        cmd.arg("--directory");
    }
    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Ok(None);
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        Ok(None)
    } else {
        Ok(Some(path))
    }
}

// ============================================================================
// Hook Installer & Doctor Diagnostics
// ============================================================================

#[tauri::command]
pub async fn get_doctor_report(state: State<'_, Arc<AppState>>) -> Result<DoctorReport, String> {
    let state_bg = Arc::clone(state.inner());
    tokio::task::spawn_blocking(move || {
        let t0 = Instant::now();
        let mut checks = Vec::new();

        let server_port = state_bg.current_server_port();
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
            status: if toprail_core::installation::executable_file(&hook_bin) {
                DoctorCheckStatus::Pass
            } else {
                DoctorCheckStatus::Warn
            },
            detail_value: Some(hook_bin_str.clone()),
            latency_ms: None,
        });

        let fts_count = state_bg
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

        let backend = state_bg.window_manager.capability();
        checks.push(DoctorCheckItem {
            id: "windowing_backend".into(),
            status: if backend == WindowingCapability::TrayPopoverFallback {
                DoctorCheckStatus::Warn
            } else {
                DoctorCheckStatus::Pass
            },
            detail_value: serde_json::to_value(backend)
                .ok()
                .and_then(|v| v.as_str().map(String::from)),
            latency_ms: None,
        });
        let agents = state_bg.adapters.descriptors();
        let installed_agents = agents.iter().filter(|d| d.installed).count();
        let total_agents = agents.len();
        checks.push(DoctorCheckItem {
            id: "detected_agents".into(),
            status: if installed_agents > 0 {
                DoctorCheckStatus::Pass
            } else {
                DoctorCheckStatus::Warn
            },
            detail_value: Some(format!("{installed_agents}/{total_agents}")),
            latency_ms: None,
        });

        DoctorReport {
            checks,
            server_port,
            hook_binary_path: Some(hook_bin_str),
            checked_at: Utc::now(),
        }
    })
    .await
    .map_err(|e| e.to_string())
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
