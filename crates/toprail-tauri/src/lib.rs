//! Tauri v2 desktop application bootstrap wiring `toprail-core`, `toprail-adapters`,
//! `toprail-server`, `toprail-widgets`, and `toprail-platform` end-to-end.

pub mod commands;
pub mod runtime;
pub mod state;
pub mod updater;

use std::sync::Arc;

use tauri::RunEvent;

use crate::state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "toprail=info".into()),
        )
        .try_init();

    #[cfg(target_os = "windows")]
    toprail_platform::windows::enable_dark_mode_menus();

    let app_state = Arc::new(AppState::new());
    let state_for_setup = Arc::clone(&app_state);
    let state_for_exit = Arc::clone(&app_state);

    let context = tauri::generate_context!();
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let context = {
        let mut context = context;
        // Install Linux surface hints or the Win32 input region before mapping
        // the topmost HUD. Never expose the full transparent rectangle at startup.
        if let Some(hud) = context
            .config_mut()
            .app
            .windows
            .iter_mut()
            .find(|w| w.label == "hud")
        {
            hud.visible = false;
        }
        context
    };

    let app = tauri::Builder::default()
        .manage(app_state)
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(move |app| {
            let handle = app.handle().clone();
            runtime::configure_hud_window(&handle, &state_for_setup);
            if let Err(err) = runtime::setup_system_tray(&handle) {
                tracing::warn!(error = %err, "failed to initialize Toprail system tray");
            }
            runtime::sync_launch_at_login(&handle, &state_for_setup);
            runtime::sync_global_shortcuts(&handle, &state_for_setup);
            runtime::start_background_services(handle, Arc::clone(&state_for_setup));
            Ok(())
        })
        .on_menu_event(|app, event| {
            runtime::handle_hud_context_menu_event(app, event);
        })
        .on_window_event(|window, event| {
            // Hide the secondary overlay instead of destroying it so re-opening is instant.
            if window.label() == "overlay" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            // Settings & Windowing
            commands::get_app_settings,
            commands::update_app_settings,
            commands::get_windowing_capability,
            commands::get_monitor_metrics,
            commands::update_active_rect,
            commands::set_hud_floating_offset,
            commands::toggle_overlay_window,
            commands::show_hud_context_menu,
            commands::get_update_status,
            commands::check_for_updates,
            commands::install_available_update,
            commands::quit_app,
            // Multi-Agent Fleet, Approvals, Questions & Cost
            commands::get_agent_descriptors,
            commands::get_fleet_state,
            commands::get_cost_summary,
            commands::session_rate,
            commands::get_token_speeds,
            commands::refresh_usage_telemetry,
            commands::resolve_approval,
            commands::answer_question,
            commands::defer_question_to_terminal,
            commands::get_reviews,
            commands::mark_review,
            commands::indexed_session,
            commands::quota_history,
            commands::focus_session,
            commands::search_sessions,
            commands::resume_session,
            // Widgets
            commands::get_git_status,
            commands::toggle_git_pin,
            commands::get_system_stats,
            commands::get_listening_ports,
            commands::kill_port,
            commands::open_external_url,
            commands::get_docker_snapshot,
            commands::control_docker_container,
            commands::get_focus_timer_state,
            commands::control_focus_timer,
            commands::get_clipboard_state,
            commands::set_clipboard_paused,
            commands::clear_clipboard_history,
            commands::toggle_clipboard_pin,
            commands::delete_clipboard_entry,
            commands::reveal_local_path,
            commands::simulate_test_approval,
            commands::read_clipboard_text,
            commands::write_clipboard_text,
            commands::capture_screenshot_ocr,
            commands::get_translation_history,
            commands::translate_text,
            commands::set_translator_api_key,
            commands::has_translator_api_key,
            commands::list_ollama_models,
            commands::get_quick_launch_slots,
            commands::save_quick_launch_slots,
            commands::launch_quick_slot,
            commands::pick_quick_launch_target,
            // Hook Installer & Doctor
            commands::get_doctor_report,
            commands::preview_agent_hook,
            commands::install_agent_hook,
            commands::uninstall_agent_hook,
        ])
        .build(context)
        .expect("error while building Toprail");

    app.run(move |_app_handle, event| {
        if matches!(event, RunEvent::Exit | RunEvent::ExitRequested { .. }) {
            state_for_exit.window_manager.stop_hover_tracking();
            state_for_exit.shutdown_server_sync();
        }
    });
}
