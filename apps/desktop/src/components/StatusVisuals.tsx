import {
  AlertTriangle,
  Check,
  HelpCircle,
  Loader2,
  MessageSquare,
  ShieldAlert,
  Sparkles,
  WifiOff,
  Wrench,
} from 'lucide-react';
import { motion } from 'motion/react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon } from '@/components/AgentIcons';
import { formatClockSecs, formatCompactNumber } from '@/lib/format';
import type {
  AgentId,
  AgentSession,
  AgentUsageSnapshot,
  CollapsedQuotaRingMode,
  PromptCacheWindow,
  QuotaWindow,
  RightEarIconStyle,
  SessionState,
} from '@/types/protocol';

export type RightEarSemanticKind =
  | 'thinking'
  | 'running_tool'
  | 'compacting'
  | 'waiting_approval'
  | 'waiting_answer'
  | 'completed'
  | 'waiting_user'
  | 'error'
  | 'idle'
  | 'disconnected';

/**
 * Mirrors `toprail_core::state_machine::is_session_compacting`:
 * adapters represent context compaction via active tool names `compact`, `compacting`, or `pre_compress`.
 */
export function isSessionCompacting(session: AgentSession | null): boolean {
  if (!session) return false;
  if (session.state.kind !== 'thinking' && session.state.kind !== 'running_tool') {
    return false;
  }
  const name = session.active_tool?.name.toLowerCase();
  return name === 'compact' || name === 'compacting' || name === 'pre_compress';
}

export function resolveRightEarKind(
  session: AgentSession | null,
  options?: {
    completionFlash?: boolean;
    hasPendingApproval?: boolean;
    hasPendingQuestion?: boolean;
  },
): RightEarSemanticKind {
  if (options?.completionFlash) return 'completed';
  if (options?.hasPendingApproval) return 'waiting_approval';
  if (options?.hasPendingQuestion) return 'waiting_answer';
  if (!session) return 'idle';
  if (isSessionCompacting(session)) return 'compacting';
  return session.state.kind;
}

export function getSemanticKindColor(kind: RightEarSemanticKind): string {
  switch (kind) {
    case 'running_tool':
      return 'var(--toprail-state-running, #34d399)';
    case 'thinking':
      return 'var(--toprail-state-thinking, #a78bfa)';
    case 'compacting':
      return 'var(--toprail-state-compacting, #22d3ee)';
    case 'waiting_approval':
      return 'var(--toprail-state-approval, #fb923c)';
    case 'waiting_answer':
      return 'var(--toprail-state-question, #f472b6)';
    case 'waiting_user':
      return 'var(--toprail-state-waiting, #fbbf24)';
    case 'completed':
      return 'var(--toprail-state-running, #34d399)';
    case 'error':
      return 'var(--toprail-state-error, #f87171)';
    case 'disconnected':
      return 'var(--toprail-state-disconnected, #64748b)';
    case 'idle':
    default:
      return 'var(--toprail-state-idle, #94a3b8)';
  }
}

export function getSessionStateColor(state: SessionState | null): string {
  if (!state) return 'var(--toprail-state-idle, #94a3b8)';
  return getSemanticKindColor(state.kind);
}

const EAR_RING_VIEWBOX = 26;
const EAR_RING_CENTER = 13;
const EAR_RING_RADIUS = 11.4;
const EAR_RING_STROKE = 2.1;
const EAR_RING_CIRCUMFERENCE = 2 * Math.PI * EAR_RING_RADIUS;

/**
 * Crisp 16×16 vector glyphs for Right-Ear Status Icons.
 * - `thinking`: sleek dual-arc orbital spinner around a soft center nucleus (NO 4-point sparkle)
 * - `idle`: mathematically centered crescent moon (`X=[2.91, 13.09] mid=8.00`, `Y=[2.71, 13.29] mid=8.00`)
 * - All other icons centered optically at `(8, 8)`.
 */
