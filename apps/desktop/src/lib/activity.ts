import type { AgentErrorCode, AgentId, AgentSession, AppSettings, SessionHistoryEntry } from '@/types/protocol';

export interface Review {
  id: number;
  agent_id: AgentId;
  session_id: string;
  project: string | null;
  branch: string | null;
  model: string | null;
  finished_at: string;
  elapsed_secs: number | null;
  tools: number;
  breakdown?: { reads: number; edits: number; commands: number; other: number };
  last_output: number | null;
  error: AgentErrorCode | null;
  handled: boolean;
}

export interface QuotaPoint { at: number; used: number; reset: number | null }

export const sessionKey = (s: Pick<AgentSession, 'id' | 'agent_id'>) => JSON.stringify([s.agent_id, s.id]);
export const sameSession = (s: Pick<AgentSession, 'id' | 'agent_id'>, agent: AgentId, id: string) =>
  s.agent_id === agent && s.id === id;

export function canFocus(s?: AgentSession) {
  return !!s?.pid && s.pid > 0 && s.state.kind !== 'disconnected';
}

export const isBusySession = (s: AgentSession) =>
  ['thinking', 'running_tool', 'waiting_approval', 'waiting_answer'].includes(s.state.kind);

// Use a stable circular order rather than recency, which changes continuously.
export function cycleSession(sessions: AgentSession[], current: AgentSession | null, direction: number) {
  const running = sessions.filter(isBusySession).sort((a, b) => sessionKey(a).localeCompare(sessionKey(b)));
  if (running.length < 2 || !direction) return null;
  const index = current ? running.findIndex(s => sameSession(s, current.agent_id, current.id)) : -1;
  if (index < 0) return direction > 0 ? running[0] : running[running.length - 1];
  return running[(index + Math.sign(direction) + running.length) % running.length];
}

export function taskGroups(sessions: AgentSession[]) {
  const groups = new Map<string, AgentSession[]>();
  const rank = { waiting_approval: 0, waiting_answer: 1, running_tool: 2, thinking: 2,
    error: 3, waiting_user: 4, completed: 4, idle: 5, disconnected: 6 };
  for (const session of sessions.slice().sort((a, b) => rank[a.state.kind] - rank[b.state.kind] ||
    Date.parse(b.updated_at) - Date.parse(a.updated_at))) {
    if (!isBusySession(session)) continue;
    const key = session.cwd || session.project_name || sessionKey(session);
    const existing = groups.get(key);
    if (existing) existing.push(session);
    else groups.set(key, [session]);
  }
  return [...groups];
}

export function availableHistory(entries: SessionHistoryEntry[], agent: AgentId, id: string) {
  return entries.find(e => sameSession(e, agent, id));
}

export const editableStates = ['thinking', 'running_tool', 'waiting_user', 'idle'] as const;

export const cleanLabel = (text: string) =>
  Array.from(text.replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g, '').trim()).slice(0, 12).join('');

export function statusLabel(kind: string, normal: string, labels?: AppSettings['capsule_labels']) {
  const allowed = editableStates.find(name => name === kind);
  const text = allowed && labels?.[allowed];
  return (text && cleanLabel(text)) || normal;
}

export function centreText(mode: AppSettings['capsule_text'], session: AgentSession | null,
  kind: string, status: string, elapsed: string, rate: number | null): string {
  // Never obscure an approval, question, error or completion with a metric.
  if (!session || !['thinking', 'running_tool'].includes(kind)) return status;
  let value: string | null;
  switch (mode) {
    case 'project': value = session.project_name; break;
    case 'model': value = session.model; break;
    case 'elapsed': value = elapsed; break;
    case 'smart':
      if (kind === 'running_tool') return status;
      if (!rate) return elapsed || status;
      value = '≈' + Math.round(rate) + ' tok/s';
      break;
    case 'speed': value = rate ? '≈' + Math.round(rate) + ' tok/s' : null; break;
    default: return status;
  }
  // A long local path or model ID is less useful than the original status.
  return value && [...value].length <= 26 ? value : status;
}

export function showPeriod(flush: boolean, notch: boolean, period?: '5h' | '7d') {
  return flush || notch ? undefined : period;
}

const minute = 60_000;
const hour = 60 * minute;
export function estimateQuota(samples: QuotaPoint[], used: number, reset: number | null, now: number, weekly = false) {
  if (!Number.isFinite(used) || used >= 100 || used < 0 || (reset != null && (!Number.isFinite(reset) || reset <= now))) return null;
  const horizon = weekly ? 24 * hour : 2 * hour;
  const maxGap = weekly ? 6 * hour : 30 * minute;
  const history: QuotaPoint[] = [];
  for (const point of samples) {
    if (point.at < now - horizon || point.at > now + minute || !Number.isFinite(point.at) ||
        !Number.isFinite(point.used) || point.used < 0 || point.used > 100) continue;
    const prev = history.at(-1);
    if (prev && point.at <= prev.at) continue;
    const resetChanged = reset == null ? point.reset != null :
      point.reset == null || !Number.isFinite(point.reset) || Math.abs(point.reset - reset) > 2 * minute;
    if (resetChanged) { history.length = 0; continue; }
    if (prev && (point.used < prev.used || point.at - prev.at > maxGap)) history.length = 0;
    history.push(point);
  }
  if (history.length < 3) return null;
  const first = history[0], last = history[history.length - 1];
  if (now - last.at > (weekly ? 90 : 15) * minute || Math.abs(used - last.used) > 0.5) return null;
  const span = last.at - first.at;
  const delta = last.used - first.used;
  if (span < (weekly ? 60 : 10) * minute || delta < 1 || new Set(history.map(v => v.used)).size < 3) return null;
  const perHour = delta * hour / span;
  const remainingMs = (100 - used) * hour / perHour;
  const marginMs = reset == null ? null : reset - now - remainingMs;
  return { perHour, remainingMs, marginMs, history, span };
}
