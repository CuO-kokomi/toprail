import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Activity,
  Check,
  Globe,
  History,
  Languages,
  Layers,
  Lock,
  LockOpen,
  PanelTop,
  Plus,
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
import { WidgetManagerDrawer } from '@/components/WidgetManagerDrawer';
import { LOCALE_ENDONYMS, SUPPORTED_LOCALES } from '@/i18n';
import { formatElapsedCompact } from '@/lib/format';
import { isTauriRuntime } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { ActiveRect, OverlayTab, WidgetId } from '@/types/protocol';
import { CostDashboardView } from '@/views/CostDashboardView';
import { HookDoctorView } from '@/views/HookDoctorView';
import { SessionManagerView } from '@/views/SessionManagerView';
import { SettingsView } from '@/views/SettingsView';
import { TranslatorView } from '@/views/TranslatorView';
import { WIDGET_COMPONENTS } from '@/widgets';

interface HudShellProps {
  onOpenOverlayPreview?: (tab: OverlayTab) => void;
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
  const collapseTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastReportedRectRef = useRef<ActiveRect | null>(null);
  const prevNativeHoveredRef = useRef<boolean>(false);
  const [draggingId, setDraggingId] = useState<WidgetId | null>(null);
  const [dragOverId, setDragOverId] = useState<WidgetId | null>(null);
  const [langMenuOpen, setLangMenuOpen] = useState(false);

  const pendingApproval = fleet.pending_approvals[0] ?? null;
  const pendingQuestion = fleet.pending_questions[0] ?? null;

