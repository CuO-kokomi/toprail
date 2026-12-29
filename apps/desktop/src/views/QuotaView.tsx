import { ArrowUpRight, Clock3, RefreshCw } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon } from '@/components/AgentIcons';
import { getQuotaHealthTier } from '@/components/StatusVisuals';
import { liveSubscriptionWindows } from '@/lib/capsule';
import { useQuotaLabels } from '@/lib/useQuotaLabels';
import { useHudStore } from '@/stores/hudStore';
import type { QuotaFocus } from '@/types/protocol';

interface Props {
  focus: QuotaFocus;
  onDetails: () => void;
}

export function QuotaView({ focus, onDetails }: Props) {
  const { t } = useTranslation();
  const { costSummary, nowMs, refreshUsage } = useHudStore();
  const [refreshing, setRefreshing] = useState(false);
  const { formatWindowLabel, formatReset } = useQuotaLabels(nowMs);
  const { agentId, windowId, windowIds } = focus;
  const agent = t(`agents.${agentId}`, { defaultValue: agentId });
  const snapshot = costSummary?.by_agent[agentId];
  const windows = liveSubscriptionWindows(agentId, snapshot, nowMs);
  const refresh = async () => {
    if (refreshing) return;
    setRefreshing(true);
    try {
      await refreshUsage(agentId);
    } finally {
      setRefreshing(false);
    }
  };

  return (
    <section className="tr-quota-view toprail-scroll">
      <header>
        <h2>{t('usage_cost.remaining_title')}</h2>
        <button type="button" onClick={onDetails}>
          {t('usage_cost.open_dashboard')} <ArrowUpRight size={15} aria-hidden />
        </button>
      </header>
      <div className="tr-quota-agent">
        <AgentBrandIcon agentId={agentId} size={19} />
        <strong>{agent}</strong>
        <span>{snapshot?.plan_tier}</span>
        <button
          type="button"
          disabled={refreshing}
          title={t('usage_cost.refresh_agent', { agent })}
          aria-label={t('usage_cost.refresh_agent', { agent })}
          onClick={() => void refresh()}
        >
          <RefreshCw size={14} aria-hidden className={refreshing ? 'animate-spin' : ''} />
        </button>
      </div>
      {windowIds.map((id, index) => {
        const w = windows.find((candidate) => candidate.id === id);
        if (!w) return <p key={id}>{t('usage_cost.no_quota_data')}</p>;
        const value = Math.max(0, Math.min(100, 100 - w.used_percent));
        const { tier } = getQuotaHealthTier(value);
        const label = formatWindowLabel(w);
        const reset = formatReset(w.resets_at);
        return (
          <article key={id} data-selected={windowId === id} data-period={index} data-tier={tier}>
            <div>
              <span>{label}</span>
              <strong>{Math.round(value)}%</strong>
            </div>
            <div
              role="meter"
              aria-label={label}
              aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(value)}
            >
              <i style={{ width: `${value}%` }} />
            </div>
            {reset !== '—' && (
              <small>
                <Clock3 size={12} aria-hidden />
                {reset === t('usage_cost.reset_soon') ? reset : t('usage_cost.resets_in', { time: reset })}
              </small>
            )}
          </article>
        );
      })}
    </section>
  );
}
