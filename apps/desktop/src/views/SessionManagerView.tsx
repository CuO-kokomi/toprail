import { useEffect, useMemo, useState } from 'react';
import {
  Archive, ArrowUpRight, Check, ChevronDown, ChevronRight, CircleCheck, Folder, GitBranch,
  Inbox, Layers3, Pin, PinOff, Play, RefreshCw, RotateCcw, Timer, Wrench, X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon, getAgentShortName } from '@/components/AgentIcons';
import { getSemanticKindColor } from '@/components/StatusVisuals';
import { availableHistory, canFocus, isBusySession, sameSession, sessionKey, taskGroups, type Review } from '@/lib/activity';
import { formatClockSecs, formatElapsedCompact, formatRelativeTime } from '@/lib/format';
import { isTauriRuntime, tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import { unreadCount, useReviews } from '@/stores/reviewStore';
import type { AgentId, AgentSession, SessionHistoryEntry } from '@/types/protocol';
import { HistoryList } from './HistoryList';
import './tasks.css';

type Section = 'live' | 'inbox' | 'history';
interface ViewProps {
  compact?: boolean;
  onReview: (kind?: 'approval' | 'question') => void;
}
export type Jump = (agent: AgentId, id: string, resume?: boolean) => void;

function LiveRow({ session: s, jump }: { session: AgentSession; jump: Jump }) {
  const { t } = useTranslation();
  const now = useHudStore(state => state.nowMs);
  const pin = useHudStore(state => state.setPinnedSessionId);
  const pinned = useHudStore(state => state.pinnedSessionId === s.id &&
    (!state.pinnedAgentId || state.pinnedAgentId === s.agent_id));
  const state = useHudStore(({ fleet }) => {
    const matches = (r: { agent_id: AgentId; session_id: string | null }) =>
      s.id === r.session_id && s.agent_id === r.agent_id;
    if (fleet.pending_approvals.some(matches)) return 'waiting_approval';
    if (fleet.pending_questions.some(matches)) return 'waiting_answer';
    return s.state.kind;
  });
  const detail = [s.active_tool?.name, s.active_tool?.target].filter(Boolean).join(' · ') || s.last_summary;
  const pinLabel = t(pinned ? 'common.unpin' : 'tasks.pin');
  return <article className="tr-task-row" data-pinned={pinned}>
    <AgentBrandIcon agentId={s.agent_id} size={21} />
    <div className="tr-task-copy">
      <div>
        <strong>{getAgentShortName(s.agent_id)}</strong>
        <span className="tr-task-state" style={{ color: getSemanticKindColor(state) }}>{t('states.' + state)}</span>
        <time>{formatElapsedCompact(s.started_at, now)}</time>
      </div>
      <small title={[s.model, detail, s.git_branch].filter(Boolean).join(' · ')}>
        {[!isBusySession(s) && s.project_name, s.model, detail || s.git_branch, s.context && t('agent_status.context_inline', { percent: Math.round(s.context.used_percent) })].filter(Boolean).join(' · ')}
      </small>
    </div>
    <div className="tr-task-actions">
      <button type="button" title={pinLabel} aria-label={pinLabel} aria-pressed={pinned}
        onClick={() => pinned ? pin(null) : pin(s.id, s.agent_id)}>
        {pinned ? <PinOff size={14} /> : <Pin size={14} />}
      </button>
      {canFocus(s) && <button type="button" className="tr-task-link" title={t('tasks.jump')} aria-label={t('tasks.jump')}
        onClick={() => jump(s.agent_id, s.id)}><ArrowUpRight size={15} /><span>{t('tasks.jump')}</span></button>}
    </div>
  </article>;
}

function ReceiptDetail({ row, jump }: { row: Review; jump: Jump }) {
  const { t, i18n } = useTranslation();
  const match = useHudStore(state => availableHistory(state.recentSessions, row.agent_id, row.session_id));
  const live = useHudStore(state => state.fleet.sessions.find(s => sameSession(s, row.agent_id, row.session_id)));
  const [indexed, setIndexed] = useState<SessionHistoryEntry | null>();
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (match) return;
    let active = true;
    void tauriBridge.indexedSession(row.agent_id, row.session_id)
      .then(entry => { if (active) setIndexed(entry); })
      .catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, [row.agent_id, row.session_id, match]);
  const entry = match ?? indexed;
  const canJump = canFocus(live);
  return <div className="tr-task-detail">
    {!match && entry?.title && <p>{entry.title}</p>}
    {match?.title && row.model && <p>{row.model}</p>}
    {row.error && <p className="tr-task-failure">{t('errors.' + row.error, { defaultValue: row.error })}</p>}
    <div className="tr-receipt-data">
      {row.elapsed_secs != null && <span><Timer size={13} />{formatClockSecs(row.elapsed_secs)}</span>}
      <span><Wrench size={13} />{t('tasks.tools', { value: row.tools })}</span>
      {row.last_output != null && <span>{t('tasks.lastOutput', { value: row.last_output.toLocaleString(i18n.language) })}</span>}
      {row.branch && <span><GitBranch size={13} />{row.branch}</span>}
    </div>
    {row.breakdown && row.tools > 0 && <div className="tr-receipt-data tr-tool-summary">
      {(['reads', 'edits', 'commands', 'other'] as const).map(k => row.breakdown?.[k]
        ? <span key={k}>{t('tasks.' + k)} <b>{row.breakdown[k]}</b></span> : null)}
    </div>}
    <div className="tr-receipt-foot">
      <small title={row.session_id}>{new Date(row.finished_at).toLocaleString(i18n.language)} · {row.session_id.slice(-8)}</small>
      {canJump || entry?.resumable ? (
        <button type="button" className="tr-task-link" onClick={() => jump(row.agent_id, row.session_id, !canJump)}>
          {canJump ? <ArrowUpRight size={14} /> : <Play size={12} />}{t(canJump ? 'tasks.jump' : 'tasks.resume')}
        </button>
      ) : <small>{t(failed ? 'tasks.loadFailed' : entry === undefined ? 'common.loading' : 'tasks.noResume')}</small>}
    </div>
  </div>;
}

