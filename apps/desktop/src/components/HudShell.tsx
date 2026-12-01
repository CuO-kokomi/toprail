import {
  type PointerEvent as ReactPointerEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { createPortal } from 'react-dom';
import {
  Activity,
  Check,
  ChevronLeft,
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
import { getSessionStateColor, StatusOrb } from '@/components/StatusVisuals';
import type { TitleAlignment } from '@/components/WidgetCard';
import { WidgetManagerDrawer } from '@/components/WidgetManagerDrawer';
import { LOCALE_ENDONYMS, SUPPORTED_LOCALES } from '@/i18n';
import { formatElapsedCompact } from '@/lib/format';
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
const CARD_WIDTH_PX = 176;
const CARD_GAP_PX = 10;
const ISLAND_PAD_X_PX = 16;
const STRIP_PADDING_X_PX = ISLAND_PAD_X_PX * 2;
const FLUSH_TOP_TUCK_PX = 4;
const FALLBACK_MENU_WIDTH_PX = 204;
const FALLBACK_MENU_HEIGHT_PX = 344;
const FALLBACK_SUBMENU_WIDTH_PX = 152;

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
    expanded,
    locked,
    hovered,
    inlineMode,
    completionFlash,
    peekVisible,
    monitorMetrics,
    settings,
    fleet,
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
  const stripRef = useRef<HTMLDivElement | null>(null);
  const [stripEl, setStripEl] = useState<HTMLDivElement | null>(null);
  const attachStripRef = useCallback((node: HTMLDivElement | null) => {
    stripRef.current = node;
    setStripEl(node);
  }, []);
  const collapseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastReportedRectRef = useRef<ActiveRect | null>(null);
  const prevNativeHoveredRef = useRef<boolean>(false);

  const [draggingId, setDraggingId] = useState<WidgetId | null>(null);
  const [removeReady, setRemoveReady] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const [menuAnchor, setMenuAnchor] = useState<{ x: number; y: number } | null>(null);
  const [langSubmenuOpen, setLangSubmenuOpen] = useState(false);
  const [stripFade, setStripFade] = useState<{ left: boolean; right: boolean }>({
    left: false,
    right: false,
  });
  const [viewportSize, setViewportSize] = useState<{ width: number; height: number }>(() =>
    typeof window !== 'undefined'
      ? { width: window.innerWidth, height: window.innerHeight }
      : { width: 1328, height: 396 },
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

  const activeAgentIds = useMemo(
    () => Array.from(new Set(fleet.sessions.map((s) => s.agent_id))),
    [fleet.sessions],
  );

  const wantsKeyboard =
    expanded &&
    (inlineMode === 'sessions' ||
      inlineMode === 'translator' ||
      inlineMode === 'settings' ||
      inlineMode === 'question' ||
      inlineMode === 'doctor' ||
      inlineMode === 'cost' ||
      settings.clipboard_opt_in);

  const inTauri = isTauriRuntime();
  const isFlush = settings.placement === 'flush_top';
  const flushTopTuck = isFlush && inTauri ? FLUSH_TOP_TUCK_PX : 0;
  const cornerRadius = expanded ? 34 : 21;
  const squareTopCorners = isFlush;

  // Sync exact ActiveRect geometry & native vibrancy mask metadata to Tauri backend
  // on every mount, mode switch, resize, and spring morph frame.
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
      prev.square_top_corners === next.square_top_corners &&
      prev.vibrancy_enabled === next.vibrancy_enabled
    ) {
      return;
    }
    lastReportedRectRef.current = next;
    reportActiveRect(next);
  }, [cornerRadius, expanded, reportActiveRect, squareTopCorners, wantsKeyboard]);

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
    peekVisible,
    settings.placement,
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
      if (locked || draggingId !== null || menuOpen || inlineMode !== 'widgets') {
        return;
      }
      if (collapseTimerRef.current) {
        clearTimeout(collapseTimerRef.current);
      }
      collapseTimerRef.current = setTimeout(() => {
        setExpanded(false);
      }, 120);
    }
  }, [draggingId, expanded, hovered, inTauri, inlineMode, locked, menuOpen, pendingApproval, setExpanded]);

  // Global keyboard shortcuts inside the island: Y / N / A for approvals, Esc to dismiss inline view.
  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      const target = ev.target;
      const isTyping =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement;

      if (ev.key === 'Escape') {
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
        cardStep: CARD_WIDTH_PX + CARD_GAP_PX,
        activated: false,
        removeReady: false,
      };
    },
    [],
  );

  useEffect(() => {
    const onPointerMove = (e: PointerEvent) => {
      const session = dragSessionRef.current;
      if (!session) return;

      const dx = e.clientX - session.startX;
      const dy = e.clientY - session.startY;

      if (!session.activated) {
        if (Math.hypot(dx, dy) < DRAG_ACTIVATION_PX) {
          return;
        }
        session.activated = true;
        suppressNextClickRef.current = true;
        setDraggingId(session.id);
        setMenuOpen(false);
        setLangSubmenuOpen(false);
      }

      const list = activeWidgetsRef.current;
      const canRemove = list.length > 2;
      const nextRemoveReady = canRemove && Math.abs(dy) > DRAG_REMOVE_THRESHOLD_PX;
      if (nextRemoveReady !== session.removeReady) {
        session.removeReady = nextRemoveReady;
        setRemoveReady(nextRemoveReady);
      }

      // Live left/right neighbor swap once dragged past half a card width.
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
    // Keep open when locked, dragging, quick-menu open, or inside an interactive modal/form view.
    if (locked || draggingId !== null || menuOpen || inlineMode !== 'widgets') {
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

  // Layout geometry locking every widget card to 176×172px (~1:1 aspect ratio).
  // Strictly snaps expanded widget-strip width to whole cards so no rightmost card is ever clipped;
  // when activeWidgets.length > maxFitCards, shows exact maxFitCards whole cards with smooth scroll.
  const showPeekLine =
    !expanded &&
    settings.peek_notifications &&
    (Boolean(pendingApproval) || peekVisible || completionFlash);

  const maxExpandedWidth = Math.max(
    394,
    Math.min(
      1280,
      viewportWidth - 32,
      monitorMetrics ? monitorMetrics.width_logical - 48 : viewportWidth - 32,
    ),
  );

  const availableInnerWidth = Math.max(CARD_WIDTH_PX * 2 + CARD_GAP_PX, maxExpandedWidth - STRIP_PADDING_X_PX);
  const maxFitCards = Math.max(
    2,
    Math.floor((availableInnerWidth + CARD_GAP_PX) / (CARD_WIDTH_PX + CARD_GAP_PX)),
  );
  const visibleCardCount = Math.min(Math.max(2, activeWidgets.length), maxFitCards);
  const snappedWidgetsWidth =
    visibleCardCount * CARD_WIDTH_PX +
    Math.max(0, visibleCardCount - 1) * CARD_GAP_PX +
    STRIP_PADDING_X_PX;

  const expandedWidth = useMemo(() => {
    if (inlineMode === 'question') return Math.min(740, maxExpandedWidth);
    if (inlineMode === 'add_widgets') return Math.min(640, maxExpandedWidth);
    if (inlineMode !== 'widgets') return Math.min(860, maxExpandedWidth);
    return snappedWidgetsWidth;
  }, [inlineMode, maxExpandedWidth, snappedWidgetsWidth]);

  const stripScrollable = inlineMode === 'widgets' && activeWidgets.length > maxFitCards;

  const scrollStripByCard = useCallback((direction: -1 | 1) => {
    const el = stripRef.current;
    if (!el) return;
    el.scrollBy({
      left: direction * (CARD_WIDTH_PX + CARD_GAP_PX),
      behavior: prefersReducedMotion ? 'auto' : 'smooth',
    });
  }, [prefersReducedMotion]);

  const updateStripFade = useCallback(() => {
    const el = stripRef.current;
    if (!el) {
      setStripFade({ left: false, right: false });
      return;
    }
    const maxScroll = Math.max(0, el.scrollWidth - el.clientWidth);
    const left = el.scrollLeft > 4;
    const right = maxScroll > 4 && el.scrollLeft < maxScroll - 4;
    setStripFade((prev) => (prev.left === left && prev.right === right ? prev : { left, right }));
  }, []);

  useEffect(() => {
    if (!stripEl || !expanded || inlineMode !== 'widgets') {
      setStripFade({ left: false, right: false });
      return;
    }
    const id = requestAnimationFrame(updateStripFade);
    let ro: ResizeObserver | null = null;
    if (typeof ResizeObserver !== 'undefined') {
      ro = new ResizeObserver(() => updateStripFade());
      ro.observe(stripEl);
      const inner = stripEl.firstElementChild;
      if (inner) ro.observe(inner);
    }
    return () => {
      cancelAnimationFrame(id);
      ro?.disconnect();
    };
  }, [activeWidgets.length, expanded, expandedWidth, inlineMode, stripEl, updateStripFade]);

  const expandedHeight = useMemo(() => {
    if (inlineMode === 'question') return 220 + flushTopTuck;
    if (inlineMode === 'add_widgets') return 226 + flushTopTuck;
    if (inlineMode !== 'widgets') return 344 + flushTopTuck;
    // Sleek 198px horizontal notch strip (172px card + 10px top + 16px bottom padding)
    return 198 + flushTopTuck;
  }, [flushTopTuck, inlineMode]);

  const collapsedHeight = (showPeekLine ? 68 : 42) + flushTopTuck;
  const targetWidth = expanded ? expandedWidth : 260;
  const targetHeight = expanded ? expandedHeight : collapsedHeight;

  const borderRadiusStyle = isFlush
    ? {
        borderTopLeftRadius: 0,
        borderTopRightRadius: 0,
        borderBottomLeftRadius: cornerRadius,
        borderBottomRightRadius: cornerRadius,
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

  const collapsedStatusLine = useMemo(() => {
    if (completionFlash) return t('hud.completed_toast');
    if (pendingQuestion) {
      return t('hud.pending_questions', { count: fleet.pending_questions.length });
    }
    if (!dominantSession) return t('hud.idle');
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
  }, [completionFlash, dominantSession, fleet.pending_questions.length, nowMs, pendingQuestion, t]);

  const collapsedStatusColor = completionFlash
    ? '#34d399'
    : pendingQuestion
      ? '#f472b6'
      : getSessionStateColor(dominantSession?.state ?? null);

  const cardGapClass = 'gap-[10px]';

  return (
    <div
      className={`flex flex-col items-center w-full h-full pointer-events-none ${
        isFlush || inTauri ? 'pt-0' : 'pt-2.5'
      }`}
    >
      <motion.div
        ref={islandRef}
        data-flush-top={isFlush ? 'true' : 'false'}
        data-hud-expanded={expanded ? 'true' : 'false'}
        animate={{
          width: targetWidth,
          height: targetHeight,
          ...borderRadiusStyle,
        }}
        transition={springTransition}
        onUpdate={syncActiveRect}
        onMouseEnter={handleMouseEnter}
        onMouseLeave={handleMouseLeave}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          openContextMenuAt(e.clientX, e.clientY);
        }}
        style={{ paddingTop: flushTopTuck }}
        className={`pointer-events-auto relative overflow-hidden ${
          expanded ? 'toprail-glass' : 'toprail-pill-glass'
        } ${completionFlash && !expanded ? 'toprail-completion-glow' : ''}`}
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
              {/* Primary 42px collapsed notch pill row */}
              <div className="flex items-center justify-between gap-2 px-2.5 h-[42px] shrink-0">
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
                      className="w-[26px] h-[26px] rounded-full bg-emerald-400 hover:bg-emerald-300 text-slate-950 flex items-center justify-center shrink-0 transition-transform active:scale-95"
                    >
                      <Check className="w-3.5 h-3.5 stroke-[3]" />
                    </button>

                    <button
                      type="button"
                      onClick={() => setExpanded(true)}
                      className="flex flex-col items-center justify-center min-w-0 flex-1 text-center"
                    >
                      <div className="flex items-center gap-1 max-w-full">
                        <AgentBrandIcon agentId={pendingApproval.agent_id} size={11} />
                        <span className="text-[11px] font-bold text-amber-300 truncate">
                          {t('hud.peek_approval', { tool: pendingApproval.tool_name })}
                        </span>
                        {fleet.pending_approvals.length > 1 && (
                          <span className="text-[9.5px] font-bold text-amber-200/80 shrink-0 tabular-nums">
                            {t('hud.peek_queued', { count: fleet.pending_approvals.length - 1 })}
                          </span>
                        )}
                      </div>
                      <span className="text-[10px] font-mono text-white/75 truncate max-w-full">
                        {pendingApproval.summary ?? t('approval.awaiting_detail')}
                      </span>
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
                      className="w-[26px] h-[26px] rounded-full bg-rose-400 hover:bg-rose-300 text-slate-950 flex items-center justify-center shrink-0 transition-transform active:scale-95"
                    >
                      <X className="w-3.5 h-3.5 stroke-[3]" />
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    onClick={() => setExpanded(true)}
                    aria-label={t('hud.expand_hint')}
                    className="flex items-center justify-between gap-2 w-full h-full text-center"
                  >
                    <div className="shrink-0">
                      {completionFlash ? (
                        <StatusOrb state={{ kind: 'completed' }} compact completionCheck />
                      ) : dominantSession ? (
                        <div className="w-6 h-6 rounded-full bg-white/10 flex items-center justify-center">
                          <AgentBrandIcon agentId={dominantSession.agent_id} size={14} />
                        </div>
                      ) : (
                        <StatusOrb state={{ kind: 'idle' }} compact />
                      )}
                    </div>

                    <div className="flex flex-col items-center justify-center min-w-0 flex-1">
                      <div className="flex items-center gap-1.5 max-w-full">
                        <span className="text-[11px] font-semibold text-white/95 truncate leading-tight">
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
                        className="text-[10px] font-medium tabular-nums truncate max-w-full leading-tight"
                        style={{ color: collapsedStatusColor }}
                      >
                        {collapsedStatusLine}
                        {fleet.sessions.length >= 2 &&
                          `  ${t('hud.session_multiplier', { count: fleet.sessions.length })}`}
                      </span>
                    </div>

                    <div className="w-6 h-6 flex items-center justify-center shrink-0">
                      <span
                        className="w-2.5 h-2.5 rounded-full"
                        style={{ backgroundColor: collapsedStatusColor }}
                      />
                    </div>
                  </button>
                )}
              </div>

              {/* Optional 26px peek row below collapsed pill */}
              {showPeekLine && (
                <div className="flex items-center justify-center h-[26px] px-4 shrink-0">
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
                    <span
                      className="text-[10.5px] font-semibold truncate"
                      style={{ color: pendingApproval ? '#fbbf24' : collapsedStatusColor }}
                    >
                      {pendingApproval
                        ? t('hud.peek_approval_detail', {
                            tool: pendingApproval.tool_name,
                            detail: pendingApproval.summary ?? t('approval.awaiting_detail'),
                          })
                        : collapsedStatusLine}
                    </span>
                  )}
                </div>
              )}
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
                /* Sleek Modular Horizontal Widget Strip — locked 176×172px card aspect ratio snapped to exact whole cards */
                <div className="group/strip relative flex flex-col h-full w-full px-4 pt-2.5 pb-4">
                  <div
                    ref={attachStripRef}
                    data-widget-strip="true"
                    data-strip-scrollable={stripScrollable ? 'true' : 'false'}
                    data-max-fit-cards={maxFitCards}
                    onScroll={updateStripFade}
                    onWheel={(e) => {
                      const el = stripRef.current;
                      if (!el || el.scrollWidth <= el.clientWidth + 1) return;
                      // Only translate vertical mouse wheel when user isn't scrolling inside a scrollable card list
                      const target = e.target as HTMLElement | null;
                      const nestedScroll = target?.closest('.toprail-scroll');
                      if (
                        nestedScroll &&
                        nestedScroll.scrollHeight > nestedScroll.clientHeight + 1 &&
                        Math.abs(e.deltaY) >= Math.abs(e.deltaX)
                      ) {
                        return;
                      }
                      if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
                        el.scrollLeft += e.deltaY;
                        updateStripFade();
                      }
                    }}
                    className="flex items-center justify-start flex-1 min-h-0 w-full overflow-x-auto overflow-y-hidden toprail-strip-scroll"
                  >
                    <div className={`flex items-center ${cardGapClass} w-max mx-auto shrink-0`}>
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
                  </div>

                  {/* Subtle horizontal edge fade cues + hover chevron controls when strip scrolls */}
                  {stripFade.left && (
                    <>
                      <div
                        aria-hidden="true"
                        className="pointer-events-none absolute inset-y-2 start-0 w-7 z-10 bg-gradient-to-r from-black/45 to-transparent"
                      />
                      <button
                        type="button"
                        data-no-drag="true"
                        onClick={() => scrollStripByCard(-1)}
                        aria-label={t('hud.scroll_left')}
                        title={t('hud.scroll_left')}
                        className="opacity-0 group-hover/strip:opacity-100 focus:opacity-100 transition-opacity absolute start-1 top-1/2 -translate-y-1/2 z-20 w-5 h-7 rounded-full bg-black/55 hover:bg-black/75 border border-white/15 text-white/80 hover:text-white flex items-center justify-center"
                      >
                        <ChevronLeft className="w-3.5 h-3.5" />
                      </button>
                    </>
                  )}
                  {stripFade.right && (
                    <>
                      <div
                        aria-hidden="true"
                        className="pointer-events-none absolute inset-y-2 end-0 w-7 z-10 bg-gradient-to-l from-black/45 to-transparent"
                      />
                      <button
                        type="button"
                        data-no-drag="true"
                        onClick={() => scrollStripByCard(1)}
                        aria-label={t('hud.scroll_right')}
                        title={t('hud.scroll_right')}
                        className="opacity-0 group-hover/strip:opacity-100 focus:opacity-100 transition-opacity absolute end-1 top-1/2 -translate-y-1/2 z-20 w-5 h-7 rounded-full bg-black/55 hover:bg-black/75 border border-white/15 text-white/80 hover:text-white flex items-center justify-center"
                      >
                        <ChevronRight className="w-3.5 h-3.5" />
                      </button>
                    </>
                  )}

                  {/* Minimalist original floating bottom-left Lock & bottom-right Quick Menu / + */}
                  <button
                    type="button"
                    data-no-drag="true"
                    onClick={() => setLocked(!locked)}
                    aria-label={locked ? t('hud.unlock_open') : t('hud.lock_open')}
                    title={locked ? t('hud.unlock_open') : t('hud.lock_open')}
                    className={`absolute start-2.5 bottom-1 z-20 w-[18px] h-[18px] rounded-full flex items-center justify-center transition-colors ${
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
                    className="absolute end-2.5 bottom-1 z-20 flex items-center gap-1"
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
                      className={`w-[18px] h-[18px] rounded-full flex items-center justify-center transition-colors ${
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
                      className="w-[18px] h-[18px] rounded-full bg-white/[0.08] hover:bg-white/18 text-white/55 hover:text-white flex items-center justify-center transition-colors"
                    >
                      <Plus className="w-2.5 h-2.5" />
                    </button>
                  </div>
                </div>
              )}
            </motion.div>
          )}
        </AnimatePresence>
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
                  className="w-[204px] rounded-xl toprail-popover-glass p-1.5 flex flex-col gap-0.5"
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
