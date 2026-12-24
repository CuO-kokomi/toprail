import {
  BookOpen,
  Keyboard,
  Lock,
  MousePointerClick,
  Move,
  ShieldAlert,
  Timer,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon } from '@/components/AgentIcons';
import {
  type BottleneckQuota,
  getSemanticKindColor,
  LeftEarAgentQuotaBadge,
  type RightEarSemanticKind,
  RightEarStatusIndicator,
} from '@/components/StatusVisuals';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId, RightEarIconStyle } from '@/types/protocol';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
}

const LEGEND_STATES: ReadonlyArray<{
  kind: RightEarSemanticKind;
  descKey: string;
  sampleQuota: BottleneckQuota;
}> = [
  {
    kind: 'thinking',
    descKey: 'guide_view.icon_desc_thinking',
    sampleQuota: { remainingPercent: 78, usedPercent: 22, windowLabel: '7d', windowId: '7d' },
  },
  {
    kind: 'running_tool',
    descKey: 'guide_view.icon_desc_running_tool',
    sampleQuota: { remainingPercent: 64, usedPercent: 36, windowLabel: '7d', windowId: '7d' },
  },
  {
    kind: 'compacting',
    descKey: 'guide_view.icon_desc_compacting',
    sampleQuota: { remainingPercent: 52, usedPercent: 48, windowLabel: '7d', windowId: '7d' },
  },
  {
    kind: 'waiting_approval',
    descKey: 'guide_view.icon_desc_waiting_approval',
    sampleQuota: { remainingPercent: 34, usedPercent: 66, windowLabel: '7d', windowId: '7d' },
  },
  {
    kind: 'waiting_answer',
    descKey: 'guide_view.icon_desc_waiting_answer',
    sampleQuota: { remainingPercent: 46, usedPercent: 54, windowLabel: '7d', windowId: '7d' },
  },
  {
    kind: 'waiting_user',
    descKey: 'guide_view.icon_desc_waiting_user',
    sampleQuota: { remainingPercent: 68, usedPercent: 32, windowLabel: '7d', windowId: '7d' },
  },
  {
    kind: 'completed',
    descKey: 'guide_view.icon_desc_completed',
    sampleQuota: { remainingPercent: 82, usedPercent: 18, windowLabel: '7d', windowId: '7d' },
  },
  {
    kind: 'error',
    descKey: 'guide_view.icon_desc_error',
    sampleQuota: { remainingPercent: 11, usedPercent: 89, windowLabel: '7d', windowId: '7d' },
  },
  {
    kind: 'idle',
    descKey: 'guide_view.icon_desc_idle',
    sampleQuota: { remainingPercent: 90, usedPercent: 10, windowLabel: '7d', windowId: '7d' },
  },
];

const SUPPORTED_AGENTS: readonly AgentId[] = [
  'claude_code',
  'codex',
  'opencode',
  'gemini_cli',
  'antigravity',
  'workbuddy',
  'cursor',
  'kiro',
];

const DEMO_LEFT_QUOTA: BottleneckQuota = {
  remainingPercent: 72,
  usedPercent: 28,
  windowLabel: '5h',
  windowId: '5h',
};

const DEMO_RIGHT_QUOTA: BottleneckQuota = {
  remainingPercent: 32,
  usedPercent: 68,
  windowLabel: '7d',
  windowId: '7d',
};

function MiniRingSwatch({ percent, color }: { percent: number; color: string }) {
  const r = 6.2;
  const c = 2 * Math.PI * r;
  const offset = c * (1 - percent / 100);
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" className="-rotate-90 shrink-0">
      <circle cx="8" cy="8" r={r} fill="none" stroke="currentColor" strokeOpacity="0.16" strokeWidth="2.1" />
      <circle
        cx="8"
        cy="8"
        r={r}
        fill="none"
        stroke={color}
        strokeWidth="2.1"
        strokeLinecap="round"
        strokeDasharray={c}
        strokeDashoffset={offset}
      />
    </svg>
  );
}