function RightEarGlyphSvg({
  kind,
  size,
  onSolid = false,
}: {
  kind: RightEarSemanticKind;
  size: number;
  onSolid?: boolean;
}) {
  const strokeWeight = onSolid ? 2.05 : 2.15;

  switch (kind) {
    case 'thinking': {
      const dotR = onSolid ? 1.6 : 1.75;
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          className="shrink-0 overflow-visible"
        >
          <circle
            cx="3.1"
            cy="8"
            r={dotR}
            fill="currentColor"
            className="toprail-ear-dot toprail-ear-dot-1"
          />
          <circle
            cx="8"
            cy="8"
            r={dotR}
            fill="currentColor"
            className="toprail-ear-dot toprail-ear-dot-2"
          />
          <circle
            cx="12.9"
            cy="8"
            r={dotR}
            fill="currentColor"
            className="toprail-ear-dot toprail-ear-dot-3"
          />
        </svg>
      );
    }

    case 'running_tool':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          className="shrink-0"
        >
          <path
            d="M 2.8 4.4 L 6.8 8 L 2.8 11.6"
            stroke="currentColor"
            strokeWidth={strokeWeight}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M 8.4 11.4 H 13.2"
            stroke="currentColor"
            strokeWidth={strokeWeight}
            strokeLinecap="round"
            className="toprail-ear-cursor-blink"
          />
        </svg>
      );

    case 'compacting':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          className="shrink-0"
        >
          <path
            d="M 2.4 4.2 L 6.2 8 L 2.4 11.8"
            stroke="currentColor"
            strokeWidth={onSolid ? 1.95 : 2.05}
            strokeLinecap="round"
            strokeLinejoin="round"
            className="toprail-ear-chevron-left"
          />
          <path
            d="M 13.6 4.2 L 9.8 8 L 13.6 11.8"
            stroke="currentColor"
            strokeWidth={onSolid ? 1.95 : 2.05}
            strokeLinecap="round"
            strokeLinejoin="round"
            className="toprail-ear-chevron-right"
          />
        </svg>
      );

    case 'waiting_approval':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          className="shrink-0"
        >
          <path
            d="M 8 2.1 L 13.1 4.1 V 7.8 C 13.1 10.9 10.9 13.1 8 14.1 C 5.1 13.1 2.9 10.9 2.9 7.8 V 4.1 L 8 2.1 Z"
            stroke="currentColor"
            strokeWidth={onSolid ? 1.65 : 1.7}
            strokeLinejoin="round"
          />
          <path
            d="M 8 5.4 V 8.5"
            stroke="currentColor"
            strokeWidth="1.85"
            strokeLinecap="round"
          />
          <circle cx="8" cy="10.95" r="1.05" fill="currentColor" />
        </svg>
      );

    case 'waiting_answer':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          className="shrink-0 toprail-ear-question-bounce"
        >
          <path
            d="M 5.4 5.9 C 5.4 4.15 6.6 3.0 8.15 3.0 C 9.75 3.0 10.8 4.0 10.8 5.4 C 10.8 6.55 10.05 7.2 9.0 7.75 C 8.3 8.12 8.0 8.55 8.0 9.4"
            stroke="currentColor"
            strokeWidth={strokeWeight}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <circle cx="8" cy="12.5" r="1.2" fill="currentColor" />
        </svg>
      );

    case 'waiting_user':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          className="shrink-0"
        >
          <path
            d="M 3.2 4.1 C 3.2 3.3 3.9 2.7 4.7 2.7 H 11.3 C 12.1 2.7 12.8 3.3 12.8 4.1 V 9.3 C 12.8 10.1 12.1 10.7 11.3 10.7 H 6.6 L 3.8 13.1 V 10.7 H 4.7 C 3.9 10.7 3.2 10.1 3.2 9.3 V 4.1 Z"
            stroke="currentColor"
            strokeWidth={onSolid ? 1.65 : 1.7}
            strokeLinejoin="round"
          />
          <circle cx="6.35" cy="6.7" r="1.05" fill="currentColor" />
          <circle cx="9.65" cy="6.7" r="1.05" fill="currentColor" />
        </svg>
      );

    case 'completed':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          className="shrink-0"
        >
          <path
            d="M 3.7 8.4 L 6.7 11.3 L 12.4 4.9"
            stroke="#FFFFFF"
            strokeWidth="2.5"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );

    case 'error':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          className="shrink-0"
        >
          <path
            d="M 4.1 4.1 L 11.9 11.9 M 11.9 4.1 L 4.1 11.9"
            stroke="currentColor"
            strokeWidth="2.3"
            strokeLinecap="round"
          />
        </svg>
      );

    case 'disconnected':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          className="shrink-0"
        >
          <circle
            cx="8"
            cy="8"
            r="4.2"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeOpacity="0.72"
          />
          <path
            d="M 4.8 11.2 L 11.2 4.8"
            stroke="currentColor"
            strokeWidth="1.65"
            strokeLinecap="round"
            strokeOpacity="0.72"
          />
        </svg>
      );

    case 'idle':
    default:
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 16 16"
          fill="none"
          aria-hidden="true"
          className="shrink-0"
        >
          {/* Mathematically centered crescent moon: bbox X=[2.91,13.09] mid=8.00, Y=[2.71,13.29] mid=8.00 */}
          <path
            d="M 13.09 10.04 A 5.3 5.3 0 1 1 7.77 2.71 A 4.55 4.55 0 0 0 13.09 10.04 Z"
            fill="currentColor"
          />
        </svg>
      );
  }
}

