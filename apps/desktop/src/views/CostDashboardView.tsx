import { useMemo, useState } from 'react';
import { ChevronDown, ChevronUp, RefreshCw, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon, getAgentAccentColor } from '@/components/AgentIcons';
import { formatModelPoolShortLabel } from '@/components/StatusVisuals';
import {
  ALL_SUPPORTED_AGENT_IDS,
  hasFreshQuotaWindows,
  scoreAgentUsefulness,
  sumTokenTotals,
} from '@/lib/agentPriority';
import {
  formatCompactNumber,
  formatCurrencyUsd,
  formatQuotaResetParts,
} from '@/lib/format';
import { useHudStore } from '@/stores/hudStore';
import type {
  AgentCostBreakdown,
  AgentId,
  CostWindowBreakdown,
  QuotaWindow,
  TokenTotals,
} from '@/types/protocol';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
}

type CostTimeRange = 'today' | '7d' | '30d';

function computeCacheHitPercent(tokens: TokenTotals | undefined): number {
  if (!tokens) return 0;
  const denom = tokens.input_tokens + tokens.cache_read_tokens + tokens.cache_write_tokens;
  if (denom <= 0) return 0;
  return Math.round((tokens.cache_read_tokens / denom) * 100);
}

export function CostDashboardView({ compact = false, onClose }: ViewProps) {
  const { t, i18n } = useTranslation();
  const { agents, fleet, costSummary, nowMs, refreshUsage } = useHudStore();

  const [selectedRange, setSelectedRange] = useState<CostTimeRange>('7d');
  const [selectedAgent, setSelectedAgent] = useState<AgentId | null>(null);
  const [modelSort, setModelSort] = useState<'cost' | 'tokens'>('cost');
  const [showInactiveAgents, setShowInactiveAgents] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  const agentName = (id: AgentId) => {
    const key = `agents.${id}`;
    const v = t(key);
    return v === key ? id : v;
  };

  const formatWindowLabel = (w: QuotaWindow, agentId: AgentId): string => {
    const prefix =
      agentId === 'antigravity'
        ? w.id.startsWith('gemini_')
          ? 'G·'
          : w.id.startsWith('claude_')
            ? 'C·'
            : ''
        : '';
    switch (w.kind.kind) {
      case 'rolling_hours':
        return `${prefix}${w.kind.hours}h`;
      case 'rolling_days':
        return `${prefix}${w.kind.days}d`;
      case 'daily':
        return `${prefix}${t('usage_cost.window_daily')}`;
      case 'monthly':
        return `${prefix}${t('usage_cost.window_monthly')}`;
      case 'model_pool': {
        const key = w.kind.pool_key.toLowerCase();
        if (key === 'extra_credits') return `${prefix}${t('usage_cost.window_extra')}`;
        if (key === 'bonus_credits') return `${prefix}${t('usage_cost.window_bonus')}`;
        if (key === 'free_trial') return `${prefix}${t('usage_cost.window_trial')}`;
        if (key === 'on_demand') return `${prefix}${t('usage_cost.window_on_demand')}`;
        return `${prefix}${formatModelPoolShortLabel(w.kind.pool_key)}`;
      }
      case 'custom':
      default:
        return `${prefix}${t('usage_cost.window_custom')}`;
    }
  };

  const formatResetShort = (resetsAt: string | null): string => {
    const parts = formatQuotaResetParts(resetsAt, nowMs);
    switch (parts.kind) {
      case 'none':
        return '';
      case 'soon':
        return '<1m';
      case 'minutes':
        return `${parts.minutes}m`;
      case 'hours':
        return `${parts.hours}h`;
      case 'hours_minutes':
        return `${parts.hours}h${parts.minutes}m`;
      case 'days':
        return `${parts.days}d`;
      case 'days_hours':
        return `${parts.days}d${parts.hours}h`;
    }
  };

  const handleRefresh = async () => {
    if (refreshing) return;
    setRefreshing(true);
    try {
      await refreshUsage(selectedAgent ?? undefined);
    } finally {
      setRefreshing(false);
    }
  };

  const activeRangeBreakdown: CostWindowBreakdown | undefined = useMemo(() => {
    if (!costSummary) return undefined;
    switch (selectedRange) {
      case 'today':
        return costSummary.today_breakdown;
      case '7d':
        return costSummary.last_7d_breakdown;
      case '30d':
        return costSummary.last_30d_breakdown;
    }
  }, [costSummary, selectedRange]);

  const activeRangeLabel = useMemo(() => {
    switch (selectedRange) {
      case 'today':
        return t('cost_view.today_spend');
      case '7d':
        return t('cost_view.week_spend');
      case '30d':
        return t('cost_view.month_spend');
    }
  }, [selectedRange, t]);

  const activeRangeTokens: TokenTotals | undefined = useMemo(() => {
    if (activeRangeBreakdown) return activeRangeBreakdown.tokens;
    if (selectedRange === 'today') return costSummary?.today_tokens;
    return costSummary?.last_7d_tokens;
  }, [activeRangeBreakdown, costSummary?.last_7d_tokens, costSummary?.today_tokens, selectedRange]);

  const todayTotalTokens = sumTokenTotals(
    costSummary?.today_breakdown?.tokens ?? costSummary?.today_tokens,
  );
  const weekTotalTokens = sumTokenTotals(
    costSummary?.last_7d_breakdown?.tokens ?? costSummary?.last_7d_tokens,
  );
  const monthTotalTokens = sumTokenTotals(costSummary?.last_30d_breakdown?.tokens);

  const cacheHitPercent = useMemo(
    () => computeCacheHitPercent(activeRangeTokens),
    [activeRangeTokens],
  );

  // Map per-agent breakdown for the selected time range
  const rangeAgentMap = useMemo(() => {
    const map = new Map<AgentId, AgentCostBreakdown>();
    if (activeRangeBreakdown) {
      for (const entry of activeRangeBreakdown.by_agent) {
        map.set(entry.agent_id, entry);
      }
    }
    return map;
  }, [activeRangeBreakdown]);

  // Rank & partition all 8 supported agents into active vs inactive for the selected time range
  const { primaryAgents, inactiveAgents } = useMemo(() => {
    const candidateIds: AgentId[] = [];
    const seen = new Set<string>();
    const add = (id: AgentId) => {
      if (!seen.has(id)) {
        seen.add(id);
        candidateIds.push(id);
      }
    };
    for (const id of ALL_SUPPORTED_AGENT_IDS) add(id);
    for (const a of agents) add(a.id);
    if (costSummary) {
      for (const id of Object.keys(costSummary.by_agent)) add(id);
    }
    if (activeRangeBreakdown) {
      for (const entry of activeRangeBreakdown.by_agent) add(entry.agent_id);
    }

    const priorityCtx = { agents, fleet, costSummary, nowMs };
    const activeList: AgentId[] = [];
    const inactiveList: AgentId[] = [];

    for (const id of candidateIds) {
      const snap = costSummary?.by_agent[id];
      const rangeEntry = rangeAgentMap.get(id);
      const hasQuota = hasFreshQuotaWindows(snap, nowMs);
      const costInRange = activeRangeBreakdown
        ? (rangeEntry?.cost_usd ?? 0)
        : (snap?.cost_today_usd ?? 0);
      const tokensInRange = activeRangeBreakdown
        ? sumTokenTotals(rangeEntry?.tokens)
        : sumTokenTotals(snap?.tokens_today);

      if (hasQuota || costInRange > 0 || tokensInRange > 0 || selectedAgent === id) {
        activeList.push(id);
      } else {
        inactiveList.push(id);
      }
    }

    const sortByRangeUsefulness = (a: AgentId, b: AgentId) => {
      const entryA = rangeAgentMap.get(a);
      const entryB = rangeAgentMap.get(b);
      const snapA = costSummary?.by_agent[a];
      const snapB = costSummary?.by_agent[b];
      const costA = activeRangeBreakdown ? (entryA?.cost_usd ?? 0) : (snapA?.cost_today_usd ?? 0);
      const costB = activeRangeBreakdown ? (entryB?.cost_usd ?? 0) : (snapB?.cost_today_usd ?? 0);
      if (costB !== costA) return costB - costA;
      const tokA = activeRangeBreakdown
        ? sumTokenTotals(entryA?.tokens)
        : sumTokenTotals(snapA?.tokens_today);
      const tokB = activeRangeBreakdown
        ? sumTokenTotals(entryB?.tokens)
        : sumTokenTotals(snapB?.tokens_today);
      if (tokB !== tokA) return tokB - tokA;
      const quotaA = hasFreshQuotaWindows(snapA, nowMs) ? 1 : 0;
      const quotaB = hasFreshQuotaWindows(snapB, nowMs) ? 1 : 0;
      if (quotaB !== quotaA) return quotaB - quotaA;
      return scoreAgentUsefulness(b, priorityCtx) - scoreAgentUsefulness(a, priorityCtx);
    };

    activeList.sort(sortByRangeUsefulness);
    inactiveList.sort((a, b) => scoreAgentUsefulness(b, priorityCtx) - scoreAgentUsefulness(a, priorityCtx));

    // If no agent has spend/quota in the selected range, show installed agents (or top 4) so the grid stays useful
    if (activeList.length === 0) {
      const installed = inactiveList.filter((id) => {
        const desc = agents.find((a) => a.id === id);
        return Boolean(desc?.installed || desc?.integration_installed);
      });
      const fallbackVisible = installed.length > 0 ? installed : inactiveList.slice(0, 4);
      const visibleSet = new Set(fallbackVisible);
      return {
        primaryAgents: fallbackVisible,
        inactiveAgents: inactiveList.filter((id) => !visibleSet.has(id)),
      };
    }

    return { primaryAgents: activeList, inactiveAgents: inactiveList };
  }, [activeRangeBreakdown, agents, costSummary, fleet, nowMs, rangeAgentMap, selectedAgent]);

  const visibleAgentIds = showInactiveAgents
    ? [...primaryAgents, ...inactiveAgents]
    : primaryAgents;

  const modelRows = useMemo(() => {
    const rawModels = activeRangeBreakdown
      ? activeRangeBreakdown.by_model
      : (costSummary?.by_model ?? []);
    const base = rawModels.filter((row) => !selectedAgent || row.agent_id === selectedAgent);
    return [...base].sort((a, b) =>
      modelSort === 'tokens'
        ? sumTokenTotals(b.tokens) - sumTokenTotals(a.tokens)
        : b.cost_usd - a.cost_usd,
    );
  }, [activeRangeBreakdown, costSummary?.by_model, modelSort, selectedAgent]);

  const maxModelValue = Math.max(
    0.01,
    ...modelRows.map((m) => (modelSort === 'tokens' ? sumTokenTotals(m.tokens) : m.cost_usd)),
  );

  const projectRows = costSummary?.by_project ?? [];
  const maxProjectCost = Math.max(0.01, ...projectRows.map((p) => p.cost_usd));

  const rangeCards: Array<{
    key: CostTimeRange;
    label: string;
    usd: number;
    tokens: number;
    valueColorClass: string;
  }> = [
    {
      key: 'today',
      label: t('cost_view.today_spend'),
      usd: costSummary?.today_breakdown?.total_usd ?? costSummary?.today_usd ?? 0,
      tokens: todayTotalTokens,
      valueColorClass: 'text-emerald-300',
    },
    {
      key: '7d',
      label: t('cost_view.week_spend'),
      usd: costSummary?.last_7d_breakdown?.total_usd ?? costSummary?.last_7d_usd ?? 0,
      tokens: weekTotalTokens,
      valueColorClass: 'text-white',
    },
    {
      key: '30d',
      label: t('cost_view.month_spend'),
      usd: costSummary?.last_30d_breakdown?.total_usd ?? costSummary?.last_30d_usd ?? 0,
      tokens: monthTotalTokens,
      valueColorClass: 'text-white/90',
    },
  ];

  return (
    <div className={`flex flex-col h-full w-full text-start ${compact ? 'px-4 py-3 gap-2' : 'gap-3'}`}>
      <div className="flex items-center justify-between gap-2 shrink-0">
        <div className="min-w-0">
          <h2 className="text-[15.5px] font-bold text-white truncate">{t('cost_view.title')}</h2>
          <p className="text-[12px] text-white/50 truncate">{t('cost_view.basis_note')}</p>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          {selectedAgent && (
            <button
              type="button"
              onClick={() => setSelectedAgent(null)}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-sky-400/18 hover:bg-sky-400/28 text-[12px] font-semibold text-sky-200 transition-colors"
            >
              <span>{t('cost_view.filter_all')}</span>
              <X className="w-3 h-3" />
            </button>
          )}
          <button
            type="button"
            disabled={refreshing}
            onClick={() => void handleRefresh()}
            aria-label={t('common.refresh')}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 disabled:opacity-60 text-[12.5px] font-semibold text-white/80"
          >
            <RefreshCw className={`w-3 h-3 ${refreshing ? 'animate-spin' : ''}`} />
            <span>{t('common.refresh')}</span>
          </button>
          {compact && onClose && (
            <button
              type="button"
              onClick={onClose}
              aria-label={t('common.close')}
              className="w-6 h-6 rounded-full bg-white/10 hover:bg-white/20 flex items-center justify-center text-white/75"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>
      </div>

      {/* Interactive Time-Range KPI Strip */}
      <div className="grid grid-cols-4 gap-2 shrink-0" role="tablist" aria-label={t('cost_view.title')}>
        {rangeCards.map(({ key, label, usd, tokens, valueColorClass }) => {
          const isActive = selectedRange === key;
          return (
            <button
              key={key}
              type="button"
              role="tab"
              aria-selected={isActive}
              data-cost-range-tab={key}
              onClick={() => setSelectedRange(key)}
              className={`rounded-xl toprail-tile px-3 py-2 text-start transition-all cursor-pointer ${
                isActive
                  ? 'ring-1.5 ring-[var(--toprail-accent)]/85 bg-white/[0.11] shadow-[0_0_16px_rgba(45,212,191,0.16)]'
                  : 'hover:bg-white/[0.08] opacity-85 hover:opacity-100'
              }`}
            >
              <div className="flex items-center justify-between gap-1">
                <span className="text-[11.5px] text-white/60 truncate">{label}</span>
                {isActive && (
                  <span className="w-1.5 h-1.5 rounded-full bg-[var(--toprail-accent)] shrink-0" />
                )}
              </div>
              <div className={`text-[18.5px] font-bold tabular-nums ${valueColorClass}`}>
                {formatCurrencyUsd(usd, i18n.language)}
              </div>
              <span className="text-[11px] text-white/50 tabular-nums">
                {tokens > 0
                  ? `${formatCompactNumber(tokens, i18n.language)} tokens`
                  : t('usage_cost.badge_api_equiv_short')}
              </span>
            </button>
          );
        })}

        <div className="rounded-xl toprail-tile px-3 py-2">
          <div className="text-[11.5px] text-white/55">{t('cost_view.hourly_burn')}</div>
          <div className="text-[18.5px] font-bold tabular-nums text-amber-300">
            {t('usage_cost.burn_rate', {
              rate: formatCurrencyUsd(costSummary?.hourly_burn_rate_usd ?? 0, i18n.language),
            })}
          </div>
          <span
            data-cost-cache-hit="true"
            className="text-[11px] text-sky-300/85 font-semibold tabular-nums"
          >
            {t('cost_view.cache_hit_rate', { percent: cacheHitPercent })}
          </span>
        </div>
      </div>

      {/* Scrollable multi-agent quota & model/project tables */}
      <div className="flex-1 min-h-0 overflow-y-auto toprail-scroll pe-1 flex flex-col gap-3">
        {/* Smart-prioritized Agents strip (click to filter models) */}
        <div>
          <div className="flex items-center justify-between gap-2 mb-1.5">
            <div className="flex items-center gap-2 min-w-0">
              <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/45 shrink-0">
                {t('cost_view.agents_section')}
              </h3>
              <span className="px-2 py-0.5 rounded-full bg-white/[0.07] text-[10.5px] font-semibold text-white/60 truncate">
                {t('cost_view.range_active_hint', { range: activeRangeLabel })}
              </span>
            </div>

            {inactiveAgents.length > 0 && (
              <button
                type="button"
                data-cost-toggle-inactive="true"
                onClick={() => setShowInactiveAgents((v) => !v)}
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-white/[0.07] hover:bg-white/[0.14] text-[11px] font-semibold text-white/65 hover:text-white transition-colors shrink-0 cursor-pointer"
              >
                <span>
                  {showInactiveAgents
                    ? t('cost_view.hide_inactive_agents')
                    : t('cost_view.show_inactive_agents', { count: inactiveAgents.length })}
                </span>
                {showInactiveAgents ? (
                  <ChevronUp className="w-3 h-3" />
                ) : (
                  <ChevronDown className="w-3 h-3" />
                )}
              </button>
            )}
          </div>

          <div
            className={`grid gap-1.5 ${
              visibleAgentIds.length <= 4 ? 'grid-cols-4' : 'grid-cols-4'
            }`}
          >
            {visibleAgentIds.map((agentId) => {
              const snap = costSummary?.by_agent[agentId];
              const rangeEntry = rangeAgentMap.get(agentId);
              const accent = getAgentAccentColor(agentId);
              const isSelected = selectedAgent === agentId;
              const isInactive = inactiveAgents.includes(agentId);
              const activeWindows = (snap?.windows ?? [])
                .filter((w) => {
                  if (!w.resets_at) return true;
                  const ms = Date.parse(w.resets_at);
                  return Number.isNaN(ms) || ms > nowMs - 60_000;
                })
                .slice(0, 2);

              const displayCost = activeRangeBreakdown
                ? (rangeEntry?.cost_usd ?? 0)
                : (snap?.cost_today_usd ?? 0);
              const displayTokens = activeRangeBreakdown
                ? sumTokenTotals(rangeEntry?.tokens)
                : sumTokenTotals(snap?.tokens_today);

              return (
                <button
                  key={agentId}
                  type="button"
                  onClick={() => setSelectedAgent((prev) => (prev === agentId ? null : agentId))}
                  className={`rounded-xl toprail-tile px-2.5 py-2 flex flex-col gap-1.5 min-w-0 text-start transition-all cursor-pointer ${
                    isSelected
                      ? 'ring-1.5 ring-sky-400/75 bg-white/[0.11]'
                      : isInactive
                        ? 'opacity-65 hover:opacity-95 hover:bg-white/[0.08]'
                        : 'hover:bg-white/[0.08]'
                  }`}
                >
                  <div className="flex items-center gap-1.5 min-w-0">
                    <AgentBrandIcon agentId={agentId} size={13} dimmed={isInactive && !isSelected} />
                    <span className="text-[12px] font-semibold text-white truncate">
                      {agentName(agentId)}
                    </span>
                  </div>
                  <div className="flex items-baseline justify-between gap-1 min-w-0">
                    <span className="text-[13.5px] font-bold tabular-nums text-white/95 leading-none">
                      {displayCost > 0
                        ? formatCurrencyUsd(displayCost, i18n.language)
                        : displayTokens > 0
                          ? formatCompactNumber(displayTokens, i18n.language)
                          : '—'}
                    </span>
                    {displayCost > 0 && displayTokens > 0 && (
                      <span className="text-[10px] text-white/45 tabular-nums truncate">
                        {formatCompactNumber(displayTokens, i18n.language)}
                      </span>
                    )}
                  </div>

                  {activeWindows.length > 0 ? (
                    <div className="flex flex-col gap-1">
                      {activeWindows.map((w) => {
                        const rem = Math.max(0, Math.min(100, Math.round(100 - w.used_percent)));
                        const resetText = formatResetShort(w.resets_at);
                        const barColor =
                          agentId === 'antigravity' && w.id.startsWith('claude_')
                            ? getAgentAccentColor('claude_code')
                            : rem <= 15
                              ? 'var(--toprail-tone-danger)'
                              : rem <= 35
                                ? 'var(--toprail-tone-warn)'
                                : accent;
                        return (
                          <div key={w.id} className="flex flex-col gap-0.5">
                            <div className="flex items-center justify-between text-[10px] gap-1 tabular-nums">
                              <span className="text-white/70 font-medium whitespace-nowrap">
                                {formatWindowLabel(w, agentId)}
                                {resetText ? ` ${resetText}` : ''}
                              </span>
                              <span className="font-bold shrink-0" style={{ color: barColor }}>
                                {rem}%
                              </span>
                            </div>
                            <div className="h-1 rounded-full bg-white/10 overflow-hidden">
                              <div
                                className="h-full rounded-full transition-all duration-300"
                                style={{ width: `${rem}%`, backgroundColor: barColor }}
                              />
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  ) : (
                    <div className="text-[10.5px] text-white/45 mt-auto truncate">
                      {snap ? t(`cost_view.telemetry_sources.${snap.source}`) : t('common.no_data')}
                    </div>
                  )}
                </button>
              );
            })}
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3">
          {/* By Model (with Cost / Tokens ranking toggle, driven by selectedRange) */}
          <div className="rounded-xl toprail-tile p-2.5 flex flex-col gap-1.5">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-[12.5px] font-bold text-white/80 truncate">
                {t('cost_view.models_section')}
              </h3>
              <div className="inline-flex items-center rounded-full bg-white/[0.07] p-0.5 shrink-0">
                <button
                  type="button"
                  onClick={() => setModelSort('cost')}
                  className={`px-2 py-0.5 rounded-full text-[10.5px] font-semibold transition-colors ${
                    modelSort === 'cost'
                      ? 'bg-[var(--toprail-accent)] text-slate-950'
                      : 'text-white/65 hover:text-white'
                  }`}
                >
                  {t('cost_view.sort_by_cost')}
                </button>
                <button
                  type="button"
                  onClick={() => setModelSort('tokens')}
                  className={`px-2 py-0.5 rounded-full text-[10.5px] font-semibold transition-colors ${
                    modelSort === 'tokens'
                      ? 'bg-[var(--toprail-accent)] text-slate-950'
                      : 'text-white/65 hover:text-white'
                  }`}
                >
                  {t('cost_view.sort_by_tokens')}
                </button>
              </div>
            </div>

            {modelRows.length === 0 ? (
              <div className="text-[11.5px] text-white/40 py-4 text-center">
                {t('cost_view.empty_breakdown')}
              </div>
            ) : (
              modelRows.map((row) => {
                const rowTokens = sumTokenTotals(row.tokens);
                const val = modelSort === 'tokens' ? rowTokens : row.cost_usd;
                const pct = Math.max(2, Math.round((val / maxModelValue) * 100));
                const accent = getAgentAccentColor(row.agent_id);
                return (
                  <div key={`${row.agent_id}-${row.model}`} className="flex flex-col gap-0.5">
                    <div className="flex items-center justify-between text-[12px] gap-2">
                      <span className="flex items-center gap-1.5 min-w-0">
                        <AgentBrandIcon agentId={row.agent_id} size={11} />
                        <span className="font-mono text-white/90 truncate">{row.model}</span>
                      </span>
                      <span className="flex items-center gap-1.5 shrink-0 tabular-nums">
                        {modelSort === 'tokens' ? (
                          <>
                            <span className="text-[11px] text-white/45">
                              {formatCurrencyUsd(row.cost_usd, i18n.language)}
                            </span>
                            <span className="font-bold text-sky-300">
                              {formatCompactNumber(rowTokens, i18n.language)}
                            </span>
                          </>
                        ) : (
                          <>
                            <span className="text-[11px] text-white/45">
                              {formatCompactNumber(rowTokens, i18n.language)}
                            </span>
                            <span className="font-bold text-white">
                              {formatCurrencyUsd(row.cost_usd, i18n.language)}
                            </span>
                          </>
                        )}
                      </span>
                    </div>
                    <div className="h-1.5 rounded-full bg-white/8 overflow-hidden">
                      <div
                        className="h-full rounded-full transition-all duration-300"
                        style={{ width: `${pct}%`, backgroundColor: accent }}
                      />
                    </div>
                  </div>
                );
              })
            )}
          </div>

          {/* By Project */}
          <div className="rounded-xl toprail-tile p-2.5 flex flex-col gap-1.5">
            <h3 className="text-[12.5px] font-bold text-white/80">
              {t('cost_view.projects_section')}
            </h3>
            {projectRows.length === 0 ? (
              <div className="text-[11.5px] text-white/40 py-4 text-center">
                {t('cost_view.empty_breakdown')}
              </div>
            ) : (
              projectRows.map((row) => {
                const pct = Math.max(2, Math.round((row.cost_usd / maxProjectCost) * 100));
                return (
                  <div key={row.cwd} className="flex flex-col gap-0.5">
                    <div className="flex items-center justify-between text-[12px] gap-2">
                      <span className="font-semibold text-white/90 truncate">
                        {row.project_name}
                      </span>
                      <span className="text-[11px] text-white/50 tabular-nums shrink-0">
                        {t('cost_view.col_cache_read')}:{' '}
                        {formatCompactNumber(row.tokens.cache_read_tokens, i18n.language)}
                      </span>
                      <span className="font-bold tabular-nums text-emerald-300 shrink-0">
                        {formatCurrencyUsd(row.cost_usd, i18n.language)}
                      </span>
                    </div>
                    <div className="h-1.5 rounded-full bg-white/8 overflow-hidden">
                      <div
                        className="h-full rounded-full bg-emerald-400/80"
                        style={{ width: `${pct}%` }}
                      />
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
