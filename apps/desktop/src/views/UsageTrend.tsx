import { useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { AgentId, CostWindowBreakdown } from '@/types/protocol';
import type { SpeedDay, SpeedMode, SpeedStats } from '@/lib/speed';
import { usageTrend, type UsageRange } from '@/lib/usage';
import { useUsageFormat } from './SpendDetails';

interface Props {
  range: UsageRange;
  now: number;
  agent: AgentId | null;
  costs: CostWindowBreakdown;
  days: SpeedDay[];
  mode: SpeedMode;
  stats?: SpeedStats | null;
}

const bands = ['00–06', '06–12', '12–18', '18–24'];

/** Two aligned lanes, each with its own scale. No interpolation across
 * missing dates, no use of untimed output as a proxy for throughput. */
export function UsageTrend({ range, now, agent, costs, days, mode, stats }: Props) {
  const { t, i18n } = useTranslation();
  const { amount, count, compact, rate } = useUsageFormat();
  const [picked, setPicked] = useState('');
  const [metric, setMetric] = useState<'cost' | 'tokens'>('cost');
  const plot = useRef<HTMLDivElement>(null);
  const points = useMemo(() => usageTrend(range, now, agent, costs, days, mode, stats),
    [range, now, agent, costs, days, mode, stats]);
  const date = useMemo(() => new Intl.DateTimeFormat(i18n.language, { month: 'short', day: 'numeric' }), [i18n.language]);
  const label = (p: typeof points[number]) => range === 'today' ? bands[Number(p.key)] : date.format(p.stamp);
  const peak = Math.max(.000001, ...points.map(p => p[metric] ?? 0));
  const fastest = Math.max(.000001, ...points.map(p => p.rate ?? 0));
  const last = points.filter(p => !p.future).length - 1;
  if (last < 0 || !costs.by_time) return null;
  const current = points.find(p => p.key === picked && !p.future) ?? points[last];
  const value = (p: typeof current) => metric === 'tokens' ? compact(p.tokens)
    : amount(p.cost) + (p.partial && p.cost != null ? '*' : '');
  const title = metric === 'cost' ? t('usage.spend') : t('cost_view.col_tokens');
  return (
    <div className="tr-usage-trend">
      <header>
        <div className="tr-speed-tabs" role="group" aria-label={t('usage.trend')}>
          <button type="button" aria-pressed={metric === 'cost'} onClick={() => setMetric('cost')}>{t('usage.spend')}</button>
          <button type="button" aria-pressed={metric === 'tokens'} onClick={() => setMetric('tokens')}>Tokens</button>
        </div>
        <strong>{label(current)}</strong>
        <span>{t('speed.samples')} · {current.samples ? count(current.samples) : '—'}</span>
      </header>
      <div className="tr-trend-chart">
        <div className="tr-trend-values">
          <div><span>{title}</span><b>{value(current)}</b></div>
          <div><span>{t('speed.mean')} · tok/s</span><b>{rate(current.rate)}</b></div>
        </div>
        <div ref={plot} className="tr-trend-plot" role="group" aria-label={t('usage.trend')}>
          {points.map((p, index) => {
            const hint = [label(p), title + ' ' + value(p), rate(p.rate) + ' tok/s'].join(' · ');
            return (
              <button type="button" key={p.key} aria-label={hint} title={hint} disabled={p.future}
                aria-pressed={p === current} tabIndex={p === current ? 0 : -1}
                onMouseEnter={() => { if (!p.future) setPicked(p.key); }} onClick={() => setPicked(p.key)}
                onFocus={() => setPicked(p.key)}
                onKeyDown={e => {
                  const target = { ArrowLeft: index - 1, ArrowRight: index + 1, Home: 0, End: last }[e.key];
                  if (target == null) return;
                  e.preventDefault();
                  plot.current?.querySelectorAll('button')[Math.max(0, Math.min(last, target))]?.focus();
                }}>
                <span>{p[metric] != null && <i style={{ height: (p[metric] / peak * 100) + '%' }} />}</span>
                <span>{p.rate != null && <i style={{ height: (p.rate / fastest * 100) + '%' }} />}</span>
              </button>
            );
          })}
        </div>
        <div className="tr-trend-axis" aria-hidden>
          {range === 'today' ? bands.map(b => <span key={b}>{b}</span>) : <>
            <span>{label(points[0])}</span><span>{label(points[last])}</span>
          </>}
        </div>
      </div>
    </div>
  );
}
