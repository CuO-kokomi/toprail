import { agentSpeeds } from '@/lib/speed';
import { scopedSpend, usageWindow, type UsageRange } from '@/lib/usage';
import { useSpeedReport } from '@/lib/useSpeedReport';
import { liveSubscriptionWindows } from '@/lib/capsule';
import './usageMini.css';
import { useEffect, useMemo, useRef, useState } from 'react';
import { ArrowUpRight, ChartNoAxesCombined, RefreshCw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import {
  AgentBrandIcon,
  getAgentAccentColor,
  getAgentShortName,
} from '@/components/AgentIcons';
import {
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
  formatUsdCompact,
} from '@/lib/format';
import { useHudStore } from '@/stores/hudStore';
import { useQuotaLabels } from '@/lib/useQuotaLabels';
import type { AgentId, CostBasis } from '@/types/protocol';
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
  const [fleetCost, setFleetCost] = useState(true);
  const all = viewMode === 'cost' && fleetCost;

  const dockAgents = useMemo(() => {
    const useful = getUsefulUsageDockAgents({ agents, fleet, costSummary, nowMs });
    if (manualPickRef.current && !useful.includes(selectedUsageAgent)) {
      return [selectedUsageAgent, ...useful];
    }
    return useful;
  }, [agents, costSummary, fleet, nowMs, selectedUsageAgent]);
  const dockCount = dockAgents.length + Number(viewMode === 'cost');
  const isScrollableDock = dockCount > 7;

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

  const { formatWindowLabel, formatReset } = useQuotaLabels(nowMs);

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
  const allWindows = liveSubscriptionWindows(selectedUsageAgent, snapshot, nowMs);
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
      title={all ? t('overlay.tabs.cost') : shortAgentName}
      icon={all ? <ChartNoAxesCombined size={14} /> : <AgentBrandIcon agentId={selectedUsageAgent} size={14} />}
      headerRight={
        <button
          type="button"
          onClick={() => setViewMode((m) => (m === 'quota' ? 'cost' : 'quota'))}
          title={viewMode === 'quota' ? t('overlay.tabs.cost') : t('usage_cost.switch_to_quota')}
          className="tr-mini-switch"
          data-no-drag="true"
        >
          {t(viewMode === 'quota' ? 'usage_cost.mode_cost' : 'usage_cost.mode_quota')}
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
                    <button type="button" key={w.id} data-no-drag="true"
                      className="rounded-xl hover:bg-white/10" aria-label={shortAgentName + ' · ' + label + ' · ' + t('tasks.forecast')}
                      onClick={() => void openFeatureView('cost', false, { quotaFocus: {
                        agentId: selectedUsageAgent, windowId: w.id, windowIds: visibleWindows.map(window => window.id),
                      } })}>
                      <QuotaRing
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
                    </button>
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
          <UsageMini agent={all ? null : selectedUsageAgent} />
        )}

        {/* Smart-prioritized useful-agent switcher bar (scrollable without shrinking if > 5) */}
        <div
          data-usage-agent-dock="true"
          data-dense={dockCount === 6 || dockCount === 7}
          className={`flex items-center gap-1 shrink-0 pt-0.5 ${
            isScrollableDock ? 'overflow-x-auto toprail-scroll' : ''
          }`}
        >
          {viewMode === 'cost' && (
            <button type="button" data-no-drag="true" aria-label={t('cost_view.filter_all')}
              title={t('cost_view.filter_all')} aria-pressed={all} className="tr-mini-fleet"
              onClick={() => setFleetCost(true)}><ChartNoAxesCombined size={13} aria-hidden /></button>
          )}
          {dockAgents.map((agentId) => {
            const selected = !all && selectedUsageAgent === agentId;
            const hasData = hasUsageTelemetry(costSummary?.by_agent[agentId], nowMs);
            const tint = getAgentAccentColor(agentId);
            return (
              <button
                key={agentId}
                type="button"
                data-no-drag="true"
                onClick={() => {
                  manualPickRef.current = true;
                  setFleetCost(false);
                  setSelectedUsageAgent(agentId);
                }}
                aria-pressed={selected}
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

function UsageMini({ agent }: { agent: AgentId | null }) {
  const { t, i18n } = useTranslation();
  const cost = useHudStore(state => state.costSummary);
  const open = useHudStore(state => state.openFeatureView);
  const active = useHudStore(state => state.expanded && state.inlineMode === 'widgets');
  const [range, setRange] = useState<UsageRange>('week');
  const { report, loading, failed } = useSpeedReport(active ? range : null);
  const generation = agentSpeeds(report?.generation, agent)?.all;
  const stats = generation ?? agentSpeeds(report?.request, agent)?.all;
  const spend = scopedSpend(usageWindow(cost, range), agent);
  const tokens = spend && sumTokenTotals(spend.tokens);
  const focus = { quotaFocus: { range, agentId: agent } };
  const speed = stats?.average.toLocaleString(i18n.language, { maximumFractionDigits: 1 });
  return (
    <div className="tr-usage-mini" data-no-drag="true">
      <div role="group" aria-label={t('speed.range')}>
        {(['today', 'week', 'month'] as const).map(period => {
          const entry = scopedSpend(usageWindow(cost, period), agent);
          const price = entry?.unpriced && !entry.cost_usd ? undefined : entry?.cost_usd;
          const key = period === 'week' ? '7d' : period === 'month' ? '30d' : 'today';
          const label = t('usage_cost.' + (key === 'today' ? key : 'last_' + key) + '_label');
          const full = price == null ? '—' : formatCurrencyUsd(price, i18n.language);
          return (
            <button type="button" key={key} data-cost-tile={key} aria-pressed={range === period}
              title={label + ' · ' + full + (entry?.unpriced ? ' · ' + t('usage.partial') : '')}
              onClick={() => setRange(period)}>
              <span>{label}</span>
              <b data-cost-value={key}>{price == null ? '—' : formatUsdCompact(price) + (entry?.unpriced ? '*' : '')}</b>
            </button>
          );
        })}
      </div>
      <div className="tr-mini-values">
        <span title={tokens == null ? t('common.no_data') : tokens.toLocaleString(i18n.language) + ' tok'}>
          {tokens == null ? '—' : formatCompactNumber(tokens, i18n.language)} tok
        </span>
        <button type="button" onClick={() => void open('speed', false, focus)}
          title={failed ? t('speed.failed') : t('overlay.tabs.speed') + ' · ' + t(generation ? 'speed.generation' : 'speed.request')}>
          {speed ?? (loading ? '…' : '—')} tok/s
        </button>
      </div>
      <button type="button" className="tr-mini-open" onClick={() => void open('cost', false, focus)}>
        {t('usage_cost.open_dashboard')}<ArrowUpRight size={12} aria-hidden />
      </button>
    </div>
  );
}
