import { initialLocale } from '@/i18n';
import type {
  AgentDescriptor,
  AgentId,
  AppSettings,
  ApprovalRequest,
  ClipboardState,
  CostSummary,
  DockerSnapshot,
  DoctorReport,
  FocusTimerState,
  GitStatusSnapshot,
  InstallReport,
  ListeningPort,
  QuestionRequest,
  QuickLaunchSlot,
  SessionFleetState,
  SessionHistoryEntry,
  SystemStatsSnapshot,
  TranslationRequest,
  TranslationResult,
  WidgetConfig,
  WidgetId,
  WindowingCapability,
} from '@/types/protocol';

const nowIso = (offsetSecs = 0): string =>
  new Date(Date.now() + offsetSecs * 1000).toISOString();

export const PRIMARY_AGENT_IDS: readonly AgentId[] = [
  'claude_code',
  'codex',
  'opencode',
  'gemini_cli',
  'antigravity',
  'workbuddy',
  'cursor',
  'kiro',
];

export const ALL_WIDGET_IDS: readonly WidgetId[] = [
  'agent_status',
  'usage_cost',
  'session_history',
  'git_status',
  'system_stats',
  'port_monitor',
  'docker',
  'focus_timer',
  'clipboard',
  'translator',
  'quick_launch',
];

export function createDefaultWidgets(): WidgetConfig[] {
  const defaultEnabled = new Set<WidgetId>([
    'agent_status',
    'usage_cost',
    'session_history',
    'git_status',
    'system_stats',
  ]);
  return ALL_WIDGET_IDS.map((id, idx) => ({
    id,
    enabled: defaultEnabled.has(id),
    order: idx,
    settings: {},
  }));
}

export function createDefaultSettings(): AppSettings {
  return {
    locale: initialLocale,
    placement: 'floating_top',
    glass_theme: 'light',
    overlay_mode: 'centered_overlay',
    peek_notifications: true,
    peek_on_status_change: false,
    show_collapsed_quota_ring: true,
    collapsed_quota_ring_mode: 'five_hour',
    flush_collapsed_top_rounded: false,
    collapsed_glass_style: 'auto',
    right_ear_icon_style: 'minimal',
    compact_collapsed_pill: true,
    floating_offset_x: null,
    floating_offset_y: null,
    desktop_notifications: true,
    sound_effects: false,
    launch_at_login: true,
    auto_check_updates: true,
    auto_install_updates: false,
    ignored_update_version: null,
    auto_install_hooks: true,
    translator_auto_copy: false,
    clipboard_opt_in: false,
    global_shortcuts_opt_in: true,
    global_shortcuts_enabled: true,
    translator_shortcut: 'Alt+A',
    selection_translate_shortcut: 'Alt+D',
    screenshot_translate_shortcut: 'Alt+S',
    palette_shortcut: 'CommandOrControl+Shift+K',
    translator_preset: 'instant_free',
    preferred_terminal: null,
    preferred_editor: null,
    hud_monitor_id: null,
    active_widgets: createDefaultWidgets(),
  };
}

export function createDemoAgents(): AgentDescriptor[] {
  return [
    {
      id: 'claude_code',
      icon_key: 'claude_code',
      accent_token: 'agent-claude',
      installed: true,
      integration_installed: true,
      version: '2.1.42',
      binary_path: '/usr/local/bin/claude',
      capabilities: {
        live_status: true,
        tool_detail: true,
        bidirectional_approval: true,
        interactive_questions: true,
        context_window: true,
        prompt_cache_ttl: true,
        rate_limit_quota: true,
        token_cost_telemetry: true,
        session_history: true,
        session_resume: true,
        terminal_focus: true,
        subagent_tracking: true,
      },
    },
    {
      id: 'codex',
      icon_key: 'codex',
      accent_token: 'agent-codex',
      installed: true,
      integration_installed: true,
      version: '0.39.0',
      binary_path: '/opt/homebrew/bin/codex',
      capabilities: {
        live_status: true,
        tool_detail: true,
        bidirectional_approval: true,
        interactive_questions: false,
        context_window: true,
        prompt_cache_ttl: true,
        rate_limit_quota: true,
        token_cost_telemetry: true,
        session_history: true,
        session_resume: true,
        terminal_focus: true,
        subagent_tracking: false,
      },
    },
    {
      id: 'opencode',
      icon_key: 'opencode',
      accent_token: 'agent-opencode',
      installed: true,
      integration_installed: true,
      version: '1.2.15',
      binary_path: '/opt/homebrew/bin/opencode',
      capabilities: {
        live_status: true,
        tool_detail: true,
        bidirectional_approval: true,
        interactive_questions: true,
        context_window: true,
        prompt_cache_ttl: true,
        rate_limit_quota: false,
        token_cost_telemetry: true,
        session_history: true,
        session_resume: true,
        terminal_focus: true,
        subagent_tracking: true,
      },
    },
    {
      id: 'gemini_cli',
      icon_key: 'gemini_cli',
      accent_token: 'agent-gemini',
      installed: true,
      integration_installed: true,
      version: '0.18.4',
      binary_path: '/opt/homebrew/bin/gemini',
      capabilities: {
        live_status: true,
        tool_detail: true,
        bidirectional_approval: true,
        interactive_questions: false,
        context_window: true,
        prompt_cache_ttl: true,
        rate_limit_quota: true,
        token_cost_telemetry: true,
        session_history: true,
        session_resume: true,
        terminal_focus: true,
        subagent_tracking: false,
      },
    },
    {
      id: 'antigravity',
      icon_key: 'antigravity',
      accent_token: 'agent-antigravity',
      installed: true,
      integration_installed: false,
      version: '2.0.8',
      binary_path: '/usr/local/bin/agy',
      capabilities: {
        live_status: true,
        tool_detail: true,
        bidirectional_approval: false,
        interactive_questions: false,
        context_window: true,
        prompt_cache_ttl: true,
        rate_limit_quota: true,
        token_cost_telemetry: true,
        session_history: true,
        session_resume: true,
        terminal_focus: true,
        subagent_tracking: true,
      },
    },
    {
      id: 'workbuddy',
      icon_key: 'workbuddy',
      accent_token: 'agent-workbuddy',
      installed: false,
      integration_installed: false,
      version: null,
      binary_path: null,
      capabilities: {
        live_status: true,
        tool_detail: true,
        bidirectional_approval: false,
        interactive_questions: false,
        context_window: true,
        prompt_cache_ttl: false,
        rate_limit_quota: true,
        token_cost_telemetry: true,
        session_history: true,
        session_resume: false,
        terminal_focus: true,
        subagent_tracking: false,
      },
    },
    {
      id: 'cursor',
      icon_key: 'cursor',
      accent_token: 'agent-cursor',
      installed: true,
      integration_installed: false,
      version: '1.1.4',
      binary_path: '/usr/local/bin/cursor',
      capabilities: {
        live_status: true,
        tool_detail: true,
        bidirectional_approval: false,
        interactive_questions: false,
        context_window: true,
        prompt_cache_ttl: false,
        rate_limit_quota: true,
        token_cost_telemetry: true,
        session_history: true,
        session_resume: false,
        terminal_focus: true,
        subagent_tracking: false,
      },
    },
    {
      id: 'kiro',
      icon_key: 'kiro',
      accent_token: 'agent-kiro',
      installed: false,
      integration_installed: false,
      version: null,
      binary_path: null,
      capabilities: {
        live_status: true,
        tool_detail: true,
        bidirectional_approval: false,
        interactive_questions: false,
        context_window: true,
        prompt_cache_ttl: false,
        rate_limit_quota: true,
        token_cost_telemetry: true,
        session_history: true,
        session_resume: false,
        terminal_focus: true,
        subagent_tracking: false,
      },
    },
  ];
}

