//! Background services, loopback server wiring, platform HUD windowing, and system tray.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tokio::sync::mpsc;
use toprail_adapters::{AntigravityAdapter, ClaudeCodeAdapter};
use toprail_core::{
    AgentId, CollapsedGlassStyle, GlassTheme, NormalizedAgentEvent, OverlayMode, PlacementMode,
    RawHookEvent, SessionState,
};
use toprail_platform::clipboard_guard;
use toprail_platform::windowing::{HudEnvelope, NativeWindowHandle};
use toprail_server::pending::PendingBroker;
use toprail_server::{start_server_with_statusline, ServerConfig, StatuslineEvent};
use toprail_widgets::{ClipboardIngestOutcome, ClipboardMetadata};

use crate::state::{save_settings_to_disk, AppState, OpenOverlayTabPayload, OverlayTab};

/// Event names mirrored 1:1 in `apps/desktop/src/lib/tauriBridge.ts`.
pub const EVENT_FLEET_UPDATED: &str = "toprail://fleet-updated";
pub const EVENT_HUD_EVENT: &str = "toprail://hud-event";
pub const EVENT_COST_UPDATED: &str = "toprail://cost-updated";
pub const EVENT_HOVER_CHANGED: &str = "toprail://hover-changed";
pub const EVENT_MONITOR_CHANGED: &str = "toprail://monitor-changed";
pub const EVENT_OPEN_OVERLAY: &str = "toprail://open-overlay";
pub const EVENT_OPEN_OVERLAY_TAB: &str = "toprail://open-overlay-tab";
pub const EVENT_CLIPBOARD_UPDATED: &str = "toprail://clipboard-updated";
pub const EVENT_SETTINGS_UPDATED: &str = "toprail://settings-updated";
pub const EVENT_HUD_CONTEXT_ACTION: &str = "toprail://hud-context-action";
/// Emitted after the native HUD context menu closes (popup_menu returns) so the island does not
/// stay collapsed behind a stale menu-sized glass during the popup.
pub const EVENT_HUD_MENU_CLOSED: &str = "toprail://hud-menu-closed";
pub const EVENT_UPDATE_STATUS: &str = "toprail://update-status";

/// Cleanly tears down hover tracking, deletes `runtime.json`, shuts down the loopback server,
/// and exits the Tauri application.
pub fn quit_app_cleanly(app: &AppHandle, state: &AppState) {
    state.window_manager.stop_hover_tracking();
    state.shutdown_server_sync();
    app.exit(0);
}

fn open_feature_from_menu(app: &AppHandle, tab: OverlayTab) {
    let overlay_mode = app
        .try_state::<Arc<AppState>>()
        .and_then(|st| st.settings.lock().ok().map(|s| s.overlay_mode))
        .unwrap_or(OverlayMode::CenteredOverlay);

    if overlay_mode == OverlayMode::CenteredOverlay {
        let _ = open_or_toggle_overlay(app, true, Some(tab));
    } else {
        let action = match tab {
            OverlayTab::Sessions => "open_sessions",
            OverlayTab::Cost => "open_cost",
            OverlayTab::Translator => "open_translator",
            OverlayTab::Doctor => "open_doctor",
            OverlayTab::Settings => "open_settings",
        };
        let _ = app.emit(EVENT_HUD_CONTEXT_ACTION, action);
    }
}

