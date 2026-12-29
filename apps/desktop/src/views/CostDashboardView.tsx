import { Fragment, useMemo, useState } from 'react';
import { Activity, ArrowDown, ArrowUp, ArrowUpRight, ChevronDown, ChevronRight, Coins, DatabaseZap, Folder, Layers3 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon } from '@/components/AgentIcons';
import { sumTokenTotals } from '@/lib/agentPriority';
import { plotPoints, type SpeedBreakdown, type SpeedDay, type SpeedMode, type SpeedStats, type SpeedTarget } from '@/lib/speed';
import { hitRatio, rankUsage, rankValue, scopedSpend, usageRows, type Dimension, type Ranking, type UsageRange } from '@/lib/usage';
import type { AgentId, CostWindowBreakdown, QuotaFocus } from '@/types/protocol';
import { UsageTrend } from './UsageTrend';
import { QuotaView } from './QuotaView';
import { TokenMix, useUsageFormat } from './SpendDetails';

interface Props {
  agent: AgentId | null;
  range: UsageRange;
  days: SpeedDay[];
  now: number;
  costs?: CostWindowBreakdown;
  burn?: number;
  data?: SpeedBreakdown;
  mode: SpeedMode;
  loading: boolean;
  onAgent: (id: AgentId) => void;
  onSpeed: (target?: SpeedTarget) => void;
  onQuota: (focus?: QuotaFocus) => void;
}

