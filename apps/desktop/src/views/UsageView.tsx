import { useLayoutEffect, useMemo, useRef, useState } from 'react';
import { Activity, CalendarDays, Gauge, Info, LayoutGrid, RefreshCw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { ALL_SUPPORTED_AGENT_IDS } from '@/lib/agentPriority';
import { agentSpeeds, speedKey, type SpeedMode, type SpeedTarget } from '@/lib/speed';
import { usageWindow, type UsageRange } from '@/lib/usage';
import { useSpeedReport } from '@/lib/useSpeedReport';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId, QuotaFocus, UsageFocus } from '@/types/protocol';
import { ActivityHeatmap } from './ActivityHeatmap';
import { CostDashboardView } from './CostDashboardView';
import { QuotaView } from './QuotaView';
import { TokenSpeedView } from './TokenSpeedView';
import './speed.css';
import './usage.css';

const sections = [
  ['overview', 'usage.overview', LayoutGrid],
  ['quota', 'usage_cost.mode_quota', Gauge],
  ['speed', 'overlay.tabs.speed', Activity],
  ['calendar', 'tasks.heatmap', CalendarDays],
] as const;
type Section = typeof sections[number][0];

interface Props {
  compact?: boolean;
  initialSpeed?: boolean;
  focus?: UsageFocus;
}

/** A single shared time window, agent and speed method. Quota is always
 * live, calendar is always 26 local weeks; neither mutates the report range. */
