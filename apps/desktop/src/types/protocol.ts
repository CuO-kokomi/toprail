/**
 * Canonical TypeScript protocol matching `crates/toprail-core` serde JSON shapes.
 *
 * Every enum/code is strictly structured `snake_case` — zero localized strings come from Rust.
 */

export type KnownAgentId =
  | 'claude_code'
  | 'codex'
  | 'opencode'
  | 'gemini_cli'
  | 'antigravity'
  | 'workbuddy'
  | 'cursor'
  | 'kiro';

export type AgentId = KnownAgentId | (string & {});

export interface AgentCapabilities {
  live_status: boolean;
  tool_detail: boolean;
  bidirectional_approval: boolean;
  interactive_questions: boolean;
  context_window: boolean;
  prompt_cache_ttl: boolean;
  rate_limit_quota: boolean;
  token_cost_telemetry: boolean;
  session_history: boolean;
  session_resume: boolean;
  terminal_focus: boolean;
  subagent_tracking: boolean;
}

export interface AgentDescriptor {
  id: AgentId;
  icon_key: string;
  accent_token: string;
  capabilities: AgentCapabilities;
  installed: boolean;
  integration_installed: boolean;
  version: string | null;
  binary_path: string | null;
}

export type AgentErrorCode =
  | 'rate_limit'
  | 'quota_exhausted'
  | 'auth_required'
  | 'auth_expired'
  | 'org_not_allowed'
  | 'context_overflow'
  | 'network_error'
  | 'tool_failed'
  | 'process_crashed'
  | 'unknown';

export type SessionState =
  | { kind: 'idle' }
  | { kind: 'thinking' }
  | { kind: 'running_tool' }
  | { kind: 'waiting_approval' }
  | { kind: 'waiting_answer' }
  | { kind: 'waiting_user' }
  | { kind: 'completed' }
  | { kind: 'error'; code: AgentErrorCode }
  | { kind: 'disconnected' };

export type ToolCategory =
  | 'shell'
  | 'file_read'
  | 'file_edit'
  | 'file_write'
  | 'search'
  | 'web'
  | 'mcp'
  | 'subagent'
  | 'other';

export interface ActiveTool {
  name: string;
  category: ToolCategory;
  target: string | null;
  started_at: string;
}

export interface PromptCacheWindow {
  last_turn_at: string;
  ttl_secs: number;
  expires_at: string;
  cached_tokens: number | null;
}

export interface ContextUsage {
  used_tokens: number | null;
  window_size: number | null;
  used_percent: number;
  model: string | null;
}

export interface SubagentInfo {
  id: string;
  label: string | null;
  state: SessionState;
  active_tool: ActiveTool | null;
  started_at: string;
}

export interface TokenTotals {
  input_tokens: number;
  output_tokens: number;
  cache_read_tokens: number;
  cache_write_tokens: number;
  reasoning_tokens: number;
}

export interface AgentSession {
  id: string;
  agent_id: AgentId;
  state: SessionState;
  active_tool: ActiveTool | null;
  cwd: string | null;
  project_name: string | null;
  git_branch: string | null;
  model: string | null;
  pid: number | null;
  tty: string | null;
  transcript_path: string | null;
  started_at: string;
  updated_at: string;
  context: ContextUsage | null;
  prompt_cache: PromptCacheWindow | null;
  subagents: SubagentInfo[];
  last_summary: string | null;
  turn_tokens: TokenTotals | null;
  estimated_cost_usd: number | null;
}

// ============================================================================
// Approvals & Questions
// ============================================================================

export interface ApprovalRequest {
  request_id: string;
  agent_id: AgentId;
  session_id: string | null;
  tool_name: string;
  tool_category: ToolCategory;
  summary: string | null;
  raw_args: unknown;
  always_allow_rule: unknown | null;
  supports_always_allow: boolean;
  created_at: string;
}

export type ApprovalDecision =
  | { decision: 'allow' }
  | { decision: 'always_allow' }
  | { decision: 'deny'; reason: string | null }
  | { decision: 'dismiss_to_terminal' };

export interface QuestionOption {
  label: string;
  description: string | null;
}