/// Handles clicks from the native OS HUD context menu (`ctx_*` item IDs).
pub fn handle_hud_context_menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    let id = event.id().as_ref();
    if !id.starts_with("ctx_") {
        return;
    }

    match id {
        "ctx_sessions" => open_feature_from_menu(app, OverlayTab::Sessions),
        "ctx_cost" => open_feature_from_menu(app, OverlayTab::Cost),
        "ctx_translator" => open_feature_from_menu(app, OverlayTab::Translator),
        "ctx_doctor" => open_feature_from_menu(app, OverlayTab::Doctor),
        "ctx_settings" => open_feature_from_menu(app, OverlayTab::Settings),
        "ctx_toggle_lock" => {
            let _ = app.emit(EVENT_HUD_CONTEXT_ACTION, "toggle_lock");
        }
        "ctx_toggle_peek" => {
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                let updated = state.settings.lock().ok().map(|mut s| {
                    s.peek_on_status_change = !s.peek_on_status_change;
                    s.peek_notifications = s.peek_on_status_change;
                    s.clone()
                });
                if let Some(settings) = updated {
                    save_settings_to_disk(&settings);
                    let _ = app.emit(EVENT_SETTINGS_UPDATED, &settings);
                }
            }
        }
        "ctx_flush_corners_rounded" => {
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                let updated = state.settings.lock().ok().map(|mut s| {
                    s.flush_collapsed_top_rounded = !s.flush_collapsed_top_rounded;
                    s.clone()
                });
                if let Some(settings) = updated {
                    save_settings_to_disk(&settings);
                    let _ = app.emit(EVENT_SETTINGS_UPDATED, &settings);
                }
            }
        }
        "ctx_toggle_compact_pill" => {
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                let updated = state.settings.lock().ok().map(|mut s| {
                    s.compact_collapsed_pill = !s.compact_collapsed_pill;
                    s.clone()
                });
                if let Some(settings) = updated {
                    save_settings_to_disk(&settings);
                    let _ = app.emit(EVENT_SETTINGS_UPDATED, &settings);
                }
            }
        }
        "ctx_reset_floating_position" => {
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                let updated = state.settings.lock().ok().map(|mut s| {
                    s.floating_offset_x = None;
                    s.floating_offset_y = None;
                    s.clone()
                });
                if let Some(settings) = updated {
                    let wm = Arc::clone(&state.window_manager);
                    let _ = app.run_on_main_thread(move || {
                        if let Err(err) = wm.set_floating_offset(None) {
                            tracing::warn!(error = %err, "failed to reset HUD floating offset");
                        }
                    });
                    save_settings_to_disk(&settings);
                    let _ = app.emit(EVENT_SETTINGS_UPDATED, &settings);
                }
            }
        }
        "ctx_placement_flush" | "ctx_placement_floating" => {
            let placement = if id == "ctx_placement_flush" {
                PlacementMode::FlushTop
            } else {
                PlacementMode::FloatingTop
            };
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                let updated = state.settings.lock().ok().map(|mut s| {
                    if s.placement != placement {
                        s.placement = placement;
                        let is_floating = placement == PlacementMode::FloatingTop;
                        s.compact_collapsed_pill = is_floating;
                        s.peek_on_status_change = !is_floating;
                        s.peek_notifications = !is_floating;
                    }
                    s.clone()
                });
                if let Some(settings) = updated {
                    let wm = Arc::clone(&state.window_manager);
                    let _ = app.run_on_main_thread(move || {
                        if let Err(err) = wm.set_placement(placement) {
                            tracing::warn!(error = %err, ?placement, "failed to update HUD placement");
                        }
                    });
                    save_settings_to_disk(&settings);
                    let _ = app.emit(EVENT_SETTINGS_UPDATED, &settings);
                }
            }
        }
        "ctx_glass_obsidian"
        | "ctx_glass_frosted"
        | "ctx_glass_light"
        | "ctx_glass_pure_black"
        | "ctx_glass_clear" => {
            let glass_theme = match id {
                "ctx_glass_obsidian" => GlassTheme::Obsidian,
                "ctx_glass_frosted" => GlassTheme::Frosted,
                "ctx_glass_light" => GlassTheme::Light,
                "ctx_glass_pure_black" => GlassTheme::PureBlack,
                _ => GlassTheme::Clear,
            };
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                let updated = state.settings.lock().ok().map(|mut s| {
                    s.glass_theme = glass_theme;
                    s.clone()
                });
                if let Some(settings) = updated {
                    let wm = Arc::clone(&state.window_manager);
                    let _ = app.run_on_main_thread(move || {
                        if let Err(err) = wm.set_glass_theme(glass_theme) {
                            tracing::warn!(error = %err, ?glass_theme, "failed to update HUD glass theme");
                        }
                    });
                    save_settings_to_disk(&settings);
                    let _ = app.emit(EVENT_SETTINGS_UPDATED, &settings);
                }
            }
        }
        "ctx_collapsed_glass_auto" | "ctx_collapsed_glass_glass" | "ctx_collapsed_glass_solid" => {
            let style = match id {
                "ctx_collapsed_glass_glass" => CollapsedGlassStyle::Glass,
                "ctx_collapsed_glass_solid" => CollapsedGlassStyle::Solid,
                _ => CollapsedGlassStyle::Auto,
            };
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                let updated = state.settings.lock().ok().map(|mut s| {
                    s.collapsed_glass_style = style;
                    s.clone()
                });
                if let Some(settings) = updated {
                    save_settings_to_disk(&settings);
                    let _ = app.emit(EVENT_SETTINGS_UPDATED, &settings);
                }
            }
        }
        "ctx_check_updates" => {
            open_feature_from_menu(app, OverlayTab::Settings);
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                let app_clone = app.clone();
                let state_clone = Arc::clone(&state);
                tauri::async_runtime::spawn(async move {
                    let _ = crate::updater::check_for_updates(&app_clone, &state_clone).await;
                });
            }
        }
        "ctx_open_github" => {
            use tauri_plugin_opener::OpenerExt;
            let url = format!("https://github.com/{}", crate::updater::GITHUB_REPO);
            if let Err(err) = app.opener().open_url(&url, None::<&str>) {
                tracing::warn!(error = %err, %url, "failed to open GitHub homepage from context menu");
            }
        }
        "ctx_open_releases" => {
            use tauri_plugin_opener::OpenerExt;
            if let Err(err) = app
                .opener()
                .open_url(crate::updater::GITHUB_RELEASES_PAGE, None::<&str>)
            {
                tracing::warn!(error = %err, "failed to open GitHub releases page from context menu");
            }
        }
        "ctx_quit" => {
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                quit_app_cleanly(app, &state);
            } else {
                app.exit(0);
            }
        }
        _ => {
            if let Some(locale) = id.strip_prefix("ctx_lang:") {
                if let Some(state) = app.try_state::<Arc<AppState>>() {
                    let updated = state.settings.lock().ok().map(|mut s| {
                        s.locale = locale.to_string();
                        s.clone()
                    });
                    if let Some(settings) = updated {
                        save_settings_to_disk(&settings);
                        let _ = app.emit(EVENT_SETTINGS_UPDATED, &settings);
                    }
                }
            }
        }
    }
}

/// Emits the latest [`toprail_core::SessionFleetState`] to all webview windows.
pub fn emit_fleet_snapshot(app: &AppHandle, state: &AppState) {
    let snapshot = state.fleet_snapshot();
    let _ = app.emit(EVENT_FLEET_UPDATED, snapshot);
}

/// Shows or hides the secondary centered `overlay` window and optionally switches its active tab.
pub fn open_or_toggle_overlay(
    app: &AppHandle,
    visible: bool,
    tab: Option<OverlayTab>,
) -> Result<(), String> {
    let payload = tab.map(|t| OpenOverlayTabPayload {
        tab: t,
        draft_text: None,
        auto_run: false,
        focus_input: t == OverlayTab::Translator,
    });
    open_or_toggle_overlay_with_payload(app, visible, payload)
}