export function createDemoFleet(): SessionFleetState {
  return {
    dominant_session_id: 'sess-codex-01',
    dominant_agent_id: 'codex',
    dominant_state: { kind: 'running_tool' },
    active_cwd: '/Users/dev/workspace/toprail',
    updated_at: nowIso(),
    pending_approvals: [],
    pending_questions: [],
    sessions: [
      {
        id: 'sess-codex-01',
        agent_id: 'codex',
        state: { kind: 'running_tool' },
        active_tool: {
          name: 'Shell',
          category: 'shell',
          target: 'cargo test -p toprail-core',
          started_at: nowIso(-14),
        },
        cwd: '/Users/dev/workspace/toprail',
        project_name: 'toprail',
        git_branch: 'feat/multi-agent-hud',
        model: 'gpt-5.3-codex',
        pid: 48210,
        tty: '/dev/ttys003',
        transcript_path: '~/.codex/sessions/2026/rollout-01.jsonl',
        started_at: nowIso(-920),
        updated_at: nowIso(-1),
        context: {
          used_tokens: 58400,
          window_size: 200000,
          used_percent: 29,
          model: 'gpt-5.3-codex',
        },
        prompt_cache: {
          last_turn_at: nowIso(-65),
          ttl_secs: 300,
          expires_at: nowIso(235),
          cached_tokens: 46200,
        },
        subagents: [],
        last_summary: 'Verified FTS5 migration and pricing tier math.',
        turn_tokens: {
          input_tokens: 18200,
          output_tokens: 3420,
          cache_read_tokens: 46200,
          cache_write_tokens: 2100,
          reasoning_tokens: 1480,
        },
        estimated_cost_usd: 0.42,
      },
      {
        id: 'sess-claude-01',
        agent_id: 'claude_code',
        state: { kind: 'running_tool' },
        active_tool: {
          name: 'Edit',
          category: 'file_edit',
          target: 'HudShell.tsx',
          started_at: nowIso(-7),
        },
        cwd: '/Users/dev/workspace/toprail',
        project_name: 'toprail',
        git_branch: 'feat/multi-agent-hud',
        model: 'claude-sonnet-4-6',
        pid: 47914,
        tty: '/dev/ttys001',
        transcript_path: '~/.claude/projects/toprail/s-01.jsonl',
        started_at: nowIso(-1480),
        updated_at: nowIso(-2),
        context: {
          used_tokens: 82000,
          window_size: 200000,
          used_percent: 41,
          model: 'claude-sonnet-4-6',
        },
        prompt_cache: {
          last_turn_at: nowIso(-195),
          ttl_secs: 300,
          expires_at: nowIso(105),
          cached_tokens: 71800,
        },
        subagents: [
          {
            id: 'sub-1',
            label: 'ui-verifier',
            state: { kind: 'running_tool' },
            active_tool: {
              name: 'Grep',
              category: 'search',
              target: 'apps/desktop/src',
              started_at: nowIso(-4),
            },
            started_at: nowIso(-35),
          },
          {
            id: 'sub-2',
            label: 'i18n-audit',
            state: { kind: 'thinking' },
            active_tool: null,
            started_at: nowIso(-18),
          },
        ],
        last_summary: 'Wired responsive spring layout and ActiveRect observer.',
        turn_tokens: {
          input_tokens: 24500,
          output_tokens: 4180,
          cache_read_tokens: 71800,
          cache_write_tokens: 3900,
          reasoning_tokens: 0,
        },
        estimated_cost_usd: 0.68,
      },
      {
        id: 'sess-opencode-01',
        agent_id: 'opencode',
        state: { kind: 'thinking' },
        active_tool: null,
        cwd: '/Users/dev/workspace/edge-gateway',
        project_name: 'edge-gateway',
        git_branch: 'main',
        model: 'deepseek-r1',
        pid: 49012,
        tty: '/dev/ttys005',
        transcript_path: '~/.local/share/opencode/opencode.db',
        started_at: nowIso(-410),
        updated_at: nowIso(-3),
        context: {
          used_tokens: 34200,
          window_size: 128000,
          used_percent: 27,
          model: 'deepseek-r1',
        },
        prompt_cache: {
          last_turn_at: nowIso(-265),
          ttl_secs: 300,
          expires_at: nowIso(35),
          cached_tokens: 24100,
        },
        subagents: [],
        last_summary: 'Analyzing zero-copy HTTP/3 middleware streaming path.',
        turn_tokens: {
          input_tokens: 11200,
          output_tokens: 2900,
          cache_read_tokens: 24100,
          cache_write_tokens: 1200,
          reasoning_tokens: 4100,
        },
        estimated_cost_usd: 0.14,
      },
      {
        id: 'sess-gemini-01',
        agent_id: 'gemini_cli',
        state: { kind: 'waiting_user' },
        active_tool: null,
        cwd: '/Users/dev/workspace/ml-pipeline',
        project_name: 'ml-pipeline',
        git_branch: 'exp/eval-harness',
        model: 'gemini-2.5-pro',
        pid: 46100,
        tty: '/dev/ttys007',
        transcript_path: '~/.gemini/tmp/ml-pipeline/chats/session-09.json',
        started_at: nowIso(-1900),
        updated_at: nowIso(-140),
        context: {
          used_tokens: 215000,
          window_size: 1000000,
          used_percent: 22,
          model: 'gemini-2.5-pro',
        },
        prompt_cache: {
          last_turn_at: nowIso(-140),
          ttl_secs: 300,
          expires_at: nowIso(160),
          cached_tokens: 184000,
        },
        subagents: [],
        last_summary: 'Generated benchmark report for 14 evaluation suites — ready for review.',
        turn_tokens: {
          input_tokens: 42000,
          output_tokens: 6100,
          cache_read_tokens: 184000,
          cache_write_tokens: 8000,
          reasoning_tokens: 3200,
        },
        estimated_cost_usd: 0.31,
      },
      {
        id: 'sess-agy-01',
        agent_id: 'antigravity',
        state: { kind: 'running_tool' },
        active_tool: {
          name: 'verify_build',
          category: 'shell',
          target: 'vite build',
          started_at: nowIso(-5),
        },
        cwd: '/Users/dev/workspace/design-system',
        project_name: 'design-system',
        git_branch: 'tokens-v4',
        model: 'gemini-2.5-pro',
        pid: 51120,
        tty: null,
        transcript_path: '~/.gemini/antigravity/brain/conv-84f/transcript.jsonl',
        started_at: nowIso(-640),
        updated_at: nowIso(-1),
        context: {
          used_tokens: 94000,
          window_size: 1000000,
          used_percent: 9,
          model: 'gemini-2.5-pro',
        },
        prompt_cache: {
          last_turn_at: nowIso(-35),
          ttl_secs: 300,
          expires_at: nowIso(265),
          cached_tokens: 79000,
        },
        subagents: [
          {
            id: 'sub-agy-1',
            label: 'token-linter',
            state: { kind: 'running_tool' },
            active_tool: null,
            started_at: nowIso(-12),
          },
        ],
        last_summary: 'Audited CSS logical properties across 18 component tokens.',
        turn_tokens: {
          input_tokens: 15400,
          output_tokens: 2800,
          cache_read_tokens: 79000,
          cache_write_tokens: 3100,
          reasoning_tokens: 900,
        },
        estimated_cost_usd: 0.24,
      },
    ],
  };
}

