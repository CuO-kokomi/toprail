import { useState } from 'react';
import { ChartNoAxesColumn, ChevronDown, ChevronUp } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { getAgentShortName } from '@/components/AgentIcons';
import { bandRate, speedKey, type SpeedModel, type SpeedStats } from '@/lib/speed';

interface Props {
  stats: SpeedStats;
  models: SpeedModel[];
  selected: string;
  fmt: (n: number) => string;
}

const hours = ['00–06', '06–12', '12–18', '18–24'];

export function SpeedAnalysis({ stats, models, selected, fmt }: Props) {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState(false);
  const [left, setLeft] = useState('');
  const [right, setRight] = useState('');
  const a = models.find(m => speedKey(m) === (left || selected)) ?? models[0];
  const b = models.find(m => speedKey(m) === right && m !== a) ?? models.find(m => m !== a);
  const wait = (s: SpeedStats) => s.first_ms == null ? '—' :
    '≈' + (s.first_ms / 1000).toLocaleString(i18n.language, { maximumFractionDigits: 2 }) + ' s';
  const spread = (s: SpeedStats) => s.count < 2 ? '—' : fmt(s.p10) + '–' + fmt(s.p90);
  const peak = Math.max(...stats.bands.map(band => bandRate(band) ?? 0), 1);
  const selector = (m: SpeedModel, label: string, change: (key: string) => void) => (
    <select aria-label={t('speed.models') + ' ' + label} value={speedKey(m)}
      onChange={ev => change(ev.target.value)} title={getAgentShortName(m.agent_id) + ' · ' + m.model}>
      {models.map(o => <option key={speedKey(o)} value={speedKey(o)} disabled={label === 'B' && a === o}>
        {getAgentShortName(o.agent_id)} · {o.model}
      </option>)}
    </select>
  );
  return <section className="tr-analysis">
    <button type="button" onClick={() => setOpen(!open)} aria-expanded={open}>
      <ChartNoAxesColumn size={14} /><strong>{t('tasks.analysis')}</strong>
      <span>{t('tasks.first')} <b>{wait(stats)}</b></span>
      <span>P10–P90 <b>{spread(stats)}</b></span>
      {open ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
    </button>
    {open && <div className="tr-analysis-body toprail-card">
      <h3>{t('tasks.bands')} · tok/s</h3>
      <div className="tr-analysis-bands">
        {stats.bands.map((band, i) => {
          const rate = bandRate(band);
          return <div key={i} title={t('speed.samples') + ' · ' + band.count}>
            <small>{hours[i]}</small><b>{rate == null ? '—' : fmt(rate)}</b>
            <i><i style={{ width: ((rate ?? 0) * 100 / peak) + '%' }} /></i>
          </div>;
        })}
      </div>
      {a && b && <div className="tr-analysis-table">
        <h3>{t('tasks.compare')}</h3>
        {selector(a, 'A', setLeft)}{selector(b, 'B', setRight)}
        {([
          [t('speed.mean') + ' · tok/s', (s: SpeedStats) => fmt(s.average)],
          [t('speed.median'), (s: SpeedStats) => fmt(s.median)],
          ['P10–P90', spread],
          [t('tasks.first'), wait],
          [t('speed.samples'), (s: SpeedStats) => s.count.toLocaleString(i18n.language)],
        ] as const).map(([label, show]) => [
          <span key={label + 'label'}>{label}</span>,
          <b key={label + 'left'}>{show(a.stats)}</b>, <b key={label + 'right'}>{show(b.stats)}</b>,
        ])}
      </div>}
      <small>{t('tasks.firstHint', { value: stats.paired })}</small>
    </div>}
  </section>;
}
