import {
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { createPortal } from 'react-dom';
import { listen } from '@tauri-apps/api/event';
import { cursorPosition, getCurrentWindow } from '@tauri-apps/api/window';
import {
  Activity,
  BellRing,
  BookOpen,
  Check,
  ChevronRight,
  Globe,
  History,
  Info,
  Languages,
  Layers,
  Lock,
  LockOpen,
  Minimize2,
  MoreHorizontal,
  PanelTop,
  Plus,
  Power,
  RotateCcw,
  Settings,
  Sparkles,
  Wrench,
  X,
} from 'lucide-react';
import { AnimatePresence, motion, useReducedMotion } from 'motion/react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon, getAgentAccentColor } from '@/components/AgentIcons';
import { QuestionView } from '@/components/QuestionView';
import {
  getSemanticKindColor,
  isSessionCompacting,
  LeftEarAgentQuotaBadge,
  resolveCollapsedBottleneckQuota,
  resolveCollapsedSecondaryQuota,
  resolveRightEarKind,
  RightEarStatusIndicator,
  getSessionStateColor,
  StatusOrb,
} from '@/components/StatusVisuals';
import type { TitleAlignment } from '@/components/WidgetCard';
import { WidgetManagerDrawer } from '@/components/WidgetManagerDrawer';
import { LOCALE_ENDONYMS, SUPPORTED_LOCALES } from '@/i18n';
import { formatElapsedCompact } from '@/lib/format';
import { isHighRiskApproval } from '@/lib/approvalSafety';
import { isTauriRuntime, tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { ActiveRect, ContextMenuLabels, GlassTheme, OverlayTab, WidgetId } from '@/types/protocol';
import { AboutView } from '@/views/AboutView';
import { CostDashboardView } from '@/views/CostDashboardView';
import { GuideView } from '@/views/GuideView';
import { HookDoctorView } from '@/views/HookDoctorView';
import { SessionManagerView } from '@/views/SessionManagerView';
import { SettingsView } from '@/views/SettingsView';
import { TranslatorView } from '@/views/TranslatorView';
import { WIDGET_COMPONENTS } from '@/widgets';

interface HudShellProps {
  onOpenOverlayPreview?: (tab: OverlayTab) => void;
}

const DRAG_ACTIVATION_PX = 6;
const DRAG_REMOVE_THRESHOLD_PX = 60;
const CARD_WIDTH_PX = 170;
const CARD_HEIGHT_PX = 160;
const STRIP_PAD_TOP_PX = 6;
const STRIP_PAD_BOTTOM_PX = 16;
const NATURAL_WIDGET_STRIP_HEIGHT_PX =
  CARD_HEIGHT_PX + STRIP_PAD_TOP_PX + STRIP_PAD_BOTTOM_PX;
const COLLAPSED_FLUSH_HEIGHT_PX = 34;
const COLLAPSED_FLOATING_HEIGHT_PX = 36;
const COLLAPSED_PEEK_HEIGHT_PX = 24;
const COLLAPSED_BODY_WIDTH_PX = 260;
const COLLAPSED_COMPACT_WIDTH_PX = 78;
const EAR_WING_PX = 36;
const MAX_ENVELOPE_INNER_WIDTH_PX = 1720;
const FALLBACK_MENU_WIDTH_PX = 212;
const FALLBACK_MENU_HEIGHT_PX = 430;
const FALLBACK_SUBMENU_WIDTH_PX = 152;
const STATUS_PEEK_DURATION_MS = 1800;
const COMPACT_STRETCH_DURATION_MS = 3200;
const ATTENTION_PEEK_POST_CLEAR_MS = 900;
const FLOATING_HOVER_EXPAND_DELAY_MS = 100;
const COMPACT_POST_COLLAPSE_STAGE_MS = COMPACT_STRETCH_DURATION_MS;
const LONG_PRESS_REPOSITION_MS = 260;
const REPOSITION_DRAG_ACTIVATION_PX = 4;

/**
 * Exact notch-aware symmetrical title alignment replicated from NotchPanelView.swift:
 * - Left-of-notch widgets align titles to the left
 * - Center widget (odd counts) aligns centered
 * - Right-of-notch widgets align titles to the right
 */
export function getNotchTitleAlignment(index: number, total: number): TitleAlignment {
  if (total <= 1) return 'left';
  const midpoint = (total - 1) / 2;
  if (index < midpoint) return 'left';
  if (index > midpoint) return 'right';
  return 'center';
}

export function HudShell({ onOpenOverlayPreview }: HudShellProps) {
  const { t } = useTranslation();
  const prefersReducedMotion = useReducedMotion();

  const {
    hydrated,
    expanded,
    locked,
    hovered,
    inlineMode,
    completionFlash,
    peekVisible,
    windowingCapability,
    monitorMetrics,
    settings,
    fleet,
    pinnedSessionId,
    costSummary,
    nowMs,
    isDemoMode,
    setExpanded,
    setLocked,
    setHovered,
    setInlineMode,
    openFeatureView,
    closeInlineMode,
    reportActiveRect,
    updateSettings,
    setLocale,
    toggleWidget,
    reorderWidgets,
    resolveApproval,
    answerQuestion,
    deferQuestionToTerminal,
  } = useHudStore();

  const islandRef = useRef<HTMLDivElement | null>(null);
  const expandTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const compactPostCollapseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const prevExpandedRef = useRef<boolean>(expanded);
  const collapseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const peekRetractTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const baselinePeekKeyRef = useRef<string | null>(null);
  const prevPendingAttentionRef = useRef<boolean>(false);
  const lastReportedRectRef = useRef<ActiveRect | null>(null);
  const prevNativeHoveredRef = useRef<boolean>(false);
  const lastAutoResizeAtRef = useRef<number>(0);
  const lastPointerMoveAtRef = useRef<number>(0);
  const prevPillStretchActiveRef = useRef<boolean>(false);
  const resyncHandlesRef = useRef<{
    raf: number | null;
    t150: ReturnType<typeof setTimeout> | null;
    t400: ReturnType<typeof setTimeout> | null;
  }>({ raf: null, t150: null, t400: null });

  const [draggingId, setDraggingId] = useState<WidgetId | null>(null);
  const [removeReady, setRemoveReady] = useState(false);
  const [statusPeeking, setStatusPeeking] = useState(false);
  const [compactPostCollapsing, setCompactPostCollapsing] = useState(false);
  const [hudInputFocused, setHudInputFocused] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [menuAnchor, setMenuAnchor] = useState<{ x: number; y: number } | null>(null);
  const [langSubmenuOpen, setLangSubmenuOpen] = useState(false);
  const [isRepositioning, setIsRepositioning] = useState(false);
  const [previewFloatingOffset, setPreviewFloatingOffset] = useState<{
    x: number;
    y: number;
  } | null>(null);
  const isRepositioningRef = useRef(false);
  isRepositioningRef.current = isRepositioning;
  const repositionSessionRef = useRef<{
    pointerId: number;
    startClientX: number;
    startClientY: number;
    startScreenX: number;
    startScreenY: number;
    baseOffsetX: number;
    baseOffsetY: number;
    lastOffsetX: number;
    lastOffsetY: number;
    timer: ReturnType<typeof setTimeout> | null;
    rafId: number | null;
    pendingOffset: { x: number; y: number } | null;
    active: boolean;
    fromExpandedHandle: boolean;
  } | null>(null);
  // The native context menu takes the pointer away from the WebView (a DOM mouseleave fires) and
  // blocks the main thread while it is open. Collapsing then would run the island's size animation
  // while the native HWND is frozen at the old bounds, so hover-exit collapses are suppressed until
  // the menu reports that it has closed.
  const nativeMenuOpenRef = useRef(false);
  const lockedRef = useRef(locked);
  lockedRef.current = locked;
  const draggingIdRef = useRef(draggingId);
  draggingIdRef.current = draggingId;
  const inlineModeRef = useRef(inlineMode);
  inlineModeRef.current = inlineMode;
  const hudInputFocusedRef = useRef(hudInputFocused);
  hudInputFocusedRef.current = hudInputFocused;
  const [viewportSize, setViewportSize] = useState<{ width: number; height: number }>(() =>
    typeof window !== 'undefined'
      ? { width: window.innerWidth, height: window.innerHeight }
      : { width: 1470, height: 396 },
  );
  const viewportWidth = viewportSize.width;
  const viewportHeight = viewportSize.height;

  // Pointer drag state held in a ref for zero-lag 60fps pointermove processing.
  const dragSessionRef = useRef<{
    id: WidgetId;
    startX: number;
    startY: number;
    swapAdjustment: number;
    cardStep: number;
    fitScale: number;
    activated: boolean;
    removeReady: boolean;
  } | null>(null);
  const suppressNextClickRef = useRef(false);

  const pendingApproval = fleet.pending_approvals[0] ?? null;
  const pendingQuestion = fleet.pending_questions[0] ?? null;

  const activeWidgets = useMemo(
    () =>
      [...settings.active_widgets]
        .filter((w) => w.enabled)
        .sort((a, b) => a.order - b.order),
    [settings.active_widgets],
  );
  const activeWidgetsRef = useRef(activeWidgets);
  activeWidgetsRef.current = activeWidgets;

  // Close quick menu when clicking outside the island/menu.
  useEffect(() => {
    if (!menuOpen) return;
    const onDocPointerDown = (ev: PointerEvent) => {
      const target = ev.target as HTMLElement | null;
      if (target?.closest('[data-hud-menu="true"]')) return;
      setMenuOpen(false);
      setLangSubmenuOpen(false);
    };
    window.addEventListener('pointerdown', onDocPointerDown);
    return () => window.removeEventListener('pointerdown', onDocPointerDown);
  }, [menuOpen]);

  // Determine dominant active session with priority preemption:
  // 1. Pending approval's session (highest priority)
  // 2. User-pinned session (if still present in fleet)
  // 3. Backend dominant_session_id -> error -> running -> thinking -> waiting -> first session
  const dominantSession = useMemo(() => {
    if (pendingApproval) {
      const approvalSession = fleet.sessions.find((s) => s.id === pendingApproval.session_id);
      if (approvalSession) return approvalSession;
    }
    if (pinnedSessionId) {
      const pinned = fleet.sessions.find((s) => s.id === pinnedSessionId);
      if (pinned) return pinned;
    }
    if (fleet.dominant_session_id) {
      const found = fleet.sessions.find((s) => s.id === fleet.dominant_session_id);
      if (found) return found;
    }
    return fleet.sessions[0] ?? null;
  }, [fleet.dominant_session_id, fleet.sessions, pendingApproval, pinnedSessionId]);

  const highRiskPendingApproval = useMemo(
    () => isHighRiskApproval(pendingApproval),
    [pendingApproval],
  );

  // Subtle Apple-style bottom-rim micro-dots when >= 2 active sessions exist.
  const multiAgentDots = useMemo(() => {
    if (fleet.sessions.length < 2) return [];
    const active = fleet.sessions.filter((s) => s.state.kind !== 'idle');
    const source = active.length >= 2 ? active : fleet.sessions;
    return source.slice(0, 3).map((s) => ({
      id: s.id,
      isDominant: dominantSession?.id === s.id,
      color: getSessionStateColor(s.state),
    }));
  }, [dominantSession?.id, fleet.sessions]);

  const isCompacting = isSessionCompacting(dominantSession);
  const hasPendingAttention =
    fleet.pending_approvals.length > 0 || fleet.pending_questions.length > 0;

  // Deterministic semantic key for status-change peek (NEVER includes elapsed seconds).
  const dominantStateKey = dominantSession
    ? dominantSession.state.kind === 'error'
      ? `error:${dominantSession.state.code}`
      : isCompacting
        ? 'compacting'
        : dominantSession.state.kind
    : 'idle';

  const peekTriggerKey = dominantSession
    ? `${dominantSession.agent_id}|${dominantStateKey}|${dominantSession.active_tool?.name ?? ''}|${dominantSession.active_tool?.target ?? ''}|${dominantSession.last_summary ?? ''}`
    : 'idle||||';

  const clearPeekRetractTimer = useCallback(() => {
    if (peekRetractTimerRef.current) {
      clearTimeout(peekRetractTimerRef.current);
      peekRetractTimerRef.current = null;
    }
  }, []);

  // Cleanup retract timer on unmount.
  useEffect(() => () => clearPeekRetractTimer(), [clearPeekRetractTimer]);

  // Trigger downward spring peek (or horizontal sideways stretch in compact capsule mode)
  // when semantic state changes while collapsed.
  useEffect(() => {
    if (!hydrated) return;
    if (baselinePeekKeyRef.current === null) {
      baselinePeekKeyRef.current = peekTriggerKey;
      return;
    }
    if (peekTriggerKey === baselinePeekKeyRef.current) return;
    baselinePeekKeyRef.current = peekTriggerKey;

    if (!expanded && (settings.peek_on_status_change || settings.compact_collapsed_pill)) {
      setStatusPeeking(true);
      clearPeekRetractTimer();
      if (!hasPendingAttention) {
        const duration = settings.compact_collapsed_pill
          ? COMPACT_STRETCH_DURATION_MS
          : STATUS_PEEK_DURATION_MS;
        peekRetractTimerRef.current = setTimeout(() => {
          setStatusPeeking(false);
          peekRetractTimerRef.current = null;
        }, duration);
      }
    }
  }, [
    clearPeekRetractTimer,
    expanded,
    hasPendingAttention,
    hydrated,
    peekTriggerKey,
    settings.compact_collapsed_pill,
    settings.peek_on_status_change,
  ]);

  // Keep peek/stretch extended while approvals or questions are pending; retract ~0.9s after cleared.
  // Also immediately retract if user disables peek (and is not in compact mode) or expands the HUD.
  useEffect(() => {
    if ((!settings.peek_on_status_change && !settings.compact_collapsed_pill) || expanded) {
      clearPeekRetractTimer();
      setStatusPeeking(false);
      prevPendingAttentionRef.current = hasPendingAttention;
      return;
    }

    if (hasPendingAttention) {
      clearPeekRetractTimer();
      setStatusPeeking(true);
    } else if (prevPendingAttentionRef.current) {
      clearPeekRetractTimer();
      peekRetractTimerRef.current = setTimeout(() => {
        setStatusPeeking(false);
        peekRetractTimerRef.current = null;
      }, ATTENTION_PEEK_POST_CLEAR_MS);
    }
    prevPendingAttentionRef.current = hasPendingAttention;
  }, [
    clearPeekRetractTimer,
    expanded,
    hasPendingAttention,
    settings.compact_collapsed_pill,
    settings.peek_on_status_change,
  ]);

  const activeAgentIds = useMemo(
    () => Array.from(new Set(fleet.sessions.map((s) => s.agent_id))),
    [fleet.sessions],
  );

  // Only interactive text surfaces need OS keyboard focus. Clipboard-history opt-in is a
  // background watcher and must never turn a plain hover-expand into a focus grab.
  const wantsKeyboard =
    expanded &&
    (hudInputFocused ||
      inlineMode === 'sessions' ||
      inlineMode === 'translator' ||
      inlineMode === 'settings' ||
      inlineMode === 'question' ||
      inlineMode === 'doctor' ||
      inlineMode === 'cost' ||
      inlineMode === 'guide' ||
      inlineMode === 'about');

  // Release inline keyboard focus cleanly when the island collapses or another OS app takes focus.
  useEffect(() => {
    if (!expanded) {
      setHudInputFocused(false);
    }
  }, [expanded]);

  useEffect(() => {
    const onWindowBlur = () => setHudInputFocused(false);
    window.addEventListener('blur', onWindowBlur);
    return () => window.removeEventListener('blur', onWindowBlur);
  }, []);

  const inTauri = isTauriRuntime();
  const isFlush = settings.placement === 'flush_top';
  const topEarRadius = 0;
  const isWindowsPlatform =
    windowingCapability !== null
      ? windowingCapability === 'windows_win32_topmost'
      : typeof navigator !== 'undefined' &&
        /win/i.test(navigator.platform || navigator.userAgent);
  const collapsedGlassStyle = settings.collapsed_glass_style ?? 'auto';
  const useCollapsedGlass =
    collapsedGlassStyle === 'glass' ||
    (collapsedGlassStyle === 'auto' && isWindowsPlatform);
  // Light Frost floating pill always uses frosted behind-window blur (never sheer unblurred alpha).
  const isLightCollapsedPill =
    settings.glass_theme === 'light' && (useCollapsedGlass || !isFlush);
  const hasCustomFloatingOffset =
    settings.floating_offset_x !== null || settings.floating_offset_y !== null;

  // Dynamic island sizing purely from active widget count (zero pagination arrows, zero clipping):
  // - Every widget card is locked to a crisp 170×160 natural size inside `bodyWidth` with clean
  //   normal inward rounded corners on all 4 corners (zero outward concave ear inflation).
  const widgetCount = Math.max(2, activeWidgets.length);
  const cardGap = widgetCount >= 8 ? 8 : 10;
  const padX = widgetCount >= 8 ? 12 : 16;
  const naturalWidgetsWidth =
    widgetCount * CARD_WIDTH_PX + (widgetCount - 1) * cardGap + padX * 2;

  const hostWidth =
    inTauri && monitorMetrics
      ? Math.min(viewportWidth, monitorMetrics.width_logical)
      : viewportWidth;
  const maxExpandedWidth = isFlush
    ? Math.max(340, Math.min(MAX_ENVELOPE_INNER_WIDTH_PX, hostWidth - 4))
    : Math.max(360, Math.min(MAX_ENVELOPE_INNER_WIDTH_PX, hostWidth - 16));

  const fitScale =
    naturalWidgetsWidth > maxExpandedWidth ? maxExpandedWidth / naturalWidgetsWidth : 1;
  const scaledWidgetsWidth = fitScale < 1 ? maxExpandedWidth : naturalWidgetsWidth;
  const scaledWidgetsHeight =
    fitScale < 1
      ? Math.ceil(NATURAL_WIDGET_STRIP_HEIGHT_PX * fitScale)
      : NATURAL_WIDGET_STRIP_HEIGHT_PX;

  const hasHardwareNotch = Boolean(monitorMetrics?.has_hardware_notch);
  const notchWidthLogical =
    hasHardwareNotch && monitorMetrics && monitorMetrics.notch_width_logical > 0
      ? Math.round(monitorMetrics.notch_width_logical)
      : 0;
  const isNotchedFlush = isFlush && notchWidthLogical > 0;
  const isCompactCapsule = Boolean(settings.compact_collapsed_pill) && !isNotchedFlush;
  const isCompactStatusStretched =
    !expanded &&
    isCompactCapsule &&
    (hasPendingAttention || statusPeeking || peekVisible || completionFlash);
  const isCompactStretched =
    isCompactStatusStretched ||
    (!expanded && isCompactCapsule && (hovered || compactPostCollapsing));
  // Avoid double-axis downward peek while compact horizontal stretch is active —
  // horizontal sideways expansion IS the peek in compact capsule mode!
  const showPeekLine =
    !expanded &&
    !isCompactCapsule &&
    settings.peek_on_status_change &&
    (hasPendingAttention || statusPeeking || peekVisible || completionFlash);

  const expandedBodyWidth = useMemo(() => {
    if (inlineMode === 'question') return Math.min(740, maxExpandedWidth);
    if (inlineMode === 'add_widgets') return Math.min(640, maxExpandedWidth);
    if (inlineMode !== 'widgets') return Math.min(860, maxExpandedWidth);
    return scaledWidgetsWidth;
  }, [inlineMode, maxExpandedWidth, scaledWidgetsWidth]);

  const expandedHeight = useMemo(() => {
    if (inlineMode === 'question') return 220;
    if (inlineMode === 'add_widgets') return 226;
    if (inlineMode !== 'widgets') return 344;
    return scaledWidgetsHeight;
  }, [inlineMode, scaledWidgetsHeight]);

  const collapsedWidth = isNotchedFlush
    ? Math.round(notchWidthLogical + EAR_WING_PX * 2)
    : isCompactCapsule
      ? isCompactStretched
        ? COLLAPSED_BODY_WIDTH_PX
        : COLLAPSED_COMPACT_WIDTH_PX
      : COLLAPSED_BODY_WIDTH_PX;
  const collapsedBaseHeight = isNotchedFlush
    ? Math.round(
        Math.max(
          30,
          Math.min(44, monitorMetrics?.notch_height_logical || COLLAPSED_FLUSH_HEIGHT_PX),
        ),
      )
    : isFlush
      ? COLLAPSED_FLUSH_HEIGHT_PX
      : COLLAPSED_FLOATING_HEIGHT_PX;
  const collapsedHeight = showPeekLine
    ? collapsedBaseHeight + COLLAPSED_PEEK_HEIGHT_PX
    : collapsedBaseHeight;
  const targetWidth = expanded ? expandedBodyWidth : collapsedWidth;
  const targetHeight = expanded ? expandedHeight : collapsedHeight;

  const cornerRadius = expanded
    ? inlineMode === 'widgets' && fitScale < 1
      ? Math.round(24 * fitScale)
      : 24
    : isFlush
      ? 17
      : 18;
  const squareTopCorners =
    !expanded && isFlush && !settings.flush_collapsed_top_rounded;

  // Sync exact ActiveRect geometry and native behind-window vibrancy mask/region metadata
  // to the Tauri backend on every mount, mode switch, resize, and spring morph frame.
  const syncActiveRect = useCallback(() => {
    const el = islandRef.current;
    if (!el) return;

    const rect = el.getBoundingClientRect();
    const next: ActiveRect = {
      x: Math.round(rect.left),
      y: Math.round(rect.top),
      width: Math.round(rect.width),
      height: Math.round(rect.height),
      wants_keyboard: wantsKeyboard,
      expanded,
      corner_radius: cornerRadius,
      top_ear_radius: topEarRadius,
      square_top_corners: squareTopCorners,
      vibrancy_enabled:
        (expanded || useCollapsedGlass || isLightCollapsedPill) &&
        settings.glass_theme !== 'clear' &&
        settings.glass_theme !== 'pure_black',
    };
    const prev = lastReportedRectRef.current;
    if (
      prev &&
      prev.x === next.x &&
      prev.y === next.y &&
      prev.width === next.width &&
      prev.height === next.height &&
      prev.wants_keyboard === next.wants_keyboard &&
      prev.expanded === next.expanded &&
      prev.corner_radius === next.corner_radius &&
      prev.top_ear_radius === next.top_ear_radius &&
      prev.square_top_corners === next.square_top_corners &&
      prev.vibrancy_enabled === next.vibrancy_enabled
    ) {
      return;
    }
    lastReportedRectRef.current = next;
    reportActiveRect(next);
  }, [
    cornerRadius,
    expanded,
    reportActiveRect,
    settings.glass_theme,
    squareTopCorners,
    topEarRadius,
    useCollapsedGlass,
    isLightCollapsedPill,
    wantsKeyboard,
  ]);

  const syncActiveRectRef = useRef(syncActiveRect);
  syncActiveRectRef.current = syncActiveRect;

  const clearScheduledResyncs = useCallback(() => {
    const handles = resyncHandlesRef.current;
    if (handles.raf !== null) {
      cancelAnimationFrame(handles.raf);
      handles.raf = null;
    }
    if (handles.t150 !== null) {
      clearTimeout(handles.t150);
      handles.t150 = null;
    }
    if (handles.t400 !== null) {
      clearTimeout(handles.t400);
      handles.t400 = null;
    }
  }, []);

  const scheduleTransitionResync = useCallback(() => {
    lastReportedRectRef.current = null;
    if (typeof window !== 'undefined') {
      const width = window.innerWidth;
      const height = window.innerHeight;
      setViewportSize((prev) =>
        prev.width === width && prev.height === height ? prev : { width, height },
      );
    }
    clearScheduledResyncs();
    resyncHandlesRef.current.raf = requestAnimationFrame(() => {
      resyncHandlesRef.current.raf = null;
      lastReportedRectRef.current = null;
      syncActiveRectRef.current();
    });
    resyncHandlesRef.current.t150 = setTimeout(() => {
      resyncHandlesRef.current.t150 = null;
      lastReportedRectRef.current = null;
      if (typeof window !== 'undefined') {
        const width = window.innerWidth;
        const height = window.innerHeight;
        setViewportSize((prev) =>
          prev.width === width && prev.height === height ? prev : { width, height },
        );
      }
      syncActiveRectRef.current();
    }, 150);
    resyncHandlesRef.current.t400 = setTimeout(() => {
      resyncHandlesRef.current.t400 = null;
      lastReportedRectRef.current = null;
      if (typeof window !== 'undefined') {
        const width = window.innerWidth;
        const height = window.innerHeight;
        setViewportSize((prev) =>
          prev.width === width && prev.height === height ? prev : { width, height },
        );
      }
      syncActiveRectRef.current();
    }, 400);
  }, [clearScheduledResyncs]);

  // Keep viewportSize reactive & force ActiveRect resync on window resize (display hotplug / DPI change).
  useEffect(() => {
    const onResize = () => scheduleTransitionResync();
    window.addEventListener('resize', onResize);
    return () => {
      window.removeEventListener('resize', onResize);
      clearScheduledResyncs();
    };
  }, [clearScheduledResyncs, scheduleTransitionResync]);

  // Force ActiveRect invalidation & staggered reflow sync whenever host monitor metrics change.
  useEffect(() => {
    if (!monitorMetrics) return;
    scheduleTransitionResync();
    return () => clearScheduledResyncs();
  }, [
    clearScheduledResyncs,
    monitorMetrics,
    monitorMetrics?.id,
    monitorMetrics?.width_logical,
    monitorMetrics?.height_logical,
    monitorMetrics?.scale_factor,
    monitorMetrics?.origin_x,
    monitorMetrics?.origin_y,
    monitorMetrics?.notch_width_logical,
    monitorMetrics?.notch_height_logical,
    scheduleTransitionResync,
  ]);

  useEffect(() => {
    syncActiveRect();
    const el = islandRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const obs = new ResizeObserver(() => syncActiveRect());
    obs.observe(el);
    if (typeof document !== 'undefined' && document.documentElement) {
      obs.observe(document.documentElement);
    }
    return () => obs.disconnect();
  }, [
    syncActiveRect,
    inlineMode,
    pendingApproval?.request_id,
    pendingQuestion?.request_id,
    peekVisible,
    statusPeeking,
    settings.peek_on_status_change,
    settings.placement,
    settings.collapsed_glass_style,
    settings.compact_collapsed_pill,
    isCompactStretched,
    activeWidgets.length,
    viewportWidth,
    viewportHeight,
    monitorMetrics?.id,
    monitorMetrics?.width_logical,
    monitorMetrics?.height_logical,
    monitorMetrics?.scale_factor,
    monitorMetrics?.notch_width_logical,
    monitorMetrics?.notch_height_logical,
  ]);

  // Track user pointer movement and pill auto-resize timestamps so an expanding
  // status stretch or downward peek colliding with a stationary cursor never
  // falsely triggers hover-expand.
  useEffect(() => {
    const onMove = () => {
      lastPointerMoveAtRef.current = Date.now();
    };
    window.addEventListener('pointermove', onMove, { passive: true });
    return () => window.removeEventListener('pointermove', onMove);
  }, []);

  useEffect(() => {
    const stretchActive = isCompactStatusStretched || showPeekLine;
    if (stretchActive && !prevPillStretchActiveRef.current) {
      lastAutoResizeAtRef.current = Date.now();
    }
    prevPillStretchActiveRef.current = stretchActive;
  }, [isCompactStatusStretched, showPeekLine]);

  // Run symmetric 2-stage collapse when leaving expanded state in compact capsule mode
  // (expanded -> 260px stretched pill -> COMPACT_STRETCH_DURATION_MS dwell -> 78px compact capsule).
  useEffect(() => {
    const wasExpanded = prevExpandedRef.current;
    prevExpandedRef.current = expanded;

    if (expanded || !isCompactCapsule) {
      if (compactPostCollapseTimerRef.current) {
        clearTimeout(compactPostCollapseTimerRef.current);
        compactPostCollapseTimerRef.current = null;
      }
      setCompactPostCollapsing(false);
      return;
    }

    if (wasExpanded && !expanded) {
      setCompactPostCollapsing(true);
      if (compactPostCollapseTimerRef.current) {
        clearTimeout(compactPostCollapseTimerRef.current);
      }
      compactPostCollapseTimerRef.current = setTimeout(() => {
        compactPostCollapseTimerRef.current = null;
        setCompactPostCollapsing(false);
      }, COMPACT_POST_COLLAPSE_STAGE_MS);
    }
  }, [expanded, isCompactCapsule]);

  const triggerExpand = useCallback(() => {
    if (isRepositioningRef.current || repositionSessionRef.current !== null) return;
    if (compactPostCollapseTimerRef.current) {
      clearTimeout(compactPostCollapseTimerRef.current);
      compactPostCollapseTimerRef.current = null;
    }
    setCompactPostCollapsing(false);
    setExpanded(true);
  }, [setExpanded]);

  // Drive expand/collapse cleanly from native OS hit-test hover transitions in Tauri.
  useEffect(() => {
    if (!inTauri) return;
    if (hovered === prevNativeHoveredRef.current) return;
    prevNativeHoveredRef.current = hovered;

    if (hovered) {
      if (collapseTimerRef.current) {
        clearTimeout(collapseTimerRef.current);
        collapseTimerRef.current = null;
      }
      if (compactPostCollapseTimerRef.current) {
        clearTimeout(compactPostCollapseTimerRef.current);
        compactPostCollapseTimerRef.current = null;
      }
      setCompactPostCollapsing(false);
      const now = Date.now();
      const hitByAutoResize =
        now - lastAutoResizeAtRef.current < 550 && now - lastPointerMoveAtRef.current > 250;
      // In compact 2-icon capsule mode, hovering stretches the pill to standard 260px
      // width so you can glance at status; clicking expands into the full widget strip.
      if (
        !expanded &&
        !isCompactCapsule &&
        !pendingApproval &&
        !hitByAutoResize &&
        !isRepositioningRef.current &&
        repositionSessionRef.current === null
      ) {
        if (settings.placement === 'floating_top') {
          if (expandTimerRef.current) {
            clearTimeout(expandTimerRef.current);
          }
          expandTimerRef.current = setTimeout(() => {
            expandTimerRef.current = null;
            if (!isRepositioningRef.current && repositionSessionRef.current === null) {
              triggerExpand();
            }
          }, FLOATING_HOVER_EXPAND_DELAY_MS);
        } else {
          triggerExpand();
        }
      }
    } else {
      if (expandTimerRef.current) {
        clearTimeout(expandTimerRef.current);
        expandTimerRef.current = null;
      }
      if (
        locked ||
        draggingId !== null ||
        isRepositioningRef.current ||
        repositionSessionRef.current !== null ||
        menuOpen ||
        nativeMenuOpenRef.current ||
        inlineMode !== 'widgets' ||
        hudInputFocused
      ) {
        return;
      }
      if (collapseTimerRef.current) {
        clearTimeout(collapseTimerRef.current);
      }
      collapseTimerRef.current = setTimeout(() => {
        if (useHudStore.getState().locked) return;
        setExpanded(false);
      }, 120);
    }
  }, [
    draggingId,
    expanded,
    hovered,
    hudInputFocused,
    inTauri,
    inlineMode,
    isCompactCapsule,
    locked,
    menuOpen,
    pendingApproval,
    setExpanded,
    settings.placement,
    triggerExpand,
  ]);

  // Global keyboard shortcuts inside the island: Y / N / A for approvals, Esc to dismiss inline view.
  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      const target = ev.target;
      const isTyping =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement;

      if (ev.key === 'Escape') {
        if (isTyping && target instanceof HTMLElement) {
          target.blur();
          setHudInputFocused(false);
          return;
        }
        if (menuOpen) {
          setMenuOpen(false);
          setLangSubmenuOpen(false);
          return;
        }
        if (inlineMode !== 'widgets') {
          closeInlineMode();
          return;
        }
        if (locked) {
          setLocked(false);
          setExpanded(false);
        }
        return;
      }

      if (isTyping || !pendingApproval) return;
      // Modifier-guarded approval shortcuts only (Cmd/Ctrl+Enter allow, Cmd/Ctrl+Backspace deny)
      // so stray single-letter typing can never accidentally approve a command.
      if ((ev.metaKey || ev.ctrlKey) && ev.key === 'Enter') {
        ev.preventDefault();
        void resolveApproval(pendingApproval.request_id, { decision: 'allow' });
      } else if ((ev.metaKey || ev.ctrlKey) && ev.key === 'Backspace') {
        ev.preventDefault();
        void resolveApproval(pendingApproval.request_id, { decision: 'deny', reason: null });
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    closeInlineMode,
    inlineMode,
    locked,
    menuOpen,
    pendingApproval,
    resolveApproval,
    setExpanded,
    setLocked,
  ]);

  // Pointer-event drag-to-reorder & drag-out-to-remove (WKWebView-safe, never hijacked by file-drop).
  const handleCardPointerDown = useCallback(
    (widgetId: WidgetId, e: ReactPointerEvent<HTMLElement>) => {
      if (e.button !== 0) return;
      const target = e.target as HTMLElement | null;
      if (
        target?.closest('input, textarea, select, [data-no-drag="true"]')
      ) {
        return;
      }

      dragSessionRef.current = {
        id: widgetId,
        startX: e.clientX,
        startY: e.clientY,
        swapAdjustment: 0,
        cardStep: CARD_WIDTH_PX + cardGap,
        fitScale,
        activated: false,
        removeReady: false,
      };
    },
    [cardGap, fitScale],
  );

  useEffect(() => {
    const onPointerMove = (e: PointerEvent) => {
      const session = dragSessionRef.current;
      if (!session) return;

      const rawDx = e.clientX - session.startX;
      const rawDy = e.clientY - session.startY;

      if (!session.activated) {
        if (Math.hypot(rawDx, rawDy) < DRAG_ACTIVATION_PX) {
          return;
        }
        session.activated = true;
        suppressNextClickRef.current = true;
        setDraggingId(session.id);
        setMenuOpen(false);
        setLangSubmenuOpen(false);
      }

      const scale = session.fitScale > 0 ? session.fitScale : 1;
      const dx = rawDx / scale;
      const dy = rawDy / scale;

      const list = activeWidgetsRef.current;
      const canRemove = list.length > 2;
      const nextRemoveReady = canRemove && Math.abs(dy) > DRAG_REMOVE_THRESHOLD_PX;
      if (nextRemoveReady !== session.removeReady) {
        session.removeReady = nextRemoveReady;
        setRemoveReady(nextRemoveReady);
      }

      // Live left/right neighbor swap once dragged past half a card width (scale-adjusted).
      const currentIdx = list.findIndex((w) => w.id === session.id);
      if (currentIdx < 0) return;
      const effectiveDx = dx - session.swapAdjustment;
      const threshold = session.cardStep * 0.48;

      if (effectiveDx > threshold && currentIdx < list.length - 1) {
        const rightNeighbor = list[currentIdx + 1];
        session.swapAdjustment += session.cardStep;
        void reorderWidgets(session.id, rightNeighbor.id);
      } else if (effectiveDx < -threshold && currentIdx > 0) {
        const leftNeighbor = list[currentIdx - 1];
        session.swapAdjustment -= session.cardStep;
        void reorderWidgets(session.id, leftNeighbor.id);
      }
    };

    const finishDrag = () => {
      const session = dragSessionRef.current;
      if (!session) return;
      dragSessionRef.current = null;

      if (session.activated) {
        if (session.removeReady && activeWidgetsRef.current.length > 2) {
          void toggleWidget(session.id);
        }
        setDraggingId(null);
        setRemoveReady(false);
        setTimeout(() => {
          suppressNextClickRef.current = false;
        }, 60);
      }
    };

    const suppressClickAfterDrag = (e: MouseEvent) => {
      if (suppressNextClickRef.current) {
        e.preventDefault();
        e.stopPropagation();
        suppressNextClickRef.current = false;
      }
    };

    window.addEventListener('pointermove', onPointerMove, { passive: true });
    window.addEventListener('pointerup', finishDrag);
    window.addEventListener('pointercancel', finishDrag);
    window.addEventListener('click', suppressClickAfterDrag, true);
    return () => {
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('pointerup', finishDrag);
      window.removeEventListener('pointercancel', finishDrag);
      window.removeEventListener('click', suppressClickAfterDrag, true);
    };
  }, [reorderWidgets, toggleWidget]);

  const cancelPendingExpand = useCallback(() => {
    if (expandTimerRef.current) {
      clearTimeout(expandTimerRef.current);
      expandTimerRef.current = null;
    }
  }, []);

  const cancelPendingCollapse = useCallback(() => {
    if (collapseTimerRef.current) {
      clearTimeout(collapseTimerRef.current);
      collapseTimerRef.current = null;
    }
    if (compactPostCollapseTimerRef.current) {
      clearTimeout(compactPostCollapseTimerRef.current);
      compactPostCollapseTimerRef.current = null;
    }
    setCompactPostCollapsing(false);
  }, []);

  useEffect(() => () => {
    cancelPendingExpand();
    cancelPendingCollapse();
  }, [cancelPendingCollapse, cancelPendingExpand]);

  // True while the OS cursor is inside the island's on-screen rect. Used after the native menu
  // closes: the menu swallowed the pointer events, so the DOM cannot tell us whether the cursor
  // is still over the island.
  const cursorOverIsland = useCallback(async (): Promise<boolean> => {
    const el = islandRef.current;
    if (!el) return false;
    try {
      const win = getCurrentWindow();
      const [cursor, origin, scale] = await Promise.all([
        cursorPosition(),
        win.innerPosition(),
        win.scaleFactor(),
      ]);
      const rect = el.getBoundingClientRect();
      const x = (cursor.x - origin.x) / scale;
      const y = (cursor.y - origin.y) / scale;
      return x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom;
    } catch {
      return false;
    }
  }, []);

  useEffect(() => {
    if (locked) {
      cancelPendingCollapse();
    }
  }, [cancelPendingCollapse, locked]);

  const finishNativeContextMenu = useCallback(() => {
    if (!nativeMenuOpenRef.current) return;
    nativeMenuOpenRef.current = false;
    if (
      useHudStore.getState().locked ||
      lockedRef.current ||
      draggingIdRef.current !== null ||
      inlineModeRef.current !== 'widgets' ||
      hudInputFocusedRef.current
    ) {
      return;
    }
    void cursorOverIsland().then((inside) => {
      // A new menu may have opened or Lock Open may have been toggled while querying the cursor.
      if (nativeMenuOpenRef.current || useHudStore.getState().locked || lockedRef.current) return;
      if (inside) {
        // The menu swallowed the pointer events; resync hover so a later exit collapses normally.
        setHovered(true);
        return;
      }
      setHovered(false);
      cancelPendingCollapse();
      collapseTimerRef.current = setTimeout(() => {
        if (useHudStore.getState().locked || lockedRef.current) return;
        setExpanded(false);
      }, 140);
    });
  }, [cancelPendingCollapse, cursorOverIsland, setExpanded, setHovered]);

  // The native menu emits this after `popup_menu` returns (i.e. once it is dismissed). Keep the
  // listener subscribed once; `finishNativeContextMenu` is looked up through a ref so re-renders
  // never leave a gap where the event could be missed.
  const finishNativeMenuRef = useRef(finishNativeContextMenu);
  finishNativeMenuRef.current = finishNativeContextMenu;
  useEffect(() => {
    if (!inTauri) return;
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listen('toprail://hud-menu-closed', () => finishNativeMenuRef.current()).then((fn) => {
      if (disposed) {
        fn();
      } else {
        unlisten = fn;
      }
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [inTauri]);

  // Long-press (350ms) drag-to-reposition for collapsed floating capsule mode.
  const cancelRepositionSession = useCallback((persistFinal: boolean) => {
    const session = repositionSessionRef.current;
    if (!session) return;
    if (session.timer !== null) {
      clearTimeout(session.timer);
      session.timer = null;
    }
    if (session.rafId !== null) {
      cancelAnimationFrame(session.rafId);
      session.rafId = null;
    }
    repositionSessionRef.current = null;
    if (session.active) {
      isRepositioningRef.current = false;
      setIsRepositioning(false);
      if (persistFinal) {
        void tauriBridge.setHudFloatingOffset(session.lastOffsetX, session.lastOffsetY, true);
        if (!inTauri) {
          setPreviewFloatingOffset({ x: session.lastOffsetX, y: session.lastOffsetY });
          void updateSettings({
            floating_offset_x: session.lastOffsetX,
            floating_offset_y: session.lastOffsetY,
          });
        }
      }
      setTimeout(() => {
        suppressNextClickRef.current = false;
      }, 80);
    }
  }, [inTauri, updateSettings]);

  const startRepositionSession = useCallback(
    (e: ReactPointerEvent<HTMLElement>, immediate: boolean) => {
      cancelPendingExpand();
      cancelPendingCollapse();
      cancelRepositionSession(false);

      const baseX = settings.floating_offset_x ?? 0;
      const baseY = settings.floating_offset_y ?? 0;
      const session = {
        pointerId: e.pointerId,
        startClientX: e.clientX,
        startClientY: e.clientY,
        startScreenX: e.screenX,
        startScreenY: e.screenY,
        baseOffsetX: baseX,
        baseOffsetY: baseY,
        lastOffsetX: baseX,
        lastOffsetY: baseY,
        timer: null as ReturnType<typeof setTimeout> | null,
        rafId: null as number | null,
        pendingOffset: null as { x: number; y: number } | null,
        active: immediate,
        fromExpandedHandle: immediate,
      };
      if (immediate) {
        suppressNextClickRef.current = true;
        isRepositioningRef.current = true;
        setIsRepositioning(true);
        setMenuOpen(false);
        setLangSubmenuOpen(false);
      } else {
        session.timer = setTimeout(() => {
          if (repositionSessionRef.current !== session) return;
          session.timer = null;
          session.active = true;
          suppressNextClickRef.current = true;
          isRepositioningRef.current = true;
          setIsRepositioning(true);
          setMenuOpen(false);
          setLangSubmenuOpen(false);
        }, LONG_PRESS_REPOSITION_MS);
      }
      repositionSessionRef.current = session;
    },
    [
      cancelPendingCollapse,
      cancelPendingExpand,
      cancelRepositionSession,
      settings.floating_offset_x,
      settings.floating_offset_y,
    ],
  );

  const handleFloatingPillPointerDown = useCallback(
    (e: ReactPointerEvent<HTMLElement>) => {
      if (e.button !== 0 || expanded || settings.placement !== 'floating_top') return;
      const target = e.target as HTMLElement | null;
      if (target?.closest('[data-no-reposition="true"]')) return;
      startRepositionSession(e, false);
    },
    [expanded, settings.placement, startRepositionSession],
  );

  const handleExpandedGrabPointerDown = useCallback(
    (e: ReactPointerEvent<HTMLElement>) => {
      if (e.button !== 0 || settings.placement !== 'floating_top') return;
      e.stopPropagation();
      startRepositionSession(e, true);
    },
    [settings.placement, startRepositionSession],
  );

  useEffect(() => {
    if (settings.placement !== 'floating_top') {
      cancelRepositionSession(false);
      return;
    }
    if (expanded && !repositionSessionRef.current?.fromExpandedHandle) {
      cancelRepositionSession(false);
    }
  }, [cancelRepositionSession, expanded, settings.placement]);

  useEffect(() => {
    if (!inTauri) {
      if (settings.placement === 'floating_top' && hasCustomFloatingOffset) {
        setPreviewFloatingOffset({
          x: settings.floating_offset_x ?? 0,
          y: settings.floating_offset_y ?? 0,
        });
      } else {
        setPreviewFloatingOffset(null);
      }
    }
  }, [
    hasCustomFloatingOffset,
    inTauri,
    settings.floating_offset_x,
    settings.floating_offset_y,
    settings.placement,
  ]);

  useEffect(() => {
    const onPointerMove = (e: PointerEvent) => {
      const session = repositionSessionRef.current;
      if (!session || e.pointerId !== session.pointerId) return;

      if (!session.active) {
        const dist = Math.hypot(
          e.clientX - session.startClientX,
          e.clientY - session.startClientY,
        );
        if (dist < REPOSITION_DRAG_ACTIVATION_PX) {
          return;
        }
        if (session.timer !== null) {
          clearTimeout(session.timer);
          session.timer = null;
        }
        session.active = true;
        suppressNextClickRef.current = true;
        isRepositioningRef.current = true;
        setIsRepositioning(true);
        setMenuOpen(false);
        setLangSubmenuOpen(false);
      }

      const nextX = Math.round(session.baseOffsetX + (e.screenX - session.startScreenX));
      const nextY = Math.round(session.baseOffsetY + (e.screenY - session.startScreenY));
      if (nextX === session.lastOffsetX && nextY === session.lastOffsetY) return;
      session.lastOffsetX = nextX;
      session.lastOffsetY = nextY;
      session.pendingOffset = { x: nextX, y: nextY };

      if (session.rafId === null) {
        session.rafId = requestAnimationFrame(() => {
          session.rafId = null;
          const pending = session.pendingOffset;
          if (!pending) return;
          session.pendingOffset = null;
          void tauriBridge.setHudFloatingOffset(pending.x, pending.y, false);
          if (!inTauri) {
            setPreviewFloatingOffset(pending);
          }
        });
      }
    };

    const onPointerEnd = (e: PointerEvent) => {
      const session = repositionSessionRef.current;
      if (!session || e.pointerId !== session.pointerId) return;
      cancelRepositionSession(true);
    };

    window.addEventListener('pointermove', onPointerMove, { passive: true });
    window.addEventListener('pointerup', onPointerEnd);
    window.addEventListener('pointercancel', onPointerEnd);
    return () => {
      window.removeEventListener('pointermove', onPointerMove);
      window.removeEventListener('pointerup', onPointerEnd);
      window.removeEventListener('pointercancel', onPointerEnd);
      cancelRepositionSession(false);
    };
  }, [cancelRepositionSession, inTauri]);

  const handleMouseEnter = () => {
    cancelPendingCollapse();
    setHovered(true);
    const now = Date.now();
    const hitByAutoResize =
      now - lastAutoResizeAtRef.current < 550 && now - lastPointerMoveAtRef.current > 250;
    // In compact 2-icon capsule mode, hovering stretches to standard 260px pill; click expands.
    if (
      !expanded &&
      !isCompactCapsule &&
      !pendingApproval &&
      !hitByAutoResize &&
      !isRepositioningRef.current &&
      repositionSessionRef.current === null
    ) {
      if (settings.placement === 'floating_top') {
        cancelPendingExpand();
        expandTimerRef.current = setTimeout(() => {
          expandTimerRef.current = null;
          if (!isRepositioningRef.current && repositionSessionRef.current === null) {
            triggerExpand();
          }
        }, FLOATING_HOVER_EXPAND_DELAY_MS);
      } else {
        triggerExpand();
      }
    }
  };

  const handleMouseLeave = () => {
    cancelPendingExpand();
    setHovered(false);
    // Keep open when locked, dragging, repositioning, quick-menu open, typing inside a widget, or in inline view.
    if (
      locked ||
      draggingId !== null ||
      isRepositioningRef.current ||
      repositionSessionRef.current !== null ||
      menuOpen ||
      nativeMenuOpenRef.current ||
      inlineMode !== 'widgets' ||
      hudInputFocused
    ) {
      return;
    }
    cancelPendingCollapse();
    collapseTimerRef.current = setTimeout(() => {
      if (useHudStore.getState().locked || lockedRef.current) return;
      setExpanded(false);
    }, 140);
  };

  const handleTriggerOverlay = (tab: OverlayTab) => {
    setMenuOpen(false);
    setLangSubmenuOpen(false);
    if (isDemoMode && settings.overlay_mode === 'centered_overlay' && onOpenOverlayPreview) {
      onOpenOverlayPreview(tab);
      return;
    }
    void openFeatureView(tab);
  };

  const buildContextMenuLabels = useCallback((): ContextMenuLabels => {
    return {
      sessions: t('overlay.tabs.sessions'),
      cost: t('overlay.tabs.cost'),
      translator: t('overlay.tabs.translator'),
      doctor: t('overlay.tabs.doctor'),
      settings: t('overlay.tabs.settings'),
      glass_theme_menu: t('settings_view.glass_label'),
      collapsed_glass_menu: t('settings_view.collapsed_glass_style_label'),
      collapsed_glass_auto: t('settings_view.collapsed_glass_style_auto'),
      collapsed_glass_glass: t('settings_view.collapsed_glass_style_glass'),
      collapsed_glass_solid: t('settings_view.collapsed_glass_style_solid'),
      placement_flush_top: t('settings_view.placement_flush_top'),
      placement_floating_top: t('settings_view.placement_floating_top'),
      glass_obsidian: t('settings_view.glass_obsidian'),
      glass_frosted: t('settings_view.glass_frosted'),
      glass_light: t('settings_view.glass_light'),
      glass_pure_black: t('settings_view.glass_pure_black'),
      glass_clear: t('settings_view.glass_clear'),
      flush_corners_rounded: t('context_menu.flush_corners_rounded'),
      compact_collapsed_pill: t('context_menu.compact_collapsed_pill'),
      reset_floating_position: t('context_menu.reset_floating_position'),
      peek_on_status_change: t('context_menu.peek_on_status_change'),
      language: t('hud.switch_language'),
      guide: t('context_menu.guide'),
      about: t('context_menu.about'),
      quit: t('context_menu.quit'),
      locales: SUPPORTED_LOCALES.map((code) => ({
        code,
        label: LOCALE_ENDONYMS[code],
      })),
    };
  }, [t]);

  const openContextMenuAt = useCallback(
    (clientX: number, clientY: number) => {
      if (inTauri) {
        setMenuOpen(false);
        setLangSubmenuOpen(false);
        nativeMenuOpenRef.current = true;
        void tauriBridge.showHudContextMenu(buildContextMenuLabels()).catch(() => {
          // The menu could not even be queued; the menu-closed event will never arrive.
          nativeMenuOpenRef.current = false;
        });
        return;
      }
      setMenuAnchor({ x: Math.round(clientX), y: Math.round(clientY) });
      setMenuOpen(true);
      setLangSubmenuOpen(false);
    },
    [buildContextMenuLabels, inTauri],
  );

  const handleQuitApp = useCallback(() => {
    setMenuOpen(false);
    setLangSubmenuOpen(false);
    if (inTauri) {
      void tauriBridge.quitApp();
      return;
    }
    setLocked(false);
    setExpanded(false);
  }, [inTauri, setExpanded, setLocked]);

  const borderRadiusStyle = {
    borderTopLeftRadius: squareTopCorners ? 0 : cornerRadius,
    borderTopRightRadius: squareTopCorners ? 0 : cornerRadius,
    borderBottomLeftRadius: cornerRadius,
    borderBottomRightRadius: cornerRadius,
  };

  const springTransition = prefersReducedMotion
    ? { duration: 0.16 }
    : expanded
      ? { type: 'spring' as const, stiffness: 360, damping: 29, mass: 0.9 }
      : isCompactCapsule
        ? { type: 'spring' as const, stiffness: 380, damping: 30, mass: 0.85 }
        : { type: 'spring' as const, stiffness: 430, damping: 34, mass: 0.85 };

  const dominantAgentName = dominantSession
    ? t(`agents.${dominantSession.agent_id}`, { defaultValue: dominantSession.agent_id })
    : t('app.name');

  const leftEarQuota = useMemo(
    () =>
      resolveCollapsedBottleneckQuota(
        dominantSession?.agent_id,
        dominantSession?.model,
        dominantSession ? costSummary?.by_agent[dominantSession.agent_id] : null,
        nowMs,
        settings.show_collapsed_quota_ring,
        settings.collapsed_quota_ring_mode ?? 'five_hour',
      ),
    [
      costSummary,
      dominantSession,
      nowMs,
      settings.collapsed_quota_ring_mode,
      settings.show_collapsed_quota_ring,
    ],
  );

  const leftEarTooltip = leftEarQuota
    ? t('hud.quota_ring_tooltip', {
        agent: dominantAgentName,
        remaining: Math.round(leftEarQuota.remainingPercent),
        window: leftEarQuota.windowLabel,
      })
    : dominantAgentName;

  const rightEarQuota = useMemo(
    () =>
      resolveCollapsedSecondaryQuota(
        dominantSession?.agent_id,
        dominantSession?.model,
        dominantSession ? costSummary?.by_agent[dominantSession.agent_id] : null,
        nowMs,
        settings.show_collapsed_quota_ring,
        leftEarQuota?.windowId,
      ),
    [
      costSummary,
      dominantSession,
      leftEarQuota?.windowId,
      nowMs,
      settings.show_collapsed_quota_ring,
    ],
  );

  const rightEarKind = useMemo(
    () =>
      resolveRightEarKind(dominantSession, {
        completionFlash,
        hasPendingApproval: Boolean(pendingApproval),
        hasPendingQuestion: Boolean(pendingQuestion),
      }),
    [completionFlash, dominantSession, pendingApproval, pendingQuestion],
  );

  const rightEarStyle = settings.right_ear_icon_style ?? 'minimal';

  const rightEarTooltip = useMemo(() => {
    const stateLabel = t(`states.${rightEarKind}`);
    if (!rightEarQuota) return stateLabel;
    const quotaLabel = t('hud.quota_ring_tooltip', {
      agent: dominantAgentName,
      remaining: Math.round(rightEarQuota.remainingPercent),
      window: rightEarQuota.windowLabel,
    });
    return `${stateLabel} · ${quotaLabel}`;
  }, [dominantAgentName, rightEarKind, rightEarQuota, t]);

  const collapsedStatusLine = useMemo(() => {
    if (completionFlash) return t('hud.completed_toast');
    if (pendingQuestion) {
      return t('hud.pending_questions', { count: fleet.pending_questions.length });
    }
    if (!dominantSession) return t('hud.idle');
    if (isCompacting) return t('states.compacting');
    if (dominantSession.state.kind === 'running_tool' && dominantSession.active_tool) {
      const elapsed = formatElapsedCompact(dominantSession.active_tool.started_at, nowMs);
      const target = dominantSession.active_tool.target ?? dominantSession.active_tool.name;
      const short = target.length > 14 ? `${target.slice(0, 13)}…` : target;
      return `${short} ${elapsed}`;
    }
    if (dominantSession.state.kind === 'error') {
      return t(`errors.${dominantSession.state.code}`);
    }
    return t(`states.${dominantSession.state.kind}`);
  }, [
    completionFlash,
    dominantSession,
    fleet.pending_questions.length,
    isCompacting,
    nowMs,
    pendingQuestion,
    t,
  ]);

  const collapsedStatusColor = useMemo(() => {
    if (!isLightCollapsedPill) {
      return getSemanticKindColor(rightEarKind);
    }
    switch (rightEarKind) {
      case 'running_tool':
      case 'completed':
        return '#15803d';
      case 'thinking':
        return '#6d28d9';
      case 'compacting':
        return '#0369a1';
      case 'waiting_approval':
        return '#c2410c';
      case 'waiting_answer':
        return '#be185d';
      case 'waiting_user':
        return '#b45309';
      case 'error':
        return '#be123c';
      case 'disconnected':
      case 'idle':
      default:
        return '#475569';
    }
  }, [isLightCollapsedPill, rightEarKind]);

  const peekDetailText = useMemo(() => {
    if (pendingApproval) {
      return pendingApproval.summary
        ? `${pendingApproval.tool_name} · ${pendingApproval.summary}`
        : `${pendingApproval.tool_name} · ${t('states.waiting_approval')}`;
    }
    if (pendingQuestion) {
      return t('states.waiting_answer');
    }
    if (completionFlash || dominantSession?.state.kind === 'completed') {
      return t('states.completed');
    }
    if (!dominantSession) {
      return t('hud.idle');
    }
    if (isCompacting) {
      return t('states.compacting');
    }
    if (dominantSession.state.kind === 'running_tool' && dominantSession.active_tool) {
      const toolName = dominantSession.active_tool.name;
      const rawTarget = dominantSession.active_tool.target?.trim() ?? '';
      return rawTarget && rawTarget.toLowerCase() !== toolName.toLowerCase()
        ? `${toolName} · ${rawTarget}`
        : toolName;
    }
    if (dominantSession.state.kind === 'error') {
      return t(`errors.${dominantSession.state.code}`);
    }
    return t(`states.${dominantSession.state.kind}`);
  }, [
    completionFlash,
    dominantSession,
    isCompacting,
    pendingApproval,
    pendingQuestion,
    t,
  ]);

  // On notched displays, the physical notch covers the top center so the downward peek row
  // includes the agent name prefix. On non-notched displays, the top row merges into 1 centered
  // agent line so the peek row carries only the crisp status/tool detail (zero redundancy).
  const peekSummaryLine = useMemo(() => {
    if (!hasHardwareNotch) {
      return peekDetailText;
    }
    if (pendingApproval) {
      const agent = t(`agents.${pendingApproval.agent_id}`, {
        defaultValue: pendingApproval.agent_id,
      });
      return `${agent} · ${peekDetailText}`;
    }
    if (pendingQuestion) {
      const agent = t(`agents.${pendingQuestion.agent_id}`, {
        defaultValue: pendingQuestion.agent_id,
      });
      return `${agent} · ${peekDetailText}`;
    }
    if (!dominantSession) {
      return `${t('app.name')} · ${peekDetailText}`;
    }
    return `${dominantAgentName} · ${peekDetailText}`;
  }, [
    dominantAgentName,
    dominantSession,
    hasHardwareNotch,
    peekDetailText,
    pendingApproval,
    pendingQuestion,
    t,
  ]);

  return (
    <div
      className={`flex flex-col items-center w-full h-full pointer-events-none ${
        inTauri || isFlush ? 'pt-0' : 'pt-2.5'
      }`}
    >
      <motion.div
        ref={islandRef}
        initial={false}
        data-flush-top={isFlush ? 'true' : 'false'}
        data-square-top-corners={squareTopCorners ? 'true' : 'false'}
        data-top-ear-radius={topEarRadius}
        data-hud-expanded={expanded ? 'true' : 'false'}
        data-peek-active={showPeekLine ? 'true' : 'false'}
        data-collapsed-glass={useCollapsedGlass ? 'true' : 'false'}
        data-compact-capsule={isCompactCapsule ? 'true' : 'false'}
        data-compact-stretched={isCompactStretched ? 'true' : 'false'}
        data-repositioning={isRepositioning ? 'true' : 'false'}
        animate={{
          width: targetWidth,
          height: targetHeight,
          scale: isRepositioning && !prefersReducedMotion ? 1.04 : 1,
          x: !inTauri && !isFlush && previewFloatingOffset ? previewFloatingOffset.x : 0,
          y: !inTauri && !isFlush && previewFloatingOffset ? previewFloatingOffset.y : 0,
          ...borderRadiusStyle,
        }}
        transition={springTransition}
        onUpdate={syncActiveRect}
        onAnimationComplete={syncActiveRect}
        onMouseEnter={handleMouseEnter}
        onMouseLeave={handleMouseLeave}
        onPointerDown={handleFloatingPillPointerDown}
        onPointerDownCapture={(e) => {
          const el = e.target as HTMLElement | null;
          if (el?.closest('input, textarea, [contenteditable="true"]')) {
            setHudInputFocused(true);
          }
        }}
        onFocusCapture={(e) => {
          const el = e.target as HTMLElement | null;
          if (el?.closest('input, textarea, [contenteditable="true"]')) {
            setHudInputFocused(true);
          }
        }}
        onBlurCapture={() => {
          requestAnimationFrame(() => {
            const active = document.activeElement as HTMLElement | null;
            const stillTyping = Boolean(
              active &&
                islandRef.current?.contains(active) &&
                active.closest('input, textarea, [contenteditable="true"]'),
            );
            setHudInputFocused(stillTyping);
          });
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          openContextMenuAt(e.clientX, e.clientY);
        }}
        className={`pointer-events-auto relative overflow-hidden shrink-0 ${
          expanded || useCollapsedGlass ? 'toprail-glass' : 'toprail-pill-glass'
        } ${squareTopCorners ? 'rounded-t-none' : ''} ${
          completionFlash && !expanded ? 'toprail-completion-glow' : ''
        } ${
          isRepositioning
            ? 'cursor-grabbing ring-2 ring-sky-400/75 shadow-[0_0_24px_rgba(56,189,248,0.42)]'
            : ''
        }`}
      >
        <div className="relative z-10 flex flex-col w-full h-full box-border">
          {!expanded ? (
            <motion.div
              key="collapsed"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              transition={{ duration: prefersReducedMotion ? 0.08 : 0.14 }}
              className="flex flex-col w-full h-full"
            >
              {/* Primary slim collapsed notch pill row */}
              <div
                style={{ height: collapsedBaseHeight }}
                className={`relative flex items-center justify-between shrink-0 ${
                  isNotchedFlush
                    ? 'px-0 gap-0'
                    : isCompactCapsule && !isCompactStretched
                      ? 'px-2 gap-1.5'
                      : 'px-2.5 gap-2'
                }`}
              >
                {pendingApproval ? (
                  isNotchedFlush ? (
                    <>
                      <div className="w-[36px] h-full flex items-center justify-center shrink-0">
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            void resolveApproval(pendingApproval.request_id, { decision: 'allow' });
                          }}
                          aria-label={t('approval.allow_aria', { tool: pendingApproval.tool_name })}
                          title={t('approval.allow')}
                          className="w-[24px] h-[24px] rounded-full bg-emerald-400 hover:bg-emerald-300 text-slate-950 flex items-center justify-center shrink-0 transition-transform active:scale-95"
                        >
                          <Check className="w-3.5 h-3.5 stroke-[3]" />
                        </button>
                      </div>

                      <button
                        type="button"
                        onClick={() => setExpanded(true)}
                        aria-label={t('hud.peek_approval', { tool: pendingApproval.tool_name })}
                        data-pill-center-mode="notch-spacer"
                        style={{ width: notchWidthLogical }}
                        className="shrink-0 h-full"
                      />

                      <div className="w-[36px] h-full flex items-center justify-center shrink-0">
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            void resolveApproval(pendingApproval.request_id, {
                              decision: 'deny',
                              reason: null,
                            });
                          }}
                          aria-label={t('approval.deny_aria', { tool: pendingApproval.tool_name })}
                          title={t('approval.deny')}
                          className="w-[24px] h-[24px] rounded-full bg-rose-400 hover:bg-rose-300 text-slate-950 flex items-center justify-center shrink-0 transition-transform active:scale-95"
                        >
                          <X className="w-3.5 h-3.5 stroke-[3]" />
                        </button>
                      </div>
                    </>
                  ) : (
                    <>
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          void resolveApproval(pendingApproval.request_id, { decision: 'allow' });
                        }}
                        aria-label={t('approval.allow_aria', { tool: pendingApproval.tool_name })}
                        title={t('approval.allow')}
                        className="w-[22px] h-[22px] rounded-full bg-emerald-400 hover:bg-emerald-300 text-slate-950 flex items-center justify-center shrink-0 transition-transform active:scale-95"
                      >
                        <Check className="w-3 h-3 stroke-[3]" />
                      </button>

                      <button
                        type="button"
                        onClick={() => setExpanded(true)}
                        className="flex flex-col items-center justify-center min-w-0 flex-1 text-center h-full"
                      >
                        <div className="flex items-center justify-center gap-1 max-w-full">
                          <AgentBrandIcon agentId={pendingApproval.agent_id} size={showPeekLine ? 12 : 11} />
                          <span
                            className={`font-bold text-amber-300 truncate ${
                              showPeekLine ? 'text-[12.5px] leading-none' : 'text-[11px] leading-[1.12]'
                            }`}
                          >
                            {t('hud.peek_approval', { tool: pendingApproval.tool_name })}
                          </span>
                          {fleet.pending_approvals.length > 1 && (
                            <span className="text-[10px] font-bold text-amber-200/80 shrink-0 tabular-nums leading-none">
                              {t('hud.peek_queued', { count: fleet.pending_approvals.length - 1 })}
                            </span>
                          )}
                        </div>
                        {!showPeekLine && (
                          <span className="text-[10px] font-mono text-white/75 truncate max-w-full leading-[1.12]">
                            {pendingApproval.summary ?? t('approval.awaiting_detail')}
                          </span>
                        )}
                      </button>

                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          void resolveApproval(pendingApproval.request_id, {
                            decision: 'deny',
                            reason: null,
                          });
                        }}
                        aria-label={t('approval.deny_aria', { tool: pendingApproval.tool_name })}
                        title={t('approval.deny')}
                        className="w-[22px] h-[22px] rounded-full bg-rose-400 hover:bg-rose-300 text-slate-950 flex items-center justify-center shrink-0 transition-transform active:scale-95"
                      >
                        <X className="w-3 h-3 stroke-[3]" />
                      </button>
                    </>
                  )
                ) : (
                  <button
                    type="button"
                    onClick={() => triggerExpand()}
                    aria-label={t('hud.expand_hint')}
                    className={`flex items-center justify-between w-full h-full text-center ${
                      isNotchedFlush ? 'gap-0' : 'gap-2'
                    }`}
                  >
                    <div
                      className={`${
                        isNotchedFlush ? 'w-[36px] h-full' : 'w-[26px] h-[26px]'
                      } flex items-center justify-center shrink-0`}
                    >
                      {dominantSession ? (
                        <LeftEarAgentQuotaBadge
                          agentId={dominantSession.agent_id}
                          quota={leftEarQuota}
                          tooltip={leftEarTooltip}
                          size={26}
                        />
                      ) : completionFlash ? (
                        <StatusOrb state={{ kind: 'completed' }} compact completionCheck />
                      ) : (
                        <StatusOrb state={{ kind: 'idle' }} compact />
                      )}
                    </div>

                    {isNotchedFlush ? (
                      <div
                        data-pill-center-mode="notch-spacer"
                        aria-hidden="true"
                        style={{ width: notchWidthLogical }}
                        className="shrink-0 h-full"
                      />
                    ) : isCompactCapsule ? (
                      <AnimatePresence initial={false}>
                        {isCompactStretched && (
                          <motion.div
                            key="compact-stretch-center"
                            data-pill-center-mode="compact-stretch"
                            initial={{ opacity: 0, scale: prefersReducedMotion ? 1 : 0.92 }}
                            animate={{ opacity: 1, scale: 1 }}
                            exit={{ opacity: 0, scale: prefersReducedMotion ? 1 : 0.92 }}
                            transition={{
                              duration: prefersReducedMotion ? 0.08 : 0.18,
                              ease: [0.22, 1, 0.36, 1],
                            }}
                            className="flex flex-col items-center justify-center min-w-0 flex-1 h-full whitespace-nowrap overflow-hidden"
                          >
                            <div className="flex items-center gap-1.5 max-w-full overflow-hidden">
                              <span className="text-[11.5px] font-semibold text-white/95 truncate leading-[1.12]">
                                {dominantAgentName}
                              </span>
                              {activeAgentIds.length > 1 && (
                                <span className="flex items-center gap-0.5 shrink-0">
                                  {activeAgentIds.slice(0, 5).map((aid) => (
                                    <span
                                      key={aid}
                                      className="w-1.5 h-1.5 rounded-full"
                                      style={{ backgroundColor: getAgentAccentColor(aid) }}
                                    />
                                  ))}
                                </span>
                              )}
                            </div>
                            <span
                              className="text-[10.5px] font-medium tabular-nums truncate max-w-full leading-[1.12]"
                              style={{ color: collapsedStatusColor }}
                            >
                              {peekDetailText}
                              {fleet.sessions.length >= 2 &&
                                `  ${t('hud.session_multiplier', { count: fleet.sessions.length })}`}
                            </span>
                          </motion.div>
                        )}
                      </AnimatePresence>
                    ) : (
                      <div
                        data-pill-center-mode={showPeekLine && !hasHardwareNotch ? 'merged-single' : 'compact-dual'}
                        className="flex flex-col items-center justify-center min-w-0 flex-1 h-full"
                      >
                        {showPeekLine && !hasHardwareNotch ? (
                          <div className="flex items-center justify-center gap-1.5 max-w-full">
                            <span className="text-[13px] font-semibold text-white/95 truncate leading-none tracking-[-0.01em]">
                              {dominantAgentName}
                            </span>
                            {activeAgentIds.length > 1 && (
                              <span className="flex items-center gap-0.5 shrink-0">
                                {activeAgentIds.slice(0, 5).map((aid) => (
                                  <span
                                    key={aid}
                                    className="w-1.5 h-1.5 rounded-full"
                                    style={{ backgroundColor: getAgentAccentColor(aid) }}
                                  />
                                ))}
                              </span>
                            )}
                            {fleet.sessions.length >= 2 && (
                              <span className="text-[11.5px] font-semibold text-white/60 tabular-nums shrink-0 leading-none">
                                {t('hud.session_multiplier', { count: fleet.sessions.length })}
                              </span>
                            )}
                          </div>
                        ) : (
                          <>
                            <div className="flex items-center gap-1.5 max-w-full">
                              <span className="text-[11.5px] font-semibold text-white/95 truncate leading-[1.12]">
                                {dominantAgentName}
                              </span>
                              {activeAgentIds.length > 1 && (
                                <span className="flex items-center gap-0.5 shrink-0">
                                  {activeAgentIds.slice(0, 5).map((aid) => (
                                    <span
                                      key={aid}
                                      className="w-1.5 h-1.5 rounded-full"
                                      style={{ backgroundColor: getAgentAccentColor(aid) }}
                                    />
                                  ))}
                                </span>
                              )}
                            </div>
                            <span
                              className="text-[10.5px] font-medium tabular-nums truncate max-w-full leading-[1.12]"
                              style={{ color: collapsedStatusColor }}
                            >
                              {collapsedStatusLine}
                              {fleet.sessions.length >= 2 &&
                                `  ${t('hud.session_multiplier', { count: fleet.sessions.length })}`}
                            </span>
                          </>
                        )}
                      </div>
                    )}

                    <div
                      className={`${
                        isNotchedFlush ? 'w-[36px] h-full' : 'w-[26px] h-[26px]'
                      } flex items-center justify-center shrink-0`}
                    >
                      <RightEarStatusIndicator
                        kind={rightEarKind}
                        style={rightEarStyle}
                        quota={rightEarQuota}
                        tooltip={rightEarTooltip}
                        size={26}
                      />
                    </div>
                  </button>
                )}

                {/* Apple-grade micro pill-dot indicator along bottom rim when >= 2 agents are active */}
                {!pendingApproval && !isNotchedFlush && multiAgentDots.length >= 2 && (
                  <div
                    data-multi-agent-dots="true"
                    className="pointer-events-none absolute bottom-[2.5px] left-1/2 -translate-x-1/2 z-20 flex items-center gap-[3.5px]"
                  >
                    {multiAgentDots.map((dot) => (
                      <span
                        key={dot.id}
                        className={`rounded-full transition-all duration-300 ${
                          dot.isDominant ? 'w-[8px] h-[3px]' : 'w-[3px] h-[3px] opacity-80'
                        }`}
                        style={{
                          backgroundColor: dot.color,
                          boxShadow: dot.isDominant ? `0 0 6px ${dot.color}` : `0 0 3px ${dot.color}`,
                        }}
                      />
                    ))}
                  </div>
                )}
              </div>

              {/* Optional 24px spring peek row below collapsed pill */}
              <AnimatePresence initial={false}>
                {showPeekLine && (
                  <motion.div
                    key="peek-row"
                    data-peek-row="true"
                    initial={{ opacity: 0, y: prefersReducedMotion ? 0 : -4 }}
                    animate={{ opacity: 1, y: 0 }}
                    exit={{ opacity: 0, y: prefersReducedMotion ? 0 : -4 }}
                    transition={{ duration: prefersReducedMotion ? 0.08 : 0.16 }}
                    className="flex items-center justify-center gap-1.5 h-[24px] px-3 border-t border-white/[0.07] shrink-0"
                  >
                    {pendingApproval && pendingApproval.supports_always_allow && !highRiskPendingApproval ? (
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          void resolveApproval(pendingApproval.request_id, {
                            decision: 'always_allow',
                          });
                        }}
                        aria-label={t('approval.always_allow_aria', {
                          tool: pendingApproval.tool_name,
                        })}
                        className="px-3.5 py-0.5 rounded-full bg-amber-400/90 hover:bg-amber-300 text-slate-950 text-[11.5px] font-bold transition-colors"
                      >
                        {t('approval.always_allow')}
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => setExpanded(true)}
                        className="flex items-center justify-center gap-1.5 min-w-0 max-w-full"
                      >
                        <span
                          className="w-1.5 h-1.5 rounded-full shrink-0"
                          style={{
                            backgroundColor: collapsedStatusColor,
                            boxShadow: `0 0 6px ${collapsedStatusColor}`,
                          }}
                        />
                        <span
                          className="text-[11.5px] font-semibold truncate leading-none"
                          style={{ color: collapsedStatusColor }}
                        >
                          {peekSummaryLine}
                        </span>
                      </button>
                    )}
                  </motion.div>
                )}
              </AnimatePresence>
            </motion.div>
          ) : (
            <motion.div
              key={`expanded-${inlineMode}`}
              initial={{ opacity: 0, scale: prefersReducedMotion ? 1 : 0.97 }}
              animate={{ opacity: 1, scale: 1 }}
              transition={{ duration: prefersReducedMotion ? 0.08 : 0.16 }}
              className="relative flex flex-col w-full h-full"
            >
              {!isFlush && (
                <div
                  data-floating-drag-handle="true"
                  onPointerDown={handleExpandedGrabPointerDown}
                  className="group absolute top-0 left-1/2 -translate-x-1/2 z-30 flex items-center justify-center w-16 h-3 cursor-grab active:cursor-grabbing"
                >
                  <span className="w-9 h-[3px] rounded-full bg-white/25 group-hover:bg-white/60 transition-colors" />
                </div>
              )}
              {inlineMode === 'question' && pendingQuestion ? (
                <QuestionView
                  request={pendingQuestion}
                  projectName={
                    fleet.sessions.find((s) => s.id === pendingQuestion.session_id)?.project_name ??
                    null
                  }
                  onAnswer={(ans) => void answerQuestion(ans)}
                  onDeferToTerminal={() =>
                    void deferQuestionToTerminal(
                      pendingQuestion.request_id,
                      pendingQuestion.session_id,
                    )
                  }
                />
              ) : inlineMode === 'add_widgets' ? (
                <WidgetManagerDrawer onDone={closeInlineMode} />
              ) : inlineMode === 'sessions' ? (
                <SessionManagerView compact onClose={closeInlineMode} />
              ) : inlineMode === 'cost' ? (
                <CostDashboardView compact onClose={closeInlineMode} />
              ) : inlineMode === 'translator' ? (
                <TranslatorView compact onClose={closeInlineMode} />
              ) : inlineMode === 'doctor' ? (
                <HookDoctorView compact onClose={closeInlineMode} />
              ) : inlineMode === 'settings' ? (
                <SettingsView compact onClose={closeInlineMode} />
              ) : inlineMode === 'guide' ? (
                <GuideView compact onClose={closeInlineMode} />
              ) : inlineMode === 'about' ? (
                <AboutView compact onClose={closeInlineMode} />
              ) : (
                /* Dynamic-Width Modular Widget Strip — locked 170×170 (1:1) cards, uniform fitScale when exceeding screen, zero scroll arrows */
                <div className="relative flex items-start justify-center h-full w-full overflow-hidden">
                  <div
                    style={{
                      width: scaledWidgetsWidth,
                      height: scaledWidgetsHeight,
                    }}
                    className="relative shrink-0"
                  >
                    <div
                      data-widget-strip-stage="true"
                      data-fit-scale={fitScale.toFixed(4)}
                      data-widget-count={activeWidgets.length}
                      style={{
                        width: naturalWidgetsWidth,
                        height: NATURAL_WIDGET_STRIP_HEIGHT_PX,
                        paddingLeft: padX,
                        paddingRight: padX,
                        paddingTop: STRIP_PAD_TOP_PX,
                        paddingBottom: STRIP_PAD_BOTTOM_PX,
                        transform: fitScale < 1 ? `scale(${fitScale})` : undefined,
                        transformOrigin: 'top left',
                      }}
                      className="relative flex flex-col box-border"
                    >
                      <div
                        data-widget-strip="true"
                        style={{ gap: cardGap }}
                        className="flex items-center justify-center flex-1 min-h-0 w-full"
                      >
                        {activeWidgets.map((cfg, index) => {
                          const WidgetComp = WIDGET_COMPONENTS[cfg.id];
                          if (!WidgetComp) return null;
                          const isDragTarget = draggingId === cfg.id;
                          const align = getNotchTitleAlignment(index, activeWidgets.length);
                          return (
                            <WidgetComp
                              key={cfg.id}
                              widgetId={cfg.id}
                              titleAlignment={align}
                              isDragging={isDragTarget}
                              isRemoveReady={isDragTarget && removeReady}
                              canRemove={activeWidgets.length > 2}
                              onRemove={() => void toggleWidget(cfg.id)}
                              onPointerDown={(e) => handleCardPointerDown(cfg.id, e)}
                            />
                          );
                        })}
                      </div>

                      {/* Minimalist original floating bottom-left Lock & bottom-right Quick Menu / + */}
                      <button
                        type="button"
                        data-no-drag="true"
                        onClick={() => setLocked(!locked)}
                        aria-label={locked ? t('hud.unlock_open') : t('hud.lock_open')}
                        title={locked ? t('hud.unlock_open') : t('hud.lock_open')}
                        className={`absolute start-2.5 bottom-0.5 z-20 w-[16px] h-[16px] rounded-full flex items-center justify-center transition-colors ${
                          locked
                            ? 'bg-amber-400/20 text-amber-300'
                            : 'bg-white/[0.06] text-white/40 hover:text-white/85 hover:bg-white/14'
                        }`}
                      >
                        {locked ? <Lock className="w-2.5 h-2.5" /> : <LockOpen className="w-2.5 h-2.5" />}
                      </button>

                      <div
                        data-hud-menu="true"
                        data-no-drag="true"
                        className="absolute end-2.5 bottom-0.5 z-20 flex items-center gap-1"
                      >
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            if (inTauri) {
                              openContextMenuAt(0, 0);
                              return;
                            }
                            if (menuOpen) {
                              setMenuOpen(false);
                              setLangSubmenuOpen(false);
                              return;
                            }
                            const rect = e.currentTarget.getBoundingClientRect();
                            openContextMenuAt(rect.right - FALLBACK_MENU_WIDTH_PX, rect.bottom + 6);
                          }}
                          aria-label={t('hud.open_palette')}
                          title={t('hud.open_palette')}
                          className={`w-[16px] h-[16px] rounded-full flex items-center justify-center transition-colors ${
                            menuOpen
                              ? 'bg-white/20 text-white'
                              : 'bg-white/[0.06] text-white/45 hover:text-white/90 hover:bg-white/14'
                          }`}
                        >
                          <MoreHorizontal className="w-2.5 h-2.5" />
                        </button>

                        <button
                          type="button"
                          onClick={() => {
                            setMenuOpen(false);
                            setInlineMode('add_widgets');
                          }}
                          aria-label={t('hud.add_widgets')}
                          title={t('hud.add_widgets')}
                          className="w-[16px] h-[16px] rounded-full bg-white/[0.08] hover:bg-white/18 text-white/55 hover:text-white flex items-center justify-center transition-colors"
                        >
                          <Plus className="w-2.5 h-2.5" />
                        </button>
                      </div>
                    </div>
                  </div>
                </div>
              )}
            </motion.div>
          )}
        </div>
      </motion.div>

      {/* Browser-preview fallback context menu rendered in a top-level fixed portal outside motion.div */}
      {!inTauri &&
        menuOpen &&
        menuAnchor &&
        typeof document !== 'undefined' &&
        (() => {
          const clampedLeft = Math.max(
            8,
            Math.min(menuAnchor.x, Math.max(8, viewportWidth - FALLBACK_MENU_WIDTH_PX - 8)),
          );
          const clampedTop = Math.max(
            8,
            Math.min(menuAnchor.y, Math.max(8, viewportHeight - FALLBACK_MENU_HEIGHT_PX - 8)),
          );
          const openSubmenuLeft =
            clampedLeft + FALLBACK_MENU_WIDTH_PX + 6 + FALLBACK_SUBMENU_WIDTH_PX >
            viewportWidth - 8;

          return createPortal(
            <div
              data-hud-menu="true"
              data-context-menu-portal="true"
              style={{ left: clampedLeft, top: clampedTop }}
              className="fixed z-50 pointer-events-auto"
            >
              <div className="relative">
                <div
                  role="menu"
                  className="w-[212px] rounded-xl toprail-popover-glass p-1.5 flex flex-col gap-0.5"
                >
                  {(
                    [
                      { tab: 'sessions', Icon: History, label: t('overlay.tabs.sessions') },
                      { tab: 'cost', Icon: Activity, label: t('overlay.tabs.cost') },
                      { tab: 'translator', Icon: Languages, label: t('overlay.tabs.translator') },
                      { tab: 'doctor', Icon: Wrench, label: t('overlay.tabs.doctor') },
                      { tab: 'settings', Icon: Settings, label: t('overlay.tabs.settings') },
                    ] as Array<{ tab: OverlayTab; Icon: typeof History; label: string }>
                  ).map(({ tab, Icon, label }) => (
                    <button
                      key={tab}
                      type="button"
                      role="menuitem"
                      onClick={() => handleTriggerOverlay(tab)}
                      className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                    >
                      <Icon className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      <span className="truncate">{label}</span>
                    </button>
                  ))}

                  <div className="my-1 h-px bg-white/10" />

                  <button
                    type="button"
                    role="menuitemcheckbox"
                    aria-checked={isFlush}
                    onClick={() => {
                      setMenuOpen(false);
                      void updateSettings({
                        placement:
                          settings.placement === 'flush_top' ? 'floating_top' : 'flush_top',
                      });
                    }}
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <PanelTop className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      <span className="truncate">
                        {isFlush
                          ? t('settings_view.placement_flush_top')
                          : t('settings_view.placement_floating_top')}
                      </span>
                    </span>
                    <Check className="w-3 h-3 text-emerald-400 shrink-0" />
                  </button>

                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setMenuOpen(false);
                      const glassOrder: readonly GlassTheme[] = [
                        'obsidian',
                        'frosted',
                        'light',
                        'pure_black',
                        'clear',
                      ];
                      const nextGlass =
                        glassOrder[(glassOrder.indexOf(settings.glass_theme) + 1) % glassOrder.length];
                      void updateSettings({ glass_theme: nextGlass });
                    }}
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <Layers className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      <span className="truncate">{t('hud.toggle_glass')}</span>
                    </span>
                    <span className="text-[11px] text-white/55 shrink-0">
                      {t(`settings_view.glass_${settings.glass_theme}`)
                        .split(/[（(]/)[0]
                        .trim()}
                    </span>
                  </button>

                  <button
                    type="button"
                    role="menuitem"
                    data-menu-toggle-collapsed-glass="true"
                    onClick={() => {
                      setMenuOpen(false);
                      const nextStyle =
                        collapsedGlassStyle === 'auto'
                          ? 'glass'
                          : collapsedGlassStyle === 'glass'
                            ? 'solid'
                            : 'auto';
                      void updateSettings({ collapsed_glass_style: nextStyle });
                    }}
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <Layers className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      <span className="truncate">
                        {t('settings_view.collapsed_glass_style_label')}
                      </span>
                    </span>
                    <span className="text-[11px] text-white/55 shrink-0">
                      {t(`settings_view.collapsed_glass_style_${collapsedGlassStyle}`)}
                    </span>
                  </button>

                  <button
                    type="button"
                    role="menuitemcheckbox"
                    aria-checked={settings.flush_collapsed_top_rounded}
                    onClick={() => {
                      setMenuOpen(false);
                      void updateSettings({
                        flush_collapsed_top_rounded: !settings.flush_collapsed_top_rounded,
                      });
                    }}
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <PanelTop className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      <span className="truncate">{t('context_menu.flush_corners_rounded')}</span>
                    </span>
                    <Check
                      className={`w-3 h-3 shrink-0 ${
                        settings.flush_collapsed_top_rounded
                          ? 'text-emerald-400'
                          : 'text-transparent'
                      }`}
                    />
                  </button>

                  <button
                    type="button"
                    role="menuitemcheckbox"
                    aria-checked={settings.compact_collapsed_pill}
                    data-menu-toggle-compact="true"
                    onClick={() => {
                      setMenuOpen(false);
                      void updateSettings({
                        compact_collapsed_pill: !settings.compact_collapsed_pill,
                      });
                    }}
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <Minimize2 className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      <span className="truncate">{t('context_menu.compact_collapsed_pill')}</span>
                    </span>
                    <Check
                      className={`w-3 h-3 shrink-0 ${
                        settings.compact_collapsed_pill ? 'text-emerald-400' : 'text-transparent'
                      }`}
                    />
                  </button>

                  {!isFlush && hasCustomFloatingOffset && (
                    <button
                      type="button"
                      role="menuitem"
                      data-menu-reset-floating-pos="true"
                      onClick={() => {
                        setMenuOpen(false);
                        setPreviewFloatingOffset(null);
                        void tauriBridge.setHudFloatingOffset(null, null, true);
                        void updateSettings({
                          floating_offset_x: null,
                          floating_offset_y: null,
                        });
                      }}
                      className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                    >
                      <RotateCcw className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      <span className="truncate">{t('context_menu.reset_floating_position')}</span>
                    </button>
                  )}

                  <button
                    type="button"
                    role="menuitemcheckbox"
                    aria-checked={settings.peek_on_status_change}
                    data-menu-toggle-peek="true"
                    onClick={() => {
                      const nextPeek = !settings.peek_on_status_change;
                      setMenuOpen(false);
                      void updateSettings({
                        peek_on_status_change: nextPeek,
                        peek_notifications: nextPeek,
                      });
                    }}
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <BellRing
                        className={`w-3.5 h-3.5 shrink-0 ${
                          settings.peek_on_status_change ? 'text-emerald-300' : 'text-white/50'
                        }`}
                      />
                      <span className="truncate">{t('context_menu.peek_on_status_change')}</span>
                    </span>
                    {settings.peek_on_status_change && (
                      <Check className="w-3 h-3 text-emerald-400 shrink-0" />
                    )}
                  </button>

                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => setLangSubmenuOpen((v) => !v)}
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <Globe className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      <span className="truncate">{t('hud.switch_language')}</span>
                    </span>
                    <span className="inline-flex items-center gap-0.5 text-[11px] uppercase text-white/55 shrink-0">
                      {settings.locale}
                      <ChevronRight className="w-3 h-3" />
                    </span>
                  </button>

                  <div className="my-1 h-px bg-white/10" />

                  <button
                    type="button"
                    role="menuitem"
                    data-menu-guide="true"
                    onClick={() => handleTriggerOverlay('guide')}
                    className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <BookOpen className="w-3.5 h-3.5 text-white/60 shrink-0" />
                    <span className="truncate">{t('context_menu.guide')}</span>
                  </button>

                  <button
                    type="button"
                    role="menuitem"
                    data-menu-about="true"
                    onClick={() => handleTriggerOverlay('about')}
                    className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <Info className="w-3.5 h-3.5 text-white/60 shrink-0" />
                    <span className="truncate">{t('context_menu.about')}</span>
                  </button>

                  <button
                    type="button"
                    role="menuitem"
                    data-menu-quit="true"
                    onClick={handleQuitApp}
                    className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[12.5px] font-semibold text-rose-300 hover:bg-rose-500/20 hover:text-rose-200 transition-colors text-start"
                  >
                    <Power className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate">{t('context_menu.quit')}</span>
                  </button>
                </div>

                {langSubmenuOpen && (
                  <div
                    role="menu"
                    style={
                      openSubmenuLeft
                        ? { right: FALLBACK_MENU_WIDTH_PX + 6 }
                        : { left: FALLBACK_MENU_WIDTH_PX + 6 }
                    }
                    className="absolute bottom-0 w-[152px] rounded-xl toprail-popover-glass p-1.5 flex flex-col gap-0.5 max-h-[260px] overflow-y-auto toprail-scroll"
                  >
                    {SUPPORTED_LOCALES.map((code) => (
                      <button
                        key={code}
                        type="button"
                        role="menuitemradio"
                        aria-checked={settings.locale === code}
                        onClick={() => {
                          setMenuOpen(false);
                          setLangSubmenuOpen(false);
                          void setLocale(code);
                        }}
                        className={`flex items-center justify-between px-2 py-1 rounded-lg text-[12px] text-start transition-colors ${
                          settings.locale === code
                            ? 'bg-[var(--toprail-accent)]/25 text-white font-bold'
                            : 'text-white/75 hover:bg-white/10 hover:text-white'
                        }`}
                      >
                        <span className="truncate">{LOCALE_ENDONYMS[code]}</span>
                        {settings.locale === code && (
                          <Sparkles className="w-2.5 h-2.5 text-[var(--toprail-accent)] shrink-0" />
                        )}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            </div>,
            document.body,
          );
        })()}
    </div>
  );
}