/// Shows or hides the secondary `overlay` window with optional tab + translator draft payload.
/// Centers the overlay only on its very first open so user-dragged positions are preserved.
pub fn open_or_toggle_overlay_with_payload(
    app: &AppHandle,
    visible: bool,
    payload: Option<OpenOverlayTabPayload>,
) -> Result<(), String> {
    if let Some(ref p) = payload {
        if let Some(state) = app.try_state::<Arc<AppState>>() {
            if let Ok(mut guard) = state.last_overlay_tab.lock() {
                *guard = p.tab;
            }
        }
        let _ = app.emit(EVENT_OPEN_OVERLAY, p.tab);
        let _ = app.emit(EVENT_OPEN_OVERLAY_TAB, p);
    }

    if let Some(win) = app.get_webview_window("overlay") {
        if visible {
            let should_center = app
                .try_state::<Arc<AppState>>()
                .map(|st| {
                    st.overlay_positioned
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                })
                .unwrap_or(false);
            if should_center {
                let _ = win.center();
            }
            win.show().map_err(|e| e.to_string())?;
            let _ = win.unminimize();
            let _ = win.set_focus();
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                if let Some(handle) = extract_native_handle(&win) {
                    let wm = Arc::clone(&state.window_manager);
                    let win_clone = win.clone();
                    let _ = app.run_on_main_thread(move || {
                        if let Err(err) = wm.activate_and_focus_window(handle) {
                            tracing::debug!(error = %err, "activate_and_focus_window failed");
                        }
                        let _ = win_clone.set_focus();
                    });
                }
            }
        } else {
            win.hide().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Triggers interactive screenshot capture + 100% local OCR on a blocking worker thread,
/// protected by an `AtomicBool` re-entrancy guard so repeated `Alt+S` presses never spawn
/// overlapping `screencapture` sessions. On recognized text, activates the `overlay` window
/// and emits `toprail://open-overlay-tab` to auto-translate immediately.
pub fn trigger_screenshot_ocr_translate(app: AppHandle, state: Arc<AppState>) {
    if state
        .screenshot_ocr_in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        tracing::debug!("screenshot OCR capture already in flight; ignoring duplicate trigger");
        return;
    }

    tauri::async_runtime::spawn(async move {
        let result = tokio::task::spawn_blocking(toprail_platform::capture_screen_ocr_text).await;
        state
            .screenshot_ocr_in_flight
            .store(false, Ordering::SeqCst);

        match result {
            Ok(Ok(Some(text))) if !text.trim().is_empty() => {
                let _ = open_or_toggle_overlay_with_payload(
                    &app,
                    true,
                    Some(OpenOverlayTabPayload {
                        tab: OverlayTab::Translator,
                        draft_text: Some(text),
                        auto_run: true,
                        focus_input: false,
                    }),
                );
            }
            Ok(Ok(_)) => {
                tracing::debug!("screenshot OCR cancelled or yielded empty text");
            }
            Ok(Err(err)) => {
                tracing::warn!(error = %err, "screenshot OCR capture failed");
            }
            Err(err) => {
                tracing::warn!(error = %err, "screenshot OCR blocking task join failed");
            }
        }
    });
}

/// Synchronizes OS launch-at-login registration with `AppSettings::launch_at_login`.
/// Non-fatal: logs a warning if the OS login-item API fails.
pub fn sync_launch_at_login(app: &AppHandle, state: &AppState) {
    use tauri_plugin_autostart::ManagerExt;
    let desired = state
        .settings
        .lock()
        .map(|s| s.launch_at_login)
        .unwrap_or(true);
    let autolaunch = app.autolaunch();
    let currently_enabled = autolaunch.is_enabled().unwrap_or(false);
    if desired && !currently_enabled {
        if let Err(err) = autolaunch.enable() {
            tracing::warn!(error = %err, "failed to enable launch_at_login on startup");
        }
    } else if !desired && currently_enabled {
        if let Err(err) = autolaunch.disable() {
            tracing::warn!(error = %err, "failed to disable launch_at_login on startup");
        }
    }
}

/// Registers (or unregisters) system-wide global keyboard shortcuts from `AppSettings`.
/// Any OS registration conflict is logged cleanly as a warning without panicking.
pub fn sync_global_shortcuts(app: &AppHandle, state: &AppState) {
    let gs = app.global_shortcut();
    if let Err(err) = gs.unregister_all() {
        tracing::warn!(error = %err, "failed to clear existing global shortcuts");
    }

    let (enabled, translator_sc, selection_sc, screenshot_sc, palette_sc) = state
        .settings
        .lock()
        .map(|s| {
            (
                s.global_shortcuts_enabled,
                s.translator_shortcut.trim().to_string(),
                s.selection_translate_shortcut.trim().to_string(),
                s.screenshot_translate_shortcut.trim().to_string(),
                s.palette_shortcut.trim().to_string(),
            )
        })
        .unwrap_or((
            false,
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ));

    if !enabled {
        tracing::info!("global keyboard shortcuts disabled in settings");
        return;
    }

    let mut registered = Vec::<String>::new();

    if !translator_sc.is_empty() {
        match gs.on_shortcut(translator_sc.as_str(), |app_handle, _shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            let already_on_translator = app_handle.get_webview_window("overlay").is_some_and(|w| {
                w.is_visible().unwrap_or(false)
                    && w.is_focused().unwrap_or(false)
                    && app_handle
                        .try_state::<Arc<AppState>>()
                        .and_then(|st| st.last_overlay_tab.lock().ok().map(|t| *t))
                        == Some(OverlayTab::Translator)
            });
            if already_on_translator {
                let _ = open_or_toggle_overlay(app_handle, false, None);
            } else {
                let _ = open_or_toggle_overlay_with_payload(
                    app_handle,
                    true,
                    Some(OpenOverlayTabPayload {
                        tab: OverlayTab::Translator,
                        draft_text: None,
                        auto_run: false,
                        focus_input: true,
                    }),
                );
            }
        }) {
            Ok(()) => {
                tracing::info!(shortcut = %translator_sc, "registered translator global shortcut");
                registered.push(translator_sc.to_ascii_lowercase());
            }
            Err(err) => {
                tracing::warn!(shortcut = %translator_sc, error = %err, "could not register translator global shortcut");
            }
        }
    }

    if !selection_sc.is_empty() && !registered.contains(&selection_sc.to_ascii_lowercase()) {
        match gs.on_shortcut(selection_sc.as_str(), |app_handle, _shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            // Read selection while the user's source app is still frontmost (zero nag if untrusted),
            // falling back cleanly to the native OS clipboard. On Windows, offload the brief
            // SendInput Ctrl+C wait to a blocking task so the Win32 message loop stays responsive.
            #[cfg(target_os = "windows")]
            {
                let app_clone = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    let draft_text = tokio::task::spawn_blocking(
                        clipboard_guard::read_selection_or_clipboard_text,
                    )
                    .await
                    .ok()
                    .flatten();
                    let has_text = draft_text.as_deref().is_some_and(|s| !s.trim().is_empty());
                    let _ = open_or_toggle_overlay_with_payload(
                        &app_clone,
                        true,
                        Some(OpenOverlayTabPayload {
                            tab: OverlayTab::Translator,
                            draft_text,
                            auto_run: has_text,
                            focus_input: !has_text,
                        }),
                    );
                });
            }
            #[cfg(not(target_os = "windows"))]
            {
                let draft_text = clipboard_guard::read_selection_or_clipboard_text();
                let has_text = draft_text.as_deref().is_some_and(|s| !s.trim().is_empty());
                let _ = open_or_toggle_overlay_with_payload(
                    app_handle,
                    true,
                    Some(OpenOverlayTabPayload {
                        tab: OverlayTab::Translator,
                        draft_text,
                        auto_run: has_text,
                        focus_input: !has_text,
                    }),
                );
            }
        }) {
            Ok(()) => {
                tracing::info!(shortcut = %selection_sc, "registered selection-translate global shortcut");
                registered.push(selection_sc.to_ascii_lowercase());
            }
            Err(err) => {
                tracing::warn!(shortcut = %selection_sc, error = %err, "could not register selection-translate global shortcut");
            }
        }
    }

    if !screenshot_sc.is_empty() && !registered.contains(&screenshot_sc.to_ascii_lowercase()) {
        match gs.on_shortcut(screenshot_sc.as_str(), |app_handle, _shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            if let Some(st) = app_handle.try_state::<Arc<AppState>>() {
                trigger_screenshot_ocr_translate(app_handle.clone(), Arc::clone(st.inner()));
            }
        }) {
            Ok(()) => {
                tracing::info!(shortcut = %screenshot_sc, "registered screenshot-translate global shortcut");
                registered.push(screenshot_sc.to_ascii_lowercase());
            }
            Err(err) => {
                tracing::warn!(shortcut = %screenshot_sc, error = %err, "could not register screenshot-translate global shortcut");
            }
        }
    }

    if !palette_sc.is_empty() && !registered.contains(&palette_sc.to_ascii_lowercase()) {
        match gs.on_shortcut(palette_sc.as_str(), |app_handle, _shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            let is_visible = app_handle
                .get_webview_window("overlay")
                .is_some_and(|w| w.is_visible().unwrap_or(false));
            if is_visible {
                let _ = open_or_toggle_overlay(app_handle, false, None);
            } else {
                let _ = open_or_toggle_overlay(app_handle, true, None);
            }
        }) {
            Ok(()) => {
                tracing::info!(shortcut = %palette_sc, "registered palette global shortcut");
            }
            Err(err) => {
                tracing::warn!(shortcut = %palette_sc, error = %err, "could not register palette global shortcut");
            }
        }
    }
}

