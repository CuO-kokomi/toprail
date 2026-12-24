import type {
  AgentCostBreakdown,
  AgentDescriptor,
  AgentId,
  AgentUsageSnapshot,
  CostSummary,
  KnownAgentId,
  SessionFleetState,
  SessionHistoryEntry,
  TokenTotals,
} from '@/types/protocol';

/** Canonical ordering of all 8 supported AI coding agents. */
export const ALL_SUPPORTED_AGENT_IDS: readonly KnownAgentId[] = [
  'claude_code',
  'codex',
  'opencode',
  'gemini_cli',
  'antigravity',
  'workbuddy',
  'cursor',
  'kiro',
];

const DEFAULT_FALLBACK_DOCK_COUNT = 4;

export interface AgentPriorityContext {
  agents: readonly AgentDescriptor[];
  fleet: SessionFleetState;
  costSummary: CostSummary | null;
  nowMs: number;
}

export function sumTokenTotals(tokens: TokenTotals | null | undefined): number {
  if (!tokens) return 0;
  return (
    tokens.input_tokens +
    tokens.output_tokens +
    tokens.cache_read_tokens +
    tokens.cache_write_tokens +
    tokens.reasoning_tokens
  );
}

/**
 * Returns true if the usage snapshot has at least one valid, non-expired quota window.
 */
export function hasFreshQuotaWindows(
  snapshot: AgentUsageSnapshot | null | undefined,
  nowMs: number,
): boolean {
  if (!snapshot || snapshot.windows.length === 0) return false;
  return snapshot.windows.some((w) => {
    if (!Number.isFinite(w.used_percent)) return false;
    if (!w.resets_at) return true;
    const resetMs = Date.parse(w.resets_at);
    return Number.isNaN(resetMs) || resetMs > nowMs - 60_000;
  });
}

/**
 * Returns true if the agent has any live quota windows, today's spend/tokens,
 * or non-zero spend/tokens in an optional range breakdown entry.
 */
export function hasUsageTelemetry(
  snapshot: AgentUsageSnapshot | null | undefined,
  nowMs: number,
  rangeEntry?: AgentCostBreakdown | null,
): boolean {
  if (hasFreshQuotaWindows(snapshot, nowMs)) return true;
  if (snapshot) {
    if ((snapshot.cost_today_usd ?? 0) > 0) return true;
    if (sumTokenTotals(snapshot.tokens_today) > 0) return true;
  }
  if (rangeEntry) {
    if (rangeEntry.cost_usd > 0) return true;
    if (sumTokenTotals(rangeEntry.tokens) > 0) return true;
  }
  return false;
}

function collectCandidateAgentIds(ctx: AgentPriorityContext): AgentId[] {
  const seen = new Set<string>();
  const out: AgentId[] = [];
  const push = (id: AgentId) => {
    if (!seen.has(id)) {
      seen.add(id);
      out.push(id);
    }
  };
  for (const id of ALL_SUPPORTED_AGENT_IDS) push(id);
  for (const a of ctx.agents) push(a.id);
  for (const s of ctx.fleet.sessions) push(s.agent_id);
  if (ctx.costSummary) {
    for (const id of Object.keys(ctx.costSummary.by_agent)) push(id);
  }
  return out;
}

function canonicalOrderIndex(agentId: AgentId): number {
  const idx = ALL_SUPPORTED_AGENT_IDS.indexOf(agentId as KnownAgentId);
  return idx >= 0 ? idx : 100;
}

/**
 * Computes a deterministic usefulness score for an agent:
 * active/waiting-approval/thinking session > live quota windows > non-zero spend/tokens
 * > installed/detected > idle/uninstalled.
 */
