//! Cross-platform developer widget services for Toprail.
//!
//! Tier 2 companions: `git`, `sysinfo`, `ports`, `docker`, `timer`.
//! Tier 3 opt-in utilities: `clipboard`, `translator`, `quick_launch`.

pub mod clipboard;
pub mod docker;
pub mod git;
pub mod ports;
pub mod quick_launch;
pub mod sysinfo;
pub mod timer;
pub mod translator;

pub use clipboard::{ClipboardIngestOutcome, ClipboardMetadata, ClipboardWidgetService};
pub use docker::DockerWidgetService;
pub use git::{GitDiffStats, GitInspectionResult, GitWidgetService};
pub use ports::PortMonitorService;
pub use quick_launch::{
    QuickLaunchService, QuickLaunchValidationError, ResolvedLaunchAction, ALLOWED_URL_SCHEMES,
    MAX_QUICK_LAUNCH_SLOTS,
};
pub use sysinfo::SystemStatsService;
pub use timer::{CountdownPreset, FocusTimerService, PomodoroPreset, TimerAlert};
pub use translator::{
    builtin_provider_presets, detect_language, fetch_ollama_models, is_loopback_url,
    normalize_ollama_origin, parse_google_translate_response, parse_mymemory_response,
    parse_ollama_tags_response, ChunkCallback, HttpTranslateEngine, LocalAgentCliEngine,
    LocalCliKind, ProviderPreset, TranslateEngine, TranslatorService, DEFAULT_OLLAMA_ORIGIN,
};
