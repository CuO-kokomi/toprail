import { capsuleSession } from '@/lib/capsule';
import { useReviews } from './reviewStore';
import { version as appVersion } from '../../package.json';
import { create } from 'zustand';
import { openCapsule, reconcileAttention, type InlineIslandMode } from '@/lib/capsule';
import { isHighRiskApproval } from '@/lib/approvalSafety';
import { loadAndSetLocale } from '@/i18n';
import {
  createDefaultSettings,
  createDefaultWidgets,
  createDemoApproval,
  createDemoQuestion,
} from '@/lib/mockData';
import { tauriBridge } from '@/lib/tauriBridge';
import type {
  ActiveRect,
  AgentDescriptor,
  AgentId,
  AppSettings,
  ApprovalDecision,
  ClipboardState,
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
  OpenOverlayTabPayload,
  OverlayTab,
  UsageFocus,
  QuestionAnswer,
  QuickLaunchSlot,
  SessionFleetState,
  SessionHistoryEntry,
  SystemStatsSnapshot,
  TranslationRequest,
  TranslationResult,
  UpdateStatus,
  WidgetId,
  WindowingCapability,
} from '@/types/protocol';

const emptyFleet: SessionFleetState = {
  dominant_session_id: null,
  dominant_agent_id: null,
  dominant_state: null,
  sessions: [],
  pending_approvals: [],
  pending_questions: [],
  active_cwd: null,
  updated_at: null,
};

interface HudStoreState {
  // Hydration & runtime
  hydrated: boolean;
  isDemoMode: boolean;
  nowMs: number;
  windowingCapability: WindowingCapability | null;
  monitorMetrics: MonitorMetrics | null;

  // Dynamic Island presentation state
  expanded: boolean;
  locked: boolean;
  hovered: boolean;
  inlineMode: InlineIslandMode;
  overlayTab: OverlayTab;
  usageOpenSeq: number;
  completionFlash: boolean;
  quotaFocus?: UsageFocus;
  resolvingApprovalId: string | null;
  approvalErrorId: string | null;

  // User settings
  settings: AppSettings;

  // Multi-agent core state (strictly agent-neutral defaults)
  agents: AgentDescriptor[];
  fleet: SessionFleetState;
  pinnedSessionId: string | null;
  pinnedAgentId?: AgentId;
  selectedAgentFilter: AgentId | null;
  selectedUsageAgent: AgentId;
  costSummary: CostSummary | null;
  recentSessions: SessionHistoryEntry[];

  // Companion & utility widget states
  gitStatus: GitStatusSnapshot | null;
  systemStats: SystemStatsSnapshot | null;
  ports: ListeningPort[];
  docker: DockerSnapshot | null;
  focusTimer: FocusTimerState | null;
  clipboard: ClipboardState | null;
  translations: TranslationResult[];
  translating: boolean;
  translationError: string | null;
  translatorDraft: { text: string; autoRun: boolean } | null;
  translatorFocusSeq: number;
  quickLaunchSlots: QuickLaunchSlot[];
  doctorReport: DoctorReport | null;
  doctorError: boolean;
  installPreview: InstallReport | null;
  updateStatus: UpdateStatus | null;
  updatePromptSnoozedVersion: string | null;

  // Actions
  hydrate: () => Promise<void>;
  tickNow: () => void;
  setExpanded: (expanded: boolean) => void;
  setLocked: (locked: boolean) => void;
  setHovered: (hovered: boolean) => void;
  setInlineMode: (mode: InlineIslandMode) => void;
  setOverlayTab: (tab: OverlayTab, quotaFocus?: UsageFocus) => void;
  openFeatureView: (
    tab: OverlayTab,
    forceInline?: boolean,
    options?: Omit<OpenOverlayTabPayload, 'tab'>,
  ) => Promise<void>;
  closeInlineMode: () => void;
  reportActiveRect: (rect: ActiveRect) => void;
  triggerCompletionFlash: () => void;

  // Settings & widget customization
  updateSettings: (patch: Partial<AppSettings>) => Promise<void>;
  applySettingsUpdate: (next: AppSettings) => Promise<void>;
  setLocale: (locale: string) => Promise<void>;
  toggleWidget: (id: WidgetId) => Promise<void>;
  reorderWidgets: (fromId: WidgetId, toId: WidgetId) => Promise<void>;
  resetDefaultWidgets: () => Promise<void>;

