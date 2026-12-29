import { longQuotaWindow } from '@/lib/capsule';
import { version as appVersion } from '../../package.json';
import type { Review, QuotaPoint } from '@/lib/activity';
import { createDemoSpeedReport } from '@/lib/demoSpeed';
import type { SpeedRange, SpeedReport } from '@/lib/speed';
import { invoke } from '@tauri-apps/api/core';
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event';
import {
  createDefaultSettings,
  createDemoAgents,
  createDemoClipboard,
  createDemoCostSummary,
  createDemoDocker,
  createDemoDoctorReport,
  createDemoFleet,
  createDemoFocusTimer,
  createDemoGitStatus,
  createDemoInstallPreview,
  createDemoPorts,
  createDemoQuickLaunchSlots,
  createDemoSessionHistory,
  createDemoSystemStats,
  createDemoTranslations,
  createMockTranslation,
} from '@/lib/mockData';
import type {
  ActiveRect,
  AgentDescriptor,
  AgentId,
  AppSettings,
  ApprovalDecision,
  ClipboardState,
  ContextMenuLabels,
  CostSummary,
  DockerContainerAction,
  DockerSnapshot,
  DoctorReport,
  FocusTimerCommand,
  FocusTimerState,
  GitStatusSnapshot,
  HudEvent,
  InstallReport,
  ListeningPort,
  MonitorMetrics,
  OllamaModelInfo,
  OpenOverlayTabPayload,
  OverlayTab,
  QuestionAnswer,
  QuickLaunchSlot,
  SessionFleetState,
  SessionHistoryEntry,
  SessionSearchQuery,
  SystemStatsSnapshot,
  TranslationRequest,
  TranslationResult,
  UpdateStatus,
  WindowingCapability,
} from '@/types/protocol';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

// Native failures must never turn into demo agents, sample quotas, or a simulated install.
async function liveInvoke<T>(cmd: string, args: Record<string, unknown> | undefined, demo: () => T): Promise<T> {
  return isTauriRuntime() ? invoke<T>(cmd, args) : demo();
}

async function safeInvoke<T>(
  cmd: string,
  args: Record<string, unknown> | undefined,
  fallback: () => T,
): Promise<T> {
  if (!isTauriRuntime()) {
    return fallback();
  }
  try {
    return await invoke<T>(cmd, args);
  } catch {
    return fallback();
  }
}

// ============================================================================
// Browser Preview In-Memory State (used ONLY when `!isTauriRuntime()`)
// ============================================================================

interface DemoBackendState {
  settings: AppSettings;
  agents: AgentDescriptor[];
  fleet: SessionFleetState;
  costSummary: CostSummary;
  history: SessionHistoryEntry[];
  git: GitStatusSnapshot;
  sys: SystemStatsSnapshot;
  ports: ListeningPort[];
  docker: DockerSnapshot;
  timer: FocusTimerState;
  clipboard: ClipboardState;
  translations: TranslationResult[];
  quickLaunch: QuickLaunchSlot[];
  windowing: WindowingCapability;
}

let demoState: DemoBackendState | null = null;

function getDemoState(): DemoBackendState {
  if (!demoState) {
    const settings = createDefaultSettings();
    demoState = {
      settings,
      agents: createDemoAgents(),
      fleet: createDemoFleet(),
      costSummary: createDemoCostSummary(),
      history: createDemoSessionHistory(),
      git: createDemoGitStatus(),
      sys: createDemoSystemStats(),
      ports: createDemoPorts(),
      docker: createDemoDocker(),
      timer: createDemoFocusTimer(),
      clipboard: createDemoClipboard(settings.clipboard_opt_in),
      translations: createDemoTranslations(),
      quickLaunch: createDemoQuickLaunchSlots(),
      windowing: 'mac_os_ns_panel',
    };
  }
  return demoState;
}

