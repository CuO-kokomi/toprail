import { useEffect, useMemo, useState } from 'react';
import { ArrowUpRight, ChevronRight, Play, Search, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon, getAgentAccentColor } from '@/components/AgentIcons';
import { getSessionAgentFilterIds } from '@/lib/agentPriority';
import {
  formatCompactNumber,
  formatCurrencyUsd,
  formatRelativeTime,
  projectPastelColor,
} from '@/lib/format';
import { tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId, SessionHistoryEntry } from '@/types/protocol';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
  onReview?: () => void;
}

export function SessionManagerView({ compact = false, onClose, onReview }: ViewProps) {
  const { t, i18n } = useTranslation();
  const { recentSessions, nowMs, resumeSession, focusSession, fleet } = useHudStore();
  const pending = fleet.pending_approvals[0];

  const [queryText, setQueryText] = useState('');
  const [agentFilter, setAgentFilter] = useState<AgentId | null>(null);
  const [projectFilter, setProjectFilter] = useState<string | null>(null);
  const [results, setResults] = useState<SessionHistoryEntry[]>(recentSessions);

  useEffect(() => {
    let active = true;
    const handle = setTimeout(() => {
      void tauriBridge
        .searchSessions({
          text: queryText.trim() || null,
          agent_id: agentFilter,
          project_name: projectFilter,
          limit: 50,
          offset: 0,
        })
        .then((rows) => {
          if (active) setResults(rows);
        });
    }, 100);
    return () => {
      active = false;
      clearTimeout(handle);
    };
  }, [queryText, agentFilter, projectFilter, recentSessions]);

  const projects = useMemo(
    () => Array.from(new Set(recentSessions.map((s) => s.project_name))).sort(),
    [recentSessions],
  );
  const sessionAgents = useMemo(() => {
    const ids = getSessionAgentFilterIds(recentSessions);
    if (agentFilter && !ids.includes(agentFilter)) {
      return [agentFilter, ...ids];
    }
    return ids;
  }, [agentFilter, recentSessions]);
  const agentName = (id: AgentId) => {
    const key = `agents.${id}`;
    const v = t(key);
    return v === key ? id : v;
  };

  return (
    <div className={`flex flex-col h-full w-full text-start ${compact ? 'px-4 py-3 gap-2' : 'gap-3'}`}>
      <div className="flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <h2 className="text-[15.5px] font-bold text-white truncate">{t('sessions_view.title')}</h2>
          <span className="px-2 py-0.5 rounded-full bg-white/10 text-[12px] font-semibold tabular-nums text-white/70 shrink-0">
            {t('sessions_view.result_count', { count: results.length })}
          </span>
        </div>

        {compact && onClose && (
          <button
            type="button"
            onClick={onClose}
            aria-label={t('common.close')}
            className="w-6 h-6 rounded-full bg-white/10 hover:bg-white/20 flex items-center justify-center text-white/75"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        )}
      </div>

      {/* Search & multi-agent filter bar */}
      <div className="flex flex-wrap items-center gap-2 shrink-0">
        <div className="relative flex-1 min-w-[180px]">
          <Search className="w-3.5 h-3.5 text-white/45 absolute start-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
          <input
            type="text"
            value={queryText}
            onChange={(e) => setQueryText(e.target.value)}
            placeholder={t('sessions_view.search_placeholder')}
            className="w-full bg-white/[0.07] border border-white/12 focus:border-[var(--toprail-accent)]/70 rounded-xl ps-8 pe-3 py-1.5 text-[13.5px] text-white placeholder:text-white/40 outline-none"
          />
        </div>

        <div className="flex items-center gap-1 max-w-full overflow-x-auto toprail-scroll">
          <button
            type="button"
            onClick={() => setAgentFilter(null)}
            className={`px-2.5 py-1 rounded-full text-[12.5px] font-semibold transition-colors ${
              agentFilter === null
                ? 'bg-white/20 text-white'
                : 'bg-white/[0.06] text-white/60 hover:text-white'
            }`}
          >
            {t('common.all')}
          </button>
          {sessionAgents.map((id) => {
            const active = agentFilter === id;
            const tint = getAgentAccentColor(id);
            return (
              <button
                key={id}
                type="button"
                onClick={() => setAgentFilter(active ? null : id)}
                title={agentName(id)}
                aria-label={agentName(id)}
                className="w-7 h-7 rounded-full flex items-center justify-center transition-all border shrink-0"
                style={{
                  backgroundColor: active
                    ? `color-mix(in srgb, ${tint} 22%, transparent)`
                    : 'var(--toprail-dock-pill-bg)',
                  borderColor: active
                    ? `color-mix(in srgb, ${tint} 58%, transparent)`
                    : 'transparent',
                }}
              >
                <AgentBrandIcon agentId={id} size={13} dimmed={!active && agentFilter !== null} />
              </button>
            );
          })}
        </div>

        {projects.length > 1 && (
          <select
            value={projectFilter ?? ''}
            onChange={(e) => setProjectFilter(e.target.value || null)}
            aria-label={t('sessions_view.all_projects')}
            className="max-w-full truncate bg-white/[0.08] border border-white/12 rounded-xl px-2.5 py-1.5 text-[13px] text-white/90 outline-none"
          >
            <option value="" className="bg-slate-900">
              {t('sessions_view.all_projects')}
            </option>
            {projects.map((p) => (
              <option key={p} value={p} className="bg-slate-900">
                {p}
              </option>
            ))}
          </select>
        )}
      </div>

      {/* Results list */}
      <div className="flex-1 min-h-0 overflow-y-auto toprail-scroll pe-1 flex flex-col gap-1.5">
        {pending && onReview && !queryText && !agentFilter && !projectFilter && (
          <button type="button" onClick={onReview} className="tr-pending-session">
            <AgentBrandIcon agentId={pending.agent_id} size={18} />
            <span>
              <b>{agentName(pending.agent_id)} · {t('hud.peek_approval', { tool: pending.tool_name })}</b>
              {pending.summary && <small>{pending.summary}</small>}
            </span>
            <strong>{t('hud.review')}</strong>
            <ChevronRight size={15} aria-hidden />
          </button>
        )}
        {results.length === 0 ? (
          <div className="flex items-center justify-center flex-1 text-[13.5px] text-white/50">
            {t('sessions_view.empty_search')}
          </div>
        ) : (
          results.map((entry) => {
            const dot = projectPastelColor(entry.project_name);
            const totalTokens =
              entry.tokens.input_tokens +
              entry.tokens.output_tokens +
              entry.tokens.cache_read_tokens;
            return (
              <div
                key={entry.id}
                className="flex items-center justify-between gap-3 rounded-xl toprail-tile hover:bg-white/[0.11] px-3 py-2 transition-colors"
              >
                <div className="flex flex-col gap-0.5 min-w-0 flex-1">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <span className="w-2 h-2 rounded-full shrink-0" style={{ backgroundColor: dot }} />
                    <AgentBrandIcon agentId={entry.agent_id} size={13} />
                    <span className="text-[12px] max-w-[32%] font-semibold truncate shrink-0" title={entry.project_name}>
                      {entry.project_name}
                    </span>
                    <span className="text-[14px] font-semibold text-white truncate" title={entry.title}>
                      {entry.title}
                    </span>
                  </div>

                  {entry.snippet && (
                    <p className="text-[12.5px] text-white/55 truncate ps-3.5">{entry.snippet}</p>
                  )}

                  <div className="tr-session-meta flex items-center gap-2 text-[11.5px] text-white/55 tabular-nums ps-3.5">
                    <span>{agentName(entry.agent_id)}</span>
                    {entry.model && <span className="font-mono truncate" title={entry.model}>{entry.model}</span>}
                    <span>{t('sessions_view.messages_count', { count: entry.message_count })}</span>
                    <span>
                      {t('sessions_view.tokens_count', {
                        value: formatCompactNumber(totalTokens, i18n.language),
                      })}
                    </span>
                    {entry.cost_usd !== null && (
                      <span className="text-emerald-300/85 font-semibold">
                        {formatCurrencyUsd(entry.cost_usd, i18n.language)}
                      </span>
                    )}
                    <span>{formatRelativeTime(entry.updated_at, i18n.language, nowMs)}</span>
                  </div>
                </div>

                <div className="flex items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    onClick={() => void focusSession(entry.id)}
                    className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 text-[12.5px] font-semibold text-white/85 transition-colors"
                  >
                    <span>{t('sessions_view.focus_button')}</span>
                    <ArrowUpRight className="w-3 h-3" />
                  </button>
                  {entry.resumable && (
                    <button
                      type="button"
                      onClick={() => void resumeSession(entry.id)}
                      className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-[var(--toprail-accent)] hover:brightness-110 text-[12.5px] font-bold text-slate-950 transition-all"
                    >
                      <Play className="w-3 h-3 fill-current" />
                      <span>{t('sessions_view.resume_button')}</span>
                    </button>
                  )}
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
