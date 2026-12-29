import { create } from 'zustand';
import type { Review } from '@/lib/activity';
import { isTauriRuntime, tauriBridge } from '@/lib/tauriBridge';
import type { AgentSession } from '@/types/protocol';

type ReviewState = {
  rows: Review[];
  failed: boolean;
  volatile: boolean;
  refresh: () => Promise<void>;
  mark: (id: number, handled: boolean) => Promise<void>;
  simulate: (session: AgentSession) => void;
};

function previewRows(): Review[] {
  return [
    { agent_id: 'codex', session_id: 'hist-01', project: 'toprail', model: 'gpt-5.3-codex', branch: 'main', breakdown: { reads: 11, edits: 8, commands: 6, other: 1 },
      elapsed_secs: 1102, last_output: 842, tools: 26, error: null },
    { agent_id: 'gemini_cli', session_id: 'hist-04', project: 'ml-pipeline', model: 'gemini-2.5-pro', branch: 'benchmark', breakdown: { reads: 3, edits: 0, commands: 6, other: 0 },
      elapsed_secs: 419, last_output: 1240, tools: 9, error: null },
    { agent_id: 'claude_code', session_id: 'hist-06', project: 'toprail', model: 'claude-opus-4-6', branch: 'server', breakdown: { reads: 6, edits: 6, commands: 4, other: 1 },
      elapsed_secs: 687, last_output: 794, tools: 17, error: null },
  ].map((row, i) => ({
    ...row, finished_at: new Date(Date.now() - [125, 143, 3250][i] * 1000).toISOString(), id: 3 - i, handled: i === 2,
  }));
}

// Native windows share the Rust journal, not copies of localStorage. Refresh
// after binding the listener to catch completions during app initialization.
let generation = 0;
export const useReviews = create<ReviewState>((set, get) => ({
  rows: isTauriRuntime() ? [] : previewRows(),
  failed: false,
  volatile: false,
  refresh: async () => {
    if (!isTauriRuntime()) return;
    const request = ++generation;
    try {
      const { rows, persistent } = await tauriBridge.reviews();
      if (request === generation) set({ rows, failed: false, volatile: !persistent });
    } catch {
      if (request === generation) set({ failed: true });
    }
  },
  mark: async (id, handled) => {
    if (!isTauriRuntime()) {
      set(s => ({ rows: s.rows.map(r => r.id === id ? { ...r, handled } : r) }));
      return;
    }
    try {
      if (!await tauriBridge.markReview(id, handled)) throw new Error('missing');
      await get().refresh();
    } catch { set({ failed: true }); }
  },
  simulate: s => {
    if (isTauriRuntime()) return;
    set(prev => ({ rows: [{
      id: (prev.rows[0]?.id ?? 0) + 1, agent_id: s.agent_id, session_id: s.id,
      project: s.project_name, model: s.model, branch: s.git_branch, tools: 0,
      last_output: s.turn_tokens?.output_tokens ?? null, finished_at: new Date().toISOString(),
      elapsed_secs: null, error: null, handled: false,
    }, ...prev.rows] }));
  },
}));

export const unreadCount = (s: ReviewState) => s.rows.filter(row => !row.handled).length;