export interface QuestionItem {
  question: string;
  header: string | null;
  options: QuestionOption[];
  multi_select: boolean;
}

export interface QuestionRequest {
  request_id: string;
  agent_id: AgentId;
  session_id: string | null;
  questions: QuestionItem[];
  raw_payload: unknown;
  created_at: string;
}

export interface QuestionAnswer {
  request_id: string;
  answers: Record<string, string[]>;
}

// ============================================================================
// Usage, Quota & Cost
// ============================================================================

export type QuotaWindowKind =
  | { kind: 'rolling_hours'; hours: number }
  | { kind: 'rolling_days'; days: number }
  | { kind: 'daily' }
  | { kind: 'monthly' }
  | { kind: 'model_pool'; pool_key: string }
  | { kind: 'custom'; duration_secs: number };

export interface QuotaWindow {
  id: string;
  kind: QuotaWindowKind;
  used_percent: number;
  resets_at: string | null;
}

export type CostBasis = 'api_equivalent' | 'reported_by_agent' | 'subscription_quota';

export type TelemetrySource =
  | 'statusline'
  | 'local_logs'
  | 'local_sqlite'
  | 'official_cli'
  | 'api_key_opt_in';

export interface AgentUsageSnapshot {
  agent_id: AgentId;
  windows: QuotaWindow[];
  tokens_today: TokenTotals;
  cost_today_usd: number | null;
  cost_basis: CostBasis;
  plan_tier: string | null;
  active_model: string | null;
  source: TelemetrySource;
  updated_at: string;
}

export interface ModelBreakdown {
  unpriced?: boolean;
  model: string;
  agent_id: AgentId;
  tokens: TokenTotals;
  cost_usd: number;
  session_count: number;
}

export type ModelCostBreakdown = ModelBreakdown;

export interface AgentCostBreakdown {
  unpriced?: boolean;
  agent_id: AgentId;
  tokens: TokenTotals;
  cost_usd: number;
  session_count: number;
}

export interface SpendBucket {
  cost_usd: number;
  tokens: number;
  unpriced: boolean;
}

export interface CostWindowBreakdown {
  total_usd: number;
  tokens: TokenTotals;
  by_agent: AgentCostBreakdown[];
  by_model: ModelCostBreakdown[];
  projects_by_agent?: Record<string, ProjectBreakdown[]>;
  by_time?: Record<string, Record<string, SpendBucket>>;
}

export interface ProjectBreakdown {
  unpriced?: boolean;
  project_name: string;
  cwd: string;
  tokens: TokenTotals;
  cost_usd: number;
  session_count: number;
}

export interface CostSummary {
  today_usd: number;
  last_7d_usd: number;
  last_30d_usd: number;
  hourly_burn_rate_usd: number;
  today_tokens: TokenTotals;
  last_7d_tokens: TokenTotals;
  by_model: ModelBreakdown[];
  by_project: ProjectBreakdown[];
  by_agent: Record<string, AgentUsageSnapshot>;
  today_breakdown?: CostWindowBreakdown;
  last_7d_breakdown?: CostWindowBreakdown;
  last_30d_breakdown?: CostWindowBreakdown;
  pricing_updated_at: string | null;
  updated_at: string;
}

// ============================================================================
// History & Fleet State
// ============================================================================

export interface SessionHistoryEntry {
  id: string;
  agent_id: AgentId;
  cwd: string;
  project_name: string;
  title: string;
  snippet: string | null;
  model: string | null;
  tokens: TokenTotals;
  cost_usd: number | null;
  message_count: number;
  started_at: string;
  updated_at: string;
  source_path: string;
  resumable: boolean;
}

export interface SessionSearchQuery {
  text: string | null;
  agent_id: AgentId | null;
  project_name: string | null;
  limit: number;
  offset: number;
}

export interface ResumeOptions {
  preferred_terminal: string | null;
  extra_args: string[];
}

export interface SpawnSpec {
  program: string;
  args: string[];
  cwd: string | null;
  env: Record<string, string>;
}