export function scoreAgentUsefulness(agentId: AgentId, ctx: AgentPriorityContext): number {
  let score = 0;

  // 1. Pending approval or question (highest urgency)
  if (
    ctx.fleet.pending_approvals.some((a) => a.agent_id === agentId) ||
    ctx.fleet.pending_questions.some((q) => q.agent_id === agentId)
  ) {
    score += 10_000;
  }

  // 2. Live sessions
  const agentSessions = ctx.fleet.sessions.filter((s) => s.agent_id === agentId);
  if (agentSessions.length > 0) {
    const hasHighActivity = agentSessions.some(
      (s) =>
        s.state.kind === 'waiting_approval' ||
        s.state.kind === 'waiting_answer' ||
        s.state.kind === 'running_tool' ||
        s.state.kind === 'thinking',
    );
    const hasNonIdle = agentSessions.some(
      (s) => s.state.kind !== 'idle' && s.state.kind !== 'disconnected',
    );
    if (hasHighActivity) {
      score += 5_000;
    } else if (hasNonIdle) {
      score += 3_200;
    } else {
      score += 1_800;
    }
    if (ctx.fleet.dominant_agent_id === agentId) {
      score += 400;
    }
  }

  // 3. Live quota windows
  const snapshot = ctx.costSummary?.by_agent[agentId];
  if (hasFreshQuotaWindows(snapshot, ctx.nowMs)) {
    score += 1_000;
  }

  // 4. Non-zero spend or tokens (today or 7d/30d breakdown)
  const todayCost = snapshot?.cost_today_usd ?? 0;
  const todayTokens = sumTokenTotals(snapshot?.tokens_today);
  const range7d = ctx.costSummary?.last_7d_breakdown?.by_agent.find((a) => a.agent_id === agentId);
  const range30d = ctx.costSummary?.last_30d_breakdown?.by_agent.find((a) => a.agent_id === agentId);
  const hasSpendOrTokens =
    todayCost > 0 ||
    todayTokens > 0 ||
    (range7d !== undefined && (range7d.cost_usd > 0 || sumTokenTotals(range7d.tokens) > 0)) ||
    (range30d !== undefined && (range30d.cost_usd > 0 || sumTokenTotals(range30d.tokens) > 0));

  if (hasSpendOrTokens) {
    score += 600 + Math.min(200, Math.round((todayCost || range7d?.cost_usd || 0) * 10));
  }

  // 5. Installed / detected via doctor/adapter descriptors
  const descriptor = ctx.agents.find((a) => a.id === agentId);
  if (descriptor?.integration_installed) {
    score += 300;
  }
  if (descriptor?.installed) {
    score += 200;
  }

  return score;
}

/**
 * Ranks all candidate agents by live usefulness descending, with stable canonical tie-breaking.
 */
export function rankAgentsByUsefulness(
  ctx: AgentPriorityContext,
  candidateIds?: readonly AgentId[],
): AgentId[] {
  const ids = candidateIds ? [...candidateIds] : collectCandidateAgentIds(ctx);
  return ids.sort((a, b) => {
    const diff = scoreAgentUsefulness(b, ctx) - scoreAgentUsefulness(a, ctx);
    if (diff !== 0) return diff;
    return canonicalOrderIndex(a) - canonicalOrderIndex(b);
  });
}

/**
 * Returns useful agents for `AgentStatusWidget`'s bottom dock:
 * installed/detected, live session, or live quota/spend — falling back to top 4 if none detected yet.
 */
export function getUsefulStatusDockAgents(ctx: AgentPriorityContext): AgentId[] {
  const ranked = rankAgentsByUsefulness(ctx);
  const useful = ranked.filter((id) => scoreAgentUsefulness(id, ctx) > 0);
  if (useful.length > 0) {
    return useful;
  }
  return [...ALL_SUPPORTED_AGENT_IDS.slice(0, DEFAULT_FALLBACK_DOCK_COUNT)];
}

/**
 * Returns useful agents for `UsageCostWidget`'s bottom dock:
 * agents with live quota/spend/session or installed/detected — falling back to top 4 if none detected yet.
 */
