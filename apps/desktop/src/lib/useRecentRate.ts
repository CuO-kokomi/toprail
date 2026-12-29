import { useEffect, useState } from 'react';
import type { AgentSession } from '@/types/protocol';
import { tauriBridge } from './tauriBridge';

export function useRecentRate(session: AgentSession | null, enabled: boolean) {
  const agent = session?.agent_id;
  const id = session?.id;
  const key = JSON.stringify([agent, id, session?.model]);
  const [result, setResult] = useState<{ key: string; value: number | null }>();
  useEffect(() => {
    if (!enabled || !id || (agent !== 'codex' && agent !== 'claude_code')) return;
    let active = true;
    let timer: number;
    const load = async () => {
      if (!document.hidden) {
        const value = await tauriBridge.sessionRate(agent, id).catch(() => null);
        if (active) setResult({ key, value });
      }
      if (active) timer = window.setTimeout(() => void load(), 8000);
    };
    void load();
    return () => { active = false; window.clearTimeout(timer); };
  }, [id, agent, key, enabled]);
  return enabled && result?.key === key ? result.value : null;
}
