import type {
  AgentId,
  AgentSession,
  AgentUsageSnapshot,
  CollapsedQuotaRingMode,
  OverlayTab,
  QuotaWindow,
  SessionFleetState,
} from '@/types/protocol';

export type InlineIslandMode = 'widgets' | 'add_widgets' | 'approval' | 'question' | OverlayTab;

// An incoming request can predate its session snapshot. Never attribute the
// request, its branch, or either of its quota windows to another session.
export function capsuleSession(fleet: SessionFleetState, pinnedId: string | null, pinnedAgent?: AgentId) {
  const attention = fleet.pending_approvals[0] ?? fleet.pending_questions[0];
  const session = attention
    ? fleet.sessions.find((s) => s.id === attention.session_id && s.agent_id === attention.agent_id)
    : fleet.sessions.find((s) => s.id === pinnedId && (!pinnedAgent || s.agent_id === pinnedAgent)) ??
      fleet.sessions.find((s) => s.id === fleet.dominant_session_id &&
        (!fleet.dominant_agent_id || s.agent_id === fleet.dominant_agent_id)) ??
      fleet.sessions[0];
  return { session: session ?? null, agentId: attention?.agent_id ?? session?.agent_id ?? null };
}

export function openCapsule(fleet: SessionFleetState): InlineIslandMode {
  if (fleet.pending_approvals.length) return 'approval';
  if (fleet.pending_questions.length) return 'question';
  return 'widgets';
}

// If the active request is answered elsewhere, advance to the next one.
// A fleet refresh must never interrupt typing in the workbench.
export function reconcileAttention(
  state: { inlineMode: InlineIslandMode; expanded: boolean; locked: boolean; fleet: SessionFleetState },
  fleet: SessionFleetState,
): { inlineMode?: InlineIslandMode; expanded?: boolean } {
  if (!state.expanded) return {};
  if (state.inlineMode === 'approval' && !fleet.pending_approvals.length) {
    const next = openCapsule(fleet);
    return { inlineMode: next, expanded: state.locked || next !== 'widgets' };
  }
  if (state.inlineMode === 'question' && !fleet.pending_questions.length) {
    return { inlineMode: openCapsule(fleet) };
  }
  if (state.inlineMode === 'widgets' && !state.fleet.pending_questions.length &&
      fleet.pending_questions.length && !fleet.pending_approvals.length) {
    return { inlineMode: 'question' };
  }
  return {};
}

export type RightEarSemanticKind =
  | 'thinking'
  | 'running_tool'
  | 'compacting'
  | 'waiting_approval'
  | 'waiting_answer'
  | 'completed'
  | 'waiting_user'
  | 'error'
  | 'idle'
  | 'disconnected';

/**
 * Mirrors `toprail_core::state_machine::is_session_compacting`:
 * adapters represent context compaction via active tool names `compact`, `compacting`, or `pre_compress`.
 */
export function isSessionCompacting(session: AgentSession | null): boolean {
  if (!session) return false;
  if (session.state.kind !== 'thinking' && session.state.kind !== 'running_tool') {
    return false;
  }
  const name = session.active_tool?.name.toLowerCase();
  return name === 'compact' || name === 'compacting' || name === 'pre_compress';
}

export function resolveRightEarKind(
  session: AgentSession | null,
  options?: {
    completionFlash?: boolean;
    hasPendingApproval?: boolean;
    hasPendingQuestion?: boolean;
  },
): RightEarSemanticKind {
  if (options?.hasPendingApproval) return 'waiting_approval';
  if (options?.hasPendingQuestion) return 'waiting_answer';
  if (options?.completionFlash) return 'completed';
  if (!session) return 'idle';
  if (isSessionCompacting(session)) return 'compacting';
  return session.state.kind;
}

export interface BottleneckQuota {
  remainingPercent: number;
  usedPercent: number;
  windowLabel: string;
  windowId: string;
  period?: '5h' | '7d';
}

function poolPeriod(key: string): BottleneckQuota['period'] {
  if (/(?:^|[^a-z0-9])(?:5h|five_hour)(?:$|[^a-z0-9])/i.test(key)) return '5h';
  if (/(?:^|[^a-z0-9])(?:7d|seven_day|weekly)(?:$|[^a-z0-9])/i.test(key)) return '7d';
}

// A typed duration takes precedence over names. For instance, 15h is not
// the 5h ring, and a monthly credit pool must keep its original glyph.
export function quotaPeriod({ id, kind }: QuotaWindow): BottleneckQuota['period'] {
  switch (kind.kind) {
    case 'rolling_hours':
      return kind.hours === 5 ? '5h' : kind.hours === 168 ? '7d' : undefined;
    case 'rolling_days':
      return kind.days === 7 ? '7d' : undefined;
    case 'custom':
      return kind.duration_secs === 5 * 3600 ? '5h' : kind.duration_secs === 7 * 86400 ? '7d' : undefined;
    case 'model_pool':
      return poolPeriod(kind.pool_key) ?? poolPeriod(id);
    case 'daily':
    case 'monthly':
      return undefined;
  }
}