function getMinimalIconClass(kind: RightEarSemanticKind): string {
  switch (kind) {
    case 'thinking':
      return 'text-violet-400';
    case 'running_tool':
      return 'text-emerald-400';
    case 'compacting':
      return 'text-cyan-400';
    case 'waiting_approval':
      return 'text-orange-400 toprail-ear-alert-text-pulse';
    case 'waiting_answer':
      return 'text-pink-400';
    case 'waiting_user':
      return 'text-amber-400';
    case 'error':
      return 'text-rose-400';
    case 'disconnected':
      return 'text-slate-500';
    case 'idle':
    default:
      return 'text-slate-400';
  }
}

function getSolidDiscClass(kind: RightEarSemanticKind): string {
  switch (kind) {
    case 'thinking':
      return 'bg-violet-500 text-white shadow-[0_0_8px_rgba(139,92,246,0.45)]';
    case 'running_tool':
      return 'bg-emerald-500 text-white shadow-[0_0_8px_rgba(16,185,129,0.42)]';
    case 'compacting':
      return 'bg-cyan-500 text-white shadow-[0_0_8px_rgba(6,182,212,0.42)]';
    case 'waiting_approval':
      return 'bg-orange-500 text-white toprail-ear-alert-pulse';
    case 'waiting_answer':
      return 'bg-pink-500 text-white shadow-[0_0_8px_rgba(236,72,153,0.45)]';
    case 'waiting_user':
      return 'bg-amber-500 text-white shadow-[0_0_8px_rgba(245,158,11,0.42)]';
    case 'completed':
      return 'bg-emerald-500 text-white shadow-[0_0_10px_rgba(16,185,129,0.62)] toprail-ear-check-pop';
    case 'error':
      return 'bg-rose-500 text-white toprail-ear-error-halo';
    case 'disconnected':
      return 'bg-white/[0.08] text-slate-400';
    case 'idle':
    default:
      return 'bg-white/[0.11] text-slate-300';
  }
}

/**
 * Right-Ear Symmetrical Quota Ring + Semantic Status Icon (`26×26px` default):
 * - Mirror-symmetrical with `LeftEarAgentQuotaBadge` (`viewBox="0 0 26 26"`, `r=11.4`, `strokeWidth=2.1`)
 * - Renders secondary/7d quota ring ONLY when `quota !== null` (zero empty track when single-window or disabled)
 * - `'minimal'` (default, Scheme C): zero inner circular backdrop, bold `14px` vector symbol —
 *   EXCEPT `completed`, which ALWAYS uses a solid emerald disc + bold white `✓`
 * - `'solid'` (Scheme B): vibrant solid colored circular disc + crisp bold `#FFFFFF` symbol
 */
