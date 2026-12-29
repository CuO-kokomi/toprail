import { useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon, getAgentShortName } from '@/components/AgentIcons';
import { formatCompactNumber } from '@/lib/format';
import { calendarSummary, dayKey, speedKey, type SpeedDay, type SpeedTarget } from '@/lib/speed';

interface Props {
  days: SpeedDay[];
  now: number;
  selected?: SpeedTarget;
  onSelect: (target?: SpeedTarget) => void;
}

export function ActivityHeatmap({ days, now, selected, onSelect }: Props) {
  const { t, i18n } = useTranslation();
  const filter = selected ? speedKey(selected) : '';
  const [metric, setMetric] = useState<'output' | 'requests'>('output');
  const [picked, setPicked] = useState('');
  const grid = useRef<HTMLDivElement>(null);
  const models = useMemo(() => {
    const options = new Map<string, SpeedTarget>();
    if (selected) options.set(speedKey(selected), selected);
    for (const row of days) options.set(speedKey(row), row);
    return [...options.values()].sort((a, b) => a.agent_id.localeCompare(b.agent_id) || a.model.localeCompare(b.model));
  }, [days, selected]);
  const { cells, total, active, longest, level } = useMemo(() => calendarSummary(
    filter ? days.filter(row => speedKey(row) === filter) : days, now, metric,
  ), [filter, days, now, metric]);
  const locale = i18n.language;
  const month = useMemo(() => new Intl.DateTimeFormat(locale, { month: 'short' }), [locale]);
  const weekday = useMemo(() => new Intl.DateTimeFormat(locale, { weekday: 'short' }), [locale]);
  const unit = t(metric === 'output' ? 'speed.output' : 'tasks.requests');
  const today = dayKey(new Date(now));
  const chosen = cells.find(c => c.date === picked && !c.future) ?? cells.find(c => c.date === today)!;
  const rows = [...chosen.rows].sort((a, b) => b[metric] - a[metric]);
  const values = (v: number) => metric === 'output'
    ? v.toLocaleString(locale) + ' tok' : unit + ' · ' + v.toLocaleString(locale);
  const arrows: Record<string, number> = { ArrowUp: -1, ArrowDown: 1, ArrowLeft: -7, ArrowRight: 7 };
  return <div className="tr-calendar">
    <div className="tr-cal-filter">
      <select aria-label={t('speed.models')} value={filter} onChange={ev => onSelect(models.find(m => speedKey(m) === ev.target.value))}>
        <option value="">{t('usage.allModels')}</option>
        {Array.from(new Set(models.map(m => m.agent_id))).map(id =>
          <optgroup key={id} label={getAgentShortName(id)}>
            {models.filter(m => m.agent_id === id).map(m =>
              <option key={speedKey(m)} value={speedKey(m)}>{getAgentShortName(id)} · {m.model}</option>)}
          </optgroup>)}
      </select>
      <div className="tr-speed-tabs">
        <button type="button" aria-pressed={metric === 'output'} onClick={() => setMetric('output')}>{t('speed.output')}</button>
        <button type="button" aria-pressed={metric === 'requests'} onClick={() => setMetric('requests')}>{t('tasks.requests')}</button>
      </div>
    </div>
    <article className="toprail-card tr-cal-card">
      <div className="tr-cal-metrics">
        <span title={values(total)}><b>{formatCompactNumber(total, locale)}</b> {metric === 'output' ? 'tok' : unit}</span>
        <span>{t('tasks.activeDays')} <b>{active}</b></span>
        <span>{t('tasks.longest')} <b>{longest}</b></span>
      </div>
      <div className="tr-cal-grid" ref={grid} role="group" aria-label={t('tasks.heatmap')}>
        {cells.map((c, i) => {
          if (i % 7 || c.future || i > 161 || (i && c.stamp.getDate() > 7)) return null;
          if (i === 0 && c.stamp.getDate() > 14) return null;
          return <small key={i} style={{ gridRow: 1, gridColumn: (2 + i / 7) + ' / span 3' }}>{month.format(c.stamp)}</small>;
        })}
        {[0, 2, 4, 6].map(i => <small key={'d' + i} style={{ gridRow: 2 + i, gridColumn: 1 }}>{weekday.format(cells[i].stamp)}</small>)}
        {cells.map((c, i) => {
          if (c.future) return null;
          const label = c.date + ' · ' + values(c.value);
          return <button type="button" key={c.date} title={label} aria-label={label}
            style={{ gridRow: 2 + i % 7, gridColumn: 2 + Math.floor(i / 7) }}
            data-day={c.date} data-level={level(c.value)} aria-pressed={chosen === c} tabIndex={chosen === c ? 0 : -1}
            onClick={() => setPicked(c.date)} onKeyDown={event => {
              const delta = arrows[event.key];
              if (delta == null) return;
              event.preventDefault();
              const next = cells[i + delta];
              if (!next || next.future) return;
              setPicked(next.date);
              grid.current?.querySelector<HTMLButtonElement>('[data-day="' + next.date + '"]')?.focus();
            }} />;
        })}
      </div>
      <div className="tr-cal-legend">
        <span>{unit}</span>
        {t('tasks.less')}{[0, 1, 2, 3, 4].map(n => <i key={n} data-level={n} />)}{t('tasks.moreHeat')}
      </div>
    </article>
    <div className="tr-cal-day" aria-live="polite"><strong>{chosen.date}</strong><span>{values(chosen.value)}</span></div>
    {rows.map(row => <div key={speedKey(row)} className="tr-cal-row">
      <AgentBrandIcon agentId={row.agent_id} size={15} /><span title={row.model}>{row.model}</span>
      <i><i style={{ width: (100 * row[metric] / Math.max(1, chosen.value)) + '%' }} /></i>
      <b>{values(row[metric])}</b>
    </div>)}
    {!rows.length && <small>{t('common.no_data')}</small>}
  </div>;
}