/** Some providers encode the same week as 168h or as a named quota pool. */
export function longQuotaWindow(w: QuotaWindow) {
  return quotaPeriod(w) === '7d' || w.kind.kind === 'monthly' ||
    (w.kind.kind === 'rolling_days' && w.kind.days >= 7) ||
    (w.kind.kind === 'rolling_hours' && w.kind.hours >= 168) ||
    (w.kind.kind === 'custom' && w.kind.duration_secs >= 7 * 86400);
}

export function formatModelPoolShortLabel(poolKey: string): string {
  const key = poolKey.toLowerCase();
  switch (key) {
    case 'cursor_models':
      return 'Auto';
    case 'api_models':
      return 'API';
    case 'on_demand':
      return 'On-Demand';
    case 'extra_credits':
      return 'Extra';
    case 'free_trial':
      return 'Trial';
    case 'bonus_credits':
      return 'Bonus';
    default: {
      const period = poolPeriod(key);
      if (period) return period;
      const cleaned = poolKey.replace(/[_-]+/g, ' ').trim();
      if (!cleaned) return poolKey;
      return cleaned.replace(/\b[a-z]/g, (ch) => ch.toUpperCase());
    }
  }
}

function formatQuotaWindowShortLabel(w: QuotaWindow): string {
  switch (w.kind.kind) {
    case 'rolling_hours':
      return `${w.kind.hours}h`;
    case 'rolling_days':
      return `${w.kind.days}d`;
    case 'daily':
      return '24h';
    case 'monthly':
      return '30d';
    case 'model_pool':
      return formatModelPoolShortLabel(w.kind.pool_key);
    case 'custom': {
      const secs = w.kind.duration_secs;
      if (secs >= 86_400 && secs % 86_400 === 0) return `${secs / 86_400}d`;
      if (secs >= 3_600 && secs % 3_600 === 0) return `${secs / 3_600}h`;
      return w.id;
    }
  }
}

function isPrimaryNonFiveHourWindow(w: QuotaWindow): boolean {
  if (w.kind.kind === 'monthly' || w.kind.kind === 'daily') return true;
  const id = w.id.toLowerCase();
  const pool = w.kind.kind === 'model_pool' ? w.kind.pool_key.toLowerCase() : '';
  return (
    id === 'monthly_credits' ||
    id === 'monthly' ||
    id === 'cursor_models' ||
    pool === 'cursor_models'
  );
}

function isSecondaryPoolWindow(w: QuotaWindow): boolean {
  const id = w.id.toLowerCase();
  const pool = w.kind.kind === 'model_pool' ? w.kind.pool_key.toLowerCase() : '';
  const targets = ['extra_credits', 'bonus_credits', 'free_trial', 'api_models', 'on_demand'];
  return targets.includes(id) || targets.includes(pool);
}

function toBottleneckQuota(w: QuotaWindow): BottleneckQuota {
  const used = Math.max(0, Math.min(100, w.used_percent));
  const remaining = Math.max(0, Math.min(100, 100 - used));
  const period = quotaPeriod(w);
  return {
    remainingPercent: remaining,
    usedPercent: used,
    windowLabel: period ?? formatQuotaWindowShortLabel(w),
    windowId: w.id,
    // Badge the actual window, never its position. Bottleneck mode can put
    // the weekly allowance on the left; extra credits have no time badge.
    period,
  };
}

function pickTightestQuota(windows: QuotaWindow[]): BottleneckQuota | null {
  let bottleneck: BottleneckQuota | null = null;
  for (const w of windows) {
    const candidate = toBottleneckQuota(w);
    if (!bottleneck || candidate.remainingPercent < bottleneck.remainingPercent) {
      bottleneck = candidate;
    }
  }
  return bottleneck;
}

// The detail view receives the exact selected window IDs. Do not select a
// different model pool if the user changes sessions while it is open.
export function liveSubscriptionWindows(
  agentId: AgentId | null | undefined,
  snapshot: AgentUsageSnapshot | null | undefined,
  nowMs: number,
): QuotaWindow[] {
  if (!agentId || snapshot?.agent_id !== agentId) return [];
  if (snapshot.cost_basis !== 'subscription_quota') return [];

  return snapshot.windows.filter((w) => {
    if (!Number.isFinite(w.used_percent)) return false;
    if (!w.resets_at) return true;
    const resetMs = Date.parse(w.resets_at);
    if (Number.isNaN(resetMs)) return true;
    return resetMs > nowMs - 60_000;
  });
}