/// Captures a single clipboard snapshot through OS concealment + password-manager + SecretScrubber
/// guards and emits `toprail://clipboard-updated` whenever state changes.
pub fn snapshot_clipboard_once(app: &AppHandle, state: &AppState) -> bool {
    let active = state
        .clipboard
        .lock()
        .map(|c| c.state().enabled && !c.state().paused)
        .unwrap_or(false);
    if !active {
        return false;
    }

    let mut inspection = clipboard_guard::inspect_current_clipboard();
    if inspection.source_app.is_none() {
        inspection.source_app = clipboard_guard::frontmost_app_name();
    }
    let meta = ClipboardMetadata {
        is_concealed: inspection.is_concealed,
        is_transient: inspection.is_transient,
        source_app: inspection.source_app.clone(),
    };

    // Never read OS clipboard bytes when concealment markers or excluded password managers match.
    let text = if clipboard_guard::should_skip_clipboard(&inspection, &[]) {
        None
    } else {
        clipboard_guard::read_clipboard_text().ok().flatten()
    };

    let updated_state = state.clipboard.lock().ok().and_then(|mut clip| {
        let outcome = clip.observe_with_metadata(text, &meta);
        match outcome {
            ClipboardIngestOutcome::Stored
            | ClipboardIngestOutcome::PromotedDuplicate
            | ClipboardIngestOutcome::SkippedSecret { .. } => Some(clip.state().clone()),
            _ => None,
        }
    });

    if let Some(snapshot) = updated_state {
        let _ = app.emit(EVENT_CLIPBOARD_UPDATED, &snapshot);
        return true;
    }
    false
}

/// Attaches `ToprailWindowManager` to the native `hud` & `overlay` window handles and relays OS hover events.
pub fn configure_hud_window(app: &AppHandle, state: &AppState) {
    let (placement, glass_theme, floating_offset) = state
        .settings
        .lock()
        .map(|s| {
            let off = match (s.floating_offset_x, s.floating_offset_y) {
                (Some(x), Some(y)) => Some((x, y)),
                (Some(x), None) => Some((x, 0.0)),
                (None, Some(y)) => Some((0.0, y)),
                (None, None) => None,
            };
            (s.placement, s.glass_theme, off)
        })
        .unwrap_or((PlacementMode::FlushTop, GlassTheme::Obsidian, None));

    let _ = state.window_manager.set_glass_theme(glass_theme);
    let _ = state.window_manager.set_floating_offset(floating_offset);

    if let Some(win) = app.get_webview_window("hud") {
        let native_handle = extract_native_handle(&win);
        if let Some(handle) = native_handle {
            let app_for_monitor = app.clone();
            state
                .window_manager
                .set_monitor_changed_callback(Some(Arc::new(move |metrics| {
                    let _ = app_for_monitor.emit(EVENT_MONITOR_CHANGED, metrics);
                })));

            match state.window_manager.configure_hud_window(
                handle,
                HudEnvelope::default(),
                placement,
            ) {
                Ok(metrics) => {
                    tracing::info!(
                        monitor = %metrics.id,
                        notch = metrics.has_hardware_notch,
                        capability = ?state.window_manager.capability(),
                        ?placement,
                        ?glass_theme,
                        "configured top-anchored Toprail HUD window"
                    );
                    let _ = app.emit(EVENT_MONITOR_CHANGED, &metrics);
                }
                Err(err) => {
                    tracing::warn!(error = %err, "HUD native window setup fell back to standard Tauri window");
                }
            }

            let app_for_hover = app.clone();
            if let Err(err) = state
                .window_manager
                .start_hover_tracking(Arc::new(move |inside| {
                    let _ = app_for_hover.emit(EVENT_HOVER_CHANGED, inside);
                }))
            {
                tracing::warn!(error = %err, "unable to start native hover tracking");
            }
        }
    }

    if let Some(overlay_win) = app.get_webview_window("overlay") {
        if let Some(handle) = extract_native_handle(&overlay_win) {
            if let Err(err) = state
                .window_manager
                .configure_overlay_window(handle, glass_theme)
            {
                tracing::warn!(error = %err, "overlay native vibrancy setup failed");
            }
        }
    }
}

fn extract_native_handle(win: &tauri::WebviewWindow) -> Option<NativeWindowHandle> {
    #[cfg(target_os = "macos")]
    {
        win.ns_window().ok().map(NativeWindowHandle::MacOsNsWindow)
    }
    #[cfg(target_os = "windows")]
    {
        win.hwnd()
            .ok()
            .map(|h| NativeWindowHandle::WindowsHwnd(h.0 as isize))
    }
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::Cast;
        if let Ok(gtk_win) = win.gtk_window() {
            let widget: gtk::Widget = gtk_win.upcast();
            let ptr = glib::object::ObjectType::as_ptr(&widget) as *mut std::ffi::c_void;
            return Some(NativeWindowHandle::LinuxGtkWindow(ptr));
        }
        None
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = win;
        None
    }
}