export interface SessionFleetState {
  dominant_session_id: string | null;
  dominant_agent_id: AgentId | null;
  dominant_state: SessionState | null;
  sessions: AgentSession[];
  pending_approvals: ApprovalRequest[];
  pending_questions: QuestionRequest[];
  active_cwd: string | null;
  updated_at: string | null;
}

export type HudEvent =
  | { kind: 'session_completed'; agent_id: AgentId; session_id: string; elapsed_secs: number }
  | {
      kind: 'approval_requested';
      agent_id: AgentId;
      session_id: string | null;
      request_id: string;
      tool_name: string;
    }
  | {
      kind: 'question_requested';
      agent_id: AgentId;
      session_id: string | null;
      request_id: string;
    }
  | { kind: 'session_failed'; agent_id: AgentId; session_id: string; code: AgentErrorCode }
  | {
      kind: 'quota_threshold_reached';
      agent_id: AgentId;
      window_id: string;
      used_percent: number;
    };

// ============================================================================
// Settings, Widgets & Platform
// ============================================================================

export type WidgetId =
  | 'agent_status'
  | 'usage_cost'
  | 'session_history'
  | 'git_status'
  | 'system_stats'
  | 'port_monitor'
  | 'docker'
  | 'focus_timer'
  | 'clipboard'
  | 'translator'
  | 'quick_launch';

export type WidgetTier = 'core' | 'companion' | 'utility';

export interface WidgetConfig {
  id: WidgetId;
  enabled: boolean;
  order: number;
  settings: Record<string, unknown>;
}

export type PlacementMode = 'flush_top' | 'floating_top';
export type OverlayMode = 'centered_overlay' | 'inline_island';
export type GlassTheme = 'obsidian' | 'frosted' | 'ice' | 'light' | 'pure_black' | 'clear';
export type CollapsedQuotaRingMode = 'five_hour' | 'bottleneck';
export type CollapsedGlassStyle = 'auto' | GlassTheme;
export type RightEarIconStyle = 'minimal' | 'solid';

export interface AppSettings {
  locale: string;
  placement: PlacementMode;
  glass_theme: GlassTheme;
  overlay_mode: OverlayMode;
  peek_notifications: boolean;
  peek_on_status_change: boolean;
  show_collapsed_quota_ring: boolean;
  show_collapsed_quota_percent: boolean;
  capsule_labels: Partial<Record<'idle' | 'waiting_user' | 'thinking' | 'running_tool', string>>;
  capsule_text: 'status' | 'project' | 'model' | 'elapsed' | 'speed' | 'smart';
  collapsed_quota_ring_mode: CollapsedQuotaRingMode;
  right_ear_icon_style?: RightEarIconStyle;
  flush_collapsed_top_rounded: boolean;
  collapsed_glass_style: CollapsedGlassStyle;
  compact_collapsed_pill: boolean;
  floating_offset_x: number | null;
  floating_offset_y: number | null;
  desktop_notifications: boolean;
  sound_effects: boolean;
  launch_at_login: boolean;
  auto_check_updates: boolean;
  auto_install_updates: boolean;
  ignored_update_version?: string | null;
  auto_install_hooks: boolean;
  translator_auto_copy: boolean;
  clipboard_opt_in: boolean;
  global_shortcuts_opt_in: boolean;
  global_shortcuts_enabled: boolean;
  translator_shortcut: string;
  selection_translate_shortcut: string;
  screenshot_translate_shortcut: string;
  palette_shortcut: string;
  translator_preset: string;
  preferred_terminal: string | null;
  preferred_editor: string | null;
  hud_monitor_id: string | null;
  active_widgets: WidgetConfig[];
}

export interface ActiveRect {
  x: number;
  y: number;
  width: number;
  height: number;
  wants_keyboard: boolean;
  expanded: boolean;
  corner_radius?: number;
  top_ear_radius?: number;
  square_top_corners?: boolean;
  vibrancy_enabled?: boolean;
  collapsed_theme?: GlassTheme | null;
}

export interface RuntimeConnectionInfo {
  port: number;
  token: string;
  pid: number;
  started_at: string;
  protocol_version: number;
}

export type WindowingCapability =
  | 'mac_os_ns_panel'
  | 'windows_win32_topmost'
  | 'linux_wayland_layer_shell'
  | 'linux_x11_overlay'
  | 'tray_popover_fallback';

