import { RefreshCw, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon, getAgentAccentColor } from '@/components/AgentIcons';
import { formatCompactNumber, formatCurrencyUsd } from '@/lib/format';
import { PRIMARY_AGENT_IDS } from '@/lib/mockData';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId } from '@/types/protocol';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
}

export function CostDashboardView({ compact = false, onClose }: ViewProps) {
  const { t, i18n } = useTranslation();
  const { costSummary, refreshUsage } = useHudStore();

  const agentName = (id: AgentId) => {
    const key = `agents.${id}`;
    const v = t(key);
    return v === key ? id : v;
  };

  const maxModelCost = Math.max(
    0.01,
    ...(costSummary?.by_model.map((m) => m.cost_usd) ?? [1]),
  );
  const maxProjectCost = Math.max(
    0.01,
    ...(costSummary?.by_project.map((p) => p.cost_usd) ?? [1]),
  );

  return (
    <div className={`flex flex-col h-full w-full text-start ${compact ? 'px-4 py-3 gap-2' : 'gap-3'}`}>
      <div className="flex items-center justify-between gap-2 shrink-0">
        <div className="min-w-0">
          <h2 className="text-[15.5px] font-bold text-white truncate">{t('cost_view.title')}</h2>
          <p className="text-[12px] text-white/50 truncate">{t('cost_view.basis_note')}</p>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => void refreshUsage()}
            aria-label={t('common.refresh')}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 text-[12.5px] font-semibold text-white/80"
          >
            <RefreshCw className="w-3 h-3" />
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
          <span className="text-[11px] text-amber-300/85 font-semibold">
            {t('usage_cost.badge_api_equiv')}
          </span>
        </div>
        <div className="rounded-xl toprail-tile px-3 py-2">
          <div className="text-[11.5px] text-white/55">{t('cost_view.week_spend')}</div>
          <div className="text-[18.5px] font-bold tabular-nums text-white">
            {formatCurrencyUsd(costSummary?.last_7d_usd ?? 0, i18n.language)}
          </div>
          <span className="text-[11px] text-white/45 tabular-nums">
            {formatCompactNumber(
              (costSummary?.last_7d_tokens.input_tokens ?? 0) +
                (costSummary?.last_7d_tokens.output_tokens ?? 0) +
                (costSummary?.last_7d_tokens.cache_read_tokens ?? 0) +
                (costSummary?.last_7d_tokens.cache_write_tokens ?? 0) +
                (costSummary?.last_7d_tokens.reasoning_tokens ?? 0),
              i18n.language,
            )}
          </span>
        </div>
        <div className="rounded-xl toprail-tile px-3 py-2">
          <div className="text-[11.5px] text-white/55">{t('cost_view.month_spend')}</div>
          <div className="text-[18.5px] font-bold tabular-nums text-white/90">
            {formatCurrencyUsd(costSummary?.last_30d_usd ?? 0, i18n.language)}
          </div>
          <span className="text-[11px] text-white/45">{t('usage_cost.badge_api_equiv')}</span>
        </div>
        <div className="rounded-xl toprail-tile px-3 py-2">
          <div className="text-[11.5px] text-white/55">{t('cost_view.hourly_burn')}</div>
          <div className="text-[18.5px] font-bold tabular-nums text-amber-300">
            {t('usage_cost.burn_rate', {
              rate: formatCurrencyUsd(costSummary?.hourly_burn_rate_usd ?? 0, i18n.language),
            })}
          </div>
          <span className="text-[11px] text-sky-300/85 font-semibold">
            {t('usage_cost.badge_subscription')}
          </span>
        </div>
      </div>

      {/* Scrollable multi-agent telemetry & model/project tables */}
      <div className="flex-1 min-h-0 overflow-y-auto toprail-scroll pe-1 flex flex-col gap-3">
        {/* Equal 5-agent strip */}
        <div>
          <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/45 mb-1.5">
            {t('cost_view.agents_section')}
          </h3>
          <div className="grid grid-cols-5 gap-1.5">
            {PRIMARY_AGENT_IDS.map((agentId) => {
              const snap = costSummary?.by_agent[agentId];
              const accent = getAgentAccentColor(agentId);
              const firstWin = snap?.windows[0];
              const remaining = firstWin ? Math.max(0, Math.round(100 - firstWin.used_percent)) : null;
              const snapTokens = snap
                ? snap.tokens_today.input_tokens +
                  snap.tokens_today.output_tokens +
                  snap.tokens_today.cache_read_tokens +
                  snap.tokens_today.cache_write_tokens +
                  snap.tokens_today.reasoning_tokens
                : 0;
              return (
                <div
                  key={agentId}
                  className="rounded-xl toprail-tile px-2.5 py-2 flex flex-col gap-1 min-w-0"
                >
                  <div className="flex items-center gap-1.5 min-w-0">
                    <AgentBrandIcon agentId={agentId} size={13} />
                    <span className="text-[12.5px] font-semibold text-white truncate">
                      {agentName(agentId)}
                    </span>
                  </div>
                  <div className="text-[14.5px] font-bold tabular-nums text-white">
                    {snap?.cost_today_usd != null && snap.cost_today_usd > 0
                      ? formatCurrencyUsd(snap.cost_today_usd, i18n.language)
                      : snapTokens > 0
                        ? formatCompactNumber(snapTokens, i18n.language)
                        : '—'}
                  </div>
                  <div className="flex items-center justify-between text-[11px] text-white/50">
                    <span className="truncate">
                      {snap ? t(`cost_view.telemetry_sources.${snap.source}`) : t('common.no_data')}
                    </span>
                    {remaining !== null && (
                      <span className="font-bold tabular-nums" style={{ color: accent }}>
                        {remaining}%
                      </span>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <div className="grid grid-cols-2 gap-3">
          {/* By Model */}
          <div className="rounded-xl toprail-tile p-2.5 flex flex-col gap-1.5">
            <h3 className="text-[12.5px] font-bold text-white/80">{t('cost_view.models_section')}</h3>
            {(costSummary?.by_model ?? []).map((row) => {
              const pct = Math.round((row.cost_usd / maxModelCost) * 100);
              const accent = getAgentAccentColor(row.agent_id);
              return (
                <div key={`${row.agent_id}-${row.model}`} className="flex flex-col gap-0.5">
                  <div className="flex items-center justify-between text-[12.5px] gap-2">
                    <span className="flex items-center gap-1.5 min-w-0">
                      <AgentBrandIcon agentId={row.agent_id} size={11} />
                      <span className="font-mono text-white/90 truncate">{row.model}</span>
                    </span>
                    <span className="font-bold tabular-nums text-white shrink-0">
                      {formatCurrencyUsd(row.cost_usd, i18n.language)}
                    </span>
                  </div>
                  <div className="h-1.5 rounded-full bg-white/8 overflow-hidden">
                    <div
                      className="h-full rounded-full"
                      style={{ width: `${pct}%`, backgroundColor: accent }}
                    />
                  </div>
                </div>
              );
            })}
          </div>

          {/* By Project */}
          <div className="rounded-xl toprail-tile p-2.5 flex flex-col gap-1.5">
            <h3 className="text-[12.5px] font-bold text-white/80">{t('cost_view.projects_section')}</h3>
            {(costSummary?.by_project ?? []).map((row) => {
              const pct = Math.round((row.cost_usd / maxProjectCost) * 100);
              return (
                <div key={row.cwd} className="flex flex-col gap-0.5">
                  <div className="flex items-center justify-between text-[12.5px] gap-2">
                    <span className="font-semibold text-white/90 truncate">{row.project_name}</span>
                    <span className="text-[11.5px] text-white/50 tabular-nums shrink-0">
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
            })}
          </div>
        </div>
      </div>
    </div>
  );
}