export function RightEarStatusIndicator({
  kind,
  style = 'minimal',
  quota = null,
  tooltip,
  size = 26,
}: {
  kind: RightEarSemanticKind;
  style?: RightEarIconStyle;
  quota?: BottleneckQuota | null;
  tooltip?: string;
  size?: number;
}) {
  const clamped = quota ? Math.max(0, Math.min(100, quota.remainingPercent)) : null;
  const dashOffset =
    clamped !== null ? EAR_RING_CIRCUMFERENCE * (1 - clamped / 100) : EAR_RING_CIRCUMFERENCE;
  const health = clamped !== null ? getQuotaHealthTier(clamped) : null;

  const isCompleted = kind === 'completed';
  const useSolidDisc = style === 'solid' || isCompleted;
  const isNeutralSolid = useSolidDisc && (kind === 'idle' || kind === 'disconnected');
  const discSize = Math.round(size * 0.7);
  const glyphSize = useSolidDisc ? Math.max(10, Math.round(size * 0.46)) : Math.max(12, Math.round(size * 0.54));

  return (
    <span
      title={tooltip}
      data-right-ear-state={kind}
      data-right-ear-style={style}
      data-right-ear-quota-badge="true"
      data-right-ear-quota-tier={health ? health.tier : 'none'}
      data-right-ear-quota-remaining={clamped !== null ? String(Math.round(clamped)) : ''}
      style={{ width: size, height: size }}
      className="relative inline-flex items-center justify-center shrink-0"
    >
      {health && clamped !== null && (
        <svg
          width={size}
          height={size}
          viewBox={`0 0 ${EAR_RING_VIEWBOX} ${EAR_RING_VIEWBOX}`}
          aria-hidden="true"
          className={`absolute inset-0 -rotate-90 pointer-events-none ${
            health.critical ? 'toprail-quota-critical-pulse' : ''
          }`}
        >
          <circle
            cx={EAR_RING_CENTER}
            cy={EAR_RING_CENTER}
            r={EAR_RING_RADIUS}
            fill="none"
            stroke="rgba(255,255,255,0.14)"
            strokeWidth={EAR_RING_STROKE}
          />
          {clamped > 0 && (
            <circle
              data-right-ear-quota-arc="true"
              cx={EAR_RING_CENTER}
              cy={EAR_RING_CENTER}
              r={EAR_RING_RADIUS}
              fill="none"
              stroke={health.color}
              strokeWidth={EAR_RING_STROKE}
              strokeLinecap="round"
              strokeDasharray={EAR_RING_CIRCUMFERENCE}
              strokeDashoffset={dashOffset}
              className="transition-[stroke-dashoffset,stroke] duration-500 ease-out"
            />
          )}
        </svg>
      )}

      {useSolidDisc ? (
        <span
          data-right-ear-disc={isNeutralSolid ? 'neutral' : 'solid'}
          style={{ width: discSize, height: discSize }}
          className={`relative inline-flex items-center justify-center rounded-full shrink-0 ${getSolidDiscClass(kind)}`}
        >
          <RightEarGlyphSvg kind={kind} size={glyphSize} onSolid />
        </span>
      ) : (
        <span
          data-right-ear-glyph="minimal"
          className={`relative inline-flex items-center justify-center shrink-0 ${getMinimalIconClass(kind)}`}
        >
          <RightEarGlyphSvg kind={kind} size={glyphSize} />
        </span>
      )}
    </span>
  );
}

export function StatusOrb({
  state,
  compact = false,
  completionCheck = false,
}: {
  state: SessionState | null;
  compact?: boolean;
  completionCheck?: boolean;
}) {
  const sizeClass = compact ? 'w-[22px] h-[22px]' : 'w-9 h-9';
  const iconSize = compact ? 'w-3 h-3' : 'w-4 h-4';

  if (completionCheck) {
    return (
      <motion.div
        initial={{ scale: 0.55, opacity: 0.4 }}
        animate={{ scale: 1, opacity: 1 }}
        transition={{ type: 'spring', stiffness: 460, damping: 20 }}
        className={`${sizeClass} rounded-full bg-emerald-400 text-slate-950 flex items-center justify-center ring-1 ring-white/25 shrink-0`}
      >
        <Check className={`${iconSize} stroke-[3]`} />
      </motion.div>
    );
  }

  const kind = state?.kind ?? 'idle';
  const color = getSessionStateColor(state);
  const isIdle = kind === 'idle' || kind === 'disconnected';

  const renderIcon = () => {
    switch (kind) {
      case 'thinking':
        return <Loader2 className={`${iconSize} animate-spin`} />;
      case 'running_tool':
        return <Wrench className={iconSize} />;
      case 'waiting_approval':
        return <ShieldAlert className={iconSize} />;
      case 'waiting_answer':
        return <HelpCircle className={iconSize} />;
      case 'waiting_user':
        return <MessageSquare className={iconSize} />;
      case 'completed':
        return <Check className={`${iconSize} stroke-[2.8]`} />;
      case 'error':
        return <AlertTriangle className={iconSize} />;
      case 'disconnected':
        return <WifiOff className={iconSize} />;
      case 'idle':
      default:
        return <Sparkles className={iconSize} />;
    }
  };

  return (
    <div
      className={`${sizeClass} rounded-full flex items-center justify-center ring-1 ring-white/20 shrink-0 transition-colors duration-200`}
      style={{
        backgroundColor: isIdle ? 'var(--toprail-orb-idle-bg, rgba(148, 163, 184, 0.24))' : color,
        color: isIdle ? 'var(--toprail-orb-idle-fg, rgba(255, 255, 255, 0.84))' : 'var(--toprail-orb-active-fg, rgba(9, 11, 16, 0.9))',
      }}
    >
      {renderIcon()}
    </div>
  );
}

