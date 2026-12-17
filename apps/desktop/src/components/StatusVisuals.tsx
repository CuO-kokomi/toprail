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
      return '#34d399';
    case 'thinking':
      return '#a78bfa';
    case 'compacting':
      return '#22d3ee';
    case 'waiting_approval':
      return '#fb923c';
    case 'waiting_answer':
      return '#f472b6';
    case 'waiting_user':
      return '#fbbf24';
    case 'completed':
      return '#34d399';
    case 'error':
      return '#f87171';
    case 'disconnected':
      return '#64748b';
    case 'idle':
    default:
      return '#94a3b8';
  }
}

export function getSessionStateColor(state: SessionState | null): string {
  if (!state) return '#94a3b8';
  return getSemanticKindColor(state.kind);
}

/**
 * Option 1 Right-Ear Dynamic Semantic Micro-Icon (`18×18px`):
 * Communicates live agent state via shape + subtle motion + color with zero extra text,
 * preserving the sleek 260px collapsed pill width.
 */
export function RightEarStatusIndicator({
  kind,
  size = 18,
}: {
  kind: RightEarSemanticKind;
  size?: number;
}) {
  const boxStyle = { width: size, height: size };

  switch (kind) {
    case 'thinking':
      return (
        <span
          data-right-ear-state="thinking"
          aria-hidden="true"
          style={boxStyle}
          className="relative inline-flex items-center justify-center rounded-full bg-violet-400/18 ring-1 ring-violet-400/40 shadow-[0_0_8px_rgba(167,139,250,0.42)] shrink-0"
        >
          <span className="inline-flex items-center gap-[2px]">
            <span className="w-[2.5px] h-[2.5px] rounded-full bg-violet-300 toprail-ear-dot toprail-ear-dot-1" />
            <span className="w-[2.5px] h-[2.5px] rounded-full bg-indigo-200 toprail-ear-dot toprail-ear-dot-2" />
            <span className="w-[2.5px] h-[2.5px] rounded-full bg-violet-300 toprail-ear-dot toprail-ear-dot-3" />
          </span>
        </span>
      );

    case 'running_tool':
      return (
        <span
          data-right-ear-state="running_tool"
          aria-hidden="true"
          style={boxStyle}
          className="relative inline-flex items-center justify-center rounded-full bg-emerald-400/16 ring-1 ring-emerald-400/40 shadow-[0_0_8px_rgba(52,211,153,0.36)] shrink-0"
        >
          <span className="inline-flex items-end gap-[1.5px] h-[9px]">
            <span className="w-[2px] h-[6px] rounded-full bg-emerald-400 origin-bottom toprail-ear-bar toprail-ear-bar-1" />
            <span className="w-[2px] h-[9px] rounded-full bg-emerald-300 origin-bottom toprail-ear-bar toprail-ear-bar-2" />
            <span className="w-[2px] h-[7px] rounded-full bg-emerald-400 origin-bottom toprail-ear-bar toprail-ear-bar-3" />
          </span>
        </span>
      );

    case 'compacting':
      return (
        <span
          data-right-ear-state="compacting"
          aria-hidden="true"
          style={boxStyle}
          className="relative inline-flex items-center justify-center rounded-full bg-cyan-400/16 ring-1 ring-cyan-400/40 shadow-[0_0_8px_rgba(34,211,238,0.35)] shrink-0"
        >
          <svg
            width="12"
            height="12"
            viewBox="0 0 12 12"
            fill="none"
            className="text-cyan-300 toprail-ear-compress"
          >
            <path
              d="M1.75 3.5L4.5 6L1.75 8.5"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
              className="toprail-ear-chevron-left"
            />
            <path
              d="M10.25 3.5L7.5 6L10.25 8.5"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
              className="toprail-ear-chevron-right"
            />
          </svg>
        </span>
      );

    case 'waiting_approval':
      return (
        <span
          data-right-ear-state="waiting_approval"
          aria-hidden="true"
          style={boxStyle}
          className="relative inline-flex items-center justify-center rounded-full bg-orange-400/22 ring-1 ring-orange-400/55 text-orange-300 toprail-ear-alert-pulse shrink-0"
        >
          <ShieldAlert className="w-[10.5px] h-[10.5px] stroke-[2.3]" />
        </span>
      );

    case 'waiting_answer':
      return (
        <span
          data-right-ear-state="waiting_answer"
          aria-hidden="true"
          style={boxStyle}
          className="relative inline-flex items-center justify-center rounded-full bg-pink-400/20 ring-1 ring-pink-400/55 shadow-[0_0_8px_rgba(244,114,182,0.4)] shrink-0"
        >
          <span className="text-[11px] font-black leading-none text-pink-300 toprail-ear-question-bounce">
            ?
          </span>
        </span>
      );

    case 'completed':
      return (
        <span
          data-right-ear-state="completed"
          aria-hidden="true"
          style={boxStyle}
          className="relative inline-flex items-center justify-center rounded-full bg-emerald-400 text-slate-950 ring-1 ring-emerald-200/70 shadow-[0_0_10px_rgba(52,211,153,0.72)] toprail-ear-check-pop shrink-0"
        >
          <Check className="w-[11px] h-[11px] stroke-[3.2]" />
        </span>
      );

    case 'waiting_user':
      return (
        <span
          data-right-ear-state="waiting_user"
          aria-hidden="true"
          style={boxStyle}
          className="relative inline-flex items-center justify-center rounded-full bg-amber-400/16 ring-1 ring-amber-400/40 text-amber-300 shrink-0"
        >
          <MessageSquare className="w-[10px] h-[10px] stroke-[2.2]" />
        </span>
      );

    case 'error':
      return (
        <span
          data-right-ear-state="error"
          aria-hidden="true"
          style={boxStyle}
          className="relative inline-flex items-center justify-center rounded-full bg-rose-500/20 ring-1 ring-rose-400/50 text-rose-400 toprail-ear-error-halo shrink-0"
        >
          <AlertTriangle className="w-[10.5px] h-[10.5px] stroke-[2.4]" />
        </span>
      );

    case 'disconnected':
      return (
        <span
          data-right-ear-state="disconnected"
          aria-hidden="true"
          style={boxStyle}
          className="relative inline-flex items-center justify-center shrink-0"
        >
          <span className="w-[6px] h-[6px] rounded-full bg-slate-500/35" />
        </span>
      );

    case 'idle':
    default:
      return (
        <span
          data-right-ear-state="idle"
          aria-hidden="true"
          style={boxStyle}
          className="relative inline-flex items-center justify-center shrink-0"
        >
          <span className="w-[6px] h-[6px] rounded-full bg-slate-400/40" />
        </span>
      );
  }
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
        backgroundColor: isIdle ? 'rgba(148, 163, 184, 0.24)' : color,
        color: isIdle ? 'rgba(255, 255, 255, 0.84)' : 'rgba(9, 11, 16, 0.9)',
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
      ? 'rgba(255,255,255,0.16)'
      : clamped <= 10
        ? '#f87171'
        : clamped <= 30
          ? '#fbbf24'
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
    ratio > 0.5 ? '#34d399' : ratio > 0.2 ? '#fbbf24' : '#f87171';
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
  if (percent > 85) return '#f87171';
  if (percent > 60) return '#fbbf24';
  return 'rgba(255, 255, 255, 0.78)';
}

