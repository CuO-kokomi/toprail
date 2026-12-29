import { useEffect, useId, useMemo, useRef, useState } from 'react';
import { Activity, ChevronLeft, ChevronRight, Info, RefreshCw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { AgentBrandIcon } from '@/components/AgentIcons';
import { formatCompactNumber } from '@/lib/format';
import { isTauriRuntime, tauriBridge } from '@/lib/tauriBridge';
import {
  plotPoints, pointRate, speedKey, speedSelection,
  type SpeedMode, type SpeedPoint, type SpeedRange, type SpeedReport, type SpeedTarget,
} from '@/lib/speed';
import './speed.css';

function useSpeedReport(range: SpeedRange) {
  const [result, setResult] = useState<{ range: SpeedRange; report: SpeedReport }>();
  const [failed, setFailed] = useState(false);
  const [loading, setLoading] = useState(true);
  const refresh = useRef<() => void>(() => {});

  useEffect(() => {
    let active = true;
    let busy = false;
    const load = async (background = false) => {
      if (!active || busy || (background && document.hidden)) return;
      busy = true;
      try {
        // The native palette can be hidden without unmounting its WebView.
        if (background && isTauriRuntime() && !await getCurrentWindow().isVisible()) return;
        if (!active) return;
        if (!background) setLoading(true);
        const report = await tauriBridge.getTokenSpeeds(range);
        if (active) {
          setResult({ range, report });
          setFailed(false);
        }
      } catch {
        if (active) setFailed(true);
      } finally {
        busy = false;
        if (active) setLoading(false);
      }
    };
    setFailed(false);
    refresh.current = () => void load();
    const onShow = () => void load(true);
    const timer = isTauriRuntime() ? window.setInterval(onShow, 15000) : undefined;
    document.addEventListener('visibilitychange', onShow);
    // Let an immediate unmount (e.g. StrictMode) cancel the initial scan.
    queueMicrotask(() => void load());
    return () => {
      active = false;
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', onShow);
    };
  }, [range]);

  return { report: result?.range === range ? result.report : undefined, loading, failed, refresh };
}

function SpeedTrend({ points, format }: { points: SpeedPoint[]; format: (n: number) => string }) {
  const { t, i18n } = useTranslation();
  const [cursor, setCursor] = useState<number | null>(null);
  const fill = useId().replace(/:/g, '');
  const plot = useMemo(() => plotPoints(points), [points]);
  const path = plot.map(p => p.x + ',' + p.y).join(' ');
  const last = plot.length - 1;
  const index = Math.min(cursor ?? last, last);
  const point = points[index];
  const xy = plot[index];
  const time = new Date(point.at_ms).toLocaleString(i18n.language, {
    month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit',
  });
  const label = [t('agents.' + point.agent_id), point.model, time, format(xy.rate) + ' tok/s'].join(' · ');
  return (
    <div className="tr-speed-trend">
      <div className="tr-speed-trend-top">
        <span>{cursor === null ? t('speed.recent', { count: points.length }) : (
          <><AgentBrandIcon agentId={point.agent_id} size={14} />{time}</>
        )}</span>
        <b>{format(xy.rate)} tok/s</b>
      </div>
      <div className="tr-speed-chart" role="slider" tabIndex={0}
        aria-label={t('speed.trend')} aria-valuemin={1} aria-valuemax={points.length}
        aria-valuenow={index + 1} aria-valuetext={label} title={label}
        onPointerMove={event => {
          const rect = event.currentTarget.getBoundingClientRect();
          setCursor(Math.max(0, Math.min(last, Math.round((event.clientX - rect.left) * last / rect.width))));
        }}
        onPointerLeave={() => setCursor(null)} onBlur={() => setCursor(null)}
        onKeyDown={event => {
          let target = index;
          switch (event.key) {
            case 'ArrowLeft': case 'ArrowDown': target--; break;
            case 'ArrowRight': case 'ArrowUp': target++; break;
            case 'Home': target = 0; break;
            case 'End': target = last; break;
            default: return;
          }
          event.preventDefault();
          setCursor(Math.max(0, Math.min(last, target)));
        }}
      >
        <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
          <defs>
            <linearGradient id={fill} x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="currentColor" stopOpacity=".24" />
              <stop offset="100%" stopColor="currentColor" stopOpacity=".015" />
            </linearGradient>
          </defs>
          {[16, 53, 90].map(y => (
            <line key={y} x1="0" y1={y} x2="100" y2={y} stroke="currentColor" opacity=".22"
              strokeDasharray="2 4" vectorEffect="non-scaling-stroke" />
          ))}
          {points.length > 1 && (
            <>
              <polygon points={'0,100 ' + path + ' 100,100'} fill={'url(#' + fill + ')'} />
              <polyline points={path} fill="none" stroke="currentColor" strokeWidth="1.85" strokeLinejoin="round"
                strokeLinecap="round" vectorEffect="non-scaling-stroke" />
            </>
          )}
        </svg>
        <i style={{ left: xy.x + '%', top: xy.y + '%' }} />
      </div>
    </div>
  );
}

export function TokenSpeedView({ compact = false }: { compact?: boolean }) {
  const { t, i18n } = useTranslation();
  const [range, setRange] = useState<SpeedRange>('week');
  const [choice, setChoice] = useState<SpeedMode>();
  const [selected, setSelected] = useState<SpeedTarget>();
  const modelKey = selected ? speedKey(selected) : '';
  const [help, setHelp] = useState(false);
  const { report, loading, failed, refresh } = useSpeedReport(range);
  const mode = choice ?? (report && !report.generation.all && report.request.all ? 'request' : 'generation');
  const data = report?.[mode];
  const stats = speedSelection(data, selected);
  const nf = useMemo(() => new Intl.NumberFormat(i18n.language, {
    minimumFractionDigits: 1, maximumFractionDigits: 1,
  }), [i18n.language]);
  const fmt = (v: number) => v < .05 ? '<0.1' : nf.format(v);
  const count = (n: number) => n.toLocaleString(i18n.language);
  const peak = data?.models[0]?.stats.average || 1;
  const updated = report && new Date(report.updated_at_ms).toLocaleTimeString(i18n.language);
  const other: SpeedMode = mode === 'request' ? 'generation' : 'request';
  const otherStats = speedSelection(report?.[other], selected);
  const requestOnly = !selected && report && mode === 'generation'
    ? report.request.models.filter(m => !speedSelection(data, m)).length : 0;
  const backButton = useRef<HTMLButtonElement>(null);
  const selectedRow = useRef<HTMLButtonElement>(null);
  const previousModel = useRef('');
  const scroll = useRef<HTMLDivElement>(null);

  useEffect(() => {
    scroll.current?.scrollTo(0, 0);
  }, [range, mode, help]);

  useEffect(() => {
    if (modelKey) {
      backButton.current?.focus({ preventScroll: true });
    } else if (previousModel.current) {
      selectedRow.current?.focus({ preventScroll: true });
      selectedRow.current?.scrollIntoView({ block: 'nearest' });
    }
    previousModel.current = modelKey;
  }, [modelKey]);

  return (
    <section className="tr-speed" data-compact={compact} data-speed-mode={mode} aria-busy={loading}>
      <header>
        <div className="tr-speed-title">
          <h2>{t('overlay.tabs.speed')}</h2>
          <button type="button" className="tr-speed-icon" aria-pressed={help}
            title={t('speed.method')} aria-label={t('speed.method')} onClick={() => setHelp(v => !v)}>
            <Info size={14} aria-hidden />
          </button>
        </div>
        <div className="tr-speed-tabs" role="group" aria-label={t('speed.method')}>
          {(['generation', 'request'] as const).map(item => (
            <button type="button" key={item} aria-pressed={mode === item} data-speed-mode-choice={item}
              title={t('speed.' + item + '_hint')} onClick={() => setChoice(item)}>
              {t('speed.' + item)}
            </button>
          ))}
        </div>
        <div className="tr-speed-tabs" role="group" aria-label={t('speed.range')}>
          {(['today', 'week', 'month'] as const).map(r => (
            <button type="button" key={r} aria-pressed={range === r} data-speed-range={r}
              onClick={() => setRange(r)}>{t('speed.' + r)}</button>
          ))}
        </div>
        <button type="button" className="tr-speed-icon" disabled={loading}
          aria-label={t('common.refresh')} title={updated ? t('speed.updated', { time: updated }) : t('common.refresh')}
          onClick={() => refresh.current()}>
          <RefreshCw size={14} aria-hidden className={loading ? 'animate-spin' : ''} />
        </button>
      </header>

      <div className="tr-speed-body toprail-scroll" ref={scroll}>
        {selected && (
          <button type="button" className="tr-speed-back" ref={backButton} onClick={() => setSelected(undefined)}>
            <ChevronLeft size={15} aria-hidden />{t('speed.models')}
            <AgentBrandIcon agentId={selected.agent_id} size={16} />
            <span className="sr-only">{t('agents.' + selected.agent_id)}</span>
            <strong>{selected.model}</strong>
          </button>
        )}
        {help && (
          <div className="tr-speed-help">
            <p>{t('speed.formula')}</p>
            <p>{t('speed.' + mode + '_hint')}</p>
          </div>
        )}
        {failed && <p role="alert" className="tr-speed-notice">{t('speed.failed')}</p>}
        {!!report?.skipped_files && (
          <p className="tr-speed-notice">{t('speed.skipped', { count: report.skipped_files })}</p>
        )}
        {!report && !failed && <p role="status" className="tr-speed-empty">{t('common.loading')}</p>}
        {data && !stats && (
          <div className="tr-speed-empty">
            <Activity size={26} aria-hidden />
            <strong>{t('speed.empty')}</strong>
            <p>{t(otherStats ? 'speed.' + mode + '_hint' : 'speed.requirements')}</p>
            {otherStats && (
              <button type="button" onClick={() => setChoice(other)}>
                {t('speed.' + other)} · {t('speed.samples')} {count(otherStats.count)}
              </button>
            )}
          </div>
        )}
        {stats && data && (
          <>
            <article className="tr-speed-summary toprail-card">
              <div className="tr-speed-mean">
                <span>{t('speed.average')}</span>
                <div><span aria-hidden>≈</span><strong>{fmt(stats.average)}</strong><small>tok/s</small></div>
              </div>
              <SpeedTrend key={modelKey + mode + range} points={stats.recent} format={fmt} />
              <div className="tr-speed-facts">
                <span>{t('speed.samples')} <b>{count(stats.count)}</b></span>
                <span title={count(stats.output_tokens) + ' tok'}>{t('speed.output')} <b>{formatCompactNumber(stats.output_tokens, i18n.language)}</b></span>
                <span>{t('speed.median')} <b>{fmt(stats.median)}</b></span>
                <span>P90 <b>{fmt(stats.p90)}</b></span>
              </div>
            </article>
            {!selected ? (
              <div className="tr-speed-list">
                <div className="tr-speed-columns" aria-hidden="true">
                  <span>{t('speed.models')}</span><span>{t('speed.samples')}</span>
                  <span>{t('speed.mean')} · tok/s</span><span>{t('speed.median')}</span><span>P90</span>
                </div>
                {data.models.map(model => (
                  <button type="button" key={speedKey(model)} className="tr-speed-columns" data-speed-model={model.model}
                    ref={previousModel.current === speedKey(model) ? selectedRow : undefined}
                    title={t('agents.' + model.agent_id) + ' · ' + model.model}
                    onClick={() => {
                      setChoice(mode);
                      setSelected({ agent_id: model.agent_id, model: model.model });
                      scroll.current?.scrollTo(0, 0);
                    }}>
                    <span><AgentBrandIcon agentId={model.agent_id} size={17} />
                      <span className="sr-only">{t('agents.' + model.agent_id)}</span>
                      <strong>{model.model}</strong>
                    </span>
                    <span>{count(model.stats.count)}</span>
                    <b><span className="tr-speed-bar"><i style={{ width: 100 * model.stats.average / peak + '%' }} /></span>
                      {fmt(model.stats.average)}</b>
                    <span>{fmt(model.stats.median)}</span><span>{fmt(model.stats.p90)}</span>
                    <ChevronRight aria-hidden size={14} />
                  </button>
                ))}
                {requestOnly > 0 && (
                  <button type="button" className="tr-speed-more" onClick={() => setChoice('request')}>
                    {t('speed.request_only', { count: requestOnly })}<ChevronRight size={14} aria-hidden />
                  </button>
                )}
              </div>
            ) : (
              <div className="tr-speed-list" data-detail="true">
                <div className="tr-speed-columns">
                  <span>{t('speed.recent', { count: stats.recent.length })}</span>
                  <span>{t('speed.output')}</span><span>{t('speed.elapsed')}</span><span>tok/s</span>
                </div>
                {stats.recent.slice().reverse().map((p, i) => (
                  <div key={i} className="tr-speed-columns" data-speed-point>
                    <span>{new Date(p.at_ms).toLocaleString(i18n.language, {
                      month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit', second: '2-digit',
                    })}</span>
                    <span>{count(p.output_tokens)}</span>
                    <span>{fmt(p.duration_ms / 1000)} s</span>
                    <b>{fmt(pointRate(p))}</b>
                  </div>
                ))}
              </div>
            )}
          </>
        )}
      </div>
    </section>
  );
}