export function createDemoCostSummary(): CostSummary {
  const updated = nowIso(-20);
  return {
    today_usd: 14.86,
    last_7d_usd: 86.42,
    last_30d_usd: 312.75,
    hourly_burn_rate_usd: 2.35,
    today_tokens: {
      input_tokens: 1_420_000,
      output_tokens: 286_000,
      cache_read_tokens: 8_940_000,
      cache_write_tokens: 510_000,
      reasoning_tokens: 142_000,
    },
    last_7d_tokens: {
      input_tokens: 8_240_000,
      output_tokens: 1_690_000,
      cache_read_tokens: 51_400_000,
      cache_write_tokens: 3_120_000,
      reasoning_tokens: 910_000,
    },
    pricing_updated_at: nowIso(-3600),
    updated_at: updated,
    by_agent: {
      claude_code: {
        agent_id: 'claude_code',
        windows: [
          { id: '5h', kind: { kind: 'rolling_hours', hours: 5 }, used_percent: 38, resets_at: nowIso(9420) },
          { id: '7d', kind: { kind: 'rolling_days', days: 7 }, used_percent: 24, resets_at: nowIso(388800) },
        ],
        tokens_today: {
          input_tokens: 410_000,
          output_tokens: 82_000,
          cache_read_tokens: 3_150_000,
          cache_write_tokens: 190_000,
          reasoning_tokens: 18_000,
        },
        cost_today_usd: 5.18,
        cost_basis: 'subscription_quota',
        plan_tier: 'Max 5x',
        active_model: 'claude-sonnet-4-6',
        source: 'statusline',
        updated_at: updated,
      },
      codex: {
        agent_id: 'codex',
        windows: [
          { id: '5h', kind: { kind: 'rolling_hours', hours: 5 }, used_percent: 22, resets_at: nowIso(12100) },
          { id: '7d', kind: { kind: 'rolling_days', days: 7 }, used_percent: 41, resets_at: nowIso(275000) },
        ],
        tokens_today: {
          input_tokens: 365_000,
          output_tokens: 74_000,
          cache_read_tokens: 2_210_000,
          cache_write_tokens: 110_000,
          reasoning_tokens: 54_000,
        },
        cost_today_usd: 4.12,
        cost_basis: 'subscription_quota',
        plan_tier: 'Pro',
        active_model: 'gpt-5.3-codex',
        source: 'local_logs',
        updated_at: updated,
      },
      opencode: {
        agent_id: 'opencode',
        windows: [],
        tokens_today: {
          input_tokens: 215_000,
          output_tokens: 49_000,
          cache_read_tokens: 1_120_000,
          cache_write_tokens: 68_000,
          reasoning_tokens: 36_000,
        },
        cost_today_usd: 1.94,
        cost_basis: 'api_equivalent',
        plan_tier: 'BYOK',
        active_model: 'deepseek-r1',
        source: 'local_sqlite',
        updated_at: updated,
      },
      gemini_cli: {
        agent_id: 'gemini_cli',
        windows: [
          { id: 'daily', kind: { kind: 'daily' }, used_percent: 16, resets_at: nowIso(31200) },
          { id: '7d', kind: { kind: 'rolling_days', days: 7 }, used_percent: 19, resets_at: nowIso(410000) },
        ],
        tokens_today: {
          input_tokens: 248_000,
          output_tokens: 44_000,
          cache_read_tokens: 1_410_000,
          cache_write_tokens: 78_000,
          reasoning_tokens: 21_000,
        },
        cost_today_usd: 2.08,
        cost_basis: 'api_equivalent',
        plan_tier: 'AI Pro',
        active_model: 'gemini-2.5-pro',
        source: 'local_logs',
        updated_at: updated,
      },
      antigravity: {
        agent_id: 'antigravity',
        windows: [
          { id: 'gemini_5h', kind: { kind: 'model_pool', pool_key: 'gemini_5h' }, used_percent: 28, resets_at: nowIso(11400) },
          { id: 'gemini_7d', kind: { kind: 'model_pool', pool_key: 'gemini_7d' }, used_percent: 14, resets_at: nowIso(462000) },
          { id: 'claude_5h', kind: { kind: 'model_pool', pool_key: 'claude_5h' }, used_percent: 76, resets_at: nowIso(5200) },
          { id: 'claude_7d', kind: { kind: 'model_pool', pool_key: 'claude_7d' }, used_percent: 52, resets_at: nowIso(320000) },
        ],
        tokens_today: {
          input_tokens: 182_000,
          output_tokens: 37_000,
          cache_read_tokens: 1_050_000,
          cache_write_tokens: 64_000,
          reasoning_tokens: 13_000,
        },
        cost_today_usd: 1.54,
        cost_basis: 'subscription_quota',
        plan_tier: 'Ultra',
        active_model: 'gemini-2.5-pro',
        source: 'local_logs',
        updated_at: updated,
      },
    },
    by_model: [
      {
        model: 'claude-sonnet-4-6',
        agent_id: 'claude_code',
        tokens: { input_tokens: 410_000, output_tokens: 82_000, cache_read_tokens: 3_150_000, cache_write_tokens: 190_000, reasoning_tokens: 18_000 },
        cost_usd: 5.18,
        session_count: 11,
      },
      {
        model: 'gpt-5.3-codex',
        agent_id: 'codex',
        tokens: { input_tokens: 365_000, output_tokens: 74_000, cache_read_tokens: 2_210_000, cache_write_tokens: 110_000, reasoning_tokens: 54_000 },
        cost_usd: 4.12,
        session_count: 8,
      },
      {
        model: 'gemini-2.5-pro',
        agent_id: 'gemini_cli',
        tokens: { input_tokens: 430_000, output_tokens: 81_000, cache_read_tokens: 2_460_000, cache_write_tokens: 142_000, reasoning_tokens: 34_000 },
        cost_usd: 3.62,
        session_count: 9,
      },
      {
        model: 'deepseek-r1',
        agent_id: 'opencode',
        tokens: { input_tokens: 215_000, output_tokens: 49_000, cache_read_tokens: 1_120_000, cache_write_tokens: 68_000, reasoning_tokens: 36_000 },
        cost_usd: 1.94,
        session_count: 6,
      },
    ],
    by_project: [
      {
        project_name: 'toprail',
        cwd: '/Users/dev/workspace/toprail',
        tokens: { input_tokens: 680_000, output_tokens: 142_000, cache_read_tokens: 4_820_000, cache_write_tokens: 264_000, reasoning_tokens: 62_000 },
        cost_usd: 8.24,
        session_count: 14,
      },
      {
        project_name: 'edge-gateway',
        cwd: '/Users/dev/workspace/edge-gateway',
        tokens: { input_tokens: 310_000, output_tokens: 61_000, cache_read_tokens: 1_780_000, cache_write_tokens: 102_000, reasoning_tokens: 41_000 },
        cost_usd: 2.96,
        session_count: 8,
      },
      {
        project_name: 'ml-pipeline',
        cwd: '/Users/dev/workspace/ml-pipeline',
        tokens: { input_tokens: 248_000, output_tokens: 46_000, cache_read_tokens: 1_390_000, cache_write_tokens: 82_000, reasoning_tokens: 24_000 },
        cost_usd: 2.12,
        session_count: 6,
      },
      {
        project_name: 'design-system',
        cwd: '/Users/dev/workspace/design-system',
        tokens: { input_tokens: 182_000, output_tokens: 37_000, cache_read_tokens: 950_000, cache_write_tokens: 62_000, reasoning_tokens: 15_000 },
        cost_usd: 1.54,
        session_count: 6,
      },
    ],
    today_breakdown: {
      total_usd: 14.86,
      tokens: {
        input_tokens: 1_420_000,
        output_tokens: 286_000,
        cache_read_tokens: 8_940_000,
        cache_write_tokens: 510_000,
        reasoning_tokens: 142_000,
      },
      by_agent: [
        {
          agent_id: 'claude_code',
          tokens: { input_tokens: 410_000, output_tokens: 82_000, cache_read_tokens: 3_150_000, cache_write_tokens: 190_000, reasoning_tokens: 18_000 },
          cost_usd: 5.18,
          session_count: 11,
        },
        {
          agent_id: 'codex',
          tokens: { input_tokens: 365_000, output_tokens: 74_000, cache_read_tokens: 2_210_000, cache_write_tokens: 110_000, reasoning_tokens: 54_000 },
          cost_usd: 4.12,
          session_count: 8,
        },
        {
          agent_id: 'gemini_cli',
          tokens: { input_tokens: 248_000, output_tokens: 44_000, cache_read_tokens: 1_410_000, cache_write_tokens: 78_000, reasoning_tokens: 21_000 },
          cost_usd: 2.08,
          session_count: 5,
        },
        {
          agent_id: 'opencode',
          tokens: { input_tokens: 215_000, output_tokens: 49_000, cache_read_tokens: 1_120_000, cache_write_tokens: 68_000, reasoning_tokens: 36_000 },
          cost_usd: 1.94,
          session_count: 6,
        },
        {
          agent_id: 'antigravity',
          tokens: { input_tokens: 182_000, output_tokens: 37_000, cache_read_tokens: 1_050_000, cache_write_tokens: 64_000, reasoning_tokens: 13_000 },
          cost_usd: 1.54,
          session_count: 4,
        },
      ],
      by_model: [
        {
          model: 'claude-sonnet-4-6',
          agent_id: 'claude_code',
          tokens: { input_tokens: 410_000, output_tokens: 82_000, cache_read_tokens: 3_150_000, cache_write_tokens: 190_000, reasoning_tokens: 18_000 },
          cost_usd: 5.18,
          session_count: 11,
        },
        {
          model: 'gpt-5.3-codex',
          agent_id: 'codex',
          tokens: { input_tokens: 365_000, output_tokens: 74_000, cache_read_tokens: 2_210_000, cache_write_tokens: 110_000, reasoning_tokens: 54_000 },
          cost_usd: 4.12,
          session_count: 8,
        },
        {
          model: 'gemini-2.5-pro',
          agent_id: 'gemini_cli',
          tokens: { input_tokens: 430_000, output_tokens: 81_000, cache_read_tokens: 2_460_000, cache_write_tokens: 142_000, reasoning_tokens: 34_000 },
          cost_usd: 3.62,
          session_count: 9,
        },
        {
          model: 'deepseek-r1',
          agent_id: 'opencode',
          tokens: { input_tokens: 215_000, output_tokens: 49_000, cache_read_tokens: 1_120_000, cache_write_tokens: 68_000, reasoning_tokens: 36_000 },
          cost_usd: 1.94,
          session_count: 6,
        },
      ],
    },
    last_7d_breakdown: {
      total_usd: 86.42,
      tokens: {
        input_tokens: 8_240_000,
        output_tokens: 1_690_000,
        cache_read_tokens: 51_400_000,
        cache_write_tokens: 3_120_000,
        reasoning_tokens: 910_000,
      },
      by_agent: [
        {
          agent_id: 'claude_code',
          tokens: { input_tokens: 2_560_000, output_tokens: 512_000, cache_read_tokens: 18_400_000, cache_write_tokens: 1_120_000, reasoning_tokens: 120_000 },
          cost_usd: 31.4,
          session_count: 42,
        },
        {
          agent_id: 'codex',
          tokens: { input_tokens: 2_140_000, output_tokens: 438_000, cache_read_tokens: 12_900_000, cache_write_tokens: 680_000, reasoning_tokens: 340_000 },
          cost_usd: 24.8,
          session_count: 31,
        },
        {
          agent_id: 'gemini_cli',
          tokens: { input_tokens: 1_420_000, output_tokens: 290_000, cache_read_tokens: 8_200_000, cache_write_tokens: 480_000, reasoning_tokens: 160_000 },
          cost_usd: 12.6,
          session_count: 19,
        },
        {
          agent_id: 'opencode',
          tokens: { input_tokens: 1_180_000, output_tokens: 250_000, cache_read_tokens: 6_300_000, cache_write_tokens: 460_000, reasoning_tokens: 210_000 },
          cost_usd: 10.22,
          session_count: 22,
        },
        {
          agent_id: 'antigravity',
          tokens: { input_tokens: 940_000, output_tokens: 200_000, cache_read_tokens: 5_600_000, cache_write_tokens: 380_000, reasoning_tokens: 80_000 },
          cost_usd: 7.4,
          session_count: 14,
        },
      ],
      by_model: [
        {
          model: 'claude-sonnet-4-6',
          agent_id: 'claude_code',
          tokens: { input_tokens: 2_560_000, output_tokens: 512_000, cache_read_tokens: 18_400_000, cache_write_tokens: 1_120_000, reasoning_tokens: 120_000 },
          cost_usd: 31.4,
          session_count: 42,
        },
        {
          model: 'gpt-5.3-codex',
          agent_id: 'codex',
          tokens: { input_tokens: 2_140_000, output_tokens: 438_000, cache_read_tokens: 12_900_000, cache_write_tokens: 680_000, reasoning_tokens: 340_000 },
          cost_usd: 24.8,
          session_count: 31,
        },
        {
          model: 'gemini-2.5-pro',
          agent_id: 'gemini_cli',
          tokens: { input_tokens: 2_360_000, output_tokens: 490_000, cache_read_tokens: 13_800_000, cache_write_tokens: 860_000, reasoning_tokens: 240_000 },
          cost_usd: 20.0,
          session_count: 33,
        },
        {
          model: 'deepseek-r1',
          agent_id: 'opencode',
          tokens: { input_tokens: 1_180_000, output_tokens: 250_000, cache_read_tokens: 6_300_000, cache_write_tokens: 460_000, reasoning_tokens: 210_000 },
          cost_usd: 10.22,
          session_count: 22,
        },
      ],
    },
    last_30d_breakdown: {
      total_usd: 312.75,
      tokens: {
        input_tokens: 29_400_000,
        output_tokens: 6_180_000,
        cache_read_tokens: 184_000_000,
        cache_write_tokens: 11_200_000,
        reasoning_tokens: 3_420_000,
      },
      by_agent: [
        {
          agent_id: 'claude_code',
          tokens: { input_tokens: 9_800_000, output_tokens: 2_040_000, cache_read_tokens: 68_000_000, cache_write_tokens: 4_100_000, reasoning_tokens: 420_000 },
          cost_usd: 118.5,
          session_count: 146,
        },
        {
          agent_id: 'codex',
          tokens: { input_tokens: 7_900_000, output_tokens: 1_620_000, cache_read_tokens: 48_000_000, cache_write_tokens: 2_700_000, reasoning_tokens: 1_280_000 },
          cost_usd: 88.25,
          session_count: 108,
        },
        {
          agent_id: 'gemini_cli',
          tokens: { input_tokens: 5_100_000, output_tokens: 1_040_000, cache_read_tokens: 29_000_000, cache_write_tokens: 1_800_000, reasoning_tokens: 640_000 },
          cost_usd: 46.2,
          session_count: 72,
        },
        {
          agent_id: 'opencode',
          tokens: { input_tokens: 3_900_000, output_tokens: 860_000, cache_read_tokens: 22_000_000, cache_write_tokens: 1_450_000, reasoning_tokens: 760_000 },
          cost_usd: 34.8,
          session_count: 68,
        },
        {
          agent_id: 'antigravity',
          tokens: { input_tokens: 2_700_000, output_tokens: 620_000, cache_read_tokens: 17_000_000, cache_write_tokens: 1_150_000, reasoning_tokens: 320_000 },
          cost_usd: 25.0,
          session_count: 45,
        },
      ],
      by_model: [
        {
          model: 'claude-sonnet-4-6',
          agent_id: 'claude_code',
          tokens: { input_tokens: 7_200_000, output_tokens: 1_540_000, cache_read_tokens: 51_000_000, cache_write_tokens: 3_000_000, reasoning_tokens: 320_000 },
          cost_usd: 82.4,
          session_count: 112,
        },
        {
          model: 'gpt-5.3-codex',
          agent_id: 'codex',
          tokens: { input_tokens: 7_900_000, output_tokens: 1_620_000, cache_read_tokens: 48_000_000, cache_write_tokens: 2_700_000, reasoning_tokens: 1_280_000 },
          cost_usd: 88.25,
          session_count: 108,
        },
        {
          model: 'gemini-2.5-pro',
          agent_id: 'gemini_cli',
          tokens: { input_tokens: 7_800_000, output_tokens: 1_660_000, cache_read_tokens: 46_000_000, cache_write_tokens: 2_950_000, reasoning_tokens: 960_000 },
          cost_usd: 71.2,
          session_count: 117,
        },
        {
          model: 'claude-opus-4-6',
          agent_id: 'claude_code',
          tokens: { input_tokens: 2_600_000, output_tokens: 500_000, cache_read_tokens: 17_000_000, cache_write_tokens: 1_100_000, reasoning_tokens: 100_000 },
          cost_usd: 36.1,
          session_count: 34,
        },
        {
          model: 'deepseek-r1',
          agent_id: 'opencode',
          tokens: { input_tokens: 3_900_000, output_tokens: 860_000, cache_read_tokens: 22_000_000, cache_write_tokens: 1_450_000, reasoning_tokens: 760_000 },
          cost_usd: 34.8,
          session_count: 68,
        },
      ],
    },
  };
}

