import type {
  AgentId, CostSummary, CostWindowBreakdown, ModelBreakdown, ProjectBreakdown, SpendBucket, TokenTotals,
} from '@/types/protocol';
import { sumTokenTotals } from './agentPriority.ts';
import {
  bandRate, dayKey, speedKey, type SpeedBreakdown, type SpeedDay, type SpeedMode, type SpeedRange,
  type SpeedStats, type SpeedTarget, type TimeBand,
} from './speed.ts';

export type UsageRange = Exclude<SpeedRange, 'calendar'>;
export type Dimension = 'model' | 'agent' | 'project';
export type Ranking = 'cost' | 'tokens' | 'rate' | 'sessions';
export type Spend = Pick<ModelBreakdown, 'cost_usd' | 'session_count' | 'tokens' | 'unpriced'>;

export function usageWindow(summary: CostSummary | null, range: UsageRange) {
  switch (range) {
    case 'today': return summary?.today_breakdown;
    case 'week': return summary?.last_7d_breakdown;
    case 'month': return summary?.last_30d_breakdown;
  }
}

/** Absence is not zero. Never substitute another period or fleet totals. */
export function scopedSpend(window: CostWindowBreakdown | undefined, agent: AgentId | null): Spend | undefined {
  if (!window) return;
  if (agent) return window.by_agent.find(a => a.agent_id === agent);
  if (!window.by_agent.length && !window.total_usd && !sumTokenTotals(window.tokens)) return;
  return {
    tokens: window.tokens, cost_usd: window.total_usd,
    session_count: window.by_agent.reduce((n, a) => n + a.session_count, 0),
    unpriced: window.by_agent.some(a => a.unpriced),
  };
}

export function hitRatio(tokens?: TokenTotals) {
  if (!tokens) return null;
  const input = tokens.input_tokens + tokens.cache_read_tokens + tokens.cache_write_tokens;
  return input > 0 ? tokens.cache_read_tokens / input : null;
}

export function addTokens(a: TokenTotals, b: TokenTotals): TokenTotals {
  return {
    input_tokens: a.input_tokens + b.input_tokens,
    output_tokens: a.output_tokens + b.output_tokens,
    cache_read_tokens: a.cache_read_tokens + b.cache_read_tokens,
    cache_write_tokens: a.cache_write_tokens + b.cache_write_tokens,
    reasoning_tokens: a.reasoning_tokens + b.reasoning_tokens,
  };
}

/** The native index groups projects by working directory, not display name.
 * Aggregate only the chosen window; CostSummary.by_project is always 30d. */
export function mergeProjects(groups: Record<string, ProjectBreakdown[]>, agent: AgentId | null) {
  if (agent) return groups[agent] ?? [];
  const merged = new Map<string, ProjectBreakdown>();
  for (const rows of Object.values(groups)) {
    for (const row of rows) {
      const key = row.cwd || row.project_name;
      const prev = merged.get(key);
      merged.set(key, prev ? {
        ...prev,
        tokens: addTokens(prev.tokens, row.tokens),
        session_count: prev.session_count + row.session_count,
        cost_usd: prev.cost_usd + row.cost_usd,
        unpriced: prev.unpriced || row.unpriced,
      } : row);
    }
  }
  return [...merged.values()];
}

export interface UsageRow {
  key: string;
  agent?: AgentId;
  model?: SpeedTarget;
  project?: ProjectBreakdown;
  spend?: Spend;
  speed?: SpeedStats;
}

/** Outer join, with exact agent + model identity. A cost-only model still
 * belongs on the list; a timed response doesn't imply a billable session. */