/// Builds the cross-platform system tray icon & menu for quick access and GNOME fallback support.
pub fn setup_system_tray(app: &AppHandle) -> Result<(), tauri::Error> {
    let toggle_hud =
        MenuItemBuilder::with_id("tray_toggle_hud", "Toggle Toprail HUD").build(app)?;
    let open_sessions =
        MenuItemBuilder::with_id("tray_sessions", "Session History & Search").build(app)?;
    let open_cost = MenuItemBuilder::with_id("tray_cost", "Usage & Cost Dashboard").build(app)?;
    let open_translator = MenuItemBuilder::with_id("tray_translator", "Translator").build(app)?;
    let open_doctor = MenuItemBuilder::with_id("tray_doctor", "Hook Doctor").build(app)?;
    let open_settings = MenuItemBuilder::with_id("tray_settings", "Settings").build(app)?;
    let quit = MenuItemBuilder::with_id("tray_quit", "Quit Toprail").build(app)?;

    let menu = MenuBuilder::new(app)
        .items(&[
            &toggle_hud,
            &open_sessions,
            &open_cost,
            &open_translator,
            &open_doctor,
            &open_settings,
            &quit,
        ])
        .build()?;

    let mut builder = TrayIconBuilder::with_id("toprail-tray")
        .menu(&menu)
        .tooltip("Toprail")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray_toggle_hud" => {
                if let Some(win) = app.get_webview_window("hud") {
                    if win.is_visible().unwrap_or(true) {
                        let _ = win.hide();
                    } else {
                        let _ = win.show();
                    }
                }
            }
            "tray_sessions" => {
                let _ = open_or_toggle_overlay(app, true, Some(OverlayTab::Sessions));
            }
            "tray_cost" => {
                let _ = open_or_toggle_overlay(app, true, Some(OverlayTab::Cost));
            }
            "tray_translator" => {
                let _ = open_or_toggle_overlay(app, true, Some(OverlayTab::Translator));
            }
            "tray_doctor" => {
                let _ = open_or_toggle_overlay(app, true, Some(OverlayTab::Doctor));
            }
            "tray_settings" => {
                let _ = open_or_toggle_overlay(app, true, Some(OverlayTab::Settings));
            }
            "tray_quit" => {
                if let Some(state) = app.try_state::<Arc<AppState>>() {
                    quit_app_cleanly(app, &state);
                } else {
                    app.exit(0);
                }
            }
            _ => {}
        });

    #[cfg(target_os = "macos")]
    {
        const TRAY_TEMPLATE_PNG: &[u8] = include_bytes!("../icons/tray-template.png");
        let icon = tauri::image::Image::from_bytes(TRAY_TEMPLATE_PNG)?;
        builder = builder.icon_templated(icon);
    }
    #[cfg(not(target_os = "macos"))]
    {
        const TRAY_ICON_PNG: &[u8] = include_bytes!("../icons/32x32.png");
        let icon = tauri::image::Image::from_bytes(TRAY_ICON_PNG)?;
        builder = builder.icon(icon);
    }

    let _tray = builder.build(app)?;
    tracing::info!("initialized borderless Toprail system tray icon");
    Ok(())
}