export function createDemoSessionHistory(): SessionHistoryEntry[] {
  return [
    {
      id: 'hist-01',
      agent_id: 'codex',
      cwd: '/Users/dev/workspace/toprail',
      project_name: 'toprail',
      title: 'Implement SQLite FTS5 cross-agent transcript indexer',
      snippet: 'Added incremental WAL indexing with snippet highlights across 5 agent formats.',
      model: 'gpt-5.3-codex',
      tokens: { input_tokens: 62_000, output_tokens: 14_200, cache_read_tokens: 340_000, cache_write_tokens: 19_000, reasoning_tokens: 9_800 },
      cost_usd: 1.24,
      message_count: 34,
      started_at: nowIso(-2400),
      updated_at: nowIso(-180),
      source_path: '~/.codex/sessions/2026/rollout-01.jsonl',
      resumable: true,
    },
    {
      id: 'hist-02',
      agent_id: 'claude_code',
      cwd: '/Users/dev/workspace/toprail',
      project_name: 'toprail',
      title: 'Design cross-platform Dynamic Island glass morph & widgets',
      snippet: 'Built 11 modular widget cards with pointer drag reordering and ActiveRect sync.',
      model: 'claude-sonnet-4-6',
      tokens: { input_tokens: 94_000, output_tokens: 21_600, cache_read_tokens: 612_000, cache_write_tokens: 38_000, reasoning_tokens: 0 },
      cost_usd: 1.86,
      message_count: 48,
      started_at: nowIso(-5200),
      updated_at: nowIso(-420),
      source_path: '~/.claude/projects/toprail/s-01.jsonl',
      resumable: true,
    },
    {
      id: 'hist-03',
      agent_id: 'opencode',
      cwd: '/Users/dev/workspace/edge-gateway',
      project_name: 'edge-gateway',
      title: 'Zero-copy QUIC stream backpressure and rate limiter',
      snippet: 'Replaced mutex channel with bounded ring queue; p99 dropped from 18ms to 2.1ms.',
      model: 'deepseek-r1',
      tokens: { input_tokens: 48_000, output_tokens: 11_400, cache_read_tokens: 220_000, cache_write_tokens: 14_000, reasoning_tokens: 15_000 },
      cost_usd: 0.62,
      message_count: 27,
      started_at: nowIso(-9600),
      updated_at: nowIso(-1500),
      source_path: '~/.local/share/opencode/opencode.db',
      resumable: true,
    },
    {
      id: 'hist-04',
      agent_id: 'gemini_cli',
      cwd: '/Users/dev/workspace/ml-pipeline',
      project_name: 'ml-pipeline',
      title: 'Benchmark synthetic RAG retrieval latency across 1M vectors',
      snippet: 'Evaluated HNSW efSearch sweeps and produced markdown summary table.',
      model: 'gemini-2.5-pro',
      tokens: { input_tokens: 142_000, output_tokens: 19_800, cache_read_tokens: 890_000, cache_write_tokens: 44_000, reasoning_tokens: 8_200 },
      cost_usd: 1.09,
      message_count: 19,
      started_at: nowIso(-18400),
      updated_at: nowIso(-3900),
      source_path: '~/.gemini/tmp/ml-pipeline/chats/session-09.json',
      resumable: true,
    },
    {
      id: 'hist-05',
      agent_id: 'antigravity',
      cwd: '/Users/dev/workspace/design-system',
      project_name: 'design-system',
      title: 'Migrate spacing scale to CSS logical properties for RTL readiness',
      snippet: 'Audited 42 components and verified zero layout shift in Storybook snapshots.',
      model: 'gemini-2.5-pro',
      tokens: { input_tokens: 76_000, output_tokens: 16_500, cache_read_tokens: 410_000, cache_write_tokens: 22_000, reasoning_tokens: 5_100 },
      cost_usd: 0.78,
      message_count: 22,
      started_at: nowIso(-32400),
      updated_at: nowIso(-8400),
      source_path: '~/.gemini/antigravity/brain/conv-84f/transcript.jsonl',
      resumable: true,
    },
    {
      id: 'hist-06',
      agent_id: 'claude_code',
      cwd: '/Users/dev/workspace/edge-gateway',
      project_name: 'edge-gateway',
      title: 'Harden loopback Bearer auth and DNS-rebinding Host validation',
      snippet: 'Added constant-time subtle comparison and strict localhost Host allowlist.',
      model: 'claude-opus-4-6',
      tokens: { input_tokens: 112_000, output_tokens: 24_000, cache_read_tokens: 740_000, cache_write_tokens: 52_000, reasoning_tokens: 0 },
      cost_usd: 3.45,
      message_count: 31,
      started_at: nowIso(-91000),
      updated_at: nowIso(-76000),
      source_path: '~/.claude/projects/edge-gateway/s-02.jsonl',
      resumable: true,
    },
  ];
}

