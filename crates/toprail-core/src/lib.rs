//! Canonical domain models, shared contracts, and core logic for Toprail.
//!
//! Design invariant: **zero localized natural-language strings** live in this crate.
//! All statuses, error codes, widget IDs, and events serialize as structured
//! `snake_case` enums/codes so the frontend i18n layer owns all user-facing copy.

pub mod activity;
pub mod agent;
pub mod approval;
pub mod config;
pub mod error;
pub mod fts;
pub mod history;
pub mod installation;
pub mod pricing;
pub mod secret_scrubber;
pub mod state_machine;
pub mod statusline_backup;
pub mod usage;
pub mod widgets;

pub use agent::{
    ActiveTool, AgentAdapter, AgentCapabilities, AgentDescriptor, AgentErrorCode, AgentId,
    AgentSession, ContextUsage, HookInstallContext, InstallChange, InstallReport, InstallStatus,
    NormalizedAgentEvent, PromptCacheWindow, RawHookEvent, SessionState, SubagentInfo,
    ToolCategory, FRESH_ERROR_PRIORITY_SECS, STALE_ERROR_ATTENTION_PRIORITY,
};
pub use approval::{
    ApprovalDecision, ApprovalRequest, QuestionAnswer, QuestionItem, QuestionOption,
    QuestionRequest,
};
pub use config::{
    config_dir, runtime_file_path, ActiveRect, AppSettings, CollapsedGlassStyle,
    CollapsedQuotaRingMode, GlassTheme, OverlayMode, PlacementMode, RightEarIconStyle,
    RuntimeConnectionInfo, WidgetConfig, WidgetId, WidgetTier, PROTOCOL_VERSION,
};
pub use error::CoreError;
pub use fts::{SessionIndex, SessionSearchQuery};
pub use history::{ResumeOptions, SessionHistoryEntry, SpawnSpec};
pub use pricing::{ModelPrice, PricingTable};
pub use secret_scrubber::{ScrubDecision, SecretRuleKind, SecretScrubber};
pub use state_machine::{FleetAggregator, HudEvent, SessionFleetState};
pub use statusline_backup::{
    legacy_statusline_backup_path, load_saved_statusline_entry, load_saved_statusline_map,
    original_statusline_path, remove_saved_statusline_entry, save_saved_statusline_map,
    store_saved_statusline, SavedStatuslineEntry, ORIGINAL_STATUSLINE_FILENAME,
};
pub use usage::{
    AgentCostBreakdown, AgentUsageSnapshot, CostBasis, CostSummary, CostWindowBreakdown,
    ModelBreakdown, ModelCostBreakdown, ProjectBreakdown, QuotaWindow, QuotaWindowKind,
    TelemetrySource, TokenTotals,
};
pub use widgets::{
    BuiltinAppRole, ClipboardItem, ClipboardState, DockerContainer, DockerSnapshot, FocusTimerMode,
    FocusTimerState, GitChangedFile, GitFileStatus, GitStatusSnapshot, ListeningPort,
    OllamaModelInfo, PomodoroPhase, QuickLaunchSlot, QuickLaunchTarget, SystemStatsSnapshot,
    TranslationEngineKind, TranslationRequest, TranslationResult,
};