/// Starts the authenticated loopback server and all background ingestion/refresh loops.
pub fn start_background_services(app: AppHandle, state: Arc<AppState>) {
    // 1. Authenticated loopback HTTP/SSE server + hook/statusline ingestion loops.
    let app_srv = app.clone();
    let state_srv = Arc::clone(&state);
    tauri::async_runtime::spawn(async move {
        let (hook_tx, mut hook_rx) = mpsc::channel::<RawHookEvent>(256);
        let (statusline_tx, mut statusline_rx) = mpsc::channel::<StatuslineEvent>(128);

        let handle =
            match start_server_with_statusline(ServerConfig::default(), hook_tx, statusline_tx)
                .await
            {
                Ok(h) => h,
                Err(err) => {
                    tracing::error!(error = %err, "failed to start Toprail loopback server");
                    return;
                }
            };

        let port = handle.addr.port();
        let pending = Arc::clone(&handle.pending);
        let hud_tx = handle.hud_tx.clone();
        tracing::info!(port, "Toprail loopback server listening on 127.0.0.1");

        if let Ok(mut g) = state_srv.server_port.lock() {
            *g = Some(port);
        }
        if let Ok(mut g) = state_srv.pending_broker.lock() {
            *g = Some(Arc::clone(&pending));
        }
        if let Ok(mut g) = state_srv.server_handle.lock() {
            *g = Some(handle);
        }

        // Hook ingestion loop
        let app_hook = app_srv.clone();
        let state_hook = Arc::clone(&state_srv);
        let hud_tx_hook = hud_tx.clone();
        let pending_hook = Arc::clone(&pending);
        tauri::async_runtime::spawn(async move {
            while let Some(raw) = hook_rx.recv().await {
                if let Some(normalized) = state_hook.adapters.normalize_hook_event(raw).await {
                    apply_normalized_event(
                        &app_hook,
                        &state_hook,
                        &pending_hook,
                        &hud_tx_hook,
                        normalized,
                    );
                }
            }
        });

        // Statusline ingestion loop
        let app_sl = app_srv.clone();
        let state_sl = Arc::clone(&state_srv);
        let hud_tx_sl = hud_tx.clone();
        let pending_sl = Arc::clone(&pending);
        tauri::async_runtime::spawn(async move {
            while let Some(sl) = statusline_rx.recv().await {
                let raw = RawHookEvent {
                    agent_id: sl.agent_id,
                    event_name: "StatusLine".into(),
                    session_id: sl
                        .payload
                        .get("session_id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string),
                    pid: None,
                    cwd: sl
                        .payload
                        .get("cwd")
                        .and_then(|v| v.as_str())
                        .map(str::to_string),
                    received_at: sl.received_at,
                    payload: sl.payload,
                };
                if let Some(normalized) = state_sl.adapters.normalize_hook_event(raw).await {
                    apply_normalized_event(&app_sl, &state_sl, &pending_sl, &hud_tx_sl, normalized);
                }
            }
        });
    });

    // 2. Focus Timer 1s ticker loop.
    let state_timer = Arc::clone(&state);
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        loop {
            interval.tick().await;
            if let Ok(mut timer) = state_timer.focus_timer.lock() {
                if let Some(alert) = timer.tick() {
                    tracing::info!(?alert, "focus timer alert triggered");
                }
            }
        }
    });

    // 3. Passive session poller & stale/dead-PID pruner (every 5s).
    let app_poll = app.clone();
    let state_poll = Arc::clone(&state);
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        loop {
            interval.tick().await;
            let passive = state_poll.adapters.poll_all_passive_sessions().await;
            let now = Utc::now();
            let mut changed = false;
            if let Ok(mut agg) = state_poll.fleet.lock() {
                for session in passive {
                    let events = agg.upsert_session_at(session, now);
                    changed = true;
                    for ev in events {
                        let _ = app_poll.emit(EVENT_HUD_EVENT, ev);
                    }
                }
                let pruned = agg.prune_stale_and_dead(
                    now,
                    toprail_core::state_machine::DEFAULT_STALE_SESSION_SECS,
                );
                if !pruned.is_empty() {
                    changed = true;
                }
            }
            if changed {
                emit_fleet_snapshot(&app_poll, &state_poll);
            }
        }
    });

    // 4. Cross-agent FTS5 session history & LiteLLM cost summary refresher (startup + every 60s).
    let app_hist = app.clone();
    let state_hist = Arc::clone(&state);
    tauri::async_runtime::spawn(async move {
        // Let windowing and loopback server finish initializing before scanning disk logs.
        tokio::time::sleep(Duration::from_millis(150)).await;
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        let mut first_run = true;
        loop {
            interval.tick().await;
            let _ = refresh_history_and_cost(Some(&app_hist), &state_hist, first_run).await;
            first_run = false;
        }
    });

    // 4b. Safe official `agy usage --json` quota refresher (startup + every 5m; zero Keychain/vscdb).
    let app_agy = app.clone();
    let state_agy = Arc::clone(&state);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let mut interval =
            tokio::time::interval(Duration::from_secs(AGY_CLI_USAGE_COOLDOWN_SECS as u64));
        loop {
            interval.tick().await;
            trigger_agy_cli_usage_if_needed(&app_agy, &state_agy, false);
        }
    });

    // 4d. Background GitHub Releases update checker (8s after startup, then every 6 hours).
    let app_upd = app.clone();
    let state_upd = Arc::clone(&state);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(8)).await;
        let mut interval = tokio::time::interval(Duration::from_secs(6 * 3600));
        loop {
            interval.tick().await;
            let (auto_check, auto_install) = state_upd
                .settings
                .lock()
                .map(|s| (s.auto_check_updates, s.auto_install_updates))
                .unwrap_or((true, false));
            if !auto_check {
                continue;
            }
            let status = crate::updater::check_for_updates(&app_upd, &state_upd).await;
            if status.phase == crate::updater::UpdatePhase::Available && auto_install {
                tracing::info!(
                    latest = ?status.latest_version,
                    "auto_install_updates enabled; downloading and installing GitHub release"
                );
                if let Err(err) =
                    crate::updater::install_available_update(&app_upd, &state_upd).await
                {
                    tracing::warn!(error = %err, "automatic update install failed");
                }
            }
        }
    });

    // 4e. First-run auto-hook installer: silently backs up & wires hooks for installed agents.
    let state_hooks = Arc::clone(&state);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let auto_install = state_hooks
            .settings
            .lock()
            .map(|s| s.auto_install_hooks)
            .unwrap_or(true);
        if !auto_install {
            return;
        }
        let hook_bin = crate::state::resolve_hook_binary_path();
        if !hook_bin.is_file() {
            tracing::debug!(path = %hook_bin.display(), "toprail-hook binary not found; skipping auto-hook setup");
            return;
        }
        let ctx = state_hooks.hook_install_context(false);
        for desc in state_hooks.adapters.descriptors() {
            if !desc.installed || desc.integration_installed {
                continue;
            }
            match state_hooks.adapters.install_for(&desc.id, &ctx).await {
                Ok(report) => {
                    tracing::info!(
                        agent = %desc.id,
                        status = ?report.status,
                        "auto-installed Toprail hooks for detected agent"
                    );
                }
                Err(err) => {
                    tracing::warn!(
                        agent = %desc.id,
                        error = %err,
                        "failed to auto-install Toprail hooks"
                    );
                }
            }
        }
    });

    // 4c. Opt-in privacy-guarded clipboard history watcher (600ms, zero-cost when disabled/paused or unchanged).
    let app_clip = app.clone();
    let state_clip = Arc::clone(&state);
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(600));
        let mut last_change_count: Option<i64> = None;
        let mut was_active = false;
        loop {
            interval.tick().await;
            let active = state_clip
                .clipboard
                .lock()
                .map(|c| c.state().enabled && !c.state().paused)
                .unwrap_or(false);
            if !active {
                was_active = false;
                last_change_count = None;
                continue;
            }

            let count = clipboard_guard::clipboard_change_count();
            let should_observe = if !was_active {
                was_active = true;
                last_change_count = count;
                true
            } else if count.is_none() || count != last_change_count {
                last_change_count = count;
                true
            } else {
                false
            };

            if should_observe {
                let app_for_snap = app_clip.clone();
                let state_for_snap = Arc::clone(&state_clip);
                let _ = tokio::task::spawn_blocking(move || {
                    snapshot_clipboard_once(&app_for_snap, &state_for_snap);
                })
                .await;
            }
        }
    });

    // 5. Graceful Unix SIGINT/SIGTERM cleanup so `runtime.json` is always deleted on exit.
    #[cfg(unix)]
    {
        let app_sig = app;
        let state_sig = state;
        tauri::async_runtime::spawn(async move {
            use tokio::signal::unix::{signal, SignalKind};

            let mut sigterm = signal(SignalKind::terminate()).ok();
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {
                    tracing::info!("received SIGINT, shutting down Toprail cleanly");
                }
                _ = async {
                    if let Some(ref mut s) = sigterm {
                        let _ = s.recv().await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => {
                    tracing::info!("received SIGTERM, shutting down Toprail cleanly");
                }
            }
            state_sig.window_manager.stop_hover_tracking();
            state_sig.shutdown_server_sync();
            app_sig.exit(0);
        });
    }
}