export function createDemoGitStatus(): GitStatusSnapshot {
  return {
    is_repo: true,
    repo_name: 'toprail',
    repo_root: '/Users/dev/workspace/toprail',
    branch: 'feat/multi-agent-hud',
    detached_head: false,
    ahead: 2,
    behind: 0,
    staged_count: 3,
    unstaged_count: 4,
    untracked_count: 1,
    last_commit_subject: 'feat(hud): spring glass morph & prompt-cache TTL bar',
    pinned_manually: false,
    synced_session_id: 'sess-codex-01',
    updated_at: nowIso(-8),
    changed_files: [
      { path: 'apps/desktop/src/components/HudShell.tsx', status: 'modified', staged: true, insertions: 94, deletions: 18 },
      { path: 'apps/desktop/src/widgets/AgentStatusWidget.tsx', status: 'added', staged: true, insertions: 62, deletions: 0 },
      { path: 'crates/toprail-core/src/state_machine.rs', status: 'modified', staged: false, insertions: 28, deletions: 14 },
      { path: 'crates/toprail-server/src/auth.rs', status: 'modified', staged: false, insertions: 19, deletions: 10 },
    ],
  };
}

export function createDemoSystemStats(): SystemStatsSnapshot {
  return {
    cpu_percent: 23,
    memory_used_bytes: 13.4 * 1024 ** 3,
    memory_total_bytes: 24 * 1024 ** 3,
    net_rx_bytes_per_sec: 148_200,
    net_tx_bytes_per_sec: 34_600,
    updated_at: nowIso(),
  };
}

