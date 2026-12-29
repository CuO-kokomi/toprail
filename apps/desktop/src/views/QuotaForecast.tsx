import { longQuotaWindow } from '@/lib/capsule';
import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { estimateQuota, type QuotaPoint } from '@/lib/activity';
import { tauriBridge } from '@/lib/tauriBridge';
import type { AgentId, QuotaWindow } from '@/types/protocol';

interface Props { agent: AgentId; quota: QuotaWindow; updated?: string; now: number }

export function QuotaForecast({ agent, quota, updated, now }: Props) {
  const { t, i18n } = useTranslation();
  const weekly = longQuotaWindow(quota);
  const [result, setResult] = useState<{ key: string; points?: QuotaPoint[] }>();
  const reset = quota.resets_at ? Date.parse(quota.resets_at) : null;
  const key = JSON.stringify([agent, quota.id, reset]);
  const used = quota.used_percent;
  useEffect(() => {
    let active = true;
    void tauriBridge.quotaHistory(agent, quota.id)
      .then(points => { if (active) setResult({ key, points }); })
      .catch(() => { if (active) setResult({ key }); });
    return () => { active = false; };
  }, [agent, quota.id, key, used, updated]);
  const points = result?.key === key ? result.points : undefined;
  const forecast = useMemo(() => estimateQuota(points ?? [], used, reset, now, weekly), [points, used, reset, now, weekly]);
  if (used >= 100) return null;
  const minutes = (ms: number) => {
    const unit = ms >= 86400000 ? 'day' : ms >= 3600000 ? 'hour' : 'minute';
    const size = unit === 'day' ? 86400000 : unit === 'hour' ? 3600000 : 60000;
    return new Intl.NumberFormat(i18n.language, { style: 'unit', unit, unitDisplay: 'short',
      maximumFractionDigits: unit === 'minute' ? 0 : 1 }).format(Math.max(1, ms / size));
  };
  if (!forecast) {
    return <small className="tr-forecast">
      {t('tasks.forecast')} · {result?.key !== key ? t('common.loading') : points
        ? t('tasks.collect', { time: minutes((weekly ? 60 : 10) * 60000) }) : t('tasks.loadFailed')}
    </small>;
  }
  const { history, perHour, span, marginMs, remainingMs } = forecast;
  const first = history[0];
  const delta = history[history.length - 1].used - first.used;
  const line = history.map(p => (1 + (p.at - first.at) * 94 / span) + ',' + (24 - (p.used - first.used) * 21 / delta)).join(' ');
  const warn = marginMs != null && marginMs > 0;
  const rate = perHour.toLocaleString(i18n.language, { maximumFractionDigits: 2 });
  return <div className="tr-forecast" data-warn={warn}>
    <svg viewBox="0 0 96 28" width="80" height="26" aria-hidden>
      <polygon points={'1,27 ' + line + ' 95,27'} fill="currentColor" opacity=".11" />
      <polyline points={line} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
    <div>
      <b>{t(marginMs != null && marginMs <= 0 ? 'tasks.enough' : 'tasks.exhaust', { time: minutes(remainingMs) })}</b>
      <small>{t('tasks.rate', { time: minutes(span), value: rate })}</small>
    </div>
  </div>;
}
