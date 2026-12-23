import { useMemo, useState } from 'react';
import { RefreshCw, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon, getAgentAccentColor } from '@/components/AgentIcons';
import {
  formatCompactNumber,
  formatCurrencyUsd,
  formatQuotaResetParts,
} from '@/lib/format';
import { PRIMARY_AGENT_IDS } from '@/lib/mockData';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId, QuotaWindow, TokenTotals } from '@/types/protocol';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
}

function sumTokens(tokens: TokenTotals | undefined): number {
  if (!tokens) return 0;
  return (
    tokens.input_tokens +
    tokens.output_tokens +
    tokens.cache_read_tokens +
    tokens.cache_write_tokens +
    tokens.reasoning_tokens
  );
}

export function CostDashboardView({ compact = false, onClose }: ViewProps) {
  const { t, i18n } = useTranslation();
  const { costSummary, nowMs, refreshUsage } = useHudStore();

  const [selectedAgent, setSelectedAgent] = useState<AgentId | null>(null);
  const [modelSort, setModelSort] = useState<'cost' | 'tokens'>('cost');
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
        return `${prefix}${t('usage_cost.window_hours', { hours: w.kind.hours })}`;
      case 'rolling_days':
        return `${prefix}${t('usage_cost.window_days', { days: w.kind.days })}`;
      case 'daily':
        return `${prefix}${t('usage_cost.window_daily')}`;
      case 'monthly':
        return `${prefix}${t('usage_cost.window_monthly')}`;
      case 'model_pool':
        return `${prefix}${
          w.kind.pool_key.endsWith('5h')
            ? t('usage_cost.window_hours', { hours: 5 })
            : t('usage_cost.window_days', { days: 7 })
        }`;
      case 'custom':
      default:
        return `${prefix}${t('usage_cost.window_custom')}`;
    }
  };

  const formatReset = (resetsAt: string | null): string => {
    const parts = formatQuotaResetParts(resetsAt, nowMs);
    switch (parts.kind) {
      case 'none':
        return '';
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

  const handleRefresh = async () => {
    if (refreshing) return;
    setRefreshing(true);
    try {
      await refreshUsage(selectedAgent ?? undefined);
    } finally {
      setRefreshing(false);
    }
  };

  const todayTotalTokens = sumTokens(costSummary?.today_tokens);
  const weekTotalTokens = sumTokens(costSummary?.last_7d_tokens);
  const cacheHitPercent = useMemo(() => {
    const t7 = costSummary?.last_7d_tokens;
    if (!t7) return 0;
    const denom = t7.input_tokens + t7.cache_read_tokens + t7.cache_write_tokens;
    if (denom <= 0) return 0;
    return Math.round((t7.cache_read_tokens / denom) * 100);
  }, [costSummary?.last_7d_tokens]);

  const modelRows = useMemo(() => {
    const base = (costSummary?.by_model ?? []).filter(
      (row) => !selectedAgent || row.agent_id === selectedAgent,
    );
    return [...base].sort((a, b) =>
      modelSort === 'tokens'
        ? sumTokens(b.tokens) - sumTokens(a.tokens)
        : b.cost_usd - a.cost_usd,
    );
  }, [costSummary?.by_model, modelSort, selectedAgent]);

  const maxModelValue = Math.max(
    0.01,
    ...modelRows.map((m) => (modelSort === 'tokens' ? sumTokens(m.tokens) : m.cost_usd)),
  );

  const projectRows = costSummary?.by_project ?? [];
  const maxProjectCost = Math.max(0.01, ...projectRows.map((p) => p.cost_usd));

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

      {/* KPI Strip */}
      <div className="grid grid-cols-4 gap-2 shrink-0">
        <div className="rounded-xl toprail-tile px-3 py-2">
          <div className="text-[11.5px] text-white/55">{t('cost_view.today_spend')}</div>
          <div className="text-[18.5px] font-bold tabular-nums text-emerald-300">
            {formatCurrencyUsd(costSummary?.today_usd ?? 0, i18n.language)}
          </div>
          <span className="text-[11px] text-white/50 tabular-nums">
            {todayTotalTokens > 0
              ? `${formatCompactNumber(todayTotalTokens, i18n.language)} tokens`
              : t('usage_cost.badge_api_equiv_short')}
          </span>
        </div>
        <div className="rounded-xl toprail-tile px-3 py-2">
          <div className="text-[11.5px] text-white/55">{t('cost_view.week_spend')}</div>
          <div className="text-[18.5px] font-bold tabular-nums text-white">
            {formatCurrencyUsd(costSummary?.last_7d_usd ?? 0, i18n.language)}
          </div>
          <span className="text-[11px] text-white/50 tabular-nums">
            {formatCompactNumber(weekTotalTokens, i18n.language)} tokens
          </span>
        </div>
        <div className="rounded-xl toprail-tile px-3 py-2">
          <div className="text-[11.5px] text-white/55">{t('cost_view.month_spend')}</div>
          <div className="text-[18.5px] font-bold tabular-nums text-white/90">
            {formatCurrencyUsd(costSummary?.last_30d_usd ?? 0, i18n.language)}
          </div>
          <span className="text-[11px] text-amber-300/80 font-semibold">
            {t('usage_cost.badge_api_equiv')}
          </span>
        </div>
        <div className="rounded-xl toprail-tile px-3 py-2">
          <div className="text-[11.5px] text-white/55">{t('cost_view.hourly_burn')}</div>
          <div className="text-[18.5px] font-bold tabular-nums text-amber-300">
            {t('usage_cost.burn_rate', {
              rate: formatCurrencyUsd(costSummary?.hourly_burn_rate_usd ?? 0, i18n.language),
            })}
          </div>
          <span className="text-[11px] text-sky-300/85 font-semibold tabular-nums">
            {t('cost_view.cache_hit_rate', { percent: cacheHitPercent })}
          </span>
        </div>
      </div>

      {/* Scrollable multi-agent quota & model/project tables */}
      <div className="flex-1 min-h-0 overflow-y-auto toprail-scroll pe-1 flex flex-col gap-3">
        {/* Equal 5-agent quota & telemetry strip (click to filter models) */}
        <div>
          <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/45 mb-1.5">
            {t('cost_view.agents_section')}
          </h3>
          <div className="grid grid-cols-5 gap-1.5">
            {PRIMARY_AGENT_IDS.map((agentId) => {
              const snap = costSummary?.by_agent[agentId];
              const accent = getAgentAccentColor(agentId);
              const isSelected = selectedAgent === agentId;
              const activeWindows = (snap?.windows ?? [])
                .filter((w) => {
                  if (!w.resets_at) return true;
                  const ms = Date.parse(w.resets_at);
                  return Number.isNaN(ms) || ms > nowMs - 60_000;
                })
                .slice(0, 2);
              const snapTokens = sumTokens(snap?.tokens_today);

              return (
                <button
                  key={agentId}
                  type="button"
                  onClick={() => setSelectedAgent((prev) => (prev === agentId ? null : agentId))}
                  className={`rounded-xl toprail-tile px-2.5 py-2 flex flex-col gap-1.5 min-w-0 text-start transition-all cursor-pointer ${
                    isSelected
                      ? 'ring-1.5 ring-sky-400/75 bg-white/[0.11]'
                      : 'hover:bg-white/[0.08]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-1 min-w-0">
                    <span className="flex items-center gap-1.5 min-w-0">
                      <AgentBrandIcon agentId={agentId} size={13} />
                      <span className="text-[12px] font-semibold text-white truncate">
                        {agentName(agentId)}
                      </span>
                    </span>
                    <span className="text-[11.5px] font-bold tabular-nums text-white/90 shrink-0">
                      {snap?.cost_today_usd != null && snap.cost_today_usd > 0
                        ? formatCurrencyUsd(snap.cost_today_usd, i18n.language)
                        : snapTokens > 0
                          ? formatCompactNumber(snapTokens, i18n.language)
                          : '—'}
                    </span>
                  </div>

                  {activeWindows.length > 0 ? (
                    <div className="flex flex-col gap-1">
                      {activeWindows.map((w) => {
                        const rem = Math.max(0, Math.min(100, Math.round(100 - w.used_percent)));
                        const resetText = formatReset(w.resets_at);
                        const barColor =
                          agentId === 'antigravity' && w.id.startsWith('claude_')
                            ? getAgentAccentColor('claude_code')
                            : rem <= 15
                              ? '#fb7185'
                              : rem <= 35
                                ? '#fbbf24'
                                : accent;
                        return (
                          <div key={w.id} className="flex flex-col gap-0.5">
                            <div className="flex items-center justify-between text-[10px] gap-1">
                              <span className="text-white/65 font-medium truncate">
                                {formatWindowLabel(w, agentId)}
                                {resetText ? ` · ${resetText}` : ''}
                              </span>
                              <span
                                className="font-bold tabular-nums shrink-0"
                                style={{ color: barColor }}
                              >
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
                    <div className="text-[10.5px] text-white/45 truncate mt-auto">
                      {snap ? t(`cost_view.telemetry_sources.${snap.source}`) : t('common.no_data')}
                    </div>
                  )}
                </button>
              );
            })}
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3">
          {/* By Model (with Cost / Tokens ranking toggle) */}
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
                const rowTokens = sumTokens(row.tokens);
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
