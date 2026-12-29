//! Shared application state, disk-backed preferences, and wire DTOs for `toprail-tauri`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as AsyncMutex;
use toprail_adapters::AdapterRegistry;
use toprail_core::{
    config_dir, AgentId, AgentUsageSnapshot, AppSettings, CostSummary, FleetAggregator,
    FocusTimerMode, HookInstallContext, PricingTable, QuickLaunchSlot, SessionFleetState,
    SessionIndex,
};
use toprail_platform::windowing::ToprailWindowManager;
use toprail_server::pending::PendingBroker;
use toprail_server::ServerHandle;
use toprail_widgets::{
    ClipboardWidgetService, DockerWidgetService, FocusTimerService, GitWidgetService,
    PortMonitorService, QuickLaunchService, SystemStatsService, TranslatorService,
};

// ============================================================================
// Wire DTOs mirroring `apps/desktop/src/types/protocol.ts`
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoctorCheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct DoctorCheckItem {
    pub id: String,
    pub status: DoctorCheckStatus,
    pub detail_value: Option<String>,
    pub latency_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct DoctorReport {
    pub checks: Vec<DoctorCheckItem>,
    pub server_port: Option<u16>,
    pub hook_binary_path: Option<String>,
    pub checked_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayTab {
    Sessions,
    Cost,
    Speed,
    Translator,
    Doctor,
    Settings,
    Guide,
    About,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaFocus {
    pub agent_id: String,
    pub window_id: String,
    pub window_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageRange {
    Today,
    Week,
    Month,
}

/// Keep existing ring payloads unchanged, while allowing the same route to
/// open a historical window from the widget rather than a live quota pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UsageFocus {
    Quota(QuotaFocus),
    History {
        #[serde(rename = "agentId")]
        agent_id: Option<String>,
        range: UsageRange,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenOverlayTabPayload {
    pub tab: OverlayTab,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quota_focus: Option<UsageFocus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft_text: Option<String>,
    #[serde(default)]
    pub auto_run: bool,
    #[serde(default)]
    pub focus_input: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockerContainerAction {
    Start,
    Stop,
    Restart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FocusTimerCommand {
    SetMode { mode: FocusTimerMode },
    ToggleRunning,
    Reset,
    SetCountdownSecs { secs: u64 },
    AdjustCountdownSecs { delta: i64 },
    SkipPhase,
}

/// Tracks the most recent Toprail-initiated clipboard write so the background
/// clipboard watcher skips self-writes instead of bumping an older history item to the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardSelfWrite {
    pub change_count: Option<i64>,
    pub text: String,
}

// ============================================================================
// Application State
// ============================================================================

/// Central application state shared across Tauri IPC commands and background tasks.
pub struct AppState {
    pub adapters: Arc<AdapterRegistry>,
    pub fleet: Mutex<FleetAggregator>,
    pub server_handle: Mutex<Option<ServerHandle>>,
    pub pending_broker: Mutex<Option<Arc<PendingBroker>>>,
    pub server_port: Mutex<Option<u16>>,
    pub session_index: Mutex<SessionIndex>,
    pub last_history_scan: Mutex<Option<DateTime<Utc>>>,
    pub pricing: Mutex<PricingTable>,
    pub agent_usage: Mutex<HashMap<AgentId, AgentUsageSnapshot>>,
    pub claude_cli_last_attempt: Mutex<Option<DateTime<Utc>>>,
    pub claude_cli_in_flight: AtomicBool,
    pub agy_cli_last_attempt: Mutex<Option<DateTime<Utc>>>,
    pub agy_cli_in_flight: AtomicBool,
    pub screenshot_ocr_in_flight: AtomicBool,
    pub update_status: Mutex<crate::updater::UpdateStatus>,
    pub update_in_flight: AtomicBool,
    pub hud_was_expanded: AtomicBool,
    pub overlay_positioned: AtomicBool,
    pub last_overlay_tab: Mutex<OverlayTab>,
    pub cost_summary: Mutex<CostSummary>,
    pub journal: Mutex<toprail_core::activity::Journal>,
    pub speed_cache: Mutex<toprail_adapters::speed::SpeedCache>,
    pub settings: Mutex<AppSettings>,
    pub window_manager: Arc<ToprailWindowManager>,
    pub git: Mutex<GitWidgetService>,
    pub system_stats: Arc<AsyncMutex<SystemStatsService>>,
    pub ports: Mutex<PortMonitorService>,
    pub docker: Arc<DockerWidgetService>,
    pub focus_timer: Mutex<FocusTimerService>,
    pub clipboard: Mutex<ClipboardWidgetService>,
    pub clipboard_self_write: Mutex<Option<ClipboardSelfWrite>>,
    pub translator: Arc<AsyncMutex<TranslatorService>>,
    pub quick_launch: Mutex<QuickLaunchService>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        let cfg_dir = config_dir();
        let mut settings = AppSettings::load_or_init(&cfg_dir);
        if settings.translator_preset.eq_ignore_ascii_case("openai")
            || settings.translator_preset.trim().is_empty()
        {
            let has_openai_key =
                toprail_platform::keyring::has_secret("translator:openai").unwrap_or(false);
            if settings.upgrade_legacy_translator_preset(has_openai_key) {
                tracing::info!(
                    "upgraded legacy translator_preset='openai' (no API key) to 'instant_free'"
                );
            }
        }

        let db_path = cfg_dir.join("sessions.db");
        let session_index = SessionIndex::open(&db_path).unwrap_or_else(|err| {
            tracing::warn!(error = %err, "falling back to in-memory FTS5 session index");
            SessionIndex::open_in_memory().expect("in-memory sqlite fts5")
        });

        let pricing = PricingTable::load_from_dir(&cfg_dir, Utc::now());

        let mut clipboard = ClipboardWidgetService::default();
        clipboard.set_enabled(settings.clipboard_opt_in);

        let quick_launch = load_quick_launch_from_disk(&cfg_dir)
            .and_then(|slots| QuickLaunchService::from_slots(slots).ok())
            .unwrap_or_default();

        let window_manager = Arc::new(ToprailWindowManager::new());

        Self {
            adapters: Arc::new(AdapterRegistry::with_defaults()),
            fleet: Mutex::new(FleetAggregator::new()),
            server_handle: Mutex::new(None),
            pending_broker: Mutex::new(None),
            server_port: Mutex::new(None),
            session_index: Mutex::new(session_index),
            last_history_scan: Mutex::new(None),
            pricing: Mutex::new(pricing),
            agent_usage: Mutex::new(HashMap::new()),
            claude_cli_last_attempt: Mutex::new(None),
            claude_cli_in_flight: AtomicBool::new(false),
            agy_cli_last_attempt: Mutex::new(None),
            agy_cli_in_flight: AtomicBool::new(false),
            screenshot_ocr_in_flight: AtomicBool::new(false),
            update_status: Mutex::new(crate::updater::UpdateStatus::default()),
            update_in_flight: AtomicBool::new(false),
            hud_was_expanded: AtomicBool::new(false),
            overlay_positioned: AtomicBool::new(false),
            last_overlay_tab: Mutex::new(OverlayTab::Sessions),
            cost_summary: Mutex::new(CostSummary::default()),
            journal: Mutex::new(
                toprail_core::activity::Journal::open(&cfg_dir.join("activity.db")).unwrap_or_else(
                    |_| {
                        tracing::warn!("Activity store unavailable; keeping receipts in memory");
                        toprail_core::activity::Journal::open(std::path::Path::new(":memory:"))
                            .expect("in-memory activity journal")
                    },
                ),
            ),
            speed_cache: Mutex::default(),
            settings: Mutex::new(settings),
            window_manager,
            git: Mutex::new(GitWidgetService::new()),
            system_stats: Arc::new(AsyncMutex::new(SystemStatsService::new())),
            ports: Mutex::new(PortMonitorService::new()),
            docker: Arc::new(DockerWidgetService::new()),
            focus_timer: Mutex::new(FocusTimerService::new()),
            clipboard: Mutex::new(clipboard),
            clipboard_self_write: Mutex::new(None),
            translator: Arc::new(AsyncMutex::new(TranslatorService::with_local_defaults())),
            quick_launch: Mutex::new(quick_launch),
        }
    }

    /// Builds a live [`SessionFleetState`] snapshot combining `FleetAggregator` and `PendingBroker`.
    pub fn fleet_snapshot(&self) -> SessionFleetState {
        let (approvals, questions) = self
            .pending_broker
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .map(|broker| (broker.list_approvals(), broker.list_questions()))
            .unwrap_or_default();

        self.fleet
            .lock()
            .map(|agg| agg.snapshot(approvals, questions))
            .unwrap_or_default()
    }

    pub fn current_server_port(&self) -> Option<u16> {
        self.server_port.lock().ok().and_then(|g| *g)
    }

    pub fn pending_broker(&self) -> Option<Arc<PendingBroker>> {
        self.pending_broker.lock().ok().and_then(|g| g.clone())
    }

    pub fn hook_install_context(&self, dry_run: bool) -> HookInstallContext {
        HookInstallContext {
            hook_binary_path: resolve_hook_binary_path(),
            server_port: self.current_server_port().unwrap_or(0),
            dry_run,
            enable_statusline: true,
        }
    }

    /// Marks an in-flight self-write before writing to the OS clipboard so the background
    /// watcher cannot race and ingest it before `finish_clipboard_self_write` records the count.
    pub fn begin_clipboard_self_write(&self, text: &str) {
        if let Ok(mut guard) = self.clipboard_self_write.lock() {
            *guard = Some(ClipboardSelfWrite {
                change_count: None,
                text: text.to_string(),
            });
        }
    }

    /// Records the post-write OS clipboard change count and text so the next watcher tick
    /// ignores Toprail's own copy action instead of bumping the copied item to the top.
    pub fn finish_clipboard_self_write(&self, text: String, change_count: Option<i64>) {
        if let Ok(mut guard) = self.clipboard_self_write.lock() {
            *guard = Some(ClipboardSelfWrite { change_count, text });
        }
    }

    /// Clears any pending self-write suppression (e.g. if the OS write failed).
    pub fn clear_clipboard_self_write(&self) {
        if let Ok(mut guard) = self.clipboard_self_write.lock() {
            *guard = None;
        }
    }

    /// Fast-path check before reading OS clipboard bytes: returns `true` (and consumes the
    /// suppression marker) when `observed_count` matches our recorded self-write change count.
    pub fn should_suppress_clipboard_count(&self, observed_count: Option<i64>) -> bool {
        let Some(obs) = observed_count else {
            return false;
        };
        if let Ok(mut guard) = self.clipboard_self_write.lock() {
            if let Some(ref sup) = *guard {
                if sup.change_count == Some(obs) {
                    *guard = None;
                    return true;
                }
            }
        }
        false
    }

    /// Full self-write suppression check after reading clipboard text.
    ///
    /// - When both recorded and observed change counts are present: suppresses iff equal,
    ///   otherwise clears the superseded self-write so a newer external copy is ingested.
    /// - When change counts are unavailable (e.g. Linux or mid-write race): suppresses iff
    ///   the observed text matches the self-written text.
    pub fn should_suppress_clipboard_observation(
        &self,
        observed_count: Option<i64>,
        observed_text: Option<&str>,
    ) -> bool {
        let Ok(mut guard) = self.clipboard_self_write.lock() else {
            return false;
        };
        let Some(sup) = guard.as_ref() else {
            return false;
        };

        match (sup.change_count, observed_count) {
            (Some(sc), Some(oc)) => {
                *guard = None;
                sc == oc
            }
            (None, None) => {
                if let Some(text) = observed_text {
                    if text == sup.text {
                        // On platforms without a clipboard change counter (e.g. Linux),
                        // keep suppressing while the identical self-written text stays on
                        // the clipboard; clear once any different text is observed.
                        true
                    } else {
                        *guard = None;
                        false
                    }
                } else {
                    false
                }
            }
            _ => {
                if let Some(text) = observed_text {
                    let matches = text == sup.text;
                    *guard = None;
                    matches
                } else {
                    false
                }
            }
        }
    }

    /// Applies self-write suppression and ingests an observed clipboard payload into the
    /// opt-in memory-only ring buffer, returning the updated state when it changed.
    pub fn ingest_clipboard_observation(
        &self,
        observed_count: Option<i64>,
        text: Option<String>,
        meta: &toprail_widgets::ClipboardMetadata,
    ) -> Option<toprail_core::ClipboardState> {
        if self.should_suppress_clipboard_observation(observed_count, text.as_deref()) {
            return None;
        }
        self.clipboard.lock().ok().and_then(|mut clip| {
            let outcome = clip.observe_with_metadata(text, meta);
            match outcome {
                toprail_widgets::ClipboardIngestOutcome::Stored
                | toprail_widgets::ClipboardIngestOutcome::PromotedDuplicate
                | toprail_widgets::ClipboardIngestOutcome::SkippedSecret { .. } => {
                    Some(clip.state().clone())
                }
                _ => None,
            }
        })
    }

    /// Gracefully stops the loopback server and deletes `runtime.json` on app exit.
    pub fn shutdown_server_sync(&self) {
        if let Ok(mut guard) = self.server_handle.lock() {
            // Dropping `ServerHandle` runs `trigger_shutdown_sync()` (releases pending approvals
            // fail-open 204, signals server shutdown, and removes `runtime.json`).
            let _ = guard.take();
        }
    }
}

/// Discovers the best path to the `toprail-hook` / `toprail` sidecar CLI binary.
pub fn resolve_hook_binary_path() -> PathBuf {
    let bin_name = if cfg!(target_os = "windows") {
        "toprail-hook.exe"
    } else {
        "toprail-hook"
    };

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidates: &[&str] = if cfg!(target_os = "windows") {
                &[
                    "toprail-hook.exe",
                    "toprail-hook-x86_64-pc-windows-msvc.exe",
                    "toprail-hook-aarch64-pc-windows-msvc.exe",
                    "toprail.exe",
                ]
            } else {
                &["toprail-hook", "toprail"]
            };
            for candidate in candidates {
                let sibling = dir.join(candidate);
                if toprail_core::installation::executable_file(&sibling) {
                    return sibling;
                }
            }
        }
    }

    if let Ok(path) = which::which("toprail-hook") {
        return path;
    }
    if let Ok(path) = which::which("toprail") {
        return path;
    }

    PathBuf::from(bin_name)
}

fn settings_file_path(cfg_dir: &std::path::Path) -> PathBuf {
    cfg_dir.join("settings.json")
}

fn quick_launch_file_path(cfg_dir: &std::path::Path) -> PathBuf {
    cfg_dir.join("quick_launch.json")
}

pub fn load_settings_from_disk(cfg_dir: &std::path::Path) -> Option<AppSettings> {
    let raw = std::fs::read_to_string(settings_file_path(cfg_dir)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_settings_to_disk(settings: &AppSettings) {
    let dir = config_dir();
    if std::fs::create_dir_all(&dir).is_ok() {
        if let Ok(json) = serde_json::to_string_pretty(settings) {
            let _ = std::fs::write(settings_file_path(&dir), json);
        }
    }
}

pub fn load_quick_launch_from_disk(cfg_dir: &std::path::Path) -> Option<Vec<QuickLaunchSlot>> {
    let raw = std::fs::read_to_string(quick_launch_file_path(cfg_dir)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_quick_launch_to_disk(slots: &[QuickLaunchSlot]) {
    let dir = config_dir();
    if std::fs::create_dir_all(&dir).is_ok() {
        if let Ok(json) = serde_json::to_string_pretty(slots) {
            let _ = std::fs::write(quick_launch_file_path(&dir), json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_selection_survives_the_overlay_event_without_affecting_legacy_events() {
        let legacy: OpenOverlayTabPayload = serde_json::from_str(r#"{"tab":"cost"}"#).unwrap();
        assert!(legacy.quota_focus.is_none());
        let mut event = legacy;
        event.quota_focus = Some(UsageFocus::Quota(QuotaFocus {
            agent_id: "codex".into(),
            window_id: "7d".into(),
            window_ids: vec!["5h".into(), "7d".into()],
        }));
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["quotaFocus"]["windowId"], "7d");
        assert_eq!(json["quotaFocus"]["agentId"], "codex");
        assert_eq!(json["quotaFocus"]["windowIds"][0], "5h");
        assert_eq!(
            serde_json::from_value::<OpenOverlayTabPayload>(json).unwrap(),
            event
        );
    }

    #[test]
    fn widget_period_and_agent_survive_both_usage_routes() {
        for tab in ["speed", "cost"] {
            let event = serde_json::json!({
                "tab": tab, "quotaFocus": { "agentId": "codex", "range": "month" }
            });
            let payload: OpenOverlayTabPayload = serde_json::from_value(event.clone()).unwrap();
            assert_eq!(
                serde_json::to_value(payload).unwrap()["quotaFocus"],
                event["quotaFocus"]
            );
        }
        assert!(
            serde_json::from_str::<UsageFocus>(r#"{"agentId":"codex","range":"invalid"}"#).is_err()
        );
    }

    #[test]
    fn wire_dtos_serialize_matching_frontend_protocol() {
        let cmd = FocusTimerCommand::SetCountdownSecs { secs: 900 };
        let json = serde_json::to_value(cmd).unwrap();
        assert_eq!(json["kind"], "set_countdown_secs");
        assert_eq!(json["secs"], 900);

        let tab = OverlayTab::Doctor;
        assert_eq!(serde_json::to_string(&tab).unwrap(), "\"doctor\"");
        assert_eq!(
            serde_json::to_string(&OverlayTab::Guide).unwrap(),
            "\"guide\""
        );
        assert_eq!(
            serde_json::to_string(&OverlayTab::About).unwrap(),
            "\"about\""
        );

        let act = DockerContainerAction::Restart;
        assert_eq!(serde_json::to_string(&act).unwrap(), "\"restart\"");

        let report = DoctorReport {
            checks: vec![DoctorCheckItem {
                id: "loopback_server".into(),
                status: DoctorCheckStatus::Pass,
                detail_value: Some("127.0.0.1:12345".into()),
                latency_ms: Some(2),
            }],
            server_port: Some(12345),
            hook_binary_path: Some("/usr/local/bin/toprail-hook".into()),
            checked_at: Utc::now(),
        };
        let encoded = serde_json::to_string(&report).unwrap();
        let decoded: DoctorReport = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.server_port, Some(12345));
        assert_eq!(decoded.checks[0].status, DoctorCheckStatus::Pass);
    }

    #[test]
    fn app_state_initializes_registered_agents_and_privacy_defaults() {
        let state = AppState::new();
        assert_eq!(state.adapters.descriptors().len(), AgentId::ALL.len());
        assert!(state.fleet_snapshot().sessions.is_empty());
        assert!(!resolve_hook_binary_path().as_os_str().is_empty());
    }

    #[test]
    fn clipboard_self_write_suppression_preserves_item_order() {
        let state = AppState::new();
        let meta = toprail_widgets::ClipboardMetadata::default();
        {
            let mut clip = state.clipboard.lock().unwrap();
            clip.set_enabled(true);
            clip.clear_all();
        }

        // Ingest 3 entries: newest is at index 0 -> ["third", "second", "first"].
        assert!(state
            .ingest_clipboard_observation(Some(1), Some("first".into()), &meta)
            .is_some());
        assert!(state
            .ingest_clipboard_observation(Some(2), Some("second".into()), &meta)
            .is_some());
        assert!(state
            .ingest_clipboard_observation(Some(3), Some("third".into()), &meta)
            .is_some());

        let order = || -> Vec<String> {
            state
                .clipboard
                .lock()
                .unwrap()
                .state()
                .items
                .iter()
                .map(|i| i.text.clone())
                .collect()
        };
        assert_eq!(order(), vec!["third", "second", "first"]);

        // Simulate clicking copy on old entry "first" (change_count advances to 4).
        state.begin_clipboard_self_write("first");
        state.finish_clipboard_self_write("first".into(), Some(4));

        // Fast-path count suppression in watcher must skip and preserve order.
        assert!(state.should_suppress_clipboard_count(Some(4)));
        assert_eq!(order(), vec!["third", "second", "first"]);

        // Direct observation suppression with matching change_count also preserves order.
        state.finish_clipboard_self_write("first".into(), Some(5));
        assert!(state
            .ingest_clipboard_observation(Some(5), Some("first".into()), &meta)
            .is_none());
        assert_eq!(order(), vec!["third", "second", "first"]);

        // Fallback text suppression (platforms without change_count, e.g. Linux) preserves order
        // across repeated poll ticks while the same self-written text remains on the clipboard.
        state.finish_clipboard_self_write("second".into(), None);
        assert!(state
            .ingest_clipboard_observation(None, Some("second".into()), &meta)
            .is_none());
        assert!(state
            .ingest_clipboard_observation(None, Some("second".into()), &meta)
            .is_none());
        assert_eq!(order(), vec!["third", "second", "first"]);

        // Different text clears the Linux fallback suppression and ingests normally.
        assert!(state
            .ingest_clipboard_observation(None, Some("fourth".into()), &meta)
            .is_some());
        assert_eq!(order(), vec!["fourth", "third", "second", "first"]);

        // Subsequent external copy of "first" with a new change_count promotes it normally.
        assert!(state
            .ingest_clipboard_observation(Some(6), Some("first".into()), &meta)
            .is_some());
        assert_eq!(order(), vec!["first", "fourth", "third", "second"]);
    }
}
