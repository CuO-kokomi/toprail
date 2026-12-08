import {
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from 'react';
import { createPortal } from 'react-dom';
import {
  Activity,
  BellRing,
  Check,
  ChevronRight,
  Globe,
  History,
  Languages,
  Layers,
  Lock,
  LockOpen,
  MoreHorizontal,
  PanelTop,
  Plus,
  Power,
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
  resolveRightEarKind,
  RightEarStatusIndicator,
  StatusOrb,
} from '@/components/StatusVisuals';
import type { TitleAlignment } from '@/components/WidgetCard';
import { WidgetManagerDrawer } from '@/components/WidgetManagerDrawer';
import { LOCALE_ENDONYMS, SUPPORTED_LOCALES } from '@/i18n';
import { formatElapsedCompact } from '@/lib/format';
import { buildFlushEarBorderPath, buildFlushEarSilhouettePath } from '@/lib/hudShape';
import { isTauriRuntime, tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { ActiveRect, ContextMenuLabels, OverlayTab, WidgetId } from '@/types/protocol';
import { CostDashboardView } from '@/views/CostDashboardView';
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
const FLUSH_COLLAPSED_EAR_RADIUS_PX = 10;
const FLUSH_EXPANDED_EAR_RADIUS_PX = 12;
const MAX_ENVELOPE_INNER_WIDTH_PX = 1720;
const MAC_FLUSH_TOP_OFFSET_PX = 5;
const FALLBACK_MENU_WIDTH_PX = 212;
const FALLBACK_MENU_HEIGHT_PX = 380;
const FALLBACK_SUBMENU_WIDTH_PX = 152;
const STATUS_PEEK_DURATION_MS = 1800;
const ATTENTION_PEEK_POST_CLEAR_MS = 900;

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
    monitorMetrics,
    settings,
    fleet,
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
  const borderSvgRef = useRef<SVGSVGElement | null>(null);
  const borderPathRef = useRef<SVGPathElement | null>(null);
  const borderGradId = useId();
  const collapseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const peekRetractTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const baselinePeekKeyRef = useRef<string | null>(null);
  const prevPendingAttentionRef = useRef<boolean>(false);
  const lastReportedRectRef = useRef<ActiveRect | null>(null);
  const prevNativeHoveredRef = useRef<boolean>(false);

  const [draggingId, setDraggingId] = useState<WidgetId | null>(null);
  const [removeReady, setRemoveReady] = useState(false);
  const [statusPeeking, setStatusPeeking] = useState(false);
  const [hudInputFocused, setHudInputFocused] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [menuAnchor, setMenuAnchor] = useState<{ x: number; y: number } | null>(null);
  const [langSubmenuOpen, setLangSubmenuOpen] = useState(false);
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

  // Keep viewportSize reactive so dynamic island width & fallback menu always clamp cleanly.
  useEffect(() => {
    const onResize = () =>
      setViewportSize({ width: window.innerWidth, height: window.innerHeight });
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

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

  // Determine dominant active session neutrally.
  const dominantSession = useMemo(() => {
    if (fleet.dominant_session_id) {
      const found = fleet.sessions.find((s) => s.id === fleet.dominant_session_id);
      if (found) return found;
    }
    return fleet.sessions[0] ?? null;
  }, [fleet.dominant_session_id, fleet.sessions]);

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

  // Trigger downward spring peek when semantic state changes while collapsed.
  useEffect(() => {
    if (!hydrated) return;
    if (baselinePeekKeyRef.current === null) {
      baselinePeekKeyRef.current = peekTriggerKey;
      return;
    }
    if (peekTriggerKey === baselinePeekKeyRef.current) return;
    baselinePeekKeyRef.current = peekTriggerKey;

    if (!expanded && settings.peek_on_status_change) {
      setStatusPeeking(true);
      clearPeekRetractTimer();
      if (!hasPendingAttention) {
        peekRetractTimerRef.current = setTimeout(() => {
          setStatusPeeking(false);
          peekRetractTimerRef.current = null;
        }, STATUS_PEEK_DURATION_MS);
      }
    }
  }, [
    clearPeekRetractTimer,
    expanded,
    hasPendingAttention,
    hydrated,
    peekTriggerKey,
    settings.peek_on_status_change,
  ]);

  // Keep peek row extended while approvals or questions are pending; retract ~0.9s after cleared.
  // Also immediately retract if user disables `peek_on_status_change` or expands the HUD.
  useEffect(() => {
    if (!settings.peek_on_status_change || expanded) {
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
  }, [clearPeekRetractTimer, expanded, hasPendingAttention, settings.peek_on_status_change]);

  const activeAgentIds = useMemo(
    () => Array.from(new Set(fleet.sessions.map((s) => s.agent_id))),
    [fleet.sessions],
  );

  const wantsKeyboard =
    expanded &&
    (hudInputFocused ||
      inlineMode === 'sessions' ||
      inlineMode === 'translator' ||
      inlineMode === 'settings' ||
      inlineMode === 'question' ||
      inlineMode === 'doctor' ||
      inlineMode === 'cost' ||
      settings.clipboard_opt_in);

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
  const isMacPlatform =
    typeof navigator !== 'undefined' && /mac/i.test(navigator.platform || navigator.userAgent);
  const isFlush = settings.placement === 'flush_top';
  // On macOS Tauri, HudEnvelope::FLUSH_TOP_TUCK positions the window 5pt above screen.frame.maxY.
  // Offsetting the island container by 5px aligns y=0 of the concave top ears right on the
  // physical top edge of the display so the full 10px/12px outward flare is visible with zero cut-off.
  const macFlushTopOffset = isFlush && inTauri && isMacPlatform ? MAC_FLUSH_TOP_OFFSET_PX : 0;
  const topEarRadius = isFlush
    ? expanded
      ? FLUSH_EXPANDED_EAR_RADIUS_PX
      : FLUSH_COLLAPSED_EAR_RADIUS_PX
    : 0;
  const expandedEarRadius = isFlush ? FLUSH_EXPANDED_EAR_RADIUS_PX : 0;

  // Dynamic island sizing purely from active widget count (zero pagination arrows, zero clipping):
  // - Every widget card is locked to a crisp 170×160 natural size inside `bodyWidth`.
  // - In flush_top mode, total silhouette width = `bodyWidth + 2 * earR` so inner content sits
  //   strictly inside `bodyWidth` while still fitting 8 full-size cards on a 1470pt MacBook
  //   (1440 + 24 = 1464 <= 1470) and 9 full-size cards on wide displays (1618 + 24 = 1642 <= 1768).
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
    ? Math.max(
        340,
        Math.min(MAX_ENVELOPE_INNER_WIDTH_PX, hostWidth - 4 - expandedEarRadius * 2),
      )
    : Math.max(360, Math.min(MAX_ENVELOPE_INNER_WIDTH_PX, hostWidth - 16));

  const fitScale =
    naturalWidgetsWidth > maxExpandedWidth ? maxExpandedWidth / naturalWidgetsWidth : 1;
  const scaledWidgetsWidth = fitScale < 1 ? maxExpandedWidth : naturalWidgetsWidth;
  const scaledWidgetsHeight =
    fitScale < 1
      ? Math.ceil(NATURAL_WIDGET_STRIP_HEIGHT_PX * fitScale)
      : NATURAL_WIDGET_STRIP_HEIGHT_PX;

  const cornerRadius = expanded
    ? inlineMode === 'widgets' && fitScale < 1
      ? Math.round(30 * fitScale)
      : 30
    : isFlush
      ? 17
      : 18;
  const squareTopCorners = isFlush;

  // Sync exact ActiveRect geometry, live SVG concave-ear silhouette, and native vibrancy mask
  // metadata to Tauri backend on every mount, mode switch, resize, and spring morph frame.
  const syncActiveRect = useCallback(() => {
    const el = islandRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();

    // Update live concave-ear CSS clipPath & open-top SVG border path synchronously with frame geometry.
    if (squareTopCorners && rect.width > 2 && rect.height > 2) {
      const clipD = buildFlushEarSilhouettePath(rect.width, rect.height, cornerRadius, topEarRadius);
      const borderD = buildFlushEarBorderPath(rect.width, rect.height, cornerRadius, topEarRadius);
      el.style.clipPath = `path("${clipD}")`;
      if (borderSvgRef.current) {
        borderSvgRef.current.setAttribute('viewBox', `0 0 ${rect.width} ${rect.height}`);
      }
      if (borderPathRef.current) {
        borderPathRef.current.setAttribute('d', borderD);
      }
    } else {
      el.style.clipPath = '';
    }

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
      vibrancy_enabled: expanded,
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
  }, [cornerRadius, expanded, reportActiveRect, squareTopCorners, topEarRadius, wantsKeyboard]);

  useEffect(() => {
    syncActiveRect();
    const el = islandRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const obs = new ResizeObserver(() => syncActiveRect());
    obs.observe(el);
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
    activeWidgets.length,
    viewportWidth,
    monitorMetrics?.id,
    monitorMetrics?.width_logical,
  ]);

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
      if (!expanded && !pendingApproval) {
        setExpanded(true);
      }
    } else {
      if (
        locked ||
        draggingId !== null ||
        menuOpen ||
        inlineMode !== 'widgets' ||
        hudInputFocused
      ) {
        return;
      }
      if (collapseTimerRef.current) {
        clearTimeout(collapseTimerRef.current);
      }
      collapseTimerRef.current = setTimeout(() => {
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
    locked,
    menuOpen,
    pendingApproval,
    setExpanded,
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
      const key = ev.key.toLowerCase();
      if (key === 'y') {
        ev.preventDefault();
        void resolveApproval(pendingApproval.request_id, { decision: 'allow' });
      } else if (key === 'n') {
        ev.preventDefault();
        void resolveApproval(pendingApproval.request_id, { decision: 'deny', reason: null });
      } else if (key === 'a' && pendingApproval.supports_always_allow) {
        ev.preventDefault();
        void resolveApproval(pendingApproval.request_id, { decision: 'always_allow' });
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

  const cancelPendingCollapse = () => {
    if (collapseTimerRef.current) {
      clearTimeout(collapseTimerRef.current);
      collapseTimerRef.current = null;
    }
  };

  const handleMouseEnter = () => {
    cancelPendingCollapse();
    setHovered(true);
    // Keep collapsed approval pill steady so users can click inline ✓/✗ immediately without target shift.
    if (!expanded && !pendingApproval) {
      setExpanded(true);
    }
  };

  const handleMouseLeave = () => {
    setHovered(false);
    // Keep open when locked, dragging, quick-menu open, typing inside a widget, or in inline view.
    if (
      locked ||
      draggingId !== null ||
      menuOpen ||
      inlineMode !== 'widgets' ||
      hudInputFocused
    ) {
      return;
    }
    cancelPendingCollapse();
    collapseTimerRef.current = setTimeout(() => {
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
      placement_flush_top: t('settings_view.placement_flush_top'),
      placement_floating_top: t('settings_view.placement_floating_top'),
      glass_obsidian: t('settings_view.glass_obsidian'),
      glass_frosted: t('settings_view.glass_frosted'),
      peek_on_status_change: t('context_menu.peek_on_status_change'),
      lock_open: locked ? t('hud.unlock_open') : t('hud.lock_open'),
      language: t('hud.switch_language'),
      quit: t('context_menu.quit'),
      locked,
      locales: SUPPORTED_LOCALES.map((code) => ({
        code,
        label: LOCALE_ENDONYMS[code],
      })),
    };
  }, [locked, t]);

  const openContextMenuAt = useCallback(
    (clientX: number, clientY: number) => {
      if (inTauri) {
        setMenuOpen(false);
        setLangSubmenuOpen(false);
        void tauriBridge.showHudContextMenu(buildContextMenuLabels());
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

  const showPeekLine =
    !expanded &&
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

  const collapsedBaseHeight = isFlush ? COLLAPSED_FLUSH_HEIGHT_PX : COLLAPSED_FLOATING_HEIGHT_PX;
  const collapsedHeight = showPeekLine
    ? collapsedBaseHeight + COLLAPSED_PEEK_HEIGHT_PX
    : collapsedBaseHeight;
  const targetBodyWidth = expanded ? expandedBodyWidth : COLLAPSED_BODY_WIDTH_PX;
  const targetWidth = targetBodyWidth + topEarRadius * 2;
  const targetHeight = expanded ? expandedHeight : collapsedHeight;

  const initialClipPathD = useMemo(
    () =>
      isFlush
        ? buildFlushEarSilhouettePath(targetWidth, targetHeight, cornerRadius, topEarRadius)
        : '',
    [cornerRadius, isFlush, targetHeight, targetWidth, topEarRadius],
  );
  const initialBorderPathD = useMemo(
    () =>
      isFlush
        ? buildFlushEarBorderPath(targetWidth, targetHeight, cornerRadius, topEarRadius)
        : '',
    [cornerRadius, isFlush, targetHeight, targetWidth, topEarRadius],
  );

  const borderRadiusStyle = isFlush
    ? {
        borderTopLeftRadius: 0,
        borderTopRightRadius: 0,
        borderBottomLeftRadius: 0,
        borderBottomRightRadius: 0,
      }
    : {
        borderTopLeftRadius: cornerRadius,
        borderTopRightRadius: cornerRadius,
        borderBottomLeftRadius: cornerRadius,
        borderBottomRightRadius: cornerRadius,
      };

  const springTransition = prefersReducedMotion
    ? { duration: 0.16 }
    : expanded
      ? { type: 'spring' as const, stiffness: 360, damping: 29, mass: 0.9 }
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
      ),
    [
      costSummary,
      dominantSession,
      nowMs,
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

  const rightEarKind = useMemo(
    () =>
      resolveRightEarKind(dominantSession, {
        completionFlash,
        hasPendingApproval: Boolean(pendingApproval),
        hasPendingQuestion: Boolean(pendingQuestion),
      }),
    [completionFlash, dominantSession, pendingApproval, pendingQuestion],
  );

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

  const collapsedStatusColor = getSemanticKindColor(rightEarKind);

  const hasHardwareNotch = Boolean(monitorMetrics?.has_hardware_notch);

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
      style={macFlushTopOffset > 0 ? { paddingTop: macFlushTopOffset } : undefined}
      className={`flex flex-col items-center w-full h-full pointer-events-none ${
        isFlush || inTauri ? 'pt-0' : 'pt-2.5'
      }`}
    >
      <motion.div
        ref={islandRef}
        initial={false}
        data-flush-top={isFlush ? 'true' : 'false'}
        data-top-ear-radius={topEarRadius}
        data-hud-expanded={expanded ? 'true' : 'false'}
        data-peek-active={showPeekLine ? 'true' : 'false'}
        animate={{
          width: targetWidth,
          height: targetHeight,
          ...borderRadiusStyle,
        }}
        transition={springTransition}
        onUpdate={syncActiveRect}
        onAnimationComplete={syncActiveRect}
        onMouseEnter={handleMouseEnter}
        onMouseLeave={handleMouseLeave}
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
        style={isFlush && initialClipPathD ? { clipPath: `path("${initialClipPathD}")` } : undefined}
        className={`pointer-events-auto relative overflow-hidden ${
          expanded ? 'toprail-glass' : 'toprail-pill-glass'
        } ${completionFlash && !expanded && !isFlush ? 'toprail-completion-glow' : ''}`}
      >
        {/* Crisp open-top SVG hairline following concave ears + vertical sides + rounded bottom (zero top edge line) */}
        {isFlush && (
          <svg
            ref={borderSvgRef}
            data-flush-ear-border="true"
            viewBox={`0 0 ${targetWidth} ${targetHeight}`}
            preserveAspectRatio="none"
            aria-hidden="true"
            className="pointer-events-none absolute inset-0 w-full h-full z-30 overflow-visible"
          >
            <defs>
              <linearGradient id={borderGradId} x1="0" y1="0" x2="0" y2="1">
                {completionFlash && !expanded ? (
                  <>
                    <stop offset="0%" stopColor="rgba(52, 211, 153, 0.0)" />
                    <stop offset="16%" stopColor="rgba(52, 211, 153, 0.95)" />
                    <stop offset="100%" stopColor="rgba(52, 211, 153, 0.95)" />
                  </>
                ) : expanded ? (
                  <>
                    <stop offset="0%" stopColor="rgba(255, 255, 255, 0.0)" />
                    <stop offset="14%" stopColor="rgba(255, 255, 255, 0.14)" />
                    <stop offset="52%" stopColor="rgba(255, 255, 255, 0.08)" />
                    <stop offset="100%" stopColor="rgba(255, 255, 255, 0.04)" />
                  </>
                ) : (
                  <>
                    <stop offset="0%" stopColor="rgba(255, 255, 255, 0.0)" />
                    <stop offset="22%" stopColor="rgba(255, 255, 255, 0.10)" />
                    <stop offset="100%" stopColor="rgba(255, 255, 255, 0.08)" />
                  </>
                )}
              </linearGradient>
            </defs>
            <path
              ref={borderPathRef}
              d={initialBorderPathD}
              fill="none"
              stroke={`url(#${borderGradId})`}
              strokeWidth={completionFlash && !expanded ? 3 : 2}
              strokeLinejoin="round"
              strokeLinecap="round"
              vectorEffect="non-scaling-stroke"
            />
          </svg>
        )}

        <div
          style={
            topEarRadius > 0
              ? { paddingLeft: topEarRadius, paddingRight: topEarRadius }
              : undefined
          }
          className="relative z-10 flex flex-col w-full h-full box-border"
        >
        <AnimatePresence mode="wait" initial={false}>
          {!expanded ? (
            <motion.div
              key="collapsed"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: prefersReducedMotion ? 0.08 : 0.14 }}
              className="flex flex-col w-full h-full"
            >
              {/* Primary slim 34px flush / 36px floating collapsed notch pill row */}
              <div
                style={{ height: collapsedBaseHeight }}
                className="flex items-center justify-between gap-2 px-2.5 shrink-0"
              >
                {pendingApproval ? (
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
                            showPeekLine ? 'text-[11.5px] leading-none' : 'text-[10.5px] leading-[1.15]'
                          }`}
                        >
                          {t('hud.peek_approval', { tool: pendingApproval.tool_name })}
                        </span>
                        {fleet.pending_approvals.length > 1 && (
                          <span className="text-[9px] font-bold text-amber-200/80 shrink-0 tabular-nums leading-none">
                            {t('hud.peek_queued', { count: fleet.pending_approvals.length - 1 })}
                          </span>
                        )}
                      </div>
                      {!showPeekLine && (
                        <span className="text-[9.5px] font-mono text-white/75 truncate max-w-full leading-[1.15]">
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
                ) : (
                  <button
                    type="button"
                    onClick={() => setExpanded(true)}
                    aria-label={t('hud.expand_hint')}
                    className="flex items-center justify-between gap-2 w-full h-full text-center"
                  >
                    <div className="w-[24px] h-[24px] flex items-center justify-center shrink-0">
                      {dominantSession ? (
                        <LeftEarAgentQuotaBadge
                          agentId={dominantSession.agent_id}
                          quota={leftEarQuota}
                          tooltip={leftEarTooltip}
                        />
                      ) : completionFlash ? (
                        <StatusOrb state={{ kind: 'completed' }} compact completionCheck />
                      ) : (
                        <StatusOrb state={{ kind: 'idle' }} compact />
                      )}
                    </div>

                    <div
                      data-pill-center-mode={showPeekLine && !hasHardwareNotch ? 'merged-single' : 'compact-dual'}
                      className="flex flex-col items-center justify-center min-w-0 flex-1 h-full"
                    >
                      {showPeekLine && !hasHardwareNotch ? (
                        <div className="flex items-center justify-center gap-1.5 max-w-full">
                          <span className="text-[12px] font-semibold text-white/95 truncate leading-none tracking-[-0.01em]">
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
                            <span className="text-[10.5px] font-semibold text-white/60 tabular-nums shrink-0 leading-none">
                              {t('hud.session_multiplier', { count: fleet.sessions.length })}
                            </span>
                          )}
                        </div>
                      ) : (
                        <>
                          <div className="flex items-center gap-1.5 max-w-full">
                            <span className="text-[10.5px] font-semibold text-white/95 truncate leading-[1.15]">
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
                            className="text-[9.5px] font-medium tabular-nums truncate max-w-full leading-[1.15]"
                            style={{ color: collapsedStatusColor }}
                          >
                            {collapsedStatusLine}
                            {fleet.sessions.length >= 2 &&
                              `  ${t('hud.session_multiplier', { count: fleet.sessions.length })}`}
                          </span>
                        </>
                      )}
                    </div>

                    <div className="w-[24px] h-[24px] flex items-center justify-center shrink-0">
                      <RightEarStatusIndicator kind={rightEarKind} />
                    </div>
                  </button>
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
                    {pendingApproval && pendingApproval.supports_always_allow ? (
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
                        className="px-3.5 py-0.5 rounded-full bg-amber-400/90 hover:bg-amber-300 text-slate-950 text-[10.5px] font-bold transition-colors"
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
                          className="text-[10.5px] font-semibold truncate leading-none"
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
              exit={{ opacity: 0 }}
              transition={{ duration: prefersReducedMotion ? 0.08 : 0.16 }}
              className="relative flex flex-col w-full h-full"
            >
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
                              void tauriBridge.showHudContextMenu(buildContextMenuLabels());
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
        </AnimatePresence>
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
                      className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[11.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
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
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[11.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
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
                      void updateSettings({
                        glass_theme:
                          settings.glass_theme === 'obsidian' ? 'frosted' : 'obsidian',
                      });
                    }}
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[11.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <Layers className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      <span className="truncate">{t('hud.toggle_glass')}</span>
                    </span>
                    <span className="text-[10px] text-white/55 shrink-0">
                      {settings.glass_theme === 'obsidian'
                        ? t('settings_view.glass_obsidian').split(/[（(]/)[0].trim()
                        : t('settings_view.glass_frosted').split(/[（(]/)[0].trim()}
                    </span>
                  </button>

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
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[11.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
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
                    role="menuitemcheckbox"
                    aria-checked={locked}
                    onClick={() => {
                      const nextLocked = !locked;
                      setLocked(nextLocked);
                      if (nextLocked && !expanded) setExpanded(true);
                      setMenuOpen(false);
                    }}
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[11.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      {locked ? (
                        <Lock className="w-3.5 h-3.5 text-amber-300 shrink-0" />
                      ) : (
                        <LockOpen className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      )}
                      <span className="truncate">
                        {locked ? t('hud.unlock_open') : t('hud.lock_open')}
                      </span>
                    </span>
                    {locked && <Check className="w-3 h-3 text-amber-300 shrink-0" />}
                  </button>

                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => setLangSubmenuOpen((v) => !v)}
                    className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-[11.5px] font-medium text-white/85 hover:bg-white/12 hover:text-white transition-colors text-start"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <Globe className="w-3.5 h-3.5 text-white/60 shrink-0" />
                      <span className="truncate">{t('hud.switch_language')}</span>
                    </span>
                    <span className="inline-flex items-center gap-0.5 text-[10px] uppercase text-white/55 shrink-0">
                      {settings.locale}
                      <ChevronRight className="w-3 h-3" />
                    </span>
                  </button>

                  <div className="my-1 h-px bg-white/10" />

                  <button
                    type="button"
                    role="menuitem"
                    data-menu-quit="true"
                    onClick={handleQuitApp}
                    className="flex items-center gap-2 px-2 py-1.5 rounded-lg text-[11.5px] font-semibold text-rose-300 hover:bg-rose-500/20 hover:text-rose-200 transition-colors text-start"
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
                        className={`flex items-center justify-between px-2 py-1 rounded-lg text-[11px] text-start transition-colors ${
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