fn apply_normalized_event(
    app: &AppHandle,
    state: &AppState,
    pending: &PendingBroker,
    hud_tx: &tokio::sync::broadcast::Sender<toprail_core::HudEvent>,
    normalized: NormalizedAgentEvent,
) {
    let now = Utc::now();

    // Keep cached per-agent usage snapshots updated when statusline/usage reports arrive,
    // and push the updated CostSummary immediately so quota rings update without waiting 60s.
    if let NormalizedAgentEvent::UsageReported { ref snapshot } = normalized {
        let merged = if let Ok(mut map) = state.agent_usage.lock() {
            let next = merge_usage_snapshot(map.get(&snapshot.agent_id), snapshot.clone(), now);
            map.insert(snapshot.agent_id.clone(), next.clone());
            Some(next)
        } else {
            None
        };
        if let Some(updated_snap) = merged {
            if let Ok(mut summary) = state.cost_summary.lock() {
                summary
                    .by_agent
                    .insert(updated_snap.agent_id.clone(), updated_snap);
                summary.updated_at = now;
                let _ = app.emit(EVENT_COST_UPDATED, &*summary);
            }
        }
    }

    // Reconcile handled-elsewhere approvals/questions when sessions advance.
    match &normalized {
        NormalizedAgentEvent::SessionUpdated { session } => {
            pending.dismiss_handled_elsewhere(&session.id, &session.state, session.updated_at);
        }
        NormalizedAgentEvent::SessionEnded { session_id, .. } => {
            pending.dismiss_handled_elsewhere(session_id, &SessionState::Disconnected, now);
        }
        _ => {}
    }

    let events = state
        .fleet
        .lock()
        .map(|mut agg| agg.apply_event_at(normalized, now))
        .unwrap_or_default();

    for ev in events {
        let _ = hud_tx.send(ev.clone());
        let _ = app.emit(EVENT_HUD_EVENT, ev);
    }

    emit_fleet_snapshot(app, state);
}

/// Merges an incoming per-agent usage snapshot with a previously cached one so
/// periodic local-log scans never clobber live statusLine quota windows, while
/// daily local token/cost totals always enrich single-session statusLine snapshots.
fn merge_usage_snapshot(
    existing: Option<&toprail_core::AgentUsageSnapshot>,
    mut incoming: toprail_core::AgentUsageSnapshot,
    now: chrono::DateTime<Utc>,
) -> toprail_core::AgentUsageSnapshot {
    incoming.prune_stale_windows(now);
    if let Some(prev) = existing {
        let prev_fresh_windows: Vec<_> = prev
            .windows
            .iter()
            .filter(|w| w.is_fresh_at(prev.updated_at, now))
            .cloned()
            .collect();
        if incoming.windows.is_empty() && !prev_fresh_windows.is_empty() {
            incoming.windows = prev_fresh_windows;
            incoming.cost_basis = toprail_core::CostBasis::SubscriptionQuota;
            if incoming.plan_tier.is_none() {
                incoming.plan_tier = prev.plan_tier.clone();
            }
            if matches!(
                prev.source,
                toprail_core::TelemetrySource::Statusline
                    | toprail_core::TelemetrySource::OfficialCli
            ) {
                incoming.source = prev.source;
            }
        }
        if prev.tokens_today.total_tokens() > incoming.tokens_today.total_tokens()
            && prev.updated_at.date_naive() == incoming.updated_at.date_naive()
        {
            incoming.tokens_today = prev.tokens_today;
        }
        if let Some(prev_cost) = prev.cost_today_usd {
            if prev.updated_at.date_naive() == incoming.updated_at.date_naive()
                && prev_cost > incoming.cost_today_usd.unwrap_or(0.0)
            {
                incoming.cost_today_usd = Some(prev_cost);
            }
        }
        if incoming.active_model.is_none() {
            incoming.active_model = prev.active_model.clone();
        }
    }
    incoming
}

/// Minimum cooldown between automatic `claude -p "/usage"` CLI fallback refreshes (5 minutes).
const CLAUDE_CLI_USAGE_COOLDOWN_SECS: i64 = 300;

/// Triggers the safe official `claude -p "/usage"` CLI fallback in a background blocking task
/// when the HUD expands (rate-limited to once per 5 minutes and skipped when statusline windows
/// are already fresh) or immediately when the user clicks manual refresh (`force = true`).
pub fn trigger_claude_cli_usage_if_needed(app: &AppHandle, state: &Arc<AppState>, force: bool) {
    let now = Utc::now();
    if !force {
        let has_fresh_windows = state
            .agent_usage
            .lock()
            .ok()
            .and_then(|map| map.get(&AgentId::ClaudeCode).cloned())
            .is_some_and(|snap| {
                snap.windows
                    .iter()
                    .any(|w| w.is_fresh_at(snap.updated_at, now))
                    && (now - snap.updated_at).num_seconds() < CLAUDE_CLI_USAGE_COOLDOWN_SECS
            });
        if has_fresh_windows {
            return;
        }
        let recently_attempted = state
            .claude_cli_last_attempt
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|ts| (now - ts).num_seconds() < CLAUDE_CLI_USAGE_COOLDOWN_SECS);
        if recently_attempted {
            return;
        }
    }

    if state
        .claude_cli_in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    if let Ok(mut guard) = state.claude_cli_last_attempt.lock() {
        *guard = Some(now);
    }

    let app_clone = app.clone();
    let state_clone = Arc::clone(state);
    tauri::async_runtime::spawn(async move {
        let fetched = tokio::task::spawn_blocking(move || {
            ClaudeCodeAdapter::new().fetch_cli_usage_blocking()
        })
        .await
        .ok()
        .flatten();

        state_clone
            .claude_cli_in_flight
            .store(false, Ordering::SeqCst);

        if let Some(snap) = fetched {
            tracing::info!(
                windows = snap.windows.len(),
                "populated Claude Code 5h/7d quota windows via official claude -p /usage"
            );
            let updated_snap = {
                let mut map = state_clone
                    .agent_usage
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let merged = merge_usage_snapshot(map.get(&AgentId::ClaudeCode), snap, Utc::now());
                map.insert(AgentId::ClaudeCode, merged.clone());
                merged
            };
            if let Ok(mut summary) = state_clone.cost_summary.lock() {
                summary.by_agent.insert(AgentId::ClaudeCode, updated_snap);
                summary.updated_at = Utc::now();
                let _ = app_clone.emit(EVENT_COST_UPDATED, &*summary);
            }
        }
    });
}

/// Minimum cooldown between automatic `agy usage --json` CLI refreshes (5 minutes).
const AGY_CLI_USAGE_COOLDOWN_SECS: i64 = 300;

