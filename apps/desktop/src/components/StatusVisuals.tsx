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
import { formatClockSecs, formatCompactNumber } from '@/lib/format';
import type { PromptCacheWindow, SessionState } from '@/types/protocol';

export function getSessionStateColor(state: SessionState | null): string {
  if (!state) return '#94a3b8';
  switch (state.kind) {
    case 'running_tool':
      return '#2dd4bf';
    case 'thinking':
      return '#60a5fa';
    case 'waiting_approval':
      return '#fb923c';
    case 'waiting_answer':
      return '#f472b6';
    case 'waiting_user':
      return '#facc15';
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
          className="absolute text-[13px] font-bold tabular-nums tracking-tight text-white leading-none"
        >
          {remainingPercent === null ? '—' : `${Math.round(clamped)}%`}
        </span>
      </div>
      <span className="text-[10px] font-semibold text-white/88 whitespace-nowrap leading-[1.15]">
        {label}
      </span>
      <span className="text-[8.5px] font-medium text-white/55 tabular-nums whitespace-nowrap leading-[1.15]">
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
      <div className="flex items-center justify-between text-[9.5px] font-medium">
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