export function usageRows(
  dimension: Dimension, agent: AgentId | null, window?: CostWindowBreakdown, data?: SpeedBreakdown,
): UsageRow[] {
  const rows = new Map<string, UsageRow>();
  if (dimension === 'project') {
    return mergeProjects(window?.projects_by_agent ?? {}, agent)
      .map(project => ({ key: project.cwd || project.project_name, project, spend: project }));
  }
  const matches = (id: string) => !agent || agent === id;
  if (dimension === 'agent') {
    for (const [id, speed] of Object.entries(data?.by_agent ?? {})) {
      if (matches(id)) rows.set(id, { key: id, agent: id, speed });
    }
    for (const spend of window?.by_agent ?? []) {
      const id = spend.agent_id;
      if (matches(id)) rows.set(id, { key: id, agent: id, spend, speed: rows.get(id)?.speed });
    }
  } else {
    for (const model of data?.models ?? []) {
      if (!matches(model.agent_id)) continue;
      const key = speedKey(model);
      rows.set(key, { key, model, agent: model.agent_id, speed: model.stats });
    }
    for (const model of window?.by_model ?? []) {
      if (!matches(model.agent_id)) continue;
      const key = speedKey(model);
      rows.set(key, { key, model, agent: model.agent_id, spend: model, speed: rows.get(key)?.speed });
    }
  }
  return [...rows.values()];
}

export function rankValue(row: UsageRow, by: Ranking): number | undefined {
  switch (by) {
    case 'tokens': return row.spend && sumTokenTotals(row.spend.tokens);
    case 'cost': return row.spend?.unpriced && !row.spend.cost_usd ? undefined : row.spend?.cost_usd;
    case 'sessions': return row.spend?.session_count;
    case 'rate': return row.speed?.average;
  }
}

export function rankUsage(rows: UsageRow[], by: Ranking, ascending: boolean) {
  return [...rows].sort((a, b) => {
    const left = rankValue(a, by), right = rankValue(b, by);
    // Missing values always come last, even with ascending sort.
    if (left == null || right == null) {
      if (left !== right) return left == null ? 1 : -1;
    } else if (left !== right) return ascending ? left - right : right - left;
    return a.key.localeCompare(b.key);
  });
}

/** Rolling windows may cover two partial local dates. Add calendar days at
 * local noon, not multiples of 24 hours across a DST boundary. */
export function usagePeriods(range: UsageRange, now: number) {
  const today = new Date(now);
  if (range === 'today') {
    return Array.from({ length: 4 }, (_, i) => ({
      key: String(i), stamp: new Date(now), future: i * 6 > today.getHours(),
    }));
  }
  const cursor = new Date(now - (range === 'week' ? 7 : 30) * 86400000);
  cursor.setHours(12, 0, 0, 0);
  today.setHours(12, 0, 0, 0);
  const result = [];
  while (cursor <= today) {
    result.push({ key: dayKey(cursor), stamp: new Date(cursor), future: false });
    cursor.setDate(cursor.getDate() + 1);
  }
  return result;
}

/** Spend belongs to session updates, speed to timed responses. Join only
 * at the displayed local period, without dividing cost by timed output. */
export function usageTrend(
  range: UsageRange, now: number, agent: AgentId | null, costs: CostWindowBreakdown,
  days: SpeedDay[], mode: SpeedMode, stats?: SpeedStats | null,
) {
  const buckets = new Map<string, SpendBucket>();
  for (const [id, series] of Object.entries(costs.by_time ?? {})) {
    if (agent && agent !== id) continue;
    for (const [key, part] of Object.entries(series)) {
      const bucket = buckets.get(key) ?? { cost_usd: 0, tokens: 0, unpriced: false };
      bucket.cost_usd += part.cost_usd;
      bucket.tokens += part.tokens;
      bucket.unpriced ||= part.unpriced;
      buckets.set(key, bucket);
    }
  }
  const timed = new Map<string, TimeBand>();
  if (range === 'today') {
    stats?.bands.forEach((b, i) => timed.set(String(i), b));
  } else {
    for (const row of days) {
      if (agent && agent !== row.agent_id) continue;
      const clock = row[mode];
      if (!clock) continue;
      const band = timed.get(row.date) ?? { count: 0, output: 0, duration_ms: 0 };
      band.count += clock.count;
      band.output += clock.output;
      band.duration_ms += clock.duration_ms;
      timed.set(row.date, band);
    }
  }
  return usagePeriods(range, now).map(period => {
    const spend = buckets.get(period.key);
    const time = timed.get(period.key);
    return {
      ...period,
      cost: spend?.unpriced && !spend.cost_usd ? undefined : spend?.cost_usd,
      partial: spend?.unpriced,
      tokens: spend?.tokens,
      rate: time ? bandRate(time) ?? undefined : undefined,
      samples: time?.count ?? 0,
    };
  });
}
