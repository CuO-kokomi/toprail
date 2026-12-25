import { useEffect, useMemo, useRef, useState } from 'react';
import { ArrowUpRight, DollarSign, Gauge, RefreshCw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import {
  AgentBrandIcon,
  getAgentAccentColor,
  getAgentShortName,
} from '@/components/AgentIcons';
import {
  formatModelPoolShortLabel,
  getContextPercentColor,
  QuotaRing,
} from '@/components/StatusVisuals';
import { WidgetCard } from '@/components/WidgetCard';
import {
  getUsefulUsageDockAgents,
  hasUsageTelemetry,
  pickBestUsageAgent,
  sumTokenTotals,
} from '@/lib/agentPriority';
import {
  formatCompactNumber,
  formatCurrencyUsd,
  formatQuotaResetParts,
  formatUsdCompact,
} from '@/lib/format';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId, CostBasis, QuotaWindow } from '@/types/protocol';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function UsageCostWidget(chrome: WidgetChromeProps) {
  const { t, i18n } = useTranslation();
  const {
    agents,
    costSummary,
    fleet,
    nowMs,
    selectedUsageAgent,
    setSelectedUsageAgent,
    refreshUsage,
    openFeatureView,
  } = useHudStore();

  const [viewMode, setViewMode] = useState<'quota' | 'cost'>('quota');
  const [agyPool, setAgyPool] = useState<'gemini' | 'claude'>('gemini');
  const [refreshing, setRefreshing] = useState(false);
  const manualPickRef = useRef(false);

  const dockAgents = useMemo(() => {
    const useful = getUsefulUsageDockAgents({ agents, fleet, costSummary, nowMs });
    if (manualPickRef.current && !useful.includes(selectedUsageAgent)) {
      return [selectedUsageAgent, ...useful];
    }
    return useful;
  }, [agents, costSummary, fleet, nowMs, selectedUsageAgent]);
  const isScrollableDock = dockAgents.length > 5;

  // Auto-select the highest-priority agent with live quota or spend when current selection has no data.
  useEffect(() => {
    if (manualPickRef.current) return;
    const best = pickBestUsageAgent({ agents, fleet, costSummary, nowMs }, selectedUsageAgent);
    if (best !== selectedUsageAgent) {
      setSelectedUsageAgent(best);
    }
  }, [agents, costSummary, fleet, nowMs, selectedUsageAgent, setSelectedUsageAgent]);

  const snapshot = costSummary?.by_agent[selectedUsageAgent] ?? null;
  const accent = getAgentAccentColor(selectedUsageAgent);
  const fullAgentName = (id: AgentId) => {
    const key = `agents.${id}`;
    const res = t(key);
    return res === key ? id : res;
  };
  const shortAgentName = getAgentShortName(selectedUsageAgent);

  const formatWindowLabel = (w: QuotaWindow): string => {
    switch (w.kind.kind) {
      case 'rolling_hours':
        return t('usage_cost.window_hours', { hours: w.kind.hours });
      case 'rolling_days':
        return t('usage_cost.window_days', { days: w.kind.days });
      case 'daily':
        return t('usage_cost.window_daily');
      case 'monthly':
        return t('usage_cost.window_monthly');
      case 'model_pool': {
        const key = w.kind.pool_key.toLowerCase();
        if (key.endsWith('5h') || key.includes('five_hour')) {
          return t('usage_cost.window_hours', { hours: 5 });
        }
        if (key.endsWith('7d') || key.includes('seven_day')) {
          return t('usage_cost.window_days', { days: 7 });
        }
        if (key === 'extra_credits') return t('usage_cost.window_extra');
        if (key === 'bonus_credits') return t('usage_cost.window_bonus');
        if (key === 'free_trial') return t('usage_cost.window_trial');
        if (key === 'on_demand') return t('usage_cost.window_on_demand');
        return formatModelPoolShortLabel(w.kind.pool_key);
      }
      case 'custom':
      default:
        return t('usage_cost.window_custom');
    }
  };

  const formatReset = (resetsAt: string | null): string => {
    const parts = formatQuotaResetParts(resetsAt, nowMs);
    switch (parts.kind) {
      case 'none':
        return '—';
      case 'soon':
        return t('usage_cost.reset_soon');
      case 'minutes':
        return t('usage_cost.reset_in_minutes', { minutes: parts.minutes });
      case 'hours':
        return t('usage_cost.reset_in_hours', { hours: parts.hours });
      case 'hours_minutes':
        return t('usage_cost.reset_in_hours_minutes', {
          hours: parts.hours,
          minutes: parts.minutes,
        });
      case 'days':
        return t('usage_cost.reset_in_days', { days: parts.days });
      case 'days_hours':
        return t('usage_cost.reset_in_days_hours', {
          days: parts.days,
          hours: parts.hours,
        });
    }
  };

  const costBasisBadge = (basis: CostBasis): { label: string; full: string; cls: string } => {
    switch (basis) {
      case 'subscription_quota':
        return {
          label: t('usage_cost.badge_subscription_short'),
          full: t('usage_cost.badge_subscription'),
          cls: 'bg-sky-400/18 text-sky-300 border-sky-400/30',
        };
      case 'reported_by_agent':
        return {
          label: t('usage_cost.badge_reported_short'),
          full: t('usage_cost.badge_reported'),
          cls: 'bg-emerald-400/18 text-emerald-300 border-emerald-400/30',
        };
      case 'api_equivalent':
      default:
        return {
          label: t('usage_cost.badge_api_equiv_short'),
          full: t('usage_cost.badge_api_equiv'),
          cls: 'bg-amber-400/18 text-amber-300 border-amber-400/30',
        };
    }
  };

  // Filter out stale expired windows (>60s past reset) so we never fabricate fake 100% / resetting soon.
  const allWindows = (snapshot?.windows ?? []).filter((w) => {
    if (!w.resets_at) return true;
    const resetMs = Date.parse(w.resets_at);
    if (Number.isNaN(resetMs)) return true;
    return resetMs > nowMs - 60_000;
  });
  // Support Antigravity dual Gemini + Claude quota pools cleanly.
  const hasDualAgyPools =
    selectedUsageAgent === 'antigravity' &&
    allWindows.some((w) => w.id.startsWith('gemini_')) &&
    allWindows.some((w) => w.id.startsWith('claude_'));

  const visibleWindows = hasDualAgyPools
    ? allWindows.filter((w) => w.id.startsWith(`${agyPool}_`)).slice(0, 2)
    : allWindows.slice(0, 2);

  const ringTint =
    hasDualAgyPools && agyPool === 'claude' ? getAgentAccentColor('claude_code') : accent;

  const liveSession = fleet.sessions.find((s) => s.agent_id === selectedUsageAgent);
  const ctxPct = liveSession?.context ? Math.round(liveSession.context.used_percent) : null;
  const todayTokens = sumTokenTotals(snapshot?.tokens_today);
  const todayCost =
    snapshot?.cost_today_usd != null && snapshot.cost_today_usd > 0 ? snapshot.cost_today_usd : null;

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await refreshUsage(selectedUsageAgent);
    } finally {
      setRefreshing(false);
    }
  };

  const basis = costBasisBadge(snapshot?.cost_basis ?? 'api_equivalent');
  const fallbackHint =
    selectedUsageAgent === 'antigravity'
      ? t('usage_cost.agy_cli_quota_hint')
      : t('usage_cost.no_quota_hint');

  return (
    <WidgetCard
      title={viewMode === 'cost' ? t('usage_cost.mode_cost') : shortAgentName}
      icon={<AgentBrandIcon agentId={selectedUsageAgent} size={14} />}
      headerRight={
        <button
          type="button"
          onClick={() => setViewMode((m) => (m === 'quota' ? 'cost' : 'quota'))}
          title={viewMode === 'quota' ? t('usage_cost.switch_to_cost') : t('usage_cost.switch_to_quota')}
          className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-full text-[10.5px] font-bold bg-white/10 hover:bg-white/18 text-white/85 transition-colors whitespace-nowrap"
        >
          {viewMode === 'quota' ? (
            <>
              <DollarSign className="w-2.5 h-2.5 text-emerald-300 shrink-0" />
              <span>{t('usage_cost.mode_cost')}</span>
            </>
          ) : (
            <>
              <Gauge className="w-2.5 h-2.5 text-sky-300 shrink-0" />
              <span>{t('usage_cost.mode_quota')}</span>
            </>
          )}
        </button>
      }
      {...chrome}
    >
      <div className="flex flex-col justify-between h-full gap-0.5 min-h-0">
        {viewMode === 'quota' ? (
          <div className="flex flex-col justify-between flex-1 min-h-0">
            {visibleWindows.length > 0 ? (
              <div className="flex items-center justify-around gap-1">
                {visibleWindows.map((w) => {
                  const effectiveUsed = Math.max(0, Math.min(100, w.used_percent));
                  const remaining = Math.max(0, Math.min(100, 100 - effectiveUsed));
                  const label = formatWindowLabel(w);
                  return (
                    <QuotaRing
                      key={w.id}
                      label={label}
                      remainingPercent={remaining}
                      sublabel={formatReset(w.resets_at)}
                      tint={ringTint}
                      tooltip={t('usage_cost.remaining_tooltip', {
                        label,
                        remaining: Math.round(remaining),
                        used: Math.round(effectiveUsed),
                      })}
                      size={56}
                    />
                  );
                })}
              </div>
            ) : todayCost !== null ? (
              <div className="flex flex-col items-center justify-center flex-1 text-center px-1 gap-0.5 min-w-0">
                <span
                  title={formatCurrencyUsd(todayCost, i18n.language)}
                  className="text-[17px] font-bold tabular-nums text-emerald-300 leading-tight whitespace-nowrap"
                >
                  {formatUsdCompact(todayCost)}
                </span>
                <span className="text-[10.5px] font-medium tabular-nums text-white/70 truncate max-w-full">
                  {todayTokens > 0
                    ? t('usage_cost.tokens_today', {
                        value: formatCompactNumber(todayTokens, i18n.language),
                      })
                    : fallbackHint}
                </span>
                {todayTokens > 0 && selectedUsageAgent === 'antigravity' && (
                  <span className="text-[9.5px] text-white/45 truncate max-w-full">
                    {fallbackHint}
                  </span>
                )}
              </div>
            ) : todayTokens > 0 ? (
              <div className="flex flex-col items-center justify-center flex-1 text-center px-1 gap-0.5">
                <span className="text-[14px] font-bold tabular-nums text-white/90 leading-tight">
                  {t('usage_cost.tokens_today', {
                    value: formatCompactNumber(todayTokens, i18n.language),
                  })}
                </span>
                <span className="text-[10px] text-white/50 line-clamp-2">{fallbackHint}</span>
              </div>
            ) : (
              <div className="flex flex-col items-center justify-center flex-1 text-center px-1 gap-0.5">
                <span className="text-[12px] font-semibold text-white/75">
                  {t('usage_cost.no_quota_data')}
                </span>
                <span className="text-[10px] text-white/50 line-clamp-2">{fallbackHint}</span>
              </div>
            )}

            <div
              data-usage-meta-row="true"
              className="flex items-center justify-between gap-1.5 text-[10.5px] w-full min-w-0"
            >
              <div className="flex items-center gap-1 min-w-0 flex-1 overflow-hidden">
                {visibleWindows.length === 0 && (
                  <span
                    title={basis.full}
                    className={`px-1.5 py-0.5 rounded-full text-[9.5px] font-bold border whitespace-nowrap shrink-0 leading-none ${basis.cls}`}
                  >
                    {basis.label}
                  </span>
                )}
                {ctxPct !== null ? (
                  <span
                    data-usage-context="true"
                    className="text-[10.5px] font-semibold tabular-nums truncate min-w-0 leading-tight"
                    style={{ color: getContextPercentColor(ctxPct) }}
                  >
                    {t('agent_status.context_inline', { percent: ctxPct })}
                  </span>
                ) : (
                  visibleWindows.length > 0 &&
                  snapshot?.plan_tier && (
                    <span className="text-[10px] font-medium text-white/50 truncate min-w-0 leading-tight">
                      {snapshot.plan_tier}
                    </span>
                  )
                )}
              </div>

              <div className="flex items-center gap-1 shrink-0">
                {hasDualAgyPools && (
                  <button
                    type="button"
                    data-usage-pool-btn="true"
                    onClick={() => setAgyPool((p) => (p === 'gemini' ? 'claude' : 'gemini'))}
                    title={t('usage_cost.switch_pool')}
                    className="px-1.5 py-0.5 rounded-full text-[10px] font-bold bg-white/12 hover:bg-white/20 text-white/90 whitespace-nowrap shrink-0 leading-none"
                  >
                    {agyPool === 'gemini'
                      ? t('usage_cost.pool_gemini_short')
                      : t('usage_cost.pool_claude_short')}{' '}
                    ▸
                  </button>
                )}
                <button
                  type="button"
                  data-usage-refresh-btn="true"
                  onClick={() => void handleRefresh()}
                  aria-label={t('usage_cost.refresh_agent', { agent: fullAgentName(selectedUsageAgent) })}
                  className="p-0.5 rounded text-white/60 hover:text-white transition-colors shrink-0"
                >
                  <RefreshCw className={`w-2.5 h-2.5 ${refreshing ? 'animate-spin' : ''}`} />
                </button>
              </div>
            </div>
          </div>
        ) : (
          <div className="flex flex-col justify-between flex-1 min-h-0 text-start">
            <div className="grid grid-cols-3 gap-1">
              {(
                [
                  {
                    key: 'today',
                    label: t('usage_cost.today_label'),
                    amount: costSummary?.today_usd ?? 0,
                    colorClass: 'text-emerald-300',
                  },
                  {
                    key: '7d',
                    label: t('usage_cost.last_7d_label'),
                    amount: costSummary?.last_7d_usd ?? 0,
                    colorClass: 'text-white',
                  },
                  {
                    key: '30d',
                    label: t('usage_cost.last_30d_label'),
                    amount: costSummary?.last_30d_usd ?? 0,
                    colorClass: 'text-white/85',
                  },
                ] as const
              ).map(({ key, label, amount, colorClass }) => {
                const formatted = formatUsdCompact(amount);
                return (
                  <div
                    key={key}
                    data-cost-tile={key}
                    title={formatCurrencyUsd(amount, i18n.language)}
                    className="min-w-0 rounded-lg toprail-tile px-0.5 py-1 text-center"
                  >
                    <div className="text-[10px] text-white/55 truncate">{label}</div>
                    <div
                      data-cost-value={key}
                      className={`${
                        formatted.length >= 6
                          ? 'text-[11px]'
                          : formatted.length >= 5
                            ? 'text-[11.5px]'
                            : 'text-[12px]'
                      } font-bold tabular-nums whitespace-nowrap leading-tight ${colorClass}`}
                    >
                      {formatted}
                    </div>
                  </div>
                );
              })}
            </div>

            <div className="flex items-center justify-between gap-1 text-[11px] min-w-0">
              <span
                title={formatCurrencyUsd(costSummary?.hourly_burn_rate_usd ?? 0, i18n.language)}
                className="text-white/65 tabular-nums whitespace-nowrap truncate min-w-0"
              >
                <strong className="text-amber-300 font-semibold">
                  {t('usage_cost.burn_rate', {
                    rate: formatUsdCompact(costSummary?.hourly_burn_rate_usd ?? 0),
                  })}
                </strong>
              </span>
              <span
                title={t('usage_cost.badge_api_equiv')}
                className="px-1.5 py-0.5 rounded-full text-[10px] font-bold border bg-amber-400/18 text-amber-300 border-amber-400/30 shrink-0 whitespace-nowrap"
              >
                {t('usage_cost.badge_api_equiv_short')}
              </span>
            </div>

            <button
              type="button"
              onClick={() => void openFeatureView('cost')}
              className="flex items-center justify-center gap-1 py-1 rounded-lg bg-white/10 hover:bg-white/16 text-[11px] font-semibold text-white/90 transition-colors"
            >
              <span className="truncate">{t('usage_cost.open_dashboard')}</span>
              <ArrowUpRight className="w-2.5 h-2.5 shrink-0" />
            </button>
          </div>
        )}

        {/* Smart-prioritized useful-agent switcher bar (scrollable without shrinking if > 5) */}
        <div
          data-usage-agent-dock="true"
          className={`flex items-center gap-1 shrink-0 pt-0.5 ${
            isScrollableDock ? 'overflow-x-auto toprail-scroll' : ''
          }`}
        >
          {dockAgents.map((agentId) => {
            const selected = selectedUsageAgent === agentId;
            const hasData = hasUsageTelemetry(costSummary?.by_agent[agentId], nowMs);
            const tint = getAgentAccentColor(agentId);
            return (
              <button
                key={agentId}
                type="button"
                data-no-drag="true"
                onClick={() => {
                  manualPickRef.current = true;
                  setSelectedUsageAgent(agentId);
                }}
                aria-label={fullAgentName(agentId)}
                title={fullAgentName(agentId)}
                className={`relative h-[20px] rounded-full flex items-center justify-center transition-all border ${
                  isScrollableDock ? 'w-[26px] shrink-0' : 'flex-1 min-w-0'
                }`}
                style={{
                  backgroundColor: selected
                    ? `color-mix(in srgb, ${tint} 22%, transparent)`
                    : 'var(--toprail-dock-pill-bg)',
                  borderColor: selected
                    ? `color-mix(in srgb, ${tint} 58%, transparent)`
                    : 'transparent',
                }}
              >
                <AgentBrandIcon agentId={agentId} size={13} dimmed={!selected && !hasData} />
                {hasData && (
                  <span
                    className="absolute top-0.5 end-1 w-1 h-1 rounded-full"
                    style={{ backgroundColor: selected ? 'var(--toprail-dot-selected)' : tint }}
                  />
                )}
              </button>
            );
          })}
        </div>
      </div>
    </WidgetCard>
  );
}