export interface BridgeEventHandlers {
  onReviewsUpdated?: () => void;
  onHistoryUpdated?: () => void;
  onPin?: (pin: { id: string | null; agent?: AgentId }) => void;
  onFleetUpdated?: (fleet: SessionFleetState) => void;
  onHudEvent?: (event: HudEvent) => void;
  onCostUpdated?: (summary: CostSummary) => void;
  onHoverChanged?: (inside: boolean) => void;
  onMonitorChanged?: (metrics: MonitorMetrics) => void;
  onOpenOverlay?: (tab: OverlayTab) => void;
  onOpenOverlayTab?: (payload: OpenOverlayTabPayload) => void;
  onClipboardUpdated?: (clipboard: ClipboardState) => void;
  onSettingsUpdated?: (settings: AppSettings) => void;
  onHudContextAction?: (action: string) => void;
  onUpdateStatus?: (status: UpdateStatus) => void;
}

export const tauriBridge = {
  broadcastPin(id: string | null, agent?: AgentId) {
    if (isTauriRuntime()) void emit('toprail://pin', { id, agent }).catch(() => undefined);
  },
  reviews() {
    return invoke<{ rows: Review[]; persistent: boolean }>('get_reviews');
  },
  markReview(id: number, handled: boolean) {
    return invoke<boolean>('mark_review', { id, handled });
  },
  indexedSession(agentId: AgentId, entryId: string) {
    return liveInvoke<SessionHistoryEntry | null>('indexed_session', { agentId, entryId }, () =>
      getDemoState().history.find(e => e.id === entryId && e.agent_id === agentId) ?? null);
  },
  sessionRate(agentId: AgentId, sessionId: string) {
    return liveInvoke<number | null>('session_rate', { agentId, sessionId }, () =>
      agentId === 'codex' ? 74.5 : agentId === 'claude_code' ? 93.1 : null);
  },
  quotaHistory(agentId: AgentId, windowId: string) {
    return liveInvoke<QuotaPoint[]>('quota_history', { agentId, windowId }, () => {
      const w = getDemoState().costSummary.by_agent[agentId]?.windows.find(p => p.id === windowId);
      if (!w) return [];
      const last = Date.now();
      const weekly = longQuotaWindow(w);
      return [16, 14, 10, 9, 9, 5, 4, 1, 0].map((v, i) => ({
        at: last - (8 - i) * 60000 * (weekly ? 150 : 7),
        used: Math.max(0, w.used_percent - v * (weekly ? .2 : 1)),
        reset: w.resets_at ? Date.parse(w.resets_at) : null,
      }));
    });
  },
  isTauri: isTauriRuntime,

  // --------------------------------------------------------------------------
  // Settings & Windowing
  // --------------------------------------------------------------------------

  getAppSettings(): Promise<AppSettings> {
    return safeInvoke('get_app_settings', undefined, () => structuredClone(getDemoState().settings));
  },

  updateAppSettings(settings: AppSettings): Promise<AppSettings> {
    return safeInvoke('update_app_settings', { settings }, () => {
      const state = getDemoState();
      state.settings = structuredClone(settings);
      state.clipboard.enabled = settings.clipboard_opt_in;
      return structuredClone(state.settings);
    });
  },

  getWindowingCapability(): Promise<WindowingCapability> {
    return safeInvoke('get_windowing_capability', undefined, () => getDemoState().windowing);
  },

  getMonitorMetrics(): Promise<MonitorMetrics | null> {
    return safeInvoke('get_monitor_metrics', undefined, () =>
      typeof window !== 'undefined'
        ? {
            id: 'browser-preview',
            origin_x: 0,
            origin_y: 0,
            width_logical: window.innerWidth,
            height_logical: window.innerHeight,
            scale_factor: window.devicePixelRatio || 1,
            has_hardware_notch: false,
            top_safe_inset: 0,
            notch_width_logical: 0,
            notch_height_logical: 0,
          }
        : null,
    );
  },

  setActiveRect(rect: ActiveRect): Promise<void> {
    if (!isTauriRuntime()) {
      return Promise.resolve();
    }
    return invoke<void>('update_active_rect', { rect }).catch(() => undefined);
  },

  setHudFloatingOffset(
    offsetX: number | null,
    offsetY: number | null,
    persist: boolean,
  ): Promise<void> {
    if (!isTauriRuntime()) {
      if (persist) {
        const state = getDemoState();
        state.settings.floating_offset_x = offsetX;
        state.settings.floating_offset_y = offsetY;
      }
      return Promise.resolve();
    }
    return invoke<void>('set_hud_floating_offset', {
      offsetX,
      offsetY,
      persist,
    }).catch(() => undefined);
  },

  toggleOverlayWindow(
    visible: boolean,
    tab?: OverlayTab,
    options?: Omit<OpenOverlayTabPayload, 'tab'>,
  ): Promise<void> {
    if (!isTauriRuntime()) {
      return Promise.resolve();
    }
    return invoke<void>('toggle_overlay_window', {
      visible,
      tab: tab ?? null,
      draftText: options?.draftText ?? null,
      autoRun: options?.autoRun ?? null,
      focusInput: options?.focusInput ?? null,
      quotaFocus: options?.quotaFocus ?? null,
    }).catch(() => undefined);
  },

  showHudContextMenu(labels: ContextMenuLabels): Promise<void> {
    if (!isTauriRuntime()) {
      return Promise.resolve();
    }
    return invoke<void>('show_hud_context_menu', { labels }).catch(() => undefined);
  },

  quitApp(): Promise<void> {
    if (!isTauriRuntime()) {
      return Promise.resolve();
    }
    return invoke<void>('quit_app').catch(() => undefined);
  },

  // --------------------------------------------------------------------------
  // Multi-Agent Fleet, Approvals, Questions & Cost
  // --------------------------------------------------------------------------

  getAgentDescriptors(): Promise<AgentDescriptor[]> {
    return liveInvoke('get_agent_descriptors', undefined, () =>
      structuredClone(getDemoState().agents),
    );
  },

  getFleetState(): Promise<SessionFleetState> {
    return liveInvoke('get_fleet_state', undefined, () => structuredClone(getDemoState().fleet));
  },

  getTokenSpeeds(range: SpeedRange): Promise<SpeedReport> {
    return liveInvoke('get_token_speeds', { range }, () => createDemoSpeedReport(range));
  },

  getCostSummary(): Promise<CostSummary> {
    return liveInvoke('get_cost_summary', undefined, () =>
      structuredClone(getDemoState().costSummary),
    );
  },

  refreshUsageTelemetry(agentId?: AgentId): Promise<CostSummary> {
    return liveInvoke('refresh_usage_telemetry', { agentId: agentId ?? null }, () => {
      const state = getDemoState();
      state.costSummary.updated_at = new Date().toISOString();
      return structuredClone(state.costSummary);
    });
  },

  resolveApproval(requestId: string, decision: ApprovalDecision): Promise<boolean> {
    if (isTauriRuntime()) {
      return invoke<boolean>('resolve_approval', { requestId, decision });
    }
    // The browser simulator can enqueue new requests directly in the UI store.
    const fleet = getDemoState().fleet;
    fleet.pending_approvals = fleet.pending_approvals.filter((r) => r.request_id !== requestId);
    return Promise.resolve(true);
  },

  answerQuestion(answer: QuestionAnswer): Promise<boolean> {
    return safeInvoke('answer_question', { answer }, () => {
      const state = getDemoState();
      const idx = state.fleet.pending_questions.findIndex((q) => q.request_id === answer.request_id);
      if (idx >= 0) {
        state.fleet.pending_questions.splice(idx, 1);
        return true;
      }
      return false;
    });
  },

  deferQuestionToTerminal(requestId: string, sessionId: string | null): Promise<boolean> {
    return safeInvoke('defer_question_to_terminal', { requestId, sessionId }, () => {
      const state = getDemoState();
      state.fleet.pending_questions = state.fleet.pending_questions.filter(
        (q) => q.request_id !== requestId,
      );
      return true;
    });
  },

  focusSession(sessionId: string, agentId?: AgentId): Promise<boolean> {
    return liveInvoke('focus_session', { sessionId, agentId }, () => true).catch(() => false);
  },

  searchSessions(query: SessionSearchQuery): Promise<SessionHistoryEntry[]> {
    return liveInvoke('search_sessions', { query }, () => {
      const state = getDemoState();
      const text = query.text?.trim().toLowerCase() ?? '';
      return state.history
        .filter((entry) => {
          if (query.agent_id && entry.agent_id !== query.agent_id) return false;
          if (query.project_name && entry.project_name !== query.project_name) return false;
          if (!text) return true;
          return (
            entry.title.toLowerCase().includes(text) ||
            entry.project_name.toLowerCase().includes(text) ||
            (entry.snippet?.toLowerCase().includes(text) ?? false) ||
            (entry.model?.toLowerCase().includes(text) ?? false)
          );
        })
        .slice(query.offset, query.offset + query.limit);
    });
  },

  resumeSession(entryId: string, agentId?: AgentId): Promise<boolean> {
    return liveInvoke('resume_session', { entryId, agentId }, () => true).catch(() => false);
  },

  // --------------------------------------------------------------------------
  // Widgets: Git, System, Ports, Docker, Timer, Clipboard, Translator, Launch
  // --------------------------------------------------------------------------

  getGitStatus(cwd?: string | null): Promise<GitStatusSnapshot> {
    return safeInvoke('get_git_status', { cwd: cwd ?? null }, () =>
      structuredClone(getDemoState().git),
    );
  },

  toggleGitPin(pinned: boolean, repoRoot: string | null): Promise<GitStatusSnapshot> {
    return safeInvoke('toggle_git_pin', { pinned, repoRoot }, () => {
      const state = getDemoState();
      state.git.pinned_manually = pinned;
      return structuredClone(state.git);
    });
  },

  getSystemStats(): Promise<SystemStatsSnapshot> {
    return safeInvoke('get_system_stats', undefined, () => {
      const state = getDemoState();
      // Subtle organic jitter in demo mode so the HUD feels alive.
      const jitter = (base: number, spread: number, min: number, max: number) =>
        Math.max(min, Math.min(max, base + (Math.random() - 0.5) * spread));
      state.sys = {
        ...state.sys,
        cpu_percent: Math.round(jitter(state.sys.cpu_percent, 6, 6, 84)),
        net_rx_bytes_per_sec: Math.round(jitter(state.sys.net_rx_bytes_per_sec, 65_000, 2_400, 920_000)),
        net_tx_bytes_per_sec: Math.round(jitter(state.sys.net_tx_bytes_per_sec, 22_000, 800, 320_000)),
        updated_at: new Date().toISOString(),
      };
      return structuredClone(state.sys);
    });
  },

  getListeningPorts(): Promise<ListeningPort[]> {
    return safeInvoke('get_listening_ports', undefined, () => structuredClone(getDemoState().ports));
  },

  killPort(pid: number, port: number): Promise<boolean> {
    return safeInvoke('kill_port', { pid, port }, () => {
      const state = getDemoState();
      state.ports = state.ports.filter((p) => p.port !== port);
      return true;
    });
  },

  openExternalUrl(url: string): Promise<void> {
    return safeInvoke('open_external_url', { url }, () => {
      if (typeof window !== 'undefined' && /^https?:\/\//i.test(url)) {
        window.open(url, '_blank', 'noopener,noreferrer');
      }
    });
  },

  getDockerSnapshot(): Promise<DockerSnapshot> {
    return safeInvoke('get_docker_snapshot', undefined, () =>
      structuredClone(getDemoState().docker),
    );
  },

  controlDockerContainer(id: string, action: DockerContainerAction): Promise<DockerSnapshot> {
    return safeInvoke('control_docker_container', { id, action }, () => {
      const state = getDemoState();
      state.docker.containers = state.docker.containers.map((c) => {
        if (c.id !== id) return c;
        if (action === 'stop') return { ...c, running: false, state: 'exited' };
        return { ...c, running: true, state: 'running' };
      });
      state.docker.updated_at = new Date().toISOString();
      return structuredClone(state.docker);
    });
  },

  getFocusTimerState(): Promise<FocusTimerState> {
    return safeInvoke('get_focus_timer_state', undefined, () =>
      structuredClone(getDemoState().timer),
    );
  },

  controlFocusTimer(command: FocusTimerCommand): Promise<FocusTimerState> {
    return safeInvoke('control_focus_timer', { command }, () => {
      const state = getDemoState();
      const t = { ...state.timer };
      switch (command.kind) {
        case 'set_mode': {
          t.mode = command.mode;
          t.running = false;
          t.elapsed_secs = 0;
          if (command.mode === 'pomodoro') {
            t.phase = 'focus';
            t.target_secs = t.work_duration_secs;
            t.remaining_secs = t.work_duration_secs;
          } else if (command.mode === 'countdown') {
            t.phase = 'idle';
            t.target_secs = t.target_secs > 0 ? t.target_secs : 15 * 60;
            t.remaining_secs = t.target_secs;
          } else {
            t.phase = 'idle';
            t.remaining_secs = 0;
          }
          break;
        }
        case 'toggle_running': {
          t.running = !t.running;
          if (t.mode === 'pomodoro' && t.phase === 'idle') {
            t.phase = 'focus';
          }
          break;
        }
        case 'reset': {
          t.running = false;
          t.elapsed_secs = 0;
          if (t.mode === 'pomodoro') {
            t.remaining_secs =
              t.phase === 'short_break'
                ? t.short_break_secs
                : t.phase === 'long_break'
                  ? t.long_break_secs
                  : t.work_duration_secs;
          } else if (t.mode === 'countdown') {
            t.remaining_secs = t.target_secs;
          }
          break;
        }
        case 'set_countdown_secs': {
          t.running = false;
          t.target_secs = Math.max(60, command.secs);
          t.remaining_secs = t.target_secs;
          break;
        }
        case 'adjust_countdown_secs': {
          const next = Math.max(60, Math.min(180 * 60, t.remaining_secs + command.delta));
          t.remaining_secs = next;
          if (!t.running) {
            t.target_secs = next;
          }
          break;
        }
        case 'skip_phase': {
          t.running = false;
          if (t.phase === 'focus') {
            t.completed_pomodoros += 1;
            const isLong = t.completed_pomodoros % 4 === 0;
            t.phase = isLong ? 'long_break' : 'short_break';
            t.remaining_secs = isLong ? t.long_break_secs : t.short_break_secs;
            t.target_secs = t.remaining_secs;
          } else {
            t.phase = 'focus';
            t.remaining_secs = t.work_duration_secs;
            t.target_secs = t.work_duration_secs;
          }
          break;
        }
      }
      state.timer = t;
      return structuredClone(t);
    });
  },

  getClipboardState(): Promise<ClipboardState> {
    return safeInvoke('get_clipboard_state', undefined, () =>
      structuredClone(getDemoState().clipboard),
    );
  },

  setClipboardPaused(paused: boolean): Promise<ClipboardState> {
    return safeInvoke('set_clipboard_paused', { paused }, () => {
      const state = getDemoState();
      state.clipboard.paused = paused;
      return structuredClone(state.clipboard);
    });
  },

  clearClipboardHistory(): Promise<ClipboardState> {
    return safeInvoke('clear_clipboard_history', undefined, () => {
      const state = getDemoState();
      state.clipboard.items = state.clipboard.items.filter((i) => i.pinned);
      return structuredClone(state.clipboard);
    });
  },

  toggleClipboardPin(id: string): Promise<ClipboardState> {
    return safeInvoke('toggle_clipboard_pin', { id }, () => {
      const state = getDemoState();
      state.clipboard.items = state.clipboard.items.map((item) =>
        item.id === id ? { ...item, pinned: !item.pinned } : item,
      );
      return structuredClone(state.clipboard);
    });
  },

  deleteClipboardEntry(id: string): Promise<ClipboardState> {
    return safeInvoke('delete_clipboard_entry', { id }, () => {
      const state = getDemoState();
      state.clipboard.items = state.clipboard.items.filter((item) => item.id !== id);
      return structuredClone(state.clipboard);
    });
  },

  revealLocalPath(path: string): Promise<void> {
    return safeInvoke('reveal_local_path', { path }, () => undefined);
  },

  simulateTestApproval(): Promise<void> {
    return safeInvoke('simulate_test_approval', undefined, () => undefined);
  },

  writeClipboardText(text: string): Promise<boolean> {
    if (isTauriRuntime()) {
      return invoke<boolean>('write_clipboard_text', { text }).catch(() => {
        if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
          return navigator.clipboard
            .writeText(text)
            .then(() => true)
            .catch(() => false);
        }
        return false;
      });
    }
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      return navigator.clipboard
        .writeText(text)
        .then(() => true)
        .catch(() => true);
    }
    return Promise.resolve(true);
  },

  copyText(text: string): Promise<boolean> {
    return this.writeClipboardText(text);
  },

  readClipboardText(): Promise<string> {
    if (isTauriRuntime()) {
      return invoke<string>('read_clipboard_text').catch(() => {
        if (typeof navigator !== 'undefined' && navigator.clipboard?.readText) {
          return navigator.clipboard.readText().catch(() => '');
        }
        return '';
      });
    }
    if (typeof navigator !== 'undefined' && navigator.clipboard?.readText) {
      return navigator.clipboard.readText().catch(() => '');
    }
    return Promise.resolve('');
  },

  captureScreenshotOcr(): Promise<string | null> {
    if (!isTauriRuntime()) {
      return Promise.resolve(null);
    }
    return invoke<string | null>('capture_screenshot_ocr').catch(() => null);
  },

  getTranslationHistory(): Promise<TranslationResult[]> {
    return safeInvoke('get_translation_history', undefined, () =>
      structuredClone(getDemoState().translations),
    );
  },

  translateText(request: TranslationRequest): Promise<TranslationResult> {
    if (isTauriRuntime()) {
      return invoke<TranslationResult>('translate_text', { request });
    }
    const state = getDemoState();
    const result = createMockTranslation(request);
    state.translations = [result, ...state.translations].slice(0, 20);
    return Promise.resolve(result);
  },

  setTranslatorApiKey(presetId: string, apiKey: string): Promise<boolean> {
    return safeInvoke('set_translator_api_key', { presetId, apiKey }, () => {
      try {
        if (apiKey.trim()) {
          localStorage.setItem(`toprail_demo_key_${presetId}`, '1');
        } else {
          localStorage.removeItem(`toprail_demo_key_${presetId}`);
        }
      } catch {
        // ignore storage errors in headless previews
      }
      return true;
    });
  },

  hasTranslatorApiKey(presetId: string): Promise<boolean> {
    return safeInvoke('has_translator_api_key', { presetId }, () => {
      try {
        return localStorage.getItem(`toprail_demo_key_${presetId}`) === '1';
      } catch {
        return false;
      }
    });
  },

  listOllamaModels(baseUrl?: string | null): Promise<OllamaModelInfo[]> {
    return safeInvoke('list_ollama_models', { baseUrl: baseUrl ?? null }, () => []);
  },

  getQuickLaunchSlots(): Promise<QuickLaunchSlot[]> {
    return safeInvoke('get_quick_launch_slots', undefined, () =>
      structuredClone(getDemoState().quickLaunch),
    );
  },

  saveQuickLaunchSlots(slots: QuickLaunchSlot[]): Promise<QuickLaunchSlot[]> {
    return safeInvoke('save_quick_launch_slots', { slots }, () => {
      const state = getDemoState();
      state.quickLaunch = structuredClone(slots);
      return structuredClone(state.quickLaunch);
    });
  },

  launchQuickSlot(slot: QuickLaunchSlot, activeCwd: string | null): Promise<boolean> {
    return safeInvoke('launch_quick_slot', { slot, activeCwd }, () => {
      if (slot.target.kind === 'url' && typeof window !== 'undefined') {
        if (/^https?:\/\//i.test(slot.target.url)) {
          window.open(slot.target.url, '_blank', 'noopener,noreferrer');
        }
      }
      return true;
    });
  },

  pickQuickLaunchTarget(kind: 'app' | 'folder'): Promise<string | null> {
    return safeInvoke('pick_quick_launch_target', { kind }, () => null);
  },

  // --------------------------------------------------------------------------
  // Hook Installer & Doctor Diagnostics
  // --------------------------------------------------------------------------

  getDoctorReport(): Promise<DoctorReport> {
    return liveInvoke('get_doctor_report', undefined, () =>
      createDemoDoctorReport(getDemoState().windowing),
    );
  },

  previewAgentHook(agentId: AgentId): Promise<InstallReport> {
    return liveInvoke('preview_agent_hook', { agentId }, () => {
      const agent = getDemoState().agents.find((a) => a.id === agentId);
      return createDemoInstallPreview(agentId, Boolean(agent?.integration_installed));
    });
  },

  installAgentHook(agentId: AgentId): Promise<InstallReport> {
    return liveInvoke('install_agent_hook', { agentId }, () => {
      const state = getDemoState();
      state.agents = state.agents.map((a) =>
        a.id === agentId ? { ...a, integration_installed: true } : a,
      );
      return {
        ...createDemoInstallPreview(agentId, true),
        status: 'installed',
      };
    });
  },

  uninstallAgentHook(agentId: AgentId): Promise<InstallReport> {
    return liveInvoke('uninstall_agent_hook', { agentId }, () => {
      const state = getDemoState();
      state.agents = state.agents.map((a) =>
        a.id === agentId ? { ...a, integration_installed: false } : a,
      );
      return {
        agent_id: agentId,
        status: 'uninstalled',
        changes: [],
      };
    });
  },

  // --------------------------------------------------------------------------
  // GitHub Releases Auto-Updater
  // --------------------------------------------------------------------------

  getUpdateStatus(): Promise<UpdateStatus> {
    return safeInvoke('get_update_status', undefined, () => ({
      current_version: appVersion,
      phase: 'idle',
      latest_version: null,
      release_notes: null,
      release_url: 'https://github.com/CuO-kokomi/toprail/releases',
      published_at: null,
      asset_name: null,
      asset_url: null,
      checksum_url: null,
      downloaded_bytes: 0,
      total_bytes: null,
      progress_percent: null,
      last_checked_at: null,
      error: null,
    }));
  },

  async checkForUpdates(): Promise<UpdateStatus> {
    if (!isTauriRuntime()) {
      return {
        current_version: appVersion,
        phase: 'up_to_date',
        latest_version: appVersion,
        release_notes: null,
        release_url: 'https://github.com/CuO-kokomi/toprail/releases',
        published_at: null,
        asset_name: null,
        asset_url: null,
        checksum_url: null,
        downloaded_bytes: 0,
        total_bytes: null,
        progress_percent: null,
        last_checked_at: new Date().toISOString(),
        error: null,
      };
    }
    return invoke<UpdateStatus>('check_for_updates');
  },

  async installAvailableUpdate(): Promise<UpdateStatus> {
    if (!isTauriRuntime()) {
      return {
        current_version: appVersion,
        phase: 'up_to_date',
        latest_version: appVersion,
        release_notes: null,
        release_url: 'https://github.com/CuO-kokomi/toprail/releases',
        published_at: null,
        asset_name: null,
        asset_url: null,
        checksum_url: null,
        downloaded_bytes: 0,
        total_bytes: null,
        progress_percent: null,
        last_checked_at: new Date().toISOString(),
        error: null,
      };
    }
    return invoke<UpdateStatus>('install_available_update');
  },

  // --------------------------------------------------------------------------
  // Event Subscriptions (Tauri Push Events)
  // --------------------------------------------------------------------------

  async subscribe(handlers: BridgeEventHandlers): Promise<() => void> {
    if (!isTauriRuntime()) {
      return () => undefined;
    }
    const unlisteners: UnlistenFn[] = [];
    const register = async <T>(event: string, fn?: (payload: T) => void) => {
      if (!fn) return;
      try {
        const un = await listen<T>(event, (ev) => fn(ev.payload));
        unlisteners.push(un);
      } catch {
        // Ignore if event listener cannot attach during early startup.
      }
    };

    await Promise.all([
      register('toprail://reviews-updated', handlers.onReviewsUpdated),
      register('toprail://history-updated', handlers.onHistoryUpdated),
      register('toprail://pin', handlers.onPin),
      register<SessionFleetState>('toprail://fleet-updated', handlers.onFleetUpdated),
      register<HudEvent>('toprail://hud-event', handlers.onHudEvent),
      register<CostSummary>('toprail://cost-updated', handlers.onCostUpdated),
      register<boolean>('toprail://hover-changed', handlers.onHoverChanged),
      register<MonitorMetrics>('toprail://monitor-changed', handlers.onMonitorChanged),
      register<OverlayTab>('toprail://open-overlay', handlers.onOpenOverlay),
      register<OpenOverlayTabPayload>('toprail://open-overlay-tab', handlers.onOpenOverlayTab),
      register<ClipboardState>('toprail://clipboard-updated', handlers.onClipboardUpdated),
      register<AppSettings>('toprail://settings-updated', handlers.onSettingsUpdated),
      register<string>('toprail://hud-context-action', handlers.onHudContextAction),
      register<UpdateStatus>('toprail://update-status', handlers.onUpdateStatus),
    ]);

    return () => {
      for (const un of unlisteners) {
        un();
      }
    };
  },
};