export function QuotaRing({
  label,
  remainingPercent,
  sublabel,
  tint,
  tooltip,
  size = 58,
}: {
  label: string;
  remainingPercent: number | null;
  sublabel: string;
  tint: string;
  tooltip: string;
  size?: number;
}) {
  const strokeWidth = 4.5;
  const radius = (size - strokeWidth) / 2;
  const circumference = 2 * Math.PI * radius;
  const clamped = remainingPercent === null ? 0 : Math.max(0, Math.min(100, remainingPercent));
  const dashOffset = circumference * (1 - clamped / 100);

  const ringColor =
    remainingPercent === null
      ? 'var(--toprail-ring-empty, rgba(255,255,255,0.16))'
      : clamped <= 10
        ? 'var(--toprail-tone-danger, #f87171)'
        : clamped <= 30
          ? 'var(--toprail-tone-warn, #fbbf24)'
          : tint;

  return (
    <div
      title={tooltip}
      data-quota-ring="true"
      className="flex flex-col items-center gap-[1px] flex-1 min-w-0"
    >
      <div
        data-quota-ring-circle="true"
        className="relative flex items-center justify-center shrink-0"
        style={{ width: size, height: size }}
      >
        <svg width={size} height={size} className="-rotate-90">
          <circle
            cx={size / 2}
            cy={size / 2}
            r={radius}
            fill="none"
            stroke="rgba(255,255,255,0.10)"
            strokeWidth={strokeWidth}
          />
          <circle
            cx={size / 2}
            cy={size / 2}
            r={radius}
            fill="none"
            stroke={ringColor}
            strokeWidth={strokeWidth}
            strokeLinecap="round"
            strokeDasharray={circumference}
            strokeDashoffset={dashOffset}
            className="transition-[stroke-dashoffset,stroke] duration-500 ease-out"
          />
        </svg>
        <span
          data-quota-ring-text="true"
          className="absolute text-[14px] font-bold tabular-nums tracking-tight text-white leading-none"
        >
          {remainingPercent === null ? '—' : `${Math.round(clamped)}%`}
        </span>
      </div>
      <span className="text-[11px] font-semibold text-white/88 whitespace-nowrap leading-[1.15]">
        {label}
      </span>
      <span
        data-quota-ring-sublabel="true"
        className="text-[9.5px] font-medium text-white/55 tabular-nums whitespace-nowrap leading-[1.15]"
      >
        {sublabel}
      </span>
    </div>
  );
}

export function PromptCacheBar({
  cache,
  nowMs,
  locale,
}: {
  cache: PromptCacheWindow;
  nowMs: number;
  locale: string;
}) {
  const { t } = useTranslation();
  const expiresMs = Date.parse(cache.expires_at);
  const ttlSecs = Math.max(1, cache.ttl_secs);
  const remainingSecs = Number.isNaN(expiresMs)
    ? 0
    : Math.max(0, Math.floor((expiresMs - nowMs) / 1000));
  const ratio = Math.max(0, Math.min(1, remainingSecs / ttlSecs));

  // Green (>50%), Amber (20-50%), Red (<20%)
  const barColor =
    ratio > 0.5
      ? 'var(--toprail-tone-ok, #34d399)'
      : ratio > 0.2
        ? 'var(--toprail-tone-warn, #fbbf24)'
        : 'var(--toprail-tone-danger, #f87171)';
  const statusLabel =
    remainingSecs === 0
      ? t('agent_status.cache_cold')
      : ratio <= 0.2
        ? t('agent_status.cache_expiring')
        : t('agent_status.cache_warm');

  const remainingFormatted = formatClockSecs(remainingSecs);
  const tooltip = cache.cached_tokens
    ? t('agent_status.cache_tokens_tooltip', {
        tokens: formatCompactNumber(cache.cached_tokens, locale),
        remaining: remainingFormatted,
      })
    : t('agent_status.cache_ttl_label', { remaining: remainingFormatted });

  return (
    <div className="flex flex-col gap-1 w-full" title={tooltip}>
      <div className="flex items-center justify-between text-[10.5px] font-medium">
        <span className="text-white/55 truncate">{statusLabel}</span>
        <span className="tabular-nums font-semibold" style={{ color: barColor }}>
          {remainingFormatted}
        </span>
      </div>
      <div className="h-1 w-full rounded-full bg-white/10 overflow-hidden">
        <div
          className="h-full rounded-full transition-[width,background-color] duration-700 ease-linear"
          style={{ width: `${Math.round(ratio * 100)}%`, backgroundColor: barColor }}
        />
      </div>
    </div>
  );
}