export function createDemoPorts(): ListeningPort[] {
  return [
    { port: 1420, protocol: 'tcp', local_addr: '127.0.0.1', pid: 44120, process_name: 'vite', watched: true },
    { port: 3000, protocol: 'tcp', local_addr: '127.0.0.1', pid: 45812, process_name: 'next-server', watched: true },
    { port: 5432, protocol: 'tcp', local_addr: '127.0.0.1', pid: 1204, process_name: 'postgres', watched: false },
    { port: 8080, protocol: 'tcp', local_addr: '127.0.0.1', pid: 48290, process_name: 'toprail-srv', watched: true },
  ];
}

export function createDemoDocker(): DockerSnapshot {
  return {
    daemon_available: true,
    runtime_kind: 'OrbStack',
    updated_at: nowIso(-10),
    containers: [
      { id: 'c-pg16', name: 'toprail-postgres', image: 'postgres:16-alpine', state: 'running', running: true, ports: [5432] },
      { id: 'c-redis', name: 'cache-redis', image: 'redis:7-alpine', state: 'running', running: true, ports: [6379] },
      { id: 'c-ollama', name: 'ollama-local', image: 'ollama/ollama:latest', state: 'running', running: true, ports: [11434] },
      { id: 'c-localstack', name: 'localstack-s3', image: 'localstack/localstack', state: 'exited', running: false, ports: [4566] },
    ],
  };
}

