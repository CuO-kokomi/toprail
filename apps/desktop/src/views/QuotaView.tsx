import { ArrowUpRight, ChevronRight, Clock3, Gauge } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon } from '@/components/AgentIcons';
import { getQuotaHealthTier } from '@/components/StatusVisuals';
import { liveSubscriptionWindows, longQuotaWindow, quotaPeriod } from '@/lib/capsule';
import { useQuotaLabels } from '@/lib/useQuotaLabels';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId, AgentUsageSnapshot, QuotaFocus, QuotaWindow } from '@/types/protocol';
import { QuotaForecast } from './QuotaForecast';

interface Props {
  agent: AgentId | null;
  focus?: QuotaFocus;
  onInspect?: (focus?: QuotaFocus) => void;
}

const remaining = (w: QuotaWindow) => Math.max(0, Math.min(100, 100 - w.used_percent));
function pool(w: QuotaWindow) {
  if (w.id.startsWith('gemini_')) return 'Gemini';
  if (w.id.startsWith('claude_')) return 'Claude';
  return '';
}

function QuotaMeter({ snapshot, quota, now, compact, selected }: {
  snapshot: AgentUsageSnapshot; quota: QuotaWindow; now: number; compact: boolean; selected: boolean;
}) {
  const { t } = useTranslation();
  const { formatWindowLabel, formatReset } = useQuotaLabels(now);
  const value = remaining(quota);
  const { tier } = getQuotaHealthTier(value);
  const period = quotaPeriod(quota);
  const label = [pool(quota), compact && period ? period : formatWindowLabel(quota)].filter(Boolean).join(' · ');
  const reset = formatReset(quota.resets_at);
  const resetLabel = reset === '—' ? '' :
    reset === t('usage_cost.reset_soon') ? reset : t('usage_cost.resets_in', { time: reset });
  const title = t('usage_cost.remaining_tooltip', { label, remaining: Math.round(value), used: Math.round(100 - value) });
  return (
    <div className="tr-quota-meter" data-selected={selected} data-tier={tier}
      data-period={longQuotaWindow(quota) ? 'long' : 'short'}
      title={[title, resetLabel].filter(Boolean).join(' · ')}>
      <div className="tr-quota-label"><span>{label}</span><strong>{Math.round(value)}%</strong></div>
      <div role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(value)}>
        <i style={{ width: value + '%' }} />
      </div>
      {!compact && <>
        {resetLabel && (
          <small><Clock3 size={12} aria-hidden />{resetLabel}</small>
        )}
        <QuotaForecast agent={snapshot.agent_id} quota={quota} updated={snapshot.updated_at} now={now} />
      </>}
    </div>
  );
}

/** Quotas are live subscription windows, independent of the historical range.
 * Show the most constrained pool first, but keep every pool in the detail view. */
export function QuotaView({ agent, focus, onInspect }: Props) {
  const { t } = useTranslation();
  const now = useHudStore(state => state.nowMs);
  const snapshots = useHudStore(state => state.costSummary?.by_agent);
  const groups = Object.values(snapshots ?? {}).flatMap(snapshot => {
    const id = snapshot.agent_id;
    if (agent && id !== agent) return [];
    const windows = liveSubscriptionWindows(id, snapshot, now);
    if (!windows.length) return [];
    const low = windows.reduce((a, b) => remaining(b) < remaining(a) ? b : a);
    return [{ id, snapshot, windows, low }];
  }).sort((a, b) => remaining(a.low) - remaining(b.low) || a.id.localeCompare(b.id));
  const limited = !!onInspect;
  const missing = focus && !groups.some(g => g.id === focus.agentId && g.windows.some(w => w.id === focus.windowId));
  if (!groups.length) {
    if (limited) return null;
    return (
      <div className="tr-speed-empty">
        <Gauge size={25} aria-hidden /><strong>{t('usage_cost.no_quota_data')}</strong>
        <p>{t('usage_cost.no_quota_hint')}</p>
      </div>
    );
  }
  return (
    <div className="tr-quota-view" data-preview={limited}>
      {limited && <div className="tr-usage-subhead">
        <h3>{t('usage.live')}</h3>
        <button type="button" onClick={() => onInspect()}>
          {t('tasks.forecast')}{groups.length > 2 && ' · ' + groups.length}<ChevronRight size={14} aria-hidden />
        </button>
      </div>}
      {!limited && missing && <p className="tr-speed-notice">{t('usage_cost.no_quota_data')}</p>}
      <div className="tr-quota-groups">
        {(limited ? groups.slice(0, 2) : groups).map(({ id, snapshot, windows, low }) => {
          const title = t('agents.' + id, { defaultValue: id });
          const priority = focus?.agentId === id ? focus.windowIds : [];
          const ordered = priority.length
            ? [...windows].sort((a, b) => Number(priority.includes(b.id)) - Number(priority.includes(a.id))) : windows;
          const preview = windows.filter(w => pool(w) === pool(low));
          const pair = preview.slice(0, 2);
          if (!pair.includes(low)) pair[1] = low;
          const Tag = onInspect ? 'button' : 'section';
          return (
            <Tag className="tr-quota-group" key={id} data-agent={id}
              {...(onInspect ? {
                type: 'button' as const,
                onClick: () => onInspect({ agentId: id, windowId: low.id, windowIds: pair.map(w => w.id) }),
              } : {})}>
              <div className="tr-quota-agent">
                <AgentBrandIcon agentId={id} size={16} />
                <strong>{title}</strong>
                {snapshot.plan_tier && <span>{snapshot.plan_tier}</span>}
                {limited ? <ArrowUpRight size={14} aria-hidden /> :
                  <small>{t('cost_view.telemetry_sources.' + snapshot.source)}</small>}
              </div>
              <div className="tr-quota-meters">
                {(limited ? pair : ordered).map(w => <QuotaMeter key={w.id} compact={limited}
                  selected={focus?.agentId === id && focus.windowId === w.id}
                  snapshot={snapshot} quota={w} now={now} />)}
              </div>
            </Tag>
          );
        })}
      </div>
    </div>
  );
}
