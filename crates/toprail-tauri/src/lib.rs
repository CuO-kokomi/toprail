//! Tauri v2 application bootstrap wiring `toprail-core`, `toprail-adapters`,
//! `toprail-server`, `toprail-widgets`, and `toprail-platform`.

pub mod commands;

use std::sync::{Arc, Mutex};

use toprail_adapters::AdapterRegistry;
use toprail_core::{AppSettings, CostSummary, SessionFleetState};
use toprail_platform::windowing::InteractiveRegionState;
use toprail_platform::WindowingCapability;
use toprail_widgets::clipboard::ClipboardWidgetService;
use toprail_widgets::timer::FocusTimerService;

/// Shared application state managed by Tauri IPC commands.
pub struct AppState {
    pub adapters: Arc<AdapterRegistry>,
    pub settings: Mutex<AppSettings>,
    pub fleet: Mutex<SessionFleetState>,
    pub cost_summary: Mutex<CostSummary>,
    pub interactive_region: Mutex<InteractiveRegionState>,
    pub windowing_capability: WindowingCapability,
    pub focus_timer: Mutex<FocusTimerService>,
    pub clipboard: Mutex<ClipboardWidgetService>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            adapters: Arc::new(AdapterRegistry::with_defaults()),
            settings: Mutex::new(AppSettings::default()),
            fleet: Mutex::new(SessionFleetState::default()),
            cost_summary: Mutex::new(CostSummary::default()),
            interactive_region: Mutex::new(InteractiveRegionState::default()),
            windowing_capability: toprail_platform::detect_windowing_capability(),
            focus_timer: Mutex::new(FocusTimerService::new()),
            clipboard: Mutex::new(ClipboardWidgetService::default()),
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "toprail=info".into()),
        )
        .try_init();

    tauri::Builder::default()
        .manage(AppState::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .invoke_handler(tauri::generate_handler![
            commands::get_app_settings,
            commands::update_app_settings,
            commands::get_agent_descriptors,
            commands::get_fleet_state,
            commands::get_cost_summary,
            commands::get_windowing_capability,
            commands::update_active_rect,
            commands::resolve_approval,
            commands::answer_question,
            commands::search_sessions,
            commands::get_focus_timer_state,
            commands::get_clipboard_state,
            commands::toggle_overlay_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Toprail");
}