function InboxList({ jump }: { jump: Jump }) {
  const { t, i18n } = useTranslation();
  const { rows, mark } = useReviews();
  const recent = useHudStore(state => state.recentSessions);
  const now = useHudStore(state => state.nowMs);
  const [archived, setArchived] = useState(false);
  const [open, setOpen] = useState<number>();
  const [limit, setLimit] = useState(32);
  const items = rows.filter(r => r.handled === archived);
  return <>
    <div className="tr-inbox-bar">
      <span>{t(archived ? 'tasks.archiveHint' : 'tasks.local')}</span>
      <button type="button" onClick={() => { setArchived(!archived); setOpen(undefined); setLimit(32); }}>
        {archived ? <Inbox size={14} /> : <Archive size={14} />}{t(archived ? 'tasks.inbox' : 'tasks.archive')}
      </button>
    </div>
    <div key={String(archived)} className="tr-task-scroll toprail-scroll">
      {!items.length && <div className="tr-task-empty"><CircleCheck size={23} />{t(archived ? 'common.no_data' : 'tasks.clear')}</div>}
      {items.slice(0, limit).map(row => {
        const expanded = open === row.id;
        const title = availableHistory(recent, row.agent_id, row.session_id)?.title;
        const description = [row.project, title || row.model || row.session_id.slice(-8)].filter(Boolean).join(' · ');
        return <article className="tr-task-card" key={row.id} data-open={expanded}>
          <div className="tr-task-row">
            <button type="button" className="tr-task-main" aria-expanded={expanded}
              onClick={() => setOpen(expanded ? undefined : row.id)}>
              <AgentBrandIcon agentId={row.agent_id} size={20} />
              <div className="tr-task-copy">
                <div><strong>{getAgentShortName(row.agent_id)}</strong>
                  <span className="tr-task-state" style={{ color: getSemanticKindColor(row.error ? 'error' : 'completed') }}>
                    {t(row.error ? 'states.error' : 'states.completed')}
                  </span>
                  <time title={new Date(row.finished_at).toLocaleString(i18n.language)}>{formatRelativeTime(row.finished_at, i18n.language, now)}</time>
                </div>
                <small title={description}>{description}</small>
              </div>
              {expanded ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
            </button>
            <button type="button" className="tr-task-link" aria-label={t(archived ? 'tasks.restore' : 'tasks.handle')}
              title={t(archived ? 'tasks.restore' : 'tasks.handle')} onClick={() => void mark(row.id, !row.handled)}>
              {archived ? <RotateCcw size={14} /> : <Check size={14} />}
              <span>{t(archived ? 'tasks.restore' : 'tasks.handle')}</span>
            </button>
          </div>
          {expanded && <ReceiptDetail row={row} jump={jump} />}
        </article>;
      })}
      {limit < items.length && <button type="button" onClick={() => setLimit(limit + 32)}>{t('common.more_count', { count: items.length - limit })}</button>}
    </div>
  </>;
}

export function SessionManagerView({ compact = false, onReview }: ViewProps) {
  const { t } = useTranslation();
  const fleet = useHudStore(state => state.fleet);
  const pending = useReviews(unreadCount);
  const failed = useReviews(state => state.failed);
  const volatile = useReviews(state => state.volatile);
  const groups = useMemo(() => taskGroups(fleet.sessions), [fleet.sessions]);
  const terminals = fleet.sessions.filter(s => !isBusySession(s) && canFocus(s));
  const count = groups.reduce((sum, [, rows]) => sum + rows.length, 0);
  const approval = fleet.pending_approvals[0], question = fleet.pending_questions[0];
  const [section, setSection] = useState<Section>(() => !count && !approval && !question && pending ? 'inbox' : 'live');
  const [message, setMessage] = useState('');
  const [busy, setBusy] = useState(false);
  const [fallback, setFallback] = useState<SessionHistoryEntry>();
  useEffect(() => { setFallback(undefined); }, [section]);
  const select = (tab: Section) => { setSection(tab); setMessage(''); };
  const jump: Jump = async (agent, id, resume = false) => {
    if (busy) return;
    setBusy(true);
    setMessage('');
    setFallback(undefined);
    const action = resume ? useHudStore.getState().resumeSession : useHudStore.getState().focusSession;
    const ok = await action(id, agent).catch(() => false);
    if (!ok) {
      setMessage(resume ? 'tasks.resumeFailed' : 'tasks.focusFailed');
      if (!resume) {
        const indexed = await tauriBridge.indexedSession(agent, id).catch(() => null);
        if (indexed?.resumable) setFallback(indexed);
      }
    } else if (!isTauriRuntime()) setMessage('tasks.preview');
    else if (!compact) await tauriBridge.toggleOverlayWindow(false);
    setBusy(false);
  };
  return <section className="tr-tasks" aria-busy={busy}>
    <header>
      <h2>{t('overlay.tabs.sessions')}</h2>
      <div className="tr-task-sections">
        {(['live', 'inbox', 'history'] as const).map(tab => {
          const n = tab === 'live' ? count : tab === 'inbox' ? pending : 0;
          return <button key={tab} type="button" onClick={() => select(tab)} aria-pressed={section === tab}>
            {t('tasks.' + tab)}{n > 0 && <b data-unread={tab === 'inbox'}>{n}</b>}
          </button>;
        })}
      </div>
    </header>
    {(message || failed || volatile) && <div className="tr-task-message" role="status">
      {t(message || (failed ? 'tasks.loadFailed' : 'tasks.volatile'))}
      {message === 'tasks.focusFailed' && fallback &&
        <button type="button" className="tr-task-link" onClick={() => jump(fallback.agent_id, fallback.id, true)}>
          <Play size={12} />{t('tasks.resume')}
        </button>}
      {failed && <button type="button" title={t('common.refresh')} onClick={() => void useReviews.getState().refresh()}><RefreshCw size={14} /></button>}
      {message && <button type="button" aria-label={t('common.close')} onClick={() => setMessage('')}><X size={13} /></button>}
    </div>}
    {section === 'live' && <div className="tr-task-scroll toprail-scroll">
      {approval && <button type="button" className="tr-task-request" onClick={() => onReview('approval')}>
        <AgentBrandIcon agentId={approval.agent_id} size={17} />
        <strong>{t('states.waiting_approval')} · {fleet.pending_approvals.length}</strong>
        <span>{approval.tool_name} · {approval.summary || getAgentShortName(approval.agent_id)}</span><ChevronRight size={14} />
      </button>}
      {question && <button type="button" className="tr-task-request" onClick={() => onReview('question')}>
        <AgentBrandIcon agentId={question.agent_id} size={17} />
        <strong>{t('states.waiting_answer')} · {fleet.pending_questions.length}</strong>
        <span>{question.questions[0]?.question ?? getAgentShortName(question.agent_id)}</span><ChevronRight size={14} />
      </button>}
      {!groups.length && !terminals.length && !approval && !question && <div className="tr-task-empty"><Layers3 size={24} />{t('tasks.empty')}
        {!!pending && <button type="button" className="tr-task-link" onClick={() => select('inbox')}>
          <Inbox size={14} />{t('tasks.inbox')} · {pending}
        </button>}
      </div>}
      {groups.map(([key, items]) => <section className="tr-task-group" key={key}>
        <h3 title={items[0].cwd ?? undefined}>
          <Folder size={13} /><strong>{items[0].project_name || items[0].cwd || getAgentShortName(items[0].agent_id)}</strong>
          <span>{items.length}</span>
        </h3>
        <div className="tr-task-card">{items.map(s => <LiveRow key={sessionKey(s)} session={s} jump={jump} />)}</div>
      </section>)}
      {terminals.length > 0 && <details className="tr-task-standby" open={!groups.length || undefined}>
        <summary>{t('tasks.available')} · {terminals.length}</summary>
        <div className="tr-task-card">{terminals.map(s => <LiveRow key={sessionKey(s)} session={s} jump={jump} />)}</div>
      </details>}
    </div>}
    {section === 'inbox' && <InboxList jump={jump} />}
    {section === 'history' && <HistoryList jump={jump} />}
  </section>;
}