function formatShortcutDisplay(raw: string): string {
  const isMac =
    typeof navigator !== 'undefined' &&
    /mac/i.test(navigator.platform || navigator.userAgent);
  return raw
    .replace(/CommandOrControl/gi, isMac ? '⌘' : 'Ctrl')
    .replace(/Shift/gi, isMac ? '⇧' : 'Shift')
    .replace(/Alt/gi, isMac ? '⌥' : 'Alt');
}

export function GuideView({ compact = false, onClose }: ViewProps) {
  const { t } = useTranslation();
  const { settings, agents, updateSettings } = useHudStore();

  const activeIconStyle: RightEarIconStyle = settings.right_ear_icon_style ?? 'minimal';
  const isMac =
    typeof navigator !== 'undefined' &&
    /mac/i.test(navigator.platform || navigator.userAgent);
  const modKey = isMac ? '⌘' : 'Ctrl';

  const agentMap = new Map(agents.map((a) => [a.id, a]));

  const shortcuts = [
    {
      label: t('settings_view.shortcut_translator_label'),
      keys: formatShortcutDisplay(settings.translator_shortcut || 'Alt+A'),
    },
    {
      label: t('settings_view.shortcut_selection_label'),
      keys: formatShortcutDisplay(settings.selection_translate_shortcut || 'Alt+D'),
    },
    {
      label: t('settings_view.shortcut_screenshot_label'),
      keys: formatShortcutDisplay(settings.screenshot_translate_shortcut || 'Alt+S'),
    },
    {
      label: t('settings_view.shortcut_palette_label'),
      keys: formatShortcutDisplay(settings.palette_shortcut || 'CommandOrControl+Shift+K'),
    },
  ];

  const gestures = [
    {
      Icon: MousePointerClick,
      accent: 'text-sky-300',
      title: t('guide_view.gesture_hover_title'),
      desc: t('guide_view.gesture_hover_desc'),
    },
    {
      Icon: Timer,
      accent: 'text-emerald-300',
      title: t('guide_view.gesture_autotuck_title'),
      desc: t('guide_view.gesture_autotuck_desc'),
    },
    {
      Icon: Move,
      accent: 'text-violet-300',
      title: t('guide_view.gesture_drag_title'),
      desc: t('guide_view.gesture_drag_desc'),
    },
    {
      Icon: Lock,
      accent: 'text-amber-300',
      title: t('guide_view.gesture_lock_title'),
      desc: t('guide_view.gesture_lock_desc'),
    },
  ];

  return (
    <div
      data-guide-view="true"
      className={`flex flex-col h-full w-full text-start ${compact ? 'px-4 py-3 gap-2.5' : 'gap-3'}`}
    >
      {/* Header */}
      <div className="flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <div className="w-7 h-7 rounded-xl bg-[var(--toprail-accent)]/16 text-[var(--toprail-accent)] flex items-center justify-center shrink-0">
            <BookOpen className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <h2 className="text-[15.5px] font-bold text-white truncate">
              {t('guide_view.title')}
            </h2>
            <p className="text-[11.5px] text-white/55 truncate">
              {t('guide_view.subtitle')}
            </p>
          </div>
        </div>

        {compact && onClose && (
          <button
            type="button"
            onClick={onClose}
            aria-label={t('common.close')}
            className="w-6 h-6 rounded-full bg-white/10 hover:bg-white/20 flex items-center justify-center text-white/75 shrink-0"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        )}
      </div>

      {/* Scrollable Guide Body */}
      <div className="flex-1 min-h-0 overflow-y-auto toprail-scroll pe-1 flex flex-col gap-3.5">
        {/* 1. Collapsed Capsule & Dual Quota Rings Diagram */}
        <section data-guide-section="capsule" className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/50">
              {t('guide_view.section_capsule')}
            </h3>
            <span className="text-[11.5px] text-white/50">
              {t('guide_view.capsule_desc')}
            </span>
          </div>

          <div className="rounded-2xl toprail-tile p-3.5 flex flex-col gap-3">
            {/* Live Interactive Capsule Diagram */}
            <div className="flex flex-col items-center gap-2.5">
              {/* Top Callouts */}
              <div className="w-full max-w-[380px] flex items-center justify-between text-[11px] font-semibold px-1">
                <span className="inline-flex items-center gap-1.5 text-emerald-300">
                  <span className="w-2 h-2 rounded-full bg-emerald-400" />
                  <span>{t('guide_view.diagram_left_callout')} · 72%</span>
                </span>
                <span className="inline-flex items-center gap-1.5 text-amber-300">
                  <span>{t('guide_view.diagram_right_callout')} · 32%</span>
                  <span className="w-2 h-2 rounded-full bg-amber-400" />
                </span>
              </div>

              {/* Live Dual-Ring Mini Capsules (Compact 2-Icon + Stretched) */}
              <div className="flex items-center justify-center gap-3 flex-wrap">
                {/* Compact 2-icon capsule demo */}
                <div
                  data-guide-compact-demo="true"
                  data-flush-top="false"
                  className="relative toprail-pill-glass rounded-full w-[82px] h-[38px] px-2 flex items-center justify-between"
                >
                  <LeftEarAgentQuotaBadge
                    agentId="claude_code"
                    quota={DEMO_LEFT_QUOTA}
                    tooltip={t('hud.quota_ring_tooltip', {
                      agent: t('agents.claude_code'),
                      remaining: 72,
                      window: '5h',
                    })}
                    size={26}
                  />
                  <RightEarStatusIndicator
                    kind="thinking"
                    style={activeIconStyle}
                    quota={DEMO_RIGHT_QUOTA}
                    size={26}
                  />
                  <div className="pointer-events-none absolute bottom-[2.5px] left-1/2 -translate-x-1/2 flex items-center gap-[3.5px]">
                    <span
                      className="w-[8px] h-[3px] rounded-full"
                      style={{ backgroundColor: '#a78bfa', boxShadow: '0 0 6px #a78bfa' }}
                    />
                    <span
                      className="w-[3px] h-[3px] rounded-full opacity-85"
                      style={{ backgroundColor: '#34d399', boxShadow: '0 0 3px #34d399' }}
                    />
                    <span
                      className="w-[3px] h-[3px] rounded-full opacity-85"
                      style={{ backgroundColor: '#fbbf24', boxShadow: '0 0 3px #fbbf24' }}
                    />
                  </div>
                </div>

                {/* Stretched capsule demo */}
                <div
                  data-guide-capsule-demo="true"
                  data-flush-top="false"
                  className="relative toprail-pill-glass rounded-full w-[268px] h-[38px] px-2.5 flex items-center justify-between gap-2"
                >
                  <LeftEarAgentQuotaBadge
                    agentId="claude_code"
                    quota={DEMO_LEFT_QUOTA}
                    tooltip={t('hud.quota_ring_tooltip', {
                      agent: t('agents.claude_code'),
                      remaining: 72,
                      window: '5h',
                    })}
                    size={26}
                  />

                  <div className="flex flex-col items-center justify-center min-w-0 flex-1">
                    <span className="text-[11.5px] font-semibold text-white/95 truncate leading-[1.12]">
                      {t('agents.claude_code')}
                    </span>
                    <span className="text-[10.5px] font-medium text-emerald-400 truncate leading-[1.12] tabular-nums">
                      Edit · HudShell.tsx
                    </span>
                  </div>

                  <RightEarStatusIndicator
                    kind="running_tool"
                    style={activeIconStyle}
                    quota={DEMO_RIGHT_QUOTA}
                    tooltip={t('hud.quota_ring_tooltip', {
                      agent: t('agents.claude_code'),
                      remaining: 32,
                      window: '7d',
                    })}
                    size={26}
                  />

                  {/* Live Bottom Multi-Agent Dots */}
                  <div className="pointer-events-none absolute bottom-[2.5px] left-1/2 -translate-x-1/2 flex items-center gap-[3.5px]">
                    <span
                      className="w-[8px] h-[3px] rounded-full"
                      style={{ backgroundColor: '#34d399', boxShadow: '0 0 6px #34d399' }}
                    />
                    <span
                      className="w-[3px] h-[3px] rounded-full opacity-85"
                      style={{ backgroundColor: '#a78bfa', boxShadow: '0 0 3px #a78bfa' }}
                    />
                    <span
                      className="w-[3px] h-[3px] rounded-full opacity-85"
                      style={{ backgroundColor: '#fbbf24', boxShadow: '0 0 3px #fbbf24' }}
                    />
                  </div>
                </div>
              </div>

              <div className="text-[10.5px] font-semibold text-white/55">
                ↑ {t('guide_view.diagram_dots_callout')}
              </div>
            </div>

            {/* 3 Anatomy Cards */}
            <div className={`grid gap-2 ${compact ? 'grid-cols-1' : 'grid-cols-3'}`}>
              <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-0.5">
                <div className="text-[12px] font-bold text-white">
                  {t('guide_view.left_ring_title')}
                </div>
                <p className="text-[11px] text-white/60 leading-snug">
                  {t('guide_view.left_ring_desc')}
                </p>
              </div>
              <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-0.5">
                <div className="text-[12px] font-bold text-white">
                  {t('guide_view.right_ring_title')}
                </div>
                <p className="text-[11px] text-white/60 leading-snug">
                  {t('guide_view.right_ring_desc')}
                </p>
              </div>
              <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-1">
                <div className="text-[12px] font-bold text-white">
                  {t('guide_view.multi_dots_title')}
                </div>
                <div className="flex items-center gap-1.5 text-[10.5px] text-white/75 leading-snug">
                  <span
                    className="w-[12px] h-[4px] rounded-full shrink-0"
                    style={{ backgroundColor: '#34d399', boxShadow: '0 0 6px #34d399' }}
                  />
                  <span>{t('guide_view.multi_dots_dominant_label')}</span>
                </div>
                <div className="flex items-center gap-1.5 text-[10.5px] text-white/65 leading-snug">
                  <span className="inline-flex items-center gap-1 shrink-0">
                    <span
                      className="w-[4.5px] h-[4.5px] rounded-full"
                      style={{ backgroundColor: '#a78bfa', boxShadow: '0 0 4px #a78bfa' }}
                    />
                    <span
                      className="w-[4.5px] h-[4.5px] rounded-full"
                      style={{ backgroundColor: '#fbbf24', boxShadow: '0 0 4px #fbbf24' }}
                    />
                  </span>
                  <span>{t('guide_view.multi_dots_other_label')}</span>
                </div>
              </div>
            </div>

            {/* Ring Health Color Thresholds Strip */}
            <div className="flex items-center justify-between gap-2 flex-wrap pt-1 border-t border-white/10">
              <span className="text-[11.5px] font-semibold text-white/65">
                {t('guide_view.ring_thresholds_label')}
              </span>
              <div className="flex items-center gap-3 flex-wrap text-[11.5px] font-semibold">
                <span className="inline-flex items-center gap-1.5 text-emerald-300">
                  <MiniRingSwatch percent={76} color="#34D399" />
                  <span>{t('guide_view.threshold_healthy')}</span>
                </span>
                <span className="inline-flex items-center gap-1.5 text-amber-300">
                  <MiniRingSwatch percent={28} color="#FBBF24" />
                  <span>{t('guide_view.threshold_caution')}</span>
                </span>
                <span className="inline-flex items-center gap-1.5 text-rose-300">
                  <MiniRingSwatch percent={10} color="#FB7185" />
                  <span>{t('guide_view.threshold_low')}</span>
                </span>
              </div>
            </div>
          </div>
        </section>

        {/* 2. All Right-Ear Status Icons Legend (All 9 states, live components) */}
        <section data-guide-section="icons" className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="flex flex-col">
              <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/50">
                {t('guide_view.section_icons')}
              </h3>
              <span className="text-[11px] text-white/50">
                {t('guide_view.icons_style_hint', {
                  style: t(`settings_view.right_ear_style_${activeIconStyle}`),
                })}
              </span>
            </div>

            {/* Live Style Switcher right in the Legend */}
            <div
              role="group"
              aria-label={t('settings_view.right_ear_style_label')}
              className="inline-flex items-center gap-1 p-0.5 rounded-full bg-white/[0.08] border border-white/10"
            >
              {(['minimal', 'solid'] as RightEarIconStyle[]).map((styleOption) => {
                const active = activeIconStyle === styleOption;
                return (
                  <button
                    key={styleOption}
                    type="button"
                    data-guide-style-toggle={styleOption}
                    aria-pressed={active}
                    onClick={() => void updateSettings({ right_ear_icon_style: styleOption })}
                    className={`px-2.5 py-0.5 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                      active
                        ? 'bg-[var(--toprail-accent)] text-slate-950'
                        : 'text-white/70 hover:text-white'
                    }`}
                  >
                    {t(`settings_view.right_ear_style_${styleOption}`)}
                  </button>
                );
              })}
            </div>
          </div>

          <div className={`grid gap-2 ${compact ? 'grid-cols-2' : 'grid-cols-3'}`}>
            {LEGEND_STATES.map(({ kind, descKey, sampleQuota }) => (
              <div
                key={kind}
                data-guide-icon-item={kind}
                className="rounded-xl toprail-tile px-3 py-2 flex items-center gap-2.5"
              >
                <RightEarStatusIndicator
                  kind={kind}
                  style={activeIconStyle}
                  quota={sampleQuota}
                  size={28}
                />
                <div className="min-w-0 flex-1">
                  <div className="text-[12px] font-bold text-white truncate">
                    {t(`states.${kind}`)}
                  </div>
                  <p className="text-[10.5px] text-white/60 leading-snug line-clamp-2">
                    {t(descKey)}
                  </p>
                </div>
              </div>
            ))}
          </div>
        </section>

        {/* 2b. Status Dots, Corner Badges & Context Colors Legend */}
        <section data-guide-section="dots" className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/50">
              {t('guide_view.section_dots')}
            </h3>
            <span className="text-[11px] text-white/50">
              {t('guide_view.dots_desc')}
            </span>
          </div>

          <div className="rounded-2xl toprail-tile p-3 flex flex-col gap-2.5">
            {/* Color Status Dots Row */}
            <div className="flex flex-wrap items-center gap-2">
              {(
                [
                  'running_tool',
                  'thinking',
                  'compacting',
                  'waiting_approval',
                  'waiting_answer',
                  'waiting_user',
                  'error',
                  'idle',
                ] as RightEarSemanticKind[]
              ).map((kind) => {
                const color = getSemanticKindColor(kind);
                return (
                  <span
                    key={kind}
                    data-guide-dot-item={kind}
                    className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full bg-white/[0.06] border border-white/10 text-[11.5px] font-semibold text-white/85"
                  >
                    <span
                      className="w-2 h-2 rounded-full shrink-0"
                      style={{
                        backgroundColor: color,
                        boxShadow: kind === 'idle' ? undefined : `0 0 6px ${color}`,
                      }}
                    />
                    <span>{t(`states.${kind}`)}</span>
                  </span>
                );
              })}
            </div>

            {/* Corner Dots & Context Usage Color Explanations */}
            <div className={`grid gap-2 pt-1.5 border-t border-white/10 ${compact ? 'grid-cols-1' : 'grid-cols-3'}`}>
              <div className="rounded-xl toprail-tile px-3 py-2 flex items-start gap-2.5">
                <div className="relative w-7 h-6 rounded-md bg-white/10 border border-white/15 flex items-center justify-center shrink-0 mt-0.5">
                  <AgentBrandIcon agentId="claude_code" size={14} />
                  <span
                    className="absolute top-0.5 end-0.5 w-1.5 h-1.5 rounded-full"
                    style={{ backgroundColor: '#34d399', boxShadow: '0 0 5px #34d399' }}
                  />
                </div>
                <div className="min-w-0">
                  <div className="text-[12px] font-bold text-white leading-tight">
                    {t('guide_view.corner_dot_fleet_title')}
                  </div>
                  <p className="text-[10.5px] text-white/60 leading-snug mt-0.5">
                    {t('guide_view.corner_dot_fleet_desc')}
                  </p>
                </div>
              </div>

              <div className="rounded-xl toprail-tile px-3 py-2 flex items-start gap-2.5">
                <div className="relative w-7 h-6 rounded-md bg-white/10 border border-white/15 flex items-center justify-center shrink-0 mt-0.5">
                  <AgentBrandIcon agentId="workbuddy" size={14} />
                  <span
                    className="absolute top-0.5 end-0.5 w-1.5 h-1.5 rounded-full"
                    style={{ backgroundColor: '#10b981' }}
                  />
                </div>
                <div className="min-w-0">
                  <div className="text-[12px] font-bold text-white leading-tight">
                    {t('guide_view.corner_dot_quota_title')}
                  </div>
                  <p className="text-[10.5px] text-white/60 leading-snug mt-0.5">
                    {t('guide_view.corner_dot_quota_desc')}
                  </p>
                </div>
              </div>

              <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-1">
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[12px] font-bold text-white leading-tight">
                    {t('guide_view.context_bar_title')}
                  </span>
                  <span className="inline-flex items-center gap-1 text-[10.5px] font-mono font-bold">
                    <span className="text-white/80">35%</span>
                    <span className="text-amber-300">72%</span>
                    <span className="text-rose-400">91%</span>
                  </span>
                </div>
                <p className="text-[10.5px] text-white/60 leading-snug">
                  {t('guide_view.context_bar_desc')}
                </p>
              </div>
            </div>
          </div>
        </section>

        {/* 3. Gestures & Capsule Controls */}
        <section data-guide-section="gestures" className="flex flex-col gap-2">
          <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/50">
            {t('guide_view.section_gestures')}
          </h3>
          <div className="grid grid-cols-2 gap-2">
            {gestures.map(({ Icon, accent, title, desc }) => (
              <div
                key={title}
                className="rounded-xl toprail-tile px-3 py-2.5 flex items-start gap-2.5"
              >
                <div className={`w-7 h-7 rounded-lg bg-white/[0.08] flex items-center justify-center shrink-0 ${accent}`}>
                  <Icon className="w-3.5 h-3.5" />
                </div>
                <div className="min-w-0 flex-1">
                  <div className="text-[12.5px] font-bold text-white leading-tight">
                    {title}
                  </div>
                  <p className="text-[11px] text-white/60 leading-snug mt-0.5">
                    {desc}
                  </p>
                </div>
              </div>
            ))}
          </div>
        </section>

        {/* 4. Shortcuts & Approval Safety */}
        <section data-guide-section="shortcuts" className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/50 flex items-center gap-1.5">
              <Keyboard className="w-3.5 h-3.5" />
              <span>{t('guide_view.section_shortcuts')}</span>
            </h3>
            {!settings.global_shortcuts_enabled && (
              <span className="px-2 py-0.5 rounded-full bg-white/10 text-[10.5px] font-semibold text-white/60">
                {t('guide_view.shortcuts_disabled_badge')}
              </span>
            )}
          </div>

          <div className="rounded-2xl toprail-tile p-3 flex flex-col gap-2.5">
            {/* Global Hotkeys */}
            <div className="grid grid-cols-2 gap-2">
              {shortcuts.map(({ label, keys }) => (
                <div
                  key={label}
                  className="rounded-xl toprail-tile px-2.5 py-1.5 flex items-center justify-between gap-2"
                >
                  <span className="text-[11.5px] font-medium text-white/75 truncate">
                    {label}
                  </span>
                  <kbd className="px-2 py-0.5 rounded-md bg-white/12 border border-white/15 font-mono text-[11px] font-bold text-white shrink-0">
                    {keys}
                  </kbd>
                </div>
              ))}
            </div>

            {/* Approval Shortcuts + High-Risk Guard */}
            <div className="grid grid-cols-2 gap-2 pt-1.5 border-t border-white/10">
              <div className="rounded-xl toprail-tile px-2.5 py-1.5 flex items-center justify-between gap-2">
                <span className="text-[11.5px] font-semibold text-emerald-300 truncate">
                  {t('guide_view.approval_allow_label')}
                </span>
                <kbd className="px-2 py-0.5 rounded-md bg-emerald-400/15 border border-emerald-400/30 font-mono text-[11px] font-bold text-emerald-200 shrink-0">
                  {modKey}+Enter
                </kbd>
              </div>
              <div className="rounded-xl toprail-tile px-2.5 py-1.5 flex items-center justify-between gap-2">
                <span className="text-[11.5px] font-semibold text-rose-300 truncate">
                  {t('guide_view.approval_deny_label')}
                </span>
                <kbd className="px-2 py-0.5 rounded-md bg-rose-400/15 border border-rose-400/30 font-mono text-[11px] font-bold text-rose-200 shrink-0">
                  {modKey}+⌫
                </kbd>
              </div>
            </div>

            <div className="rounded-xl bg-amber-400/10 border border-amber-400/25 px-3 py-2 flex items-start gap-2">
              <ShieldAlert className="w-4 h-4 text-amber-300 shrink-0 mt-0.5" />
              <div className="min-w-0">
                <div className="text-[12px] font-bold text-amber-200">
                  {t('guide_view.approval_safety_title')}
                </div>
                <p className="text-[11px] text-white/70 leading-snug mt-0.5">
                  {t('guide_view.approval_safety_desc')}
                </p>
              </div>
            </div>
          </div>
        </section>

        {/* 5. 8 Supported AI Coding Agents */}
        <section data-guide-section="agents" className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2 flex-wrap">
            <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/50">
              {t('guide_view.section_agents')}
            </h3>
            <span className="text-[11px] text-white/50">
              {t('guide_view.agents_desc')}
            </span>
          </div>

          <div className={`grid gap-2 ${compact ? 'grid-cols-2 sm:grid-cols-4' : 'grid-cols-4'}`}>
            {SUPPORTED_AGENTS.map((agentId) => {
              const info = agentMap.get(agentId);
              const connected = Boolean(info?.integration_installed);
              const detected = Boolean(info?.installed);
              return (
                <div
                  key={agentId}
                  data-guide-agent={agentId}
                  className="rounded-xl toprail-tile px-2.5 py-2 flex items-center gap-2 min-w-0"
                >
                  <AgentBrandIcon agentId={agentId} size={18} />
                  <div className="min-w-0 flex-1">
                    <div className="text-[12px] font-semibold text-white truncate">
                      {t(`agents.${agentId}`)}
                    </div>
                    <div
                      className={`text-[10px] font-semibold truncate ${
                        connected
                          ? 'text-emerald-300'
                          : detected
                            ? 'text-sky-300'
                            : 'text-white/45'
                      }`}
                    >
                      {connected
                        ? t('guide_view.agent_connected')
                        : detected
                          ? t('guide_view.agent_detected')
                          : t('guide_view.agent_ready')}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      </div>
    </div>
  );
}