// ============================================================================
// Widget DTOs
// ============================================================================

export type GitFileStatus =
  | 'added'
  | 'modified'
  | 'deleted'
  | 'renamed'
  | 'untracked'
  | 'conflicted';

export interface GitChangedFile {
  path: string;
  status: GitFileStatus;
  staged: boolean;
  insertions: number | null;
  deletions: number | null;
}

export interface GitStatusSnapshot {
  is_repo: boolean;
  repo_name: string | null;
  repo_root: string | null;
  branch: string | null;
  detached_head: boolean;
  ahead: number;
  behind: number;
  staged_count: number;
  unstaged_count: number;
  untracked_count: number;
  last_commit_subject: string | null;
  pinned_manually: boolean;
  synced_session_id: string | null;
  changed_files: GitChangedFile[];
  updated_at: string | null;
}

export interface SystemStatsSnapshot {
  cpu_percent: number;
  memory_used_bytes: number;
  memory_total_bytes: number;
  net_rx_bytes_per_sec: number;
  net_tx_bytes_per_sec: number;
  updated_at: string | null;
}

export interface ListeningPort {
  port: number;
  protocol: string;
  local_addr: string;
  pid: number;
  process_name: string;
  watched: boolean;
}

export interface DockerContainer {
  id: string;
  name: string;
  image: string;
  state: string;
  running: boolean;
  ports: number[];
}

export interface DockerSnapshot {
  daemon_available: boolean;
  runtime_kind: string | null;
  containers: DockerContainer[];
  updated_at: string | null;
}

export type FocusTimerMode = 'stopwatch' | 'countdown' | 'pomodoro';
export type PomodoroPhase = 'idle' | 'focus' | 'short_break' | 'long_break';

export interface FocusTimerState {
  mode: FocusTimerMode;
  phase: PomodoroPhase;
  running: boolean;
  elapsed_secs: number;
  remaining_secs: number;
  target_secs: number;
  completed_pomodoros: number;
  work_duration_secs: number;
  short_break_secs: number;
  long_break_secs: number;
}

export type SecretRuleKind =
  | 'os_concealed_marker'
  | 'excluded_app'
  | 'open_ai_or_anthropic_key'
  | 'git_hub_token'
  | 'aws_access_key'
  | 'private_key_pem'
  | 'jwt_token'
  | 'bearer_token'
  | 'generic_high_entropy_secret';

export interface ClipboardItem {
  id: string;
  text: string;
  preview: string;
  char_count: number;
  pinned: boolean;
  copied_at: string;
}

export interface ClipboardState {
  enabled: boolean;
  paused: boolean;
  items: ClipboardItem[];
  skipped_secret_count: number;
  last_skipped_rule: SecretRuleKind | null;
}

export type TranslationEngineKind =
  | 'free_instant'
  | 'open_ai_compatible'
  | 'anthropic_api'
  | 'gemini_api'
  | 'ollama_local'
  | 'deep_l'
  | 'libre_translate'
  | 'local_agent_cli';

export interface TranslationRequest {
  text: string;
  source_lang: string | null;
  target_lang: string;
  engine: TranslationEngineKind;
  preset_id: string | null;
  base_url: string | null;
  model: string | null;
}

export interface TranslationResult {
  id: string;
  source_text: string;
  translated_text: string;
  detected_source_lang: string | null;
  target_lang: string;
  engine: TranslationEngineKind;
  model: string | null;
  created_at: string;
}

export interface OllamaModelInfo {
  name: string;
  parameter_size: string | null;
  quantization_level: string | null;
  size_bytes: number | null;
  modified_at: string | null;
}

export type BuiltinAppRole =
  | 'terminal'
  | 'file_manager'
  | 'browser'
  | 'system_monitor'
  | 'editor';

export type QuickLaunchTarget =
  | { kind: 'builtin_role'; role: BuiltinAppRole }
  | { kind: 'app'; path_or_id: string; args: string[] }
  | { kind: 'url'; url: string }
  | { kind: 'project_dir'; path: string; open_with: BuiltinAppRole | null }
  | { kind: 'active_agent_cwd'; open_with: BuiltinAppRole };