/// Triggers the safe official `agy usage --json` CLI refresh in a background blocking task
/// on startup, periodically (every 5 minutes), on HUD expand, or immediately on manual refresh
/// (`force = true`). Zero Keychain reads, zero `state.vscdb` / OAuth credential scraping.
pub fn trigger_agy_cli_usage_if_needed(app: &AppHandle, state: &Arc<AppState>, force: bool) {
    let now = Utc::now();
    if !force {
        let has_fresh_statusline_windows = state
            .agent_usage
            .lock()
            .ok()
            .and_then(|map| map.get(&AgentId::Antigravity).cloned())
            .is_some_and(|snap| {
                snap.source == toprail_core::TelemetrySource::Statusline
                    && snap
                        .windows
                        .iter()
                        .any(|w| w.is_fresh_at(snap.updated_at, now))
                    && (now - snap.updated_at).num_seconds() < AGY_CLI_USAGE_COOLDOWN_SECS
            });
        if has_fresh_statusline_windows {
            return;
        }
        let recently_attempted = state
            .agy_cli_last_attempt
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|ts| (now - ts).num_seconds() < AGY_CLI_USAGE_COOLDOWN_SECS);
        if recently_attempted {
            return;
        }
    }

    if state
        .agy_cli_in_flight
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    if let Ok(mut guard) = state.agy_cli_last_attempt.lock() {
        *guard = Some(now);
    }

    let app_clone = app.clone();
    let state_clone = Arc::clone(state);
    tauri::async_runtime::spawn(async move {
        let fetched = tokio::task::spawn_blocking(move || {
            AntigravityAdapter::new().fetch_cli_usage_blocking()
        })
        .await
        .ok()
        .flatten();

        state_clone.agy_cli_in_flight.store(false, Ordering::SeqCst);

        if let Some(snap) = fetched {
            tracing::info!(
                windows = snap.windows.len(),
                "populated Antigravity 5h/7d quota windows via official agy usage --json"
            );
            let updated_snap = {
                let mut map = state_clone
                    .agent_usage
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let merged = merge_usage_snapshot(map.get(&AgentId::Antigravity), snap, Utc::now());
                map.insert(AgentId::Antigravity, merged.clone());
                merged
            };
            if let Ok(mut summary) = state_clone.cost_summary.lock() {
                summary.by_agent.insert(AgentId::Antigravity, updated_snap);
                summary.updated_at = Utc::now();
                let _ = app_clone.emit(EVENT_COST_UPDATED, &*summary);
            }
        }
    });
}

/// Scans all 5 agents for session history + safe usage telemetry, indexes into SQLite FTS5,
/// and recomputes the unified [`toprail_core::CostSummary`].
pub async fn refresh_history_and_cost(
    app: Option<&AppHandle>,
    state: &AppState,
    force_today_rescan: bool,
) -> toprail_core::CostSummary {
    let now = Utc::now();
    let start_of_today = now
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|naive| chrono::DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc))
        .unwrap_or(now - chrono::Duration::hours(24));

    // Use incremental mtime cutoffs whenever we already have indexed sessions so large
    // multi-GB local history archives are never re-parsed from scratch every 60 seconds.
    // On startup or manual refresh (`force_today_rescan`), always include today's logs
    // so newly added pricing rules and fresh transcripts are picked up immediately.
    let since = {
        let last = state.last_history_scan.lock().ok().and_then(|g| *g);
        let incremental = if let Some(ts) = last {
            Some(ts - chrono::Duration::minutes(2))
        } else {
            state
                .session_index
                .lock()
                .ok()
                .and_then(|idx| {
                    idx.search(&toprail_core::SessionSearchQuery {
                        text: None,
                        agent_id: None,
                        project_name: None,
                        limit: 1,
                        offset: 0,
                    })
                    .ok()
                })
                .and_then(|rows| rows.into_iter().next())
                .map(|latest| latest.updated_at - chrono::Duration::minutes(5))
        };
        if force_today_rescan {
            let today_cutoff = start_of_today - chrono::Duration::minutes(5);
            incremental.map(|ts| ts.min(today_cutoff))
        } else {
            incremental
        }
    };

    // Offload synchronous filesystem parsing from Tokio's async worker pool so loopback HTTP
    // and Tauri IPC stay responsive.
    let adapters = Arc::clone(&state.adapters);
    let rt_handle = tokio::runtime::Handle::current();
    let (entries, fetched_usage) = tokio::task::spawn_blocking(move || {
        rt_handle.block_on(async move {
            let entries = adapters.scan_all_session_history(since).await;
            let usage = adapters.fetch_all_usage_telemetry().await;
            (entries, usage)
        })
    })
    .await
    .unwrap_or_default();

    if let Ok(mut guard) = state.last_history_scan.lock() {
        *guard = Some(now);
    }

    let indexed_entries = if let Ok(mut index) = state.session_index.lock() {
        if !entries.is_empty() {
            let _ = index.upsert_entries(&entries);
        }
        index
            .search(&toprail_core::SessionSearchQuery {
                text: None,
                agent_id: None,
                project_name: None,
                limit: 5000,
                offset: 0,
            })
            .unwrap_or(entries)
    } else {
        entries
    };

    let merged_usage = {
        let mut map = state.agent_usage.lock().unwrap_or_else(|e| e.into_inner());
        for (id, snap) in fetched_usage {
            let merged = merge_usage_snapshot(map.get(&id), snap, now);
            map.insert(id, merged);
        }
        // Also prune any cached snapshots whose windows expired since the last refresh.
        for snap in map.values_mut() {
            snap.prune_stale_windows(now);
        }
        map.clone()
    };

    let summary = {
        let pricing = state.pricing.lock().unwrap_or_else(|e| e.into_inner());
        pricing.aggregate_from_history(&indexed_entries, merged_usage, now)
    };

    if force_today_rescan {
        let agent_windows: Vec<String> = summary
            .by_agent
            .iter()
            .map(|(id, snap)| {
                let win_desc: Vec<String> = snap
                    .windows
                    .iter()
                    .map(|w| format!("{}:{}%rem", w.id, (100.0 - w.used_percent).round() as i32))
                    .collect();
                format!(
                    "{}={:?}[{}]",
                    id.as_str(),
                    snap.cost_basis,
                    win_desc.join(",")
                )
            })
            .collect();
        tracing::info!(
            today_usd = format!("{:.2}", summary.today_usd),
            last_7d_usd = format!("{:.2}", summary.last_7d_usd),
            last_30d_usd = format!("{:.2}", summary.last_30d_usd),
            agents = %agent_windows.join(" "),
            "refreshed multi-agent usage & quota summary"
        );
    }

    if let Ok(mut guard) = state.cost_summary.lock() {
        *guard = summary.clone();
    }
    if let Some(app_handle) = app {
        let _ = app_handle.emit(EVENT_COST_UPDATED, &summary);
    }
    summary
}