  const activeWidgets = useMemo(
    () =>
      [...settings.active_widgets]
        .filter((w) => w.enabled)
        .sort((a, b) => a.order - b.order),
    [settings.active_widgets],
  );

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
  }, [syncActiveRect, inlineMode, pendingApproval?.request_id, peekVisible, settings.placement]);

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
      setLangMenuOpen(false);
      if (locked || draggingId !== null || inlineMode !== 'widgets') {
        return;
      }
      if (collapseTimerRef.current) {
        clearTimeout(collapseTimerRef.current);
      }
      collapseTimerRef.current = setTimeout(() => {
        setExpanded(false);
      }, 140);
    }
  }, [draggingId, expanded, hovered, inTauri, inlineMode, locked, pendingApproval, setExpanded]);

  // Global keyboard shortcuts inside the island: Y / N / A for approvals, Esc to dismiss inline view.
  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      const target = ev.target;
      const isTyping =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement;

      if (ev.key === 'Escape') {
        if (langMenuOpen) {
          setLangMenuOpen(false);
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
    langMenuOpen,
    locked,
    pendingApproval,
    resolveApproval,
    setExpanded,
    setLocked,
  ]);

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
    setLangMenuOpen(false);
    // Keep open when locked, dragging, or inside an interactive modal/form view.
    if (locked || draggingId !== null || inlineMode !== 'widgets') {
      return;
    }
    cancelPendingCollapse();
    collapseTimerRef.current = setTimeout(() => {
      setExpanded(false);
    }, 160);
  };

  const handleTriggerOverlay = (tab: OverlayTab) => {
    if (isDemoMode && settings.overlay_mode === 'centered_overlay' && onOpenOverlayPreview) {
      onOpenOverlayPreview(tab);
      return;
    }
    void openFeatureView(tab);
  };

  // Layout geometry calculation
  const showPeekLine =
    !expanded &&
    settings.peek_notifications &&
    (Boolean(pendingApproval) || peekVisible || completionFlash);

  const expandedWidth = useMemo(() => {
    if (inlineMode === 'question') return 740;
    if (inlineMode === 'add_widgets') return 780;
    if (inlineMode !== 'widgets') return 860;
    // Dynamic width scaling gracefully for 2..9 widgets up to max envelope 940px
    const ideal = activeWidgets.length * 192 + 36;
    return Math.max(430, Math.min(936, ideal));
  }, [activeWidgets.length, inlineMode]);

  const expandedHeight = useMemo(() => {
    if (inlineMode === 'question') return 224;
    if (inlineMode === 'add_widgets') return 264;
    if (inlineMode !== 'widgets') return 352;
    return 234;
  }, [inlineMode]);

  const collapsedHeight = showPeekLine ? 68 : 42;
  const targetWidth = expanded ? expandedWidth : 284;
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
      const short = target.length > 16 ? `${target.slice(0, 15)}…` : target;
      return `${short} · ${elapsed}`;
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

  return (
    <div
      className={`flex flex-col items-center w-full h-full pointer-events-none ${
        isFlush || inTauri ? 'pt-0' : 'pt-2.5'
      }`}
    >
      <motion.div
        ref={islandRef}
        animate={{
          width: targetWidth,
          height: targetHeight,
          ...borderRadiusStyle,
        }}
        transition={springTransition}
        onUpdate={syncActiveRect}
        onMouseEnter={handleMouseEnter}
        onMouseLeave={handleMouseLeave}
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
              {/* Primary 42px collapsed pill row */}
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
                    className="flex items-center justify-between gap-2 w-full h-full text-start"
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      {completionFlash ? (
                        <StatusOrb state={{ kind: 'completed' }} compact completionCheck />
                      ) : dominantSession ? (
                        <div className="w-6 h-6 rounded-full bg-white/10 ring-1 ring-white/15 flex items-center justify-center shrink-0">
                          <AgentBrandIcon agentId={dominantSession.agent_id} size={14} />
                        </div>
                      ) : (
                        <StatusOrb state={{ kind: 'idle' }} compact />
                      )}

                      <div className="flex flex-col min-w-0">
                        <div className="flex items-center gap-1.5 min-w-0">
                          <span className="text-[11px] font-semibold text-white/95 truncate leading-tight">
                            {dominantAgentName}
                          </span>
                          {/* Fleet active color dots */}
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
                          className="text-[10px] font-medium tabular-nums truncate leading-tight"
                          style={{ color: collapsedStatusColor }}
                        >
                          {collapsedStatusLine}
                        </span>
                      </div>
                    </div>

                    <div className="flex items-center gap-1.5 shrink-0">
                      {fleet.sessions.length >= 2 && (
                        <span className="px-1.5 py-0.5 rounded-full bg-white/12 text-[10px] font-bold tabular-nums text-white/90">
                          {t('hud.session_multiplier', { count: fleet.sessions.length })}
                        </span>
                      )}
                      <span
                        className="w-2 h-2 rounded-full shrink-0"
                        style={{ backgroundColor: collapsedStatusColor }}
                      />
                    </div>
                  </button>
                )}
              </div>

              {/* Optional 26px peek row below collapsed pill */}
              {showPeekLine && (
                <div className="flex items-center justify-center h-[26px] px-4 border-t border-white/8 shrink-0">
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
              className="flex flex-col w-full h-full"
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
                /* Modular Horizontal Widget Strip + Micro-Toolbar */
                <div className="flex flex-col h-full w-full px-3 pt-2.5 pb-2 gap-1.5">
                  <div className="flex items-stretch gap-2.5 flex-1 min-h-0 overflow-x-auto toprail-scroll pb-0.5">
                    {activeWidgets.map((cfg) => {
                      const WidgetComp = WIDGET_COMPONENTS[cfg.id];
                      if (!WidgetComp) return null;
                      return (
                        <WidgetComp
                          key={cfg.id}
                          draggable
                          isDragTarget={dragOverId === cfg.id && draggingId !== cfg.id}
                          canRemove={activeWidgets.length > 2}
                          onRemove={() => void toggleWidget(cfg.id)}
                          onDragStart={() => setDraggingId(cfg.id)}
                          onDragOver={(e) => {
                            e.preventDefault();
                            if (dragOverId !== cfg.id) setDragOverId(cfg.id);
                          }}
                          onDrop={() => {
                            if (draggingId && draggingId !== cfg.id) {
                              void reorderWidgets(draggingId, cfg.id);
                            }
                            setDraggingId(null);
                            setDragOverId(null);
                          }}
                          onDragEnd={() => {
                            setDraggingId(null);
                            setDragOverId(null);
                          }}
                        />
                      );
                    })}
                  </div>

                  {/* Bottom micro-toolbar: Lock, Glass/Placement, Quick Overlays, Language, + Widgets */}
                  <div className="flex items-center justify-between gap-2 px-0.5 h-[26px] shrink-0">
                    {/* Start controls: Pin Lock, Glass Theme, Top Placement */}
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        onClick={() => setLocked(!locked)}
                        aria-label={locked ? t('hud.unlock_open') : t('hud.lock_open')}
                        title={locked ? t('hud.unlock_open') : t('hud.lock_open')}
                        className={`w-6 h-6 rounded-full flex items-center justify-center transition-colors ${
                          locked
                            ? 'bg-amber-400/22 text-amber-300 ring-1 ring-amber-400/45'
                            : 'bg-white/[0.06] text-white/45 hover:text-white/85 hover:bg-white/12'
                        }`}
                      >
                        {locked ? <Lock className="w-3 h-3" /> : <LockOpen className="w-3 h-3" />}
                      </button>

                      <button
                        type="button"
                        onClick={() =>
                          void updateSettings({
                            glass_theme: settings.glass_theme === 'obsidian' ? 'frosted' : 'obsidian',
                          })
                        }
                        aria-label={t('hud.toggle_glass')}
                        title={t('hud.toggle_glass')}
                        className="w-6 h-6 rounded-full bg-white/[0.06] hover:bg-white/12 text-white/50 hover:text-white/90 flex items-center justify-center transition-colors"
                      >
                        <Layers className="w-3 h-3" />
                      </button>

                      <button
                        type="button"
                        onClick={() =>
                          void updateSettings({
                            placement: settings.placement === 'flush_top' ? 'floating_top' : 'flush_top',
                          })
                        }
                        aria-label={t('hud.toggle_placement')}
                        title={t('hud.toggle_placement')}
                        className="w-6 h-6 rounded-full bg-white/[0.06] hover:bg-white/12 text-white/50 hover:text-white/90 flex items-center justify-center transition-colors"
                      >
                        <PanelTop className="w-3 h-3" />
                      </button>
                    </div>

                    {/* Center quick feature views */}
                    <div className="flex items-center gap-1">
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
                          onClick={() => handleTriggerOverlay(tab)}
                          title={label}
                          className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-white/[0.06] hover:bg-white/[0.15] text-[10.5px] font-medium text-white/65 hover:text-white transition-colors"
                        >
                          <Icon className="w-3 h-3" />
                          <span className="hidden sm:inline">{label}</span>
                        </button>
                      ))}
                    </div>

                    {/* End controls: Language Quick-Picker + Widget Manager */}
                    <div className="relative flex items-center gap-1">
                      <button
                        type="button"
                        onClick={() => setLangMenuOpen((v) => !v)}
                        aria-label={t('hud.switch_language')}
                        title={t('hud.switch_language')}
                        className="inline-flex items-center gap-1 px-2 h-6 rounded-full bg-white/[0.06] hover:bg-white/14 text-[10px] font-semibold text-white/65 hover:text-white transition-colors"
                      >
                        <Globe className="w-3 h-3" />
                        <span className="uppercase">{settings.locale}</span>
                      </button>

                      {langMenuOpen && (
                        <div className="absolute bottom-8 end-7 z-30 w-40 rounded-xl toprail-popover-glass p-1 flex flex-col gap-0.5 max-h-44 overflow-y-auto toprail-scroll">
                          {SUPPORTED_LOCALES.map((code) => (
                            <button
                              key={code}
                              type="button"
                              onClick={() => {
                                setLangMenuOpen(false);
                                void setLocale(code);
                              }}
                              className={`flex items-center justify-between px-2 py-1 rounded-lg text-[11px] text-start transition-colors ${
                                settings.locale === code
                                  ? 'bg-[var(--toprail-accent)]/25 text-white font-bold'
                                  : 'text-white/75 hover:bg-white/10 hover:text-white'
                              }`}
                            >
                              <span>{LOCALE_ENDONYMS[code]}</span>
                              {settings.locale === code && (
                                <Sparkles className="w-2.5 h-2.5 text-[var(--toprail-accent)]" />
                              )}
                            </button>
                          ))}
                        </div>
                      )}

                      <button
                        type="button"
                        onClick={() => setInlineMode('add_widgets')}
                        aria-label={t('hud.add_widgets')}
                        title={t('hud.add_widgets')}
                        className="w-6 h-6 rounded-full bg-white/10 hover:bg-white/20 text-white/75 hover:text-white flex items-center justify-center transition-colors"
                      >
                        <Plus className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>
                </div>
              )}
            </motion.div>
          )}
        </AnimatePresence>
      </motion.div>
    </div>
  );
}