  // Agent & approval actions
  setPinnedSessionId: (sessionId: string | null, agent?: AgentId) => void;
  setSelectedAgentFilter: (agentId: AgentId | null) => void;
  setSelectedUsageAgent: (agentId: AgentId) => void;
  resolveApproval: (requestId: string, decision: ApprovalDecision) => Promise<void>;
  answerQuestion: (answer: QuestionAnswer) => Promise<void>;
  deferQuestionToTerminal: (requestId: string, sessionId: string | null) => Promise<void>;
  focusSession: (sessionId: string, agent?: AgentId) => Promise<boolean>;
  resumeSession: (entryId: string, agent?: AgentId) => Promise<boolean>;
  refreshUsage: (agentId?: AgentId) => Promise<boolean>;
  refreshRecentSessions: () => Promise<void>;

  // Widget actions
  toggleGitPin: () => Promise<void>;
  refreshSystemStats: () => Promise<void>;
  refreshPorts: () => Promise<void>;
  killPort: (pid: number, port: number) => Promise<void>;
  openUrl: (url: string) => Promise<void>;
  refreshDocker: () => Promise<void>;
  controlDocker: (id: string, action: DockerContainerAction) => Promise<void>;
  controlTimer: (cmd: FocusTimerCommand) => Promise<void>;
  setClipboardOptIn: (enabled: boolean) => Promise<void>;
  setClipboardPaused: (paused: boolean) => Promise<void>;
  clearClipboard: () => Promise<void>;
  toggleClipboardPin: (id: string) => Promise<void>;
  deleteClipboardEntry: (id: string) => Promise<void>;
  revealLocalPath: (path: string) => Promise<void>;
  simulateTestApproval: () => Promise<void>;
  translate: (req: TranslationRequest) => Promise<TranslationResult | null>;
  deleteTranslationEntry: (id: string) => void;
  setTranslatorDraft: (draft: { text: string; autoRun: boolean } | null) => void;
  requestTranslatorFocus: () => void;
  clearTranslationError: () => void;
  saveQuickLaunchSlots: (slots: QuickLaunchSlot[]) => Promise<void>;
  launchQuickSlot: (slot: QuickLaunchSlot) => Promise<void>;

  // Doctor & hook installer
  refreshDoctor: () => Promise<void>;
  previewAgentHook: (agentId: AgentId) => Promise<void>;
  clearInstallPreview: () => void;
  installAgentHook: (agentId: AgentId) => Promise<void>;
  uninstallAgentHook: (agentId: AgentId) => Promise<void>;

  // GitHub Releases auto-updater
  checkForUpdates: () => Promise<void>;
  installAvailableUpdate: () => Promise<void>;
  applyUpdateStatus: (status: UpdateStatus) => void;
  snoozeUpdatePrompt: (version: string) => void;
  skipUpdateVersion: (version: string) => Promise<void>;

  // Incoming Tauri push handlers
  applyFleetUpdate: (fleet: SessionFleetState) => void;
  applyHudEvent: (event: HudEvent) => void;
  applyCostUpdate: (costSummary: CostSummary) => void;
  applyMonitorUpdate: (metrics: MonitorMetrics) => void;
  applyClipboardUpdate: (clipboard: ClipboardState) => void;
  applyOpenOverlayTab: (payload: OpenOverlayTabPayload) => void;

  // Browser preview simulators (no-op in Tauri unless called)
  simulateApproval: () => void;
  simulateQuestion: () => void;
  simulateCompletion: () => void;
  simulateStateChange: () => void;
}

let completionTimer: ReturnType<typeof setTimeout> | null = null;
let settingsMutationSeq = 0;
let demoStateCycleIdx = 0;

