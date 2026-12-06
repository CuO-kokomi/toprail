use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::secret_scrubber::SecretRuleKind;

// ============================================================================
// Git Status (auto-synced to active agent cwd)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitFileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct GitChangedFile {
    pub path: String,
    pub status: GitFileStatus,
    pub staged: bool,
    pub insertions: Option<u32>,
    pub deletions: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct GitStatusSnapshot {
    pub is_repo: bool,
    pub repo_name: Option<String>,
    pub repo_root: Option<String>,
    pub branch: Option<String>,
    pub detached_head: bool,
    pub ahead: u32,
    pub behind: u32,
    pub staged_count: u32,
    pub unstaged_count: u32,
    pub untracked_count: u32,
    pub last_commit_subject: Option<String>,
    pub pinned_manually: bool,
    pub synced_session_id: Option<String>,
    pub changed_files: Vec<GitChangedFile>,
    pub updated_at: Option<DateTime<Utc>>,
}

// ============================================================================
// System Stats
// ============================================================================

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SystemStatsSnapshot {
    pub cpu_percent: f32,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    pub net_rx_bytes_per_sec: u64,
    pub net_tx_bytes_per_sec: u64,
    pub updated_at: Option<DateTime<Utc>>,
}

// ============================================================================
// Port Monitor
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ListeningPort {
    pub port: u16,
    pub protocol: String,
    pub local_addr: String,
    pub pid: u32,
    pub process_name: String,
    pub watched: bool,
}

// ============================================================================
// Docker
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct DockerContainer {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub running: bool,
    pub ports: Vec<u16>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct DockerSnapshot {
    pub daemon_available: bool,
    pub runtime_kind: Option<String>,
    pub containers: Vec<DockerContainer>,
    pub updated_at: Option<DateTime<Utc>>,
}

// ============================================================================
// Focus Timer (merged Stopwatch + Countdown + Pomodoro)
// ============================================================================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusTimerMode {
    Stopwatch,
    Countdown,
    #[default]
    Pomodoro,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PomodoroPhase {
    #[default]
    Idle,
    Focus,
    ShortBreak,
    LongBreak,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct FocusTimerState {
    pub mode: FocusTimerMode,
    pub phase: PomodoroPhase,
    pub running: bool,
    pub elapsed_secs: u64,
    pub remaining_secs: u64,
    pub target_secs: u64,
    pub completed_pomodoros: u32,
    pub work_duration_secs: u64,
    pub short_break_secs: u64,
    pub long_break_secs: u64,
}

impl Default for FocusTimerState {
    fn default() -> Self {
        Self {
            mode: FocusTimerMode::Pomodoro,
            phase: PomodoroPhase::Idle,
            running: false,
            elapsed_secs: 0,
            remaining_secs: 25 * 60,
            target_secs: 25 * 60,
            completed_pomodoros: 0,
            work_duration_secs: 25 * 60,
            short_break_secs: 5 * 60,
            long_break_secs: 15 * 60,
        }
    }
}

// ============================================================================
// Privacy-Safe Clipboard (opt-in, memory-only default)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ClipboardItem {
    pub id: String,
    pub text: String,
    pub preview: String,
    pub char_count: usize,
    pub pinned: bool,
    pub copied_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ClipboardState {
    pub enabled: bool,
    pub paused: bool,
    pub items: Vec<ClipboardItem>,
    pub skipped_secret_count: u64,
    pub last_skipped_rule: Option<SecretRuleKind>,
}

// ============================================================================
// Developer Translator (Zero-Config Free / BYOK / Local Ollama / Local CLI)
// ============================================================================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationEngineKind {
    #[default]
    FreeInstant,
    OpenAiCompatible,
    AnthropicApi,
    GeminiApi,
    OllamaLocal,
    DeepL,
    LibreTranslate,
    LocalAgentCli,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TranslationRequest {
    pub text: String,
    /// ISO / BCP-47 code (e.g. `"en"`, `"zh-CN"`, `"ja"`), or `None` for auto-detect.
    pub source_lang: Option<String>,
    pub target_lang: String,
    pub engine: TranslationEngineKind,
    pub preset_id: Option<String>,
    pub base_url: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TranslationResult {
    pub id: String,
    pub source_text: String,
    pub translated_text: String,
    pub detected_source_lang: Option<String>,
    pub target_lang: String,
    pub engine: TranslationEngineKind,
    pub model: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Local Ollama model metadata discovered from `/api/tags`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct OllamaModelInfo {
    pub name: String,
    pub parameter_size: Option<String>,
    pub quantization_level: Option<String>,
    pub size_bytes: Option<u64>,
    pub modified_at: Option<String>,
}

// ============================================================================
// Quick Launch (cross-platform editable grid)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuiltinAppRole {
    Terminal,
    FileManager,
    Browser,
    SystemMonitor,
    Editor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QuickLaunchTarget {
    BuiltinRole {
        role: BuiltinAppRole,
    },
    App {
        path_or_id: String,
        args: Vec<String>,
    },
    Url {
        url: String,
    },
    ProjectDir {
        path: String,
        open_with: Option<BuiltinAppRole>,
    },
    ActiveAgentCwd {
        open_with: BuiltinAppRole,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct QuickLaunchSlot {
    pub id: String,
    /// Optional custom label; if `None`, frontend translates the target role.
    pub label: Option<String>,
    pub icon_key: String,
    pub accent_token: String,
    pub target: QuickLaunchTarget,
}