export function getContextPercentColor(percent: number): string {
  if (percent > 85) return 'var(--toprail-tone-danger, #f87171)';
  if (percent > 60) return 'var(--toprail-tone-warn, #fbbf24)';
  return 'var(--toprail-ctx-normal, rgba(255, 255, 255, 0.78))';
}

export interface BottleneckQuota {
  remainingPercent: number;
  usedPercent: number;
  windowLabel: string;
  windowId: string;
}

export function formatModelPoolShortLabel(poolKey: string): string {
  const key = poolKey.toLowerCase();
  switch (key) {
    case 'cursor_models':
      return 'Auto';
    case 'api_models':
      return 'API';
    case 'on_demand':
      return 'On-Demand';
    case 'extra_credits':
      return 'Extra';
    case 'free_trial':
      return 'Trial';
    case 'bonus_credits':
      return 'Bonus';
    default: {
      if (key.includes('5h') || key.includes('five_hour')) return '5h';
      if (key.includes('7d') || key.includes('seven_day')) return '7d';
      const cleaned = poolKey.replace(/[_-]+/g, ' ').trim();
      if (!cleaned) return poolKey;
      return cleaned.replace(/\b[a-z]/g, (ch) => ch.toUpperCase());
    }
  }
}

function formatQuotaWindowShortLabel(w: QuotaWindow): string {
  switch (w.kind.kind) {
    case 'rolling_hours':
      return `${w.kind.hours}h`;
    case 'rolling_days':
      return `${w.kind.days}d`;
    case 'daily':
      return '24h';
    case 'monthly':
      return '30d';
    case 'model_pool':
      return formatModelPoolShortLabel(w.kind.pool_key);
    case 'custom': {
      const secs = w.kind.duration_secs;
      if (secs >= 86_400 && secs % 86_400 === 0) return `${secs / 86_400}d`;
      if (secs >= 3_600 && secs % 3_600 === 0) return `${secs / 3_600}h`;
      return w.id;
    }
  }
}

function isFiveHourQuotaWindow(w: QuotaWindow): boolean {
  if (w.kind.kind === 'rolling_hours') return true;
  const id = w.id.toLowerCase();
  const pool = w.kind.kind === 'model_pool' ? w.kind.pool_key.toLowerCase() : '';
  return (
    id.includes('5h') ||
    id.includes('five_hour') ||
    pool.includes('5h') ||
    pool.includes('five_hour')
  );
}

function isSevenDayQuotaWindow(w: QuotaWindow): boolean {
  if (w.kind.kind === 'rolling_days') return true;
  const id = w.id.toLowerCase();
  const pool = w.kind.kind === 'model_pool' ? w.kind.pool_key.toLowerCase() : '';
  return (
    id.includes('7d') ||
    id.includes('seven_day') ||
    id.includes('weekly') ||
    pool.includes('7d') ||
    pool.includes('seven_day') ||
    pool.includes('weekly')
  );
}

function isPrimaryNonFiveHourWindow(w: QuotaWindow): boolean {
  if (w.kind.kind === 'monthly' || w.kind.kind === 'daily') return true;
  const id = w.id.toLowerCase();
  const pool = w.kind.kind === 'model_pool' ? w.kind.pool_key.toLowerCase() : '';
  return (
    id === 'monthly_credits' ||
    id === 'monthly' ||
    id === 'cursor_models' ||
    pool === 'cursor_models'
  );
}

function isSecondaryPoolWindow(w: QuotaWindow): boolean {
  const id = w.id.toLowerCase();
  const pool = w.kind.kind === 'model_pool' ? w.kind.pool_key.toLowerCase() : '';
  const targets = ['extra_credits', 'bonus_credits', 'free_trial', 'api_models', 'on_demand'];
  return targets.includes(id) || targets.includes(pool);
}