export interface BottleneckQuota {
  remainingPercent: number;
  usedPercent: number;
  windowLabel: string;
  windowId: string;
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
    case 'model_pool': {
      const key = w.kind.pool_key.toLowerCase();
      if (key.includes('5h')) return '5h';
      if (key.includes('7d')) return '7d';
      return w.kind.pool_key;
    }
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

/**
 * Computes the remaining subscription quota for the collapsed pill's left-ear agent badge.
 * - `mode === 'five_hour'` (default): prefers the 5h window in the matched pool, falling back
 *   to the remaining pool windows only if the agent has no 5h window.
 * - `mode === 'bottleneck'`: selects the tightest remaining window (`min(5h, 7d)`).
 * Strictly returns `null` when disabled or when no valid subscription quota windows exist
 * (never falls back to context %).
 */
export function resolveCollapsedBottleneckQuota(
  agentId: AgentId | null | undefined,
  model: string | null | undefined,
  snapshot: AgentUsageSnapshot | null | undefined,
  nowMs: number,
  enabled: boolean,
  mode: CollapsedQuotaRingMode = 'five_hour',
): BottleneckQuota | null {
  if (!enabled || !agentId || !snapshot) return null;
  if (snapshot.cost_basis !== 'subscription_quota') return null;

  const freshWindows = snapshot.windows.filter((w) => {
    if (!Number.isFinite(w.used_percent)) return false;
    if (!w.resets_at) return true;
    const resetMs = Date.parse(w.resets_at);
    if (Number.isNaN(resetMs)) return true;
    return resetMs > nowMs - 60_000;
  });
  if (freshWindows.length === 0) return null;

  let candidates = freshWindows;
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
      candidates = matched;
    }
  }

  if (mode === 'five_hour') {
    const fiveHourCandidates = candidates.filter(isFiveHourQuotaWindow);
    if (fiveHourCandidates.length > 0) {
      candidates = fiveHourCandidates;
    }
  }

  let bottleneck: BottleneckQuota | null = null;
  for (const w of candidates) {
    const used = Math.max(0, Math.min(100, w.used_percent));
    const remaining = Math.max(0, Math.min(100, 100 - used));
    if (!bottleneck || remaining < bottleneck.remainingPercent) {
      bottleneck = {
        remainingPercent: remaining,
        usedPercent: used,
        windowLabel: formatQuotaWindowShortLabel(w),
        windowId: w.id,
      };
    }
  }
  return bottleneck;
}