export function createDemoFocusTimer(): FocusTimerState {
  return {
    mode: 'pomodoro',
    phase: 'focus',
    running: false,
    elapsed_secs: 0,
    remaining_secs: 25 * 60,
    target_secs: 25 * 60,
    completed_pomodoros: 2,
    work_duration_secs: 25 * 60,
    short_break_secs: 5 * 60,
    long_break_secs: 15 * 60,
  };
}

export function createDemoClipboard(enabled = false): ClipboardState {
  return {
    enabled,
    paused: false,
    skipped_secret_count: 3,
    last_skipped_rule: 'open_ai_or_anthropic_key',
    items: [
      {
        id: 'clip-1',
        text: 'cargo test --workspace --all-targets',
        preview: 'cargo test --workspace --all-targets',
        char_count: 36,
        pinned: true,
        copied_at: nowIso(-120),
      },
      {
        id: 'clip-2',
        text: 'SELECT project_name, COUNT(*) FROM sessions GROUP BY project_name;',
        preview: 'SELECT project_name, COUNT(*) FROM sessions GROUP BY project_name;',
        char_count: 66,
        pinned: false,
        copied_at: nowIso(-480),
      },
      {
        id: 'clip-3',
        text: 'https://docs.rs/tauri/latest/tauri/',
        preview: 'https://docs.rs/tauri/latest/tauri/',
        char_count: 35,
        pinned: false,
        copied_at: nowIso(-1100),
      },
    ],
  };
}

export function createDemoTranslations(): TranslationResult[] {
  return [
    {
      id: 'tr-1',
      source_text: 'Non-activating overlay windows never steal keyboard focus while coding.',
      translated_text: '非激活浮层窗口在编码时绝不会抢占键盘焦点。',
      detected_source_lang: 'en',
      target_lang: 'zh-CN',
      engine: 'free_instant',
      model: null,
      created_at: nowIso(-360),
    },
    {
      id: 'tr-2',
      source_text: 'const-time bearer token verification prevents timing side-channels',
      translated_text: '定数時間のベアラートークン検証により、タイミングサイドチャネルを防止します',
      detected_source_lang: 'en',
      target_lang: 'ja',
      engine: 'open_ai_compatible',
      model: 'gpt-4.1-mini',
      created_at: nowIso(-1400),
    },
  ];
}

export function createDemoQuickLaunchSlots(): QuickLaunchSlot[] {
  return [
    {
      id: 'ql-terminal',
      label: null,
      icon_key: 'terminal',
      accent_token: 'emerald',
      target: { kind: 'builtin_role', role: 'terminal' },
    },
    {
      id: 'ql-cwd',
      label: null,
      icon_key: 'folder_code',
      accent_token: 'teal',
      target: { kind: 'active_agent_cwd', open_with: 'editor' },
    },
    {
      id: 'ql-browser',
      label: null,
      icon_key: 'globe',
      accent_token: 'sky',
      target: { kind: 'builtin_role', role: 'browser' },
    },
    {
      id: 'ql-files',
      label: null,
      icon_key: 'folder',
      accent_token: 'blue',
      target: { kind: 'builtin_role', role: 'file_manager' },
    },
    {
      id: 'ql-monitor',
      label: null,
      icon_key: 'activity',
      accent_token: 'violet',
      target: { kind: 'builtin_role', role: 'system_monitor' },
    },
    {
      id: 'ql-github',
      label: 'GitHub',
      icon_key: 'link',
      accent_token: 'amber',
      target: { kind: 'url', url: 'https://github.com' },
    },
  ];
}

export function createDemoDoctorReport(windowing: WindowingCapability): DoctorReport {
  return {
    server_port: 49321,
    hook_binary_path: '/usr/local/bin/toprail-hook',
    checked_at: nowIso(),
    checks: [
      { id: 'loopback_server', status: 'pass', detail_value: '127.0.0.1:49321', latency_ms: 1.4 },
      { id: 'runtime_token', status: 'pass', detail_value: '0600 · 256-bit', latency_ms: 0.3 },
      { id: 'hook_binary', status: 'pass', detail_value: 'toprail-hook v0.1.0', latency_ms: 3.1 },
      { id: 'windowing_backend', status: 'pass', detail_value: windowing, latency_ms: null },
      { id: 'privacy_posture', status: 'pass', detail_value: '0 third-party reads', latency_ms: null },
    ],
  };
}