function toBottleneckQuota(w: QuotaWindow): BottleneckQuota {
  const used = Math.max(0, Math.min(100, w.used_percent));
  const remaining = Math.max(0, Math.min(100, 100 - used));
  return {
    remainingPercent: remaining,
    usedPercent: used,
    windowLabel: formatQuotaWindowShortLabel(w),
    windowId: w.id,
  };
}

function pickTightestQuota(windows: QuotaWindow[]): BottleneckQuota | null {
  let bottleneck: BottleneckQuota | null = null;
  for (const w of windows) {
    const candidate = toBottleneckQuota(w);
    if (!bottleneck || candidate.remainingPercent < bottleneck.remainingPercent) {
      bottleneck = candidate;
    }
  }
  return bottleneck;
}

function filterCollapsedQuotaCandidates(
  agentId: AgentId | null | undefined,
  model: string | null | undefined,
  snapshot: AgentUsageSnapshot | null | undefined,
  nowMs: number,
  enabled: boolean,
): QuotaWindow[] {
  if (!enabled || !agentId || !snapshot) return [];
  if (snapshot.cost_basis !== 'subscription_quota') return [];

  const freshWindows = snapshot.windows.filter((w) => {
    if (!Number.isFinite(w.used_percent)) return false;
    if (!w.resets_at) return true;
    const resetMs = Date.parse(w.resets_at);
    if (Number.isNaN(resetMs)) return true;
    return resetMs > nowMs - 60_000;
  });
  if (freshWindows.length === 0) return [];

  if (agentId === 'antigravity') {
    const modelLower = (model ?? snapshot.active_model ?? '').toLowerCase();
    const wantsThirdParty = modelLower.includes('claude') || modelLower.includes('gpt');
    const matched = freshWindows.filter((w) => {
      const id = w.id.toLowerCase();
      const pool = w.kind.kind === 'model_pool' ? w.kind.pool_key.toLowerCase() : '';
      if (wantsThirdParty) {
        return (
          id.startsWith('3p-') ||
          id.startsWith('3p_') ||
          id.startsWith('claude_') ||
          id.startsWith('claude-') ||
          pool.startsWith('3p') ||
          pool.startsWith('claude')
        );
      }
      return id.startsWith('gemini-') || id.startsWith('gemini_') || pool.startsWith('gemini');
    });
    if (matched.length > 0) {
      return matched;
    }
  }

  return freshWindows;
}

/**
 * Computes the primary remaining subscription quota for the collapsed pill's left-ear agent badge.
 * - `mode === 'five_hour'` (default): prefers 5h windows, else primary window (`monthly`/`cursor_models`/first window).
 * - `mode === 'bottleneck'`: selects the tightest remaining window (`min(5h, 7d)`).
 * Strictly returns `null` when disabled or when no valid subscription quota windows exist.
 */
export function resolveCollapsedBottleneckQuota(
  agentId: AgentId | null | undefined,
  model: string | null | undefined,
  snapshot: AgentUsageSnapshot | null | undefined,
  nowMs: number,
  enabled: boolean,
  mode: CollapsedQuotaRingMode = 'five_hour',
): BottleneckQuota | null {
  const candidates = filterCollapsedQuotaCandidates(agentId, model, snapshot, nowMs, enabled);
  if (candidates.length === 0) return null;

  if (mode === 'five_hour') {
    const fiveHourCandidates = candidates.filter(isFiveHourQuotaWindow);
    if (fiveHourCandidates.length > 0) {
      return pickTightestQuota(fiveHourCandidates);
    }
    const primaryWindow = candidates.find(isPrimaryNonFiveHourWindow) ?? candidates[0];
    return toBottleneckQuota(primaryWindow);
  }

  return pickTightestQuota(candidates);
}

/**
 * Computes the secondary / weekly subscription quota for the collapsed pill's right-ear ring:
 * - When an agent has both 5h and 7d windows (Claude, Codex, Antigravity): returns the 7d weekly window.
 * - When an agent has Monthly + Extra/Bonus/Trial/API secondary windows (WorkBuddy, Cursor, Kiro):
 *   returns the second distinct non-expired window (preferring secondary pool windows).
 * - When an agent has only 1 window (or 0 windows, or disabled): returns `null` so no empty ring renders.
 */