export function getQuotaHealthTier(remainingPercent: number): {
  tier: 'emerald' | 'amber' | 'red';
  color: string;
  critical: boolean;
} {
  if (remainingPercent > 50) {
    return { tier: 'emerald', color: '#34D399', critical: false };
  }
  if (remainingPercent >= 20) {
    return { tier: 'amber', color: '#FBBF24', critical: false };
  }
  return { tier: 'red', color: '#F87171', critical: remainingPercent < 10 };
}

/**
 * Collapsed Left-Ear Remaining Quota Ring (`24×24px`) framing the centered `15px` official
 * `AgentBrandIcon`. Sweeps clockwise from 12 o'clock (`-90deg`) for remaining subscription quota;
 * renders only a clean subtle dark circular backdrop when no subscription quota exists or disabled.
 */
export function LeftEarAgentQuotaBadge({
  agentId,
  quota,
  tooltip,
}: {
  agentId: AgentId;
  quota: BottleneckQuota | null;
  tooltip: string;
}) {
  const radius = 10.5;
  const circumference = 2 * Math.PI * radius;
  const clamped = quota ? Math.max(0, Math.min(100, quota.remainingPercent)) : null;
  const dashOffset = clamped !== null ? circumference * (1 - clamped / 100) : circumference;
  const health = clamped !== null ? getQuotaHealthTier(clamped) : null;

  return (
    <span
      title={tooltip}
      data-left-ear-quota-badge="true"
      data-left-ear-quota-tier={health ? health.tier : 'none'}
      data-left-ear-quota-remaining={clamped !== null ? String(Math.round(clamped)) : ''}
      className="relative inline-flex items-center justify-center w-[24px] h-[24px] rounded-full bg-white/[0.09] shrink-0"
    >
      {health && clamped !== null && (
        <svg
          width="24"
          height="24"
          viewBox="0 0 24 24"
          aria-hidden="true"
          className={`absolute inset-0 -rotate-90 pointer-events-none ${
            health.critical ? 'toprail-quota-critical-pulse' : ''
          }`}
        >
          <circle
            cx="12"
            cy="12"
            r={radius}
            fill="none"
            stroke="rgba(255,255,255,0.14)"
            strokeWidth="2"
          />
          {clamped > 0 && (
            <circle
              data-left-ear-quota-arc="true"
              cx="12"
              cy="12"
              r={radius}
              fill="none"
              stroke={health.color}
              strokeWidth="2"
              strokeLinecap="round"
              strokeDasharray={circumference}
              strokeDashoffset={dashOffset}
              className="transition-[stroke-dashoffset,stroke] duration-500 ease-out"
            />
          )}
        </svg>
      )}
      <AgentBrandIcon agentId={agentId} size={15} />
    </span>
  );
}