export const useHudStore = create<HudStoreState>((set, get) => ({
  hydrated: false,
  isDemoMode: !tauriBridge.isTauri(),
  nowMs: Date.now(),
  windowingCapability: null,
  monitorMetrics: null,

  expanded: false,
  locked: false,
  hovered: false,
  inlineMode: 'widgets',
  overlayTab: 'sessions',
  usageOpenSeq: 0,
  completionFlash: false,
  resolvingApprovalId: null,
  approvalErrorId: null,

  settings: { ...createDefaultSettings(), right_ear_icon_style: 'minimal' },

  agents: [],
  fleet: emptyFleet,
  pinnedSessionId: null,
  selectedAgentFilter: null,
  selectedUsageAgent: 'codex',
  costSummary: null,
  recentSessions: [],

  gitStatus: null,
  systemStats: null,
  ports: [],
  docker: null,
  focusTimer: null,
  clipboard: null,
  translations: [],
  translating: false,
  translationError: null,
  translatorDraft: null,
  translatorFocusSeq: 0,
  quickLaunchSlots: [],
  doctorReport: null,
  doctorError: false,
  installPreview: null,
  updateStatus: null,
  updatePromptSnoozedVersion: null,

  hydrate: async () => {
    try {
      const [
        settings,
        agents,
        fleet,
        costSummary,
        windowingCapability,
        monitorMetrics,
        recentSessions,
        gitStatus,
        systemStats,
        ports,
        docker,
        focusTimer,
        clipboard,
        translations,
        quickLaunchSlots,
        doctorReport,
        updateStatus,
      ] = await Promise.all([
        tauriBridge.getAppSettings(),
        tauriBridge.getAgentDescriptors().catch(() => null),
        tauriBridge.getFleetState().catch(() => get().fleet),
        tauriBridge.getCostSummary().catch(() => get().costSummary),
        tauriBridge.getWindowingCapability(),
        tauriBridge.getMonitorMetrics(),
        tauriBridge.searchSessions({ text: null, agent_id: null, project_name: null, limit: 24, offset: 0 }).catch(() => []),
        tauriBridge.getGitStatus(),
        tauriBridge.getSystemStats(),
        tauriBridge.getListeningPorts(),
        tauriBridge.getDockerSnapshot(),
        tauriBridge.getFocusTimerState(),
        tauriBridge.getClipboardState(),
        tauriBridge.getTranslationHistory(),
        tauriBridge.getQuickLaunchSlots(),
        tauriBridge.getDoctorReport().catch(() => null),
        tauriBridge.getUpdateStatus(),
      ]);

      await loadAndSetLocale(settings.locale);

      // Select initial usage agent neutrally: prefer dominant active agent, else first agent with data.
      const preferredUsageAgent =
        fleet.dominant_agent_id ??
        Object.keys(costSummary?.by_agent ?? {})[0] ??
        agents?.[0]?.id ??
        'claude_code';

      const normalizedSettings: AppSettings = {
        ...settings,
        show_collapsed_quota_percent: settings.show_collapsed_quota_percent ?? true,
        capsule_text: settings.capsule_text ?? 'status',
        right_ear_icon_style: settings.right_ear_icon_style ?? 'minimal',
      };

      set({
        hydrated: true,
        isDemoMode: !tauriBridge.isTauri(),
        settings: normalizedSettings,
        agents: agents ?? [],
        doctorError: !agents || !doctorReport,
        fleet,
        costSummary,
        windowingCapability,
        monitorMetrics,
        recentSessions,
        gitStatus,
        systemStats,
        ports,
        docker,
        focusTimer,
        clipboard,
        translations,
        quickLaunchSlots,
        doctorReport,
        updateStatus,
        selectedUsageAgent: preferredUsageAgent,
      });
    } catch {
      set({ hydrated: true });
    }
  },

  tickNow: () => {
    const state = get();
    const nextNow = Date.now();
    let nextTimer = state.focusTimer;

    // Advance running focus timer cleanly every second in local state.
    if (nextTimer && nextTimer.running) {
      if (nextTimer.mode === 'stopwatch') {
        nextTimer = { ...nextTimer, elapsed_secs: nextTimer.elapsed_secs + 1 };
      } else if (nextTimer.remaining_secs > 1) {
        nextTimer = {
          ...nextTimer,
          remaining_secs: nextTimer.remaining_secs - 1,
          elapsed_secs: nextTimer.elapsed_secs + 1,
        };
      } else {
        // Phase/countdown completed
        if (nextTimer.mode === 'pomodoro') {
          const isFocus = nextTimer.phase === 'focus';
          const completed = isFocus ? nextTimer.completed_pomodoros + 1 : nextTimer.completed_pomodoros;
          const nextPhase = isFocus
            ? completed % 4 === 0
              ? 'long_break'
              : 'short_break'
            : 'focus';
          const nextSecs =
            nextPhase === 'focus'
              ? nextTimer.work_duration_secs
              : nextPhase === 'long_break'
                ? nextTimer.long_break_secs
                : nextTimer.short_break_secs;
          nextTimer = {
            ...nextTimer,
            running: false,
            phase: nextPhase,
            completed_pomodoros: completed,
            remaining_secs: nextSecs,
            target_secs: nextSecs,
          };
        } else {
          nextTimer = { ...nextTimer, running: false, remaining_secs: 0 };
        }
        state.triggerCompletionFlash();
      }
    }

    set({ nowMs: nextNow, focusTimer: nextTimer });
  },

  setExpanded: (expanded) => {
    const state = get();
    if (!expanded) {
      set({ expanded: false, inlineMode: 'widgets' });
    } else if (!state.expanded) {
      set({ expanded: true, inlineMode: openCapsule(state.fleet) });
    }
  },

  setLocked: (locked) => set({ locked }),
  setHovered: (hovered) => set({ hovered }),
  setInlineMode: (inlineMode) => set(state => ({
    inlineMode, expanded: true, quotaFocus: undefined,
    usageOpenSeq: state.usageOpenSeq + Number(inlineMode === 'cost' || inlineMode === 'speed'),
  })),
  setOverlayTab: (overlayTab, quotaFocus) => set(state => ({
    overlayTab, quotaFocus,
    usageOpenSeq: state.usageOpenSeq + Number(overlayTab === 'cost' || overlayTab === 'speed'),
  })),

  openFeatureView: async (tab, forceInline = false, options) => {
    const { settings } = get();
    get().setOverlayTab(tab, options?.quotaFocus);
    if (!forceInline && settings.overlay_mode === 'centered_overlay' && tauriBridge.isTauri()) {
      await tauriBridge.toggleOverlayWindow(true, tab, options);
      if (!get().locked) {
        set({ expanded: false, inlineMode: 'widgets' });
      }
      return;
    }
    if (options?.draftText !== undefined) {
      set({
        translatorDraft: options.draftText
          ? { text: options.draftText, autoRun: Boolean(options.autoRun) }
          : null,
      });
    }
    if (options?.focusInput) {
      set((state) => ({ translatorFocusSeq: state.translatorFocusSeq + 1 }));
    }
    set({ expanded: true, inlineMode: tab });
  },

  closeInlineMode: () => {
    set({ inlineMode: 'widgets' });
  },

  reportActiveRect: (rect) => {
    void tauriBridge.setActiveRect(rect);
  },

  triggerCompletionFlash: () => {
    if (completionTimer) clearTimeout(completionTimer);
    set({ completionFlash: true });
    completionTimer = setTimeout(() => {
      set({ completionFlash: false });
    }, 2500);
  },

  updateSettings: async (patch) => {
    const seq = ++settingsMutationSeq;
    const prev = get().settings;
    const placementSmartPatch: Partial<AppSettings> =
      patch.placement && patch.placement !== prev.placement
        ? {
            compact_collapsed_pill:
              patch.compact_collapsed_pill ?? patch.placement === 'floating_top',
            peek_on_status_change:
              patch.peek_on_status_change ?? patch.placement === 'flush_top',
            peek_notifications:
              patch.peek_notifications ?? patch.placement === 'flush_top',
          }
        : {};
    const next: AppSettings = { ...prev, ...placementSmartPatch, ...patch };
    set({ settings: next });
    if (patch.locale) {
      await loadAndSetLocale(patch.locale);
    }
    const saved = await tauriBridge.updateAppSettings(next);
    const clipboard =
      patch.clipboard_opt_in !== undefined ? await tauriBridge.getClipboardState() : get().clipboard;
    // Ignore stale in-flight IPC replies if a newer optimistic mutation (e.g. live drag swap) occurred.
    if (seq === settingsMutationSeq) {
      set({ settings: saved, clipboard });
    }
  },

  applySettingsUpdate: async (next) => {
    const prev = get().settings;
    set({ settings: next });
    if (next.locale !== prev.locale) {
      await loadAndSetLocale(next.locale);
    }
    if (next.clipboard_opt_in !== prev.clipboard_opt_in) {
      const clipboard = await tauriBridge.getClipboardState();
      set({ clipboard });
    }
  },

  setLocale: async (locale) => {
    await get().updateSettings({ locale });
  },

  toggleWidget: async (id) => {
    const current = get().settings.active_widgets;
    const enabledCount = current.filter((w) => w.enabled).length;
    const target = current.find((w) => w.id === id);
    if (!target) return;

    // Enforce comfortable 2–9 active widgets bounds.
    if (target.enabled && enabledCount <= 2) return;
    if (!target.enabled && enabledCount >= 9) return;

    const updated = current.map((w) => (w.id === id ? { ...w, enabled: !w.enabled } : w));
    await get().updateSettings({ active_widgets: updated });
  },

  reorderWidgets: async (fromId, toId) => {
    if (fromId === toId) return;
    const sorted = [...get().settings.active_widgets].sort((a, b) => a.order - b.order);
    const fromIdx = sorted.findIndex((w) => w.id === fromId);
    const toIdx = sorted.findIndex((w) => w.id === toId);
    if (fromIdx < 0 || toIdx < 0) return;

    const [moved] = sorted.splice(fromIdx, 1);
    sorted.splice(toIdx, 0, moved);
    const reordered = sorted.map((w, idx) => ({ ...w, order: idx }));
    await get().updateSettings({ active_widgets: reordered });
  },

  resetDefaultWidgets: async () => {
    await get().updateSettings({ active_widgets: createDefaultWidgets() });
  },

  setPinnedSessionId: (pinnedSessionId, pinnedAgentId) => {
    if (!pinnedSessionId) pinnedAgentId = undefined;
    set({ pinnedSessionId, pinnedAgentId });
    tauriBridge.broadcastPin(pinnedSessionId, pinnedAgentId);
  },
  setSelectedAgentFilter: (selectedAgentFilter) => set({ selectedAgentFilter }),
  setSelectedUsageAgent: (selectedUsageAgent) => set({ selectedUsageAgent }),

  resolveApproval: async (requestId, decision) => {
    const { fleet, resolvingApprovalId } = get();
    const request = fleet.pending_approvals[0];
    if (!request || request.request_id !== requestId || resolvingApprovalId) return;
    if (decision.decision === 'always_allow' &&
        (!request.supports_always_allow || isHighRiskApproval(request))) return;
    // Keep the request visible until IPC succeeds. The broker may emit a newer
    // fleet while we wait: only remove the exact request the user reviewed.
    set({ resolvingApprovalId: requestId, approvalErrorId: null });
    try {
      const resolved = await tauriBridge.resolveApproval(requestId, decision);
      if (!resolved) {
        set({ approvalErrorId: requestId });
        return;
      }
      set((state) => {
        const next = {
          ...state.fleet,
          pending_approvals: state.fleet.pending_approvals.filter((r) => r.request_id !== requestId),
        };
        return { fleet: next, ...reconcileAttention(state, next) };
      });
    } catch {
      set({ approvalErrorId: requestId });
    } finally {
      set({ resolvingApprovalId: null });
    }
  },

  answerQuestion: async (answer) => {
    set((state) => {
      const remaining = state.fleet.pending_questions.filter(
        (q) => q.request_id !== answer.request_id,
      );
      const fleet = { ...state.fleet, pending_questions: remaining };
      return { fleet, ...reconcileAttention(state, fleet) };
    });
    await tauriBridge.answerQuestion(answer);
  },

  deferQuestionToTerminal: async (requestId, sessionId) => {
    set((state) => {
      const remaining = state.fleet.pending_questions.filter((q) => q.request_id !== requestId);
      const fleet = { ...state.fleet, pending_questions: remaining };
      return { fleet, ...reconcileAttention(state, fleet) };
    });
    await tauriBridge.deferQuestionToTerminal(requestId, sessionId);
    // The native defer command already attempts to activate the host.
  },

  focusSession: async (sessionId, agent) => {
    const ok = await tauriBridge.focusSession(sessionId, agent);
    if (ok && !get().locked) {
      set({ expanded: false, inlineMode: 'widgets' });
    }
    return ok;
  },

  resumeSession: async (entryId, agent) => {
    const ok = await tauriBridge.resumeSession(entryId, agent);
    if (ok && !get().locked) {
      set({ expanded: false, inlineMode: 'widgets' });
    }
    return ok;
  },

  refreshUsage: async (agentId) => {
    const costSummary = await tauriBridge.refreshUsageTelemetry(agentId).catch(() => null);
    if (costSummary) set({ costSummary });
    return !!costSummary;
  },

  refreshRecentSessions: async () => {
    const recentSessions = await tauriBridge.searchSessions({
      text: null,
      agent_id: null,
      project_name: null,
      limit: 24,
      offset: 0,
    }).catch(() => null);
    if (recentSessions) set({ recentSessions });
  },

  toggleGitPin: async () => {
    const current = get().gitStatus;
    if (!current) return;
    const next = await tauriBridge.toggleGitPin(!current.pinned_manually, current.repo_root);
    set({ gitStatus: next });
  },

  refreshSystemStats: async () => {
    const systemStats = await tauriBridge.getSystemStats();
    set({ systemStats });
  },

  refreshPorts: async () => {
    const ports = await tauriBridge.getListeningPorts();
    set({ ports });
  },

  killPort: async (pid, port) => {
    const ok = await tauriBridge.killPort(pid, port);
    if (ok) {
      set((state) => ({ ports: state.ports.filter((p) => p.port !== port) }));
    }
  },

  openUrl: async (url) => {
    await tauriBridge.openExternalUrl(url);
  },

  refreshDocker: async () => {
    const docker = await tauriBridge.getDockerSnapshot();
    set({ docker });
  },

  controlDocker: async (id, action) => {
    const docker = await tauriBridge.controlDockerContainer(id, action);
    set({ docker });
  },

  controlTimer: async (cmd) => {
    const focusTimer = await tauriBridge.controlFocusTimer(cmd);
    set({ focusTimer });
  },

  setClipboardOptIn: async (enabled) => {
    await get().updateSettings({ clipboard_opt_in: enabled });
  },

  setClipboardPaused: async (paused) => {
    const clipboard = await tauriBridge.setClipboardPaused(paused);
    set({ clipboard });
  },

  clearClipboard: async () => {
    const clipboard = await tauriBridge.clearClipboardHistory();
    set({ clipboard });
  },

  toggleClipboardPin: async (id) => {
    const clipboard = await tauriBridge.toggleClipboardPin(id);
    set({ clipboard });
  },

  deleteClipboardEntry: async (id) => {
    const clipboard = await tauriBridge.deleteClipboardEntry(id);
    set({ clipboard });
  },

  revealLocalPath: async (path) => {
    await tauriBridge.revealLocalPath(path);
  },

  simulateTestApproval: async () => {
    if (!tauriBridge.isTauri()) {
      get().simulateApproval();
      return;
    }
    await tauriBridge.simulateTestApproval();
  },

  deleteTranslationEntry: (id) => {
    set((state) => ({
      translations: state.translations.filter((item) => item.id !== id),
    }));
  },

  translate: async (req) => {
    if (!req.text.trim()) return null;
    set({ translating: true, translationError: null });
    try {
      const result = await tauriBridge.translateText(req);
      set((state) => ({
        translating: false,
        translationError: null,
        translations: [result, ...state.translations.filter((r) => r.id !== result.id)].slice(0, 20),
      }));
      return result;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({ translating: false, translationError: msg });
      return null;
    }
  },

  setTranslatorDraft: (translatorDraft) => set({ translatorDraft }),
  requestTranslatorFocus: () =>
    set((state) => ({ translatorFocusSeq: state.translatorFocusSeq + 1 })),
  clearTranslationError: () => set({ translationError: null }),

  saveQuickLaunchSlots: async (slots) => {
    const saved = await tauriBridge.saveQuickLaunchSlots(slots);
    set({ quickLaunchSlots: saved });
  },

  launchQuickSlot: async (slot) => {
    await tauriBridge.launchQuickSlot(slot, get().fleet.active_cwd);
  },

  refreshDoctor: async () => {
    try {
      const [doctorReport, agents] = await Promise.all([
        tauriBridge.getDoctorReport(),
        tauriBridge.getAgentDescriptors(),
      ]);
      set({ doctorReport, agents, doctorError: false });
    } catch {
      set({ doctorReport: null, agents: [], doctorError: true });
    }
  },

  previewAgentHook: async (agentId) => {
    const installPreview = await tauriBridge.previewAgentHook(agentId);
    set({ installPreview });
  },

  clearInstallPreview: () => set({ installPreview: null }),

  installAgentHook: async (agentId) => {
    try {
      await tauriBridge.installAgentHook(agentId);
      set({ installPreview: null });
      await get().refreshDoctor();
    } catch {
      set({ doctorError: true });
    }
  },

  uninstallAgentHook: async (agentId) => {
    try {
      await tauriBridge.uninstallAgentHook(agentId);
      set({ installPreview: null });
      await get().refreshDoctor();
    } catch {
      set({ doctorError: true });
    }
  },

  applyFleetUpdate: (fleet) => {
    const dominantKind = fleet.dominant_state?.kind;
    const shouldClearCompletion =
      get().completionFlash &&
      dominantKind !== undefined &&
      dominantKind !== 'completed' &&
      dominantKind !== 'idle' &&
      dominantKind !== 'waiting_user';
    if (shouldClearCompletion && completionTimer) {
      clearTimeout(completionTimer);
      completionTimer = null;
    }
    set((state) => ({
      fleet,
      completionFlash: shouldClearCompletion ? false : state.completionFlash,
      ...reconcileAttention(state, fleet),
    }));
  },

  // Pending requests are driven by the fleet itself. A separate latched peek
  // flag would leave the capsule stretched after a remote answer or timeout.
  applyHudEvent: (event) => {
    if (event.kind !== 'session_completed') return;
    const state = get();
    const { session } = capsuleSession(state.fleet, state.pinnedSessionId, state.pinnedAgentId);
    // Other tasks still receive an inbox item, not a false check on a pinned agent.
    if (session?.id === event.session_id && session.agent_id === event.agent_id) state.triggerCompletionFlash();
  },

  applyCostUpdate: (costSummary) => set({ costSummary }),

  applyMonitorUpdate: (monitorMetrics) =>
    set({
      monitorMetrics: { ...monitorMetrics },
    }),

  applyClipboardUpdate: (clipboard) => set({ clipboard }),

  checkForUpdates: async () => {
    try {
      const status = await tauriBridge.checkForUpdates();
      set({ updateStatus: status });
    } catch (err) {
      const prev = get().updateStatus;
      set({
        updateStatus: {
          current_version: prev?.current_version ?? appVersion,
          phase: 'error',
          latest_version: prev?.latest_version ?? null,
          release_notes: prev?.release_notes ?? null,
          release_url: prev?.release_url ?? 'https://github.com/CuO-kokomi/toprail/releases',
          published_at: prev?.published_at ?? null,
          asset_name: prev?.asset_name ?? null,
          asset_url: prev?.asset_url ?? null,
          checksum_url: prev?.checksum_url ?? null,
          downloaded_bytes: prev?.downloaded_bytes ?? 0,
          total_bytes: prev?.total_bytes ?? null,
          progress_percent: prev?.progress_percent ?? null,
          last_checked_at: new Date().toISOString(),
          error: err instanceof Error ? err.message : String(err),
        },
      });
    }
  },

  installAvailableUpdate: async () => {
    try {
      const status = await tauriBridge.installAvailableUpdate();
      set({ updateStatus: status });
    } catch (err) {
      const prev = get().updateStatus;
      set({
        updateStatus: {
          current_version: prev?.current_version ?? appVersion,
          phase: 'error',
          latest_version: prev?.latest_version ?? null,
          release_notes: prev?.release_notes ?? null,
          release_url: prev?.release_url ?? 'https://github.com/CuO-kokomi/toprail/releases',
          published_at: prev?.published_at ?? null,
          asset_name: prev?.asset_name ?? null,
          asset_url: prev?.asset_url ?? null,
          checksum_url: prev?.checksum_url ?? null,
          downloaded_bytes: prev?.downloaded_bytes ?? 0,
          total_bytes: prev?.total_bytes ?? null,
          progress_percent: prev?.progress_percent ?? null,
          last_checked_at: prev?.last_checked_at ?? null,
          error: err instanceof Error ? err.message : String(err),
        },
      });
    }
  },

  applyUpdateStatus: (updateStatus) => set({ updateStatus }),

  snoozeUpdatePrompt: (version) => set({ updatePromptSnoozedVersion: version }),

  skipUpdateVersion: async (version) => {
    set({ updatePromptSnoozedVersion: version });
    await get().updateSettings({ ignored_update_version: version });
  },

  applyOpenOverlayTab: (payload) =>
    set((state) => ({
      overlayTab: payload.tab,
      usageOpenSeq: state.usageOpenSeq + Number(payload.tab === 'cost' || payload.tab === 'speed'),
      quotaFocus: payload.quotaFocus,
      translatorDraft:
        payload.draftText !== undefined && payload.draftText !== null && payload.draftText.trim()
          ? { text: payload.draftText, autoRun: Boolean(payload.autoRun) }
          : state.translatorDraft,
      translatorFocusSeq: payload.focusInput
        ? state.translatorFocusSeq + 1
        : state.translatorFocusSeq,
    })),

  simulateApproval: () => {
    const approval = createDemoApproval();
    set((state) => ({
      fleet: {
        ...state.fleet,
        pending_approvals: [...state.fleet.pending_approvals, approval],
      },
    }));
  },

  simulateQuestion: () => {
    const q = createDemoQuestion();
    set((state) => ({
      expanded: true,
      inlineMode: state.fleet.pending_approvals.length ? 'approval' : 'question',
      fleet: {
        ...state.fleet,
        pending_questions: [q, ...state.fleet.pending_questions],
      },
    }));
  },

  simulateCompletion: () => {
    const { fleet } = get();
    const session = fleet.sessions.find(s => s.id === fleet.dominant_session_id && s.agent_id === fleet.dominant_agent_id);
    if (session) useReviews.getState().simulate(session);
    get().triggerCompletionFlash();
  },

  simulateStateChange: () => {
    const nowIso = new Date().toISOString();
    const presets: Array<{
      agentId: AgentId;
      state: SessionFleetState['sessions'][number]['state'];
      tool: SessionFleetState['sessions'][number]['active_tool'];
      summary: string;
      flashCompletion?: boolean;
    }> = [
      {
        agentId: 'claude_code',
        state: { kind: 'running_tool' },
        tool: { name: 'Edit', category: 'file_edit', target: 'App.swift', started_at: nowIso },
        summary: 'Edited App.swift',
      },
      {
        agentId: 'codex',
        state: { kind: 'thinking' },
        tool: null,
        summary: 'Planning architecture diff',
      },
      {
        agentId: 'opencode',
        state: { kind: 'running_tool' },
        tool: { name: 'compact', category: 'other', target: 'context window', started_at: nowIso },
        summary: 'Compacting conversation context',
      },
      {
        agentId: 'antigravity',
        state: { kind: 'waiting_approval' },
        tool: null,
        summary: 'Awaiting command approval',
      },
      {
        agentId: 'claude_code',
        state: { kind: 'waiting_answer' },
        tool: null,
        summary: 'Waiting for user answer',
      },
      {
        agentId: 'gemini_cli',
        state: { kind: 'waiting_user' },
        tool: null,
        summary: 'Ready for next instruction',
      },
      {
        agentId: 'antigravity',
        state: { kind: 'error', code: 'rate_limit' },
        tool: null,
        summary: 'Rate limit hit',
      },
      {
        agentId: 'codex',
        state: { kind: 'completed' },
        tool: null,
        summary: 'All checks passed',
        flashCompletion: true,
      },
      {
        agentId: 'claude_code',
        state: { kind: 'idle' },
        tool: null,
        summary: 'Standing by',
      },
    ];

    const preset = presets[demoStateCycleIdx % presets.length];
    demoStateCycleIdx += 1;

    if (!preset.flashCompletion && completionTimer) {
      clearTimeout(completionTimer);
      completionTimer = null;
    }

    set((state) => {
      const targetIdx = state.fleet.sessions.findIndex((s) => s.agent_id === preset.agentId);
      const baseSession = targetIdx >= 0 ? state.fleet.sessions[targetIdx] : state.fleet.sessions[0];
      if (!baseSession) return state;

      const updatedSession = {
        ...baseSession,
        agent_id: preset.agentId,
        state: preset.state,
        active_tool: preset.tool,
        last_summary: preset.summary,
        updated_at: nowIso,
      };

      const nextSessions =
        targetIdx >= 0
          ? state.fleet.sessions.map((s, idx) => (idx === targetIdx ? updatedSession : s))
          : [updatedSession, ...state.fleet.sessions];

      return {
        completionFlash: preset.flashCompletion ? state.completionFlash : false,
        fleet: {
          ...state.fleet,
          dominant_session_id: updatedSession.id,
          dominant_agent_id: updatedSession.agent_id,
          dominant_state: updatedSession.state,
          pending_approvals: [],
          pending_questions: [],
          sessions: nextSessions,
          updated_at: nowIso,
        },
      };
    });

    if (preset.flashCompletion) {
      get().triggerCompletionFlash();
    }
  },
}));

if (typeof window !== 'undefined' && !tauriBridge.isTauri()) {
  (
    window as unknown as { __TOPRAIL_PREVIEW_STORE__?: typeof useHudStore }
  ).__TOPRAIL_PREVIEW_STORE__ = useHudStore;
}