export function resolveCollapsedSecondaryQuota(
  agentId: AgentId | null | undefined,
  model: string | null | undefined,
  snapshot: AgentUsageSnapshot | null | undefined,
  nowMs: number,
  enabled: boolean,
  primaryWindowId?: string | null,
): BottleneckQuota | null {
  const candidates = filterCollapsedQuotaCandidates(agentId, model, snapshot, nowMs, enabled);
  if (candidates.length < 2) return null;

  const hasFiveHour = candidates.some(isFiveHourQuotaWindow);
  const sevenDayCandidates = candidates.filter(isSevenDayQuotaWindow);
  if (hasFiveHour && sevenDayCandidates.length > 0) {
    return pickTightestQuota(sevenDayCandidates);
  }

  const distinct = primaryWindowId
    ? candidates.filter((w) => w.id !== primaryWindowId)
    : candidates.slice(1);
  if (distinct.length === 0) return null;

  const distinctSevenDay = distinct.filter(isSevenDayQuotaWindow);
  if (distinctSevenDay.length > 0) {
    return pickTightestQuota(distinctSevenDay);
  }

  const secondaryPool = distinct.find(isSecondaryPoolWindow);
  if (secondaryPool) {
    return toBottleneckQuota(secondaryPool);
  }

  return toBottleneckQuota(distinct[0]);
}

export function getQuotaHealthTier(remainingPercent: number): {
  tier: 'emerald' | 'amber' | 'red';
  color: string;
  critical: boolean;
} {
  if (remainingPercent > 40) {
    return { tier: 'emerald', color: '#34D399', critical: false };
  }
  if (remainingPercent >= 15) {
    return { tier: 'amber', color: '#FBBF24', critical: false };
  }
  return { tier: 'red', color: '#FB7185', critical: remainingPercent < 10 };
}

/**
 * Collapsed Left-Ear Remaining Quota Ring (`26×26px` default) framing the centered official
 * `AgentBrandIcon`. Mirror-symmetrical with `RightEarStatusIndicator`: sweeps clockwise from
 * 12 o'clock (`-90deg`) for remaining subscription quota; renders cleanly without an empty ring
 * when no subscription quota exists or disabled.
 */
export function LeftEarAgentQuotaBadge({
  agentId,
  quota,
  tooltip,
  size = 26,
}: {
  agentId: AgentId;
  quota: BottleneckQuota | null;
  tooltip: string;
  size?: number;
}) {
  const clamped = quota ? Math.max(0, Math.min(100, quota.remainingPercent)) : null;
  const dashOffset =
    clamped !== null ? EAR_RING_CIRCUMFERENCE * (1 - clamped / 100) : EAR_RING_CIRCUMFERENCE;
  const health = clamped !== null ? getQuotaHealthTier(clamped) : null;
  const iconSize = Math.round(size * 0.58);

  return (
    <span
      title={tooltip}
      data-left-ear-quota-badge="true"
      data-left-ear-quota-tier={health ? health.tier : 'none'}
      data-left-ear-quota-remaining={clamped !== null ? String(Math.round(clamped)) : ''}
      style={{ width: size, height: size }}
      className="relative inline-flex items-center justify-center rounded-full bg-white/[0.08] shrink-0"
    >
      {health && clamped !== null && (
        <svg
          width={size}
          height={size}
          viewBox={`0 0 ${EAR_RING_VIEWBOX} ${EAR_RING_VIEWBOX}`}
          aria-hidden="true"
          className={`absolute inset-0 -rotate-90 pointer-events-none ${
            health.critical ? 'toprail-quota-critical-pulse' : ''
          }`}
        >
          <circle
            cx={EAR_RING_CENTER}
            cy={EAR_RING_CENTER}
            r={EAR_RING_RADIUS}
            fill="none"
            stroke="rgba(255,255,255,0.14)"
            strokeWidth={EAR_RING_STROKE}
          />
          {clamped > 0 && (
            <circle
              data-left-ear-quota-arc="true"
              cx={EAR_RING_CENTER}
              cy={EAR_RING_CENTER}
              r={EAR_RING_RADIUS}
              fill="none"
              stroke={health.color}
              strokeWidth={EAR_RING_STROKE}
              strokeLinecap="round"
              strokeDasharray={EAR_RING_CIRCUMFERENCE}
              strokeDashoffset={dashOffset}
              className="transition-[stroke-dashoffset,stroke] duration-500 ease-out"
            />
          )}
        </svg>
      )}
      <AgentBrandIcon agentId={agentId} size={iconSize} />
    </span>
  );
}