export function getUsefulUsageDockAgents(ctx: AgentPriorityContext): AgentId[] {
  const ids = collectCandidateAgentIds(ctx);
  const scoreForUsage = (id: AgentId): number => {
    const snap = ctx.costSummary?.by_agent[id];
    const hasQuota = hasFreshQuotaWindows(snap, ctx.nowMs);
    const hasSpend = (snap?.cost_today_usd ?? 0) > 0 || sumTokenTotals(snap?.tokens_today) > 0;
    const base = scoreAgentUsefulness(id, ctx);
    return (hasQuota ? 20_000 : 0) + (hasSpend ? 8_000 : 0) + base;
  };

  const useful = ids
    .filter((id) => scoreAgentUsefulness(id, ctx) > 0)
    .sort((a, b) => {
      const diff = scoreForUsage(b) - scoreForUsage(a);
      if (diff !== 0) return diff;
      return canonicalOrderIndex(a) - canonicalOrderIndex(b);
    });

  if (useful.length > 0) {
    return useful;
  }
  return [...ALL_SUPPORTED_AGENT_IDS.slice(0, DEFAULT_FALLBACK_DOCK_COUNT)];
}

/**
 * Auto-selects the most useful agent for `UsageCostWidget` when `currentAgent` has no live quota or spend data.
 */
export function pickBestUsageAgent(
  ctx: AgentPriorityContext,
  currentAgent: AgentId,
): AgentId {
  const currentSnap = ctx.costSummary?.by_agent[currentAgent];
  if (hasUsageTelemetry(currentSnap, ctx.nowMs)) {
    return currentAgent;
  }

  const dock = getUsefulUsageDockAgents(ctx);
  // Prefer highest-ranked agent that actually has live quota windows
  const withQuota = dock.find((id) => hasFreshQuotaWindows(ctx.costSummary?.by_agent[id], ctx.nowMs));
  if (withQuota) return withQuota;

  // Next, prefer highest-ranked agent with live spend or tokens
  const withTelemetry = dock.find((id) => hasUsageTelemetry(ctx.costSummary?.by_agent[id], ctx.nowMs));
  if (withTelemetry) return withTelemetry;

  // Otherwise keep current if it's in the useful dock, else top useful agent
  return dock.includes(currentAgent) ? currentAgent : (dock[0] ?? currentAgent);
}

/**
 * Returns ONLY agents that actually have sessions in `sessions`, sorted by most recent activity descending.
 */
export function getSessionAgentFilterIds(sessions: readonly SessionHistoryEntry[]): AgentId[] {
  const latestByAgent = new Map<AgentId, number>();
  for (const entry of sessions) {
    const ts = Date.parse(entry.updated_at);
    const safeTs = Number.isNaN(ts) ? 0 : ts;
    const prev = latestByAgent.get(entry.agent_id);
    if (prev === undefined || safeTs > prev) {
      latestByAgent.set(entry.agent_id, safeTs);
    }
  }
  return Array.from(latestByAgent.entries())
    .sort((a, b) => {
      if (b[1] !== a[1]) return b[1] - a[1];
      return canonicalOrderIndex(a[0]) - canonicalOrderIndex(b[0]);
    })
    .map(([id]) => id);
}

/**
 * Splits agent descriptors into `installed` (detected/connected/active) on top and
 * `other` (uninstalled supported agents) below for Hook Doctor.
 */
export function groupAgentsForDoctor(
  agents: readonly AgentDescriptor[],
  ctx: AgentPriorityContext,
): { installed: AgentDescriptor[]; other: AgentDescriptor[] } {
  const installed: AgentDescriptor[] = [];
  const other: AgentDescriptor[] = [];

  for (const agent of agents) {
    const hasLiveSession = ctx.fleet.sessions.some((s) => s.agent_id === agent.id);
    const hasTelemetry = hasUsageTelemetry(ctx.costSummary?.by_agent[agent.id], ctx.nowMs);
    if (agent.installed || agent.integration_installed || hasLiveSession || hasTelemetry) {
      installed.push(agent);
    } else {
      other.push(agent);
    }
  }

  installed.sort((a, b) => {
    const scoreDiff = scoreAgentUsefulness(b.id, ctx) - scoreAgentUsefulness(a.id, ctx);
    if (scoreDiff !== 0) return scoreDiff;
    return canonicalOrderIndex(a.id) - canonicalOrderIndex(b.id);
  });

  other.sort((a, b) => canonicalOrderIndex(a.id) - canonicalOrderIndex(b.id));

  return { installed, other };
}