export function UsageView({ compact = false, initialSpeed, focus }: Props) {
  const { t, i18n } = useTranslation();
  const summary = useHudStore(s => s.costSummary);
  const agents = useHudStore(s => s.agents);
  const refreshUsage = useHudStore(s => s.refreshUsage);
  const initialQuota = focus && 'windowId' in focus ? focus : undefined;
  const [page, setPage] = useState<Section>(initialQuota ? 'quota' : initialSpeed ? 'speed' : 'overview');
  const [range, setRange] = useState<UsageRange>(focus && 'range' in focus ? focus.range : 'week');
  const [agent, setAgent] = useState<AgentId | null>(focus?.agentId ?? null);
  const [quota, setQuota] = useState<QuotaFocus | undefined>(initialQuota);
  const [method, setMethod] = useState<SpeedMode>();
  const [model, setModel] = useState<SpeedTarget>();
  const [help, setHelp] = useState(false);
  const [updating, setUpdating] = useState(false);
  const [costError, setCostError] = useState(false);
  const body = useRef<HTMLDivElement>(null);
  const timed = page === 'overview' || page === 'speed';
  const requested = timed ? range : page === 'calendar' ? 'calendar' : null;
  const { report, loading, failed, refresh } = useSpeedReport(requested);
  const costs = usageWindow(summary, range);
  const generation = useMemo(() => agentSpeeds(report?.generation, agent), [report, agent]);
  const request = useMemo(() => agentSpeeds(report?.request, agent), [report, agent]);
  const mode = method ?? (!generation?.all && request?.all ? 'request' : 'generation');
  const data = mode === 'generation' ? generation : request;
  const other = mode === 'generation' ? request : generation;
  const updated = report?.updated_at_ms ?? (summary && Date.parse(summary.updated_at));
  const agentIds = useMemo(() => Array.from(new Set([
    ...Object.keys(summary?.by_agent ?? {}),
    ...(summary?.last_30d_breakdown?.by_agent.map(a => a.agent_id) ?? []),
    ...agents.filter(a => a.installed).map(a => a.id),
    ...Object.keys(report?.request.by_agent ?? {}), ...Object.keys(report?.generation.by_agent ?? {}),
    ...(report?.days.map(d => d.agent_id) ?? []),
    ...ALL_SUPPORTED_AGENT_IDS, ...(agent ? [agent] : []),
  ])), [agents, agent, report, summary]);
  const days = useMemo(() => agent ? report?.days.filter(d => d.agent_id === agent) : report?.days, [report, agent]);
  const selectedKey = model ? speedKey(model) : '';
  const selectedSpend = model ? costs?.by_model.find(m => speedKey(m) === selectedKey) : undefined;

  const navigate = (next: Section) => {
    setHelp(false);
    setPage(next);
  };
  const changeAgent = (id: AgentId | null) => {
    setAgent(id);
    setModel(undefined);
    setQuota(undefined);
  };
  const openSpeed = (target?: SpeedTarget) => {
    setModel(target);
    // Respect an explicit method. Only auto-select the other clock for
    // a row when there was no manual choice.
    if (!method && target && data && other) {
      const match = (item: SpeedTarget) => speedKey(item) === speedKey(target);
      if (!data.models.some(match) && other.models.some(match)) {
        setMethod(mode === 'generation' ? 'request' : 'generation');
      }
    }
    navigate('speed');
  };
  const openQuota = (next?: QuotaFocus) => {
    if (next) changeAgent(next.agentId);
    setQuota(next);
    navigate('quota');
  };
  const reload = async () => {
    if (requested) refresh.current();
    if (page !== 'overview' && page !== 'quota') return;
    setUpdating(true);
    try {
      setCostError(!await refreshUsage(agent ?? undefined));
    } finally {
      setUpdating(false);
    }
  };

  useLayoutEffect(() => {
    body.current?.scrollTo(0, 0);
  }, [page, agent, range, mode, help, selectedKey]);

  return (
    <section className="tr-speed tr-usage" data-section={page} data-compact={compact} data-speed-mode={mode}>
      <header>
        <div className="tr-speed-title">
          <h2>{t('overlay.tabs.cost')}</h2>
          <button type="button" className="tr-speed-icon" aria-pressed={help} title={t('usage.method')}
            aria-label={t('usage.method')} onClick={() => setHelp(v => !v)}><Info size={14} aria-hidden /></button>
        </div>
        <select aria-label={t('usage.agent')} value={agent ?? ''} onChange={e => changeAgent(e.target.value || null)}>
          <option value="">{t('cost_view.filter_all')}</option>
          {agentIds.map(id => <option key={id} value={id}>{t('agents.' + id, { defaultValue: id })}</option>)}
        </select>
        {timed ? (
          <div className="tr-speed-tabs" role="group" aria-label={t('speed.range')}>
            {(['today', 'week', 'month'] as const).map(r => (
              <button type="button" key={r} aria-pressed={range === r} data-speed-range={r}
                onClick={() => setRange(r)}>{t('speed.' + r)}</button>
            ))}
          </div>
        ) : <span className="tr-usage-scope">{t(page === 'calendar' ? 'tasks.weeks' : 'usage.live')}</span>}
        <button type="button" className="tr-speed-icon" disabled={loading || updating}
          aria-label={t('common.refresh')} title={updated ? t('speed.updated', {
            time: new Date(updated).toLocaleTimeString(i18n.language),
          }) : t('common.refresh')} onClick={() => void reload()}>
          <RefreshCw size={14} aria-hidden className={loading || updating ? 'animate-spin' : ''} />
        </button>
      </header>

      <div className="tr-usage-nav">
        <nav aria-label={t('overlay.tabs.cost')}>
          {sections.map(([id, label, Icon]) => (
            <button type="button" data-usage-tab={id} key={id} aria-current={page === id ? 'page' : undefined}
              onClick={() => navigate(id)}><Icon size={14} aria-hidden />{t(label)}</button>
          ))}
        </nav>
        {timed && <div className="tr-speed-tabs" role="group" aria-label={t('speed.method')}>
          {(['generation', 'request'] as const).map(item => (
            <button type="button" key={item} aria-pressed={mode === item} data-speed-mode-choice={item}
              title={t('speed.' + item + '_hint')} onClick={() => setMethod(item)}>
              {t('speed.' + item)}
            </button>
          ))}
        </div>}
      </div>
      <div className="tr-speed-body toprail-scroll" ref={body} aria-busy={loading || updating}>
        {help && <div className="tr-speed-help">
          {page === 'overview' && <p>{t('usage.scope')}</p>}
          {page === 'quota' && <p>{t('usage.quotaHint')}</p>}
          {page === 'calendar' && <p>{t('tasks.heatHint')}</p>}
          {timed && <><p>{t('speed.formula')}</p><p>{t('speed.' + mode + '_hint')}</p></>}
        </div>}
        {costError && (page === 'overview' || page === 'quota') && <p className="tr-speed-notice" role="alert">{t('tasks.loadFailed')}</p>}
        {failed && <p className="tr-speed-notice" role="alert">{t('speed.failed')}</p>}
        {!!report?.skipped_files && <p className="tr-speed-notice">{t('speed.skipped', { count: report.skipped_files })}</p>}
        {timed && <div hidden={page !== 'overview'}>
          <CostDashboardView costs={costs} agent={agent} data={data} mode={mode} loading={loading}
            range={range} days={days ?? []} now={summary ? Date.parse(summary.updated_at) : Date.now()}
            burn={!agent ? summary?.hourly_burn_rate_usd : undefined}
            onAgent={changeAgent} onSpeed={openSpeed} onQuota={openQuota} />
        </div>}
        {page === 'quota' && <QuotaView agent={agent} focus={quota} />}
        {page !== 'overview' && loading && !report && <p className="tr-speed-empty" role="status">{t('common.loading')}</p>}
        {page === 'calendar' && days && report && <ActivityHeatmap days={days} now={report.updated_at_ms}
          selected={model} onSelect={setModel} />}
        {page === 'speed' && <TokenSpeedView range={range} mode={mode} setChoice={setMethod}
          data={data} alternate={other} selected={model} setSelected={setModel} spend={selectedSpend} />}
      </div>
    </section>
  );
}