function Sparkline({ stats }: { stats?: SpeedStats }) {
  if (!stats || stats.recent.length < 2) return null;
  const path = plotPoints(stats.recent).map(p => p.x + ',' + p.y).join(' ');
  return (
    <svg className="tr-usage-spark" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden>
      <polygon points={'0,100 ' + path + ' 100,100'} fill="currentColor" opacity=".09" />
      <polyline points={path} fill="none" stroke="currentColor" strokeWidth="1.4" vectorEffect="non-scaling-stroke"
        strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

const dimensionLabels = { model: 'cost_view.col_model', agent: 'usage.agent', project: 'cost_view.col_project' } as const;
const rankLabels = { cost: 'usage.spend', tokens: 'cost_view.col_tokens', rate: 'tok/s', sessions: 'cost_view.col_sessions' } as const;

export function CostDashboardView({
  agent, costs, burn, data, mode, loading, onSpeed, onQuota, onAgent, range, days, now,
}: Props) {
  const { t } = useTranslation();
  const { count, amount, compact, ratio, rate } = useUsageFormat();
  const [mix, setMix] = useState(false);
  const [dimension, setDimension] = useState<Dimension>('model');
  const [by, setBy] = useState<Ranking>('cost');
  const [asc, setAsc] = useState(false);
  const [expanded, setExpanded] = useState<string>();
  const spend = scopedSpend(costs, agent);
  const total = spend && sumTokenTotals(spend.tokens);
  const estimate = spend?.unpriced && !spend.cost_usd ? undefined : spend?.cost_usd;
  const stats = data?.all;
  const summarySpeed = stats ? rate(stats.average) : loading ? '…' : '—';
  const rows = useMemo(() => rankUsage(usageRows(dimension, agent, costs, data), by, asc),
    [dimension, agent, costs, data, by, asc]);
  const sortIcon = asc ? <ArrowUp size={12} /> : <ArrowDown size={12} />;
  const changeDimension = (next: Dimension) => {
    if ((next === 'project' && by === 'rate') || (next !== 'project' && by === 'sessions')) {
      setBy('cost');
      setAsc(false);
    }
    setExpanded(undefined);
    setDimension(next);
  };

  return (
    <div className="tr-overview">
      <section className="tr-usage-metrics toprail-card">
        <button type="button" className="tr-usage-spend" title={t('usage.trend')} disabled={!spend}
          aria-expanded={!!spend && mix} onClick={() => setMix(v => !v)}>
          <span data-metric="cost">
            <small><Coins size={14} aria-hidden />{t('usage.spend')}</small>
            <b title={t('cost_view.col_cost')}>{amount(estimate)}{spend?.unpriced && '*'}</b>
          </span>
          <span data-metric="tokens" title={total != null ? count(total) + ' tok' : ''}>
            <small><Layers3 size={14} aria-hidden />{t('cost_view.col_tokens')}</small>
            <b>{compact(total)}</b>
          </span>
          <span data-metric="cache">
            <small><DatabaseZap size={14} aria-hidden />{t('usage.cache')}
              {spend && <ChevronDown className="tr-usage-expand" size={12} aria-hidden />}</small>
            <b data-cost-cache-hit>{ratio(hitRatio(spend?.tokens))}</b>
          </span>
        </button>
        <button type="button" data-metric="rate" title={t('speed.' + mode + '_hint')} onClick={() => onSpeed()}>
          <small><Activity size={14} aria-hidden />{t('speed.average')}<ArrowUpRight size={13} aria-hidden /></small>
          <b>{summarySpeed} <em>tok/s</em></b>
        </button>
        {mix && spend && costs && <>
          <UsageTrend key={JSON.stringify([agent, range])} range={range} now={now} agent={agent}
            costs={costs} days={days} mode={mode} stats={stats} />
          <TokenMix spend={spend} burn={burn} />
        </>}
      </section>
      {spend?.unpriced && !mix && <p className="tr-usage-partial">* {t('usage.partial')}</p>}
      <QuotaView agent={agent} onInspect={onQuota} />
      <section className="tr-usage-list" data-dimension={dimension}>
        <div className="tr-usage-row tr-usage-columns">
          <div className="tr-dimensions" role="group" aria-label={t('usage.breakdown')}>
            {(['model', 'agent', 'project'] as const).map(key => (
              <button key={key} type="button" aria-pressed={dimension === key}
                onClick={() => changeDimension(key)}>{t(dimensionLabels[key])}</button>
            ))}
          </div>
          {(['tokens', 'cost', dimension === 'project' ? 'sessions' : 'rate'] as const).map(key => (
            <button type="button" key={key} data-sort={key} aria-pressed={by === key}
              title={key === 'rate' ? t('speed.' + mode + '_hint') : undefined}
              onClick={() => { setBy(key); setAsc(key === by && !asc); }}>
              {key === 'rate' ? 'tok/s' : t(rankLabels[key])}
              {by === key && sortIcon}
            </button>
          ))}
        </div>
        {rows.map(row => {
          const { model, agent: id, project, speed, spend } = row;
          const name = id && t('agents.' + id, { defaultValue: id });
          const title = model?.model ?? project?.project_name ?? name;
          const open = !!project && row.key === expanded;
          const value = rankValue(row, 'cost');
          const tokens = rankValue(row, 'tokens');
          return (
            <Fragment key={row.key}>
              <button type="button" className="tr-usage-row" data-usage-row={title}
                aria-expanded={project ? open : undefined}
                title={project?.cwd || [name, model?.model, speed && t('speed.' + mode)].filter(Boolean).join(' · ')}
                onClick={() => {
                  if (project) setExpanded(open ? undefined : row.key);
                  else if (model) onSpeed(model);
                  else if (id) { changeDimension('model'); onAgent(id); }
                }}>
                <span className="tr-usage-name">
                  {id ? <AgentBrandIcon agentId={id} size={16} /> : <Folder size={16} aria-hidden />}
                  {model && <span className="sr-only">{name} · </span>}
                  <strong>{title || project?.cwd || '—'}</strong>
                </span>
                <span title={tokens != null ? count(tokens) + ' tok' : undefined}>{compact(tokens)}</span>
                <b title={spend?.unpriced ? t('usage.partial') : t('cost_view.col_cost')}>
                  {amount(value)}{spend?.unpriced && value != null && '*'}
                </b>
                {project ? <span>{count(project.session_count)}</span> :
                  <span className="tr-usage-rate" title={speed ? t('speed.samples') + ' · ' + count(speed.count) : t('speed.empty')}>
                    <Sparkline stats={speed} />{rate(speed?.average)}
                  </span>}
                {open ? <ChevronDown size={13} aria-hidden /> : <ChevronRight size={13} aria-hidden />}
              </button>
              {open && project && <TokenMix spend={project} />}
            </Fragment>
          );
        })}
        {!rows.length && <p className="tr-usage-blank">{t(loading ? 'common.loading' : 'cost_view.empty_breakdown')}</p>}
      </section>
    </div>
  );
}