export interface QuickLaunchSlot {
  id: string;
  label: string | null;
  icon_key: string;
  accent_token: string;
  target: QuickLaunchTarget;
}

// ============================================================================
// Hook Installation & Diagnostics (mirroring `crates/toprail-core/src/agent.rs`)
// ============================================================================

export type InstallStatus =
  | 'installed'
  | 'already_installed'
  | 'uninstalled'
  | 'preview_only'
  | 'skipped_not_found';

export interface InstallChange {
  file_path: string;
  backup_path: string | null;
  diff_preview: string;
}

export interface InstallReport {
  agent_id: AgentId;
  status: InstallStatus;
  changes: InstallChange[];
}

export type DoctorCheckStatus = 'pass' | 'warn' | 'fail';

export interface DoctorCheckItem {
  id: string;
  status: DoctorCheckStatus;
  detail_value: string | null;
  latency_ms: number | null;
}

export interface DoctorReport {
  checks: DoctorCheckItem[];
  server_port: number | null;
  hook_binary_path: string | null;
  checked_at: string;
}

export interface MonitorMetrics {
  id: string;
  origin_x: number;
  origin_y: number;
  width_logical: number;
  height_logical: number;
  scale_factor: number;
  has_hardware_notch: boolean;
  top_safe_inset: number;
  notch_width_logical: number;
  notch_height_logical: number;
}

export type OverlayTab =
  | 'sessions'
  | 'cost'
  | 'speed'
  | 'translator'
  | 'doctor'
  | 'settings'
  | 'guide'
  | 'about';

// Cross-window selection contains only IDs. The receiving view reads current
// values from its own usage snapshot instead of displaying stale percentages.
export interface QuotaFocus {
  agentId: AgentId;
  windowId: string;
  windowIds: string[];
}

/** History filters and live ring targets travel over the same legacy IPC key. */
export type UsageFocus = QuotaFocus | { agentId: AgentId | null; range: 'today' | 'week' | 'month' };

export interface OpenOverlayTabPayload {
  tab: OverlayTab;
  quotaFocus?: UsageFocus;
  draftText?: string | null;
  autoRun?: boolean;
  focusInput?: boolean;
}

export interface ContextMenuLocaleOption {
  code: string;
  label: string;
}

export type UpdatePhase =
  | 'idle'
  | 'checking'
  | 'up_to_date'
  | 'available'
  | 'downloading'
  | 'verifying'
  | 'installing'
  | 'ready_to_restart'
  | 'error';

export interface UpdateStatus {
  current_version: string;
  phase: UpdatePhase;
  latest_version: string | null;
  release_notes: string | null;
  release_url: string | null;
  published_at: string | null;
  asset_name: string | null;
  asset_url: string | null;
  checksum_url: string | null;
  downloaded_bytes: number;
  total_bytes: number | null;
  progress_percent: number | null;
  last_checked_at: string | null;
  error: string | null;
}

export interface ContextMenuLabels {
  sessions: string;
  cost: string;
  translator: string;
  doctor: string;
  settings: string;
  glass_theme_menu: string;
  collapsed_glass_menu: string;
  collapsed_glass_auto: string;
  placement_flush_top: string;
  placement_floating_top: string;
  glass_obsidian: string;
  glass_frosted: string;
  glass_ice: string;
  glass_light: string;
  glass_pure_black: string;
  glass_clear: string;
  flush_corners_rounded: string;
  compact_collapsed_pill: string;
  reset_floating_position: string;
  peek_on_status_change: string;
  language: string;
  guide: string;
  about: string;
  quit: string;
  locales: ContextMenuLocaleOption[];
}
export type DockerContainerAction = 'start' | 'stop' | 'restart';
export type FocusTimerCommand =
  | { kind: 'set_mode'; mode: FocusTimerMode }
  | { kind: 'toggle_running' }
  | { kind: 'reset' }
  | { kind: 'set_countdown_secs'; secs: number }
  | { kind: 'adjust_countdown_secs'; delta: number }
  | { kind: 'skip_phase' };