export function quotaAgentWhileIdle(
  selected: AgentId,
  usage: Record<string, AgentUsageSnapshot> | undefined,
  nowMs: number,
): AgentId | null {
  if (!usage) return null;
  const hasQuota = (id: string) => liveSubscriptionWindows(id, usage[id], nowMs).length > 0;
  if (hasQuota(selected)) return selected;
  return Object.keys(usage).find(hasQuota) ?? null;
}

function filterCollapsedQuotaCandidates(
  agentId: AgentId | null | undefined,
  model: string | null | undefined,
  snapshot: AgentUsageSnapshot | null | undefined,
  nowMs: number,
  enabled: boolean,
): QuotaWindow[] {
  if (!enabled || !snapshot) return [];
  const freshWindows = liveSubscriptionWindows(agentId, snapshot, nowMs);
  if (agentId === 'antigravity') {
    const modelLower = (model ?? snapshot.active_model ?? '').toLowerCase();
    const wantsThirdParty = modelLower.includes('claude') || modelLower.includes('gpt');
    const matched = freshWindows.filter((w) => {
      const id = w.id.toLowerCase();
      const pool = w.kind.kind === 'model_pool' ? w.kind.pool_key.toLowerCase() : '';
      if (wantsThirdParty) {
        return (
          id.startsWith('3p-') ||
          id.startsWith('3p_') ||
          id.startsWith('claude_') ||
          id.startsWith('claude-') ||
          pool.startsWith('3p') ||
          pool.startsWith('claude')
        );
      }
      return id.startsWith('gemini-') || id.startsWith('gemini_') || pool.startsWith('gemini');
    });
    if (matched.length > 0) {
      return matched;
    }
  }

  return freshWindows;
}

/**
 * Computes the primary remaining subscription quota for the collapsed pill's left-ear agent badge.
 * - `mode === 'five_hour'` (default): prefers 5h windows, else primary window (`monthly`/`cursor_models`/first window).
 * - `mode === 'bottleneck'`: selects the tightest remaining window (`min(5h, 7d)`).
 * Strictly returns `null` when disabled or when no valid subscription quota windows exist.
 */
export function resolveCollapsedBottleneckQuota(
  agentId: AgentId | null | undefined,
  model: string | null | undefined,
  snapshot: AgentUsageSnapshot | null | undefined,
  nowMs: number,
  enabled: boolean,
  mode: CollapsedQuotaRingMode = 'five_hour',
): BottleneckQuota | null {
  const candidates = filterCollapsedQuotaCandidates(agentId, model, snapshot, nowMs, enabled);
  if (candidates.length === 0) return null;

  if (mode === 'five_hour') {
    const fiveHourCandidates = candidates.filter(w => quotaPeriod(w) === '5h');
    if (fiveHourCandidates.length > 0) {
      return pickTightestQuota(fiveHourCandidates);
    }
    const primaryWindow = candidates.find(isPrimaryNonFiveHourWindow) ?? candidates[0];
    return toBottleneckQuota(primaryWindow);
  }

  return pickTightestQuota(candidates);
}

/**
 * Computes the secondary / weekly subscription quota for the collapsed pill's right-ear ring:
 * - When an agent has both 5h and 7d windows (Claude, Codex, Antigravity): prefers 7d unless already primary.
 * - When an agent has Monthly + Extra/Bonus/Trial/API secondary windows (WorkBuddy, Cursor, Kiro):
 *   returns the second distinct non-expired window (preferring secondary pool windows).
 * - When an agent has only 1 window (or 0 windows, or disabled): returns `null` so no empty ring renders.
 */
export function resolveCollapsedSecondaryQuota(
  agentId: AgentId | null | undefined,
  model: string | null | undefined,
  snapshot: AgentUsageSnapshot | null | undefined,
  nowMs: number,
  enabled: boolean,
  primaryWindowId?: string | null,
): BottleneckQuota | null {
  const candidates = filterCollapsedQuotaCandidates(agentId, model, snapshot, nowMs, enabled);
  if (candidates.length < 2) return null;

  const primary = candidates.find((w) => w.id === primaryWindowId) ?? candidates[0];
  const period = quotaPeriod(primary);
  const distinct = candidates.filter(w => w.id !== primary.id && (!period || quotaPeriod(w) !== period));
  if (distinct.length === 0) return null;

  // In bottleneck mode the weekly window can already be on the left.
  // Never paint the same period twice, even if more than one pool exists.
  const preferred = distinct.filter(w => quotaPeriod(w) === (period === '7d' ? '5h' : '7d'));
  if (preferred.length > 0) return pickTightestQuota(preferred);

  const secondaryPool = distinct.find(isSecondaryPoolWindow);
  if (secondaryPool) {
    return toBottleneckQuota(secondaryPool);
  }

  return toBottleneckQuota(distinct[0]);
}