export function createDemoApproval(): ApprovalRequest {
  const samples: ApprovalRequest[] = [
    {
      request_id: `apr-${Date.now()}`,
      agent_id: 'claude_code',
      session_id: 'sess-claude-01',
      tool_name: 'Bash',
      tool_category: 'shell',
      summary: 'cargo test --workspace && npm run typecheck',
      raw_args: { command: 'cargo test --workspace && npm run typecheck' },
      always_allow_rule: { tool: 'Bash', prefix: 'cargo test' },
      supports_always_allow: true,
      created_at: nowIso(),
    },
    {
      request_id: `apr-${Date.now() + 1}`,
      agent_id: 'opencode',
      session_id: 'sess-opencode-01',
      tool_name: 'WriteFile',
      tool_category: 'file_write',
      summary: 'src/middleware/quic_limiter.rs (+48 -12)',
      raw_args: { path: 'src/middleware/quic_limiter.rs' },
      always_allow_rule: { tool: 'WriteFile', dir: 'src/middleware/' },
      supports_always_allow: true,
      created_at: nowIso(),
    },
    {
      request_id: `apr-${Date.now() + 2}`,
      agent_id: 'gemini_cli',
      session_id: 'sess-gemini-01',
      tool_name: 'RunCommand',
      tool_category: 'shell',
      summary: 'pytest tests/eval_harness.py -k retrieval',
      raw_args: { cmd: 'pytest tests/eval_harness.py -k retrieval' },
      always_allow_rule: null,
      supports_always_allow: false,
      created_at: nowIso(),
    },
  ];
  return samples[Math.floor(Math.random() * samples.length)] ?? samples[0];
}

export function createDemoQuestion(): QuestionRequest {
  return {
    request_id: `q-${Date.now()}`,
    agent_id: 'opencode',
    session_id: 'sess-opencode-01',
    created_at: nowIso(),
    raw_payload: {},
    questions: [
      {
        header: 'Architecture',
        question: 'Which persistence strategy should back the local rate-limiter ring?',
        multi_select: false,
        options: [
          {
            label: 'SQLite WAL',
            description: 'Zero-dependency durable ring with FTS5 queries on disk.',
          },
          {
            label: 'Memory Ring',
            description: 'Sub-microsecond bounded VecDeque cleared on daemon restart.',
          },
          {
            label: 'Hybrid Flush',
            description: 'Hot in-memory buffer flushed asynchronously every 5 seconds.',
          },
        ],
      },
      {
        header: 'Verification',
        question: 'Select the test suites to execute before finishing this patch:',
        multi_select: true,
        options: [
          { label: 'Unit tests', description: 'Fast cargo test --lib checks.' },
          { label: 'Clippy lints', description: 'Enforce -D warnings across workspace.' },
          { label: 'Benchmarks', description: 'Validate p99 under 3ms threshold.' },
          { label: 'i18n parity', description: 'Verify 100% locale key coverage.' },
        ],
      },
    ],
  };
}

export function createDemoInstallPreview(agentId: AgentId, installed: boolean): InstallReport {
  const pathByAgent: Record<string, string> = {
    claude_code: '~/.claude/settings.json',
    codex: '~/.codex/config.toml',
    opencode: '~/.config/opencode/plugins/toprail.js',
    gemini_cli: '~/.gemini/settings.json',
    antigravity: '~/.config/toprail/adapters/antigravity.toml',
    workbuddy: '~/.workbuddy/settings.json',
    cursor: '~/.cursor/hooks.json',
    kiro: '~/.kiro/settings/hooks.json',
  };
  const filePath = pathByAgent[agentId] ?? `~/.config/${agentId}/hooks.json`;
  const diffLines =
    agentId === 'codex'
      ? [
          '  [notify]',
          '+ command = ["toprail-hook", "--agent", "codex"]',
          '+ timeout_ms = 2500',
        ]
      : [
          '  "hooks": {',
          '+   "PreToolUse": [{ "command": "toprail-hook --agent ' + agentId + ' --event pre_tool" }],',
          '+   "PostToolUse": [{ "command": "toprail-hook --agent ' + agentId + ' --event post_tool" }],',
          '+   "Notification": [{ "command": "toprail-hook --agent ' + agentId + ' --event notify" }]',
          '  }',
        ];
  return {
    agent_id: agentId,
    status: installed ? 'already_installed' : 'preview_only',
    changes: [
      {
        file_path: filePath,
        backup_path: `${filePath}.toprail.bak`,
        diff_preview: diffLines.join('\n'),
      },
    ],
  };
}

export function createMockTranslation(req: TranslationRequest): TranslationResult {
  const trimmed = req.text.trim();
  const hasCjk = /[\u4e00-\u9fff]/.test(trimmed);
  const hasKana = /[\u3040-\u30ff]/.test(trimmed);
  const detected = req.source_lang && req.source_lang !== 'auto'
    ? req.source_lang
    : hasKana
      ? 'ja'
      : hasCjk
        ? 'zh-CN'
        : 'en';

  const prefixMap: Record<string, string> = {
    en: '[EN]',
    'zh-CN': '【译文】',
    'zh-TW': '【譯文】',
    ja: '【翻訳】',
    ko: '[번역]',
    de: '[DE]',
    fr: '[FR]',
    es: '[ES]',
    'pt-BR': '[PT-BR]',
    ru: '[RU]',
  };

  const dictionary: Record<string, Record<string, string>> = {
    'zh-CN': {
      'Non-activating overlay windows never steal keyboard focus while coding.':
        '非激活浮层窗口在编码时绝不会抢占键盘焦点。',
    },
    en: {
      '非激活浮层窗口在编码时绝不会抢占键盘焦点。':
        'Non-activating overlay windows never steal keyboard focus while coding.',
    },
  };

  const translated =
    dictionary[req.target_lang]?.[trimmed] ??
    `${prefixMap[req.target_lang] ?? `[${req.target_lang}]`} ${trimmed}`;

  return {
    id: `tr-${Date.now()}`,
    source_text: trimmed,
    translated_text: translated,
    detected_source_lang: detected,
    target_lang: req.target_lang,
    engine: req.engine,
    model: req.model ?? (req.engine === 'ollama_local' ? 'qwen2.5:7b' : 'gpt-4.1-mini'),
    created_at: nowIso(),
  };
}
