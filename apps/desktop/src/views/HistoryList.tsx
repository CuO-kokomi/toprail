import { useEffect, useMemo, useState } from 'react';
import { ArrowUpRight, ChevronDown, ChevronRight, Play, Search } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon, getAgentShortName } from '@/components/AgentIcons';
import { getSessionAgentFilterIds } from '@/lib/agentPriority';
import { canFocus, sameSession, sessionKey } from '@/lib/activity';
import { formatCompactNumber, formatCurrencyUsd, formatRelativeTime } from '@/lib/format';
import { tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId, SessionHistoryEntry } from '@/types/protocol';
import type { Jump } from './SessionManagerView';

const pageSize = 32;
export function HistoryList({ jump }: { jump: Jump }) {
  const { t, i18n } = useTranslation();
  const recent = useHudStore(state => state.recentSessions);
  const sessions = useHudStore(state => state.fleet.sessions);
  const now = useHudStore(state => state.nowMs);
  const [query, setQuery] = useState('');
  const [agent, setAgent] = useState<AgentId | ''>('');
  const [project, setProject] = useState('');
  const [rows, setRows] = useState<SessionHistoryEntry[]>(recent);
  const [limit, setLimit] = useState(pageSize);
  const [failed, setFailed] = useState(false);
  const [open, setOpen] = useState('');
  const [busy, setBusy] = useState(false);
  const projects = useMemo(() => Array.from(new Set(recent.map(s => s.project_name).concat(project).filter(Boolean))).sort(), [recent, project]);
  const agents = useMemo(() => Array.from(new Set([...getSessionAgentFilterIds(recent), ...(agent ? [agent] : [])])), [recent, agent]);
  useEffect(() => {
    let active = true;
    setBusy(true);
    const timer = window.setTimeout(() => {
      void tauriBridge.searchSessions({
        text: query.trim() || null, agent_id: agent || null, project_name: project || null,
        limit: limit + 1, offset: 0,
      }).then(list => {
        if (active) { setRows(list); setFailed(false); }
      }).catch(() => {
        if (active) { setRows([]); setFailed(true); }
      }).finally(() => { if (active) setBusy(false); });
    }, 120);
    return () => { active = false; window.clearTimeout(timer); };
  }, [query, project, agent, recent, limit]);

  return <>
    <div className="tr-history-filter" onChange={() => { setOpen(''); setLimit(pageSize); }}>
      <label><Search size={14} />
        <input type="search" aria-label={t('common.search')} placeholder={t('sessions_view.search_placeholder')}
          value={query} onChange={ev => setQuery(ev.target.value)} />
      </label>
      <select value={agent} aria-label={t('agents.all_agents')} onChange={ev => setAgent(ev.target.value as AgentId | '')}>
        <option value="">{t('agents.all_agents')}</option>
        {agents.map(id => <option key={id} value={id}>{getAgentShortName(id)}</option>)}
      </select>
      <select value={project} aria-label={t('sessions_view.all_projects')} onChange={ev => setProject(ev.target.value)}>
        <option value="">{t('sessions_view.all_projects')}</option>
        {projects.map(name => <option key={name}>{name}</option>)}
      </select>
    </div>
    <div className="tr-task-scroll toprail-scroll" aria-busy={busy}>
      {!rows.length && <p className="tr-task-empty">{t(busy ? 'common.loading' : failed ? 'tasks.loadFailed' : 'sessions_view.empty_search')}</p>}
      {rows.slice(0, limit).map(entry => {
        const key = sessionKey(entry);
        const expanded = open === key;
        const live = canFocus(sessions.find(s => sameSession(s, entry.agent_id, entry.id)));
        const total = entry.tokens.input_tokens + entry.tokens.output_tokens + entry.tokens.cache_read_tokens;
        const caption = [getAgentShortName(entry.agent_id), entry.project_name, entry.model,
          formatRelativeTime(entry.updated_at, i18n.language, now)].filter(Boolean).join(' · ');
        return <article key={key} className="tr-task-card" data-open={expanded}>
          <div className="tr-task-row">
            <button type="button" className="tr-task-main" aria-expanded={expanded} onClick={() => setOpen(expanded ? '' : key)}>
              <AgentBrandIcon agentId={entry.agent_id} size={19} />
              <div className="tr-task-copy">
                <div><strong title={entry.title}>{entry.title || entry.project_name}</strong></div>
                <small title={caption}>{caption}</small>
              </div>
              {expanded ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
            </button>
            {(live || entry.resumable) && <button type="button" className="tr-task-link"
              aria-label={t(live ? 'tasks.jump' : 'tasks.resume')} title={t(live ? 'tasks.jump' : 'tasks.resume')}
              onClick={() => jump(entry.agent_id, entry.id, !live)}>
              {live ? <ArrowUpRight size={15} /> : <Play size={12} />}<span>{t(live ? 'tasks.jump' : 'tasks.resume')}</span>
            </button>}
          </div>
          {expanded && <div className="tr-task-detail">
            <p>{entry.snippet || entry.title}</p>
            <div className="tr-receipt-data">
              <span>{t('sessions_view.messages_count', { count: entry.message_count })}</span>
              <span>{t('sessions_view.tokens_count', { value: formatCompactNumber(total, i18n.language) })}</span>
              {entry.cost_usd != null && <span>{formatCurrencyUsd(entry.cost_usd, i18n.language)}</span>}
              {!live && !entry.resumable && <span>{t('tasks.noResume')}</span>}
            </div>
            <small>{entry.cwd}</small>
          </div>}
        </article>;
      })}
      {rows.length > limit && <button type="button" className="tr-task-link" disabled={busy}
        onClick={() => setLimit(limit + pageSize)}>{t('tasks.more')}</button>}
    </div>
  </>;
}
