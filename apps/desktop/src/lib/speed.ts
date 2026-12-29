import type { AgentId } from '@/types/protocol';

// Mirrors toprail_adapters::speed. All times are milliseconds. A point is
// a completed request, never a whole session or a token-count snapshot.
export type SpeedRange = 'today' | 'week' | 'month' | 'calendar';
export type SpeedMode = 'generation' | 'request';

export interface SpeedPoint {
  at_ms: number;
  agent_id: AgentId;
  model: string;
  output_tokens: number;
  duration_ms: number;
  first_ms: number | null;
}

export interface TimeBand { count: number; output: number; duration_ms: number }

export interface SpeedDay {
  generation?: TimeBand;
  request?: TimeBand;
  date: string;
  agent_id: AgentId;
  model: string;
  requests: number;
  output: number;
}

export interface SpeedStats {
  count: number;
  output_tokens: number;
  average: number;
  median: number;
  p10: number;
  p90: number;
  first_ms: number | null;
  paired: number;
  bands: TimeBand[];
  recent: SpeedPoint[];
}

export interface SpeedModel {
  agent_id: AgentId;
  model: string;
  stats: SpeedStats;
}

export interface SpeedBreakdown {
  all: SpeedStats | null;
  by_agent: Record<string, SpeedStats>;
  models: SpeedModel[];
}

export interface SpeedReport {
  generation: SpeedBreakdown;
  request: SpeedBreakdown;
  updated_at_ms: number;
  skipped_files: number;
  days: SpeedDay[];
}

export type SpeedTarget = Pick<SpeedModel, 'agent_id' | 'model'>;

export const speedKey = (model: SpeedTarget) =>
  JSON.stringify([model.agent_id, model.model]);

export const pointRate = (point: SpeedPoint) => 1000 * point.output_tokens / point.duration_ms;

/** Agent percentiles and timing bands require the full sample set. Never
 * average per-model percentiles or try to reconstruct them from the tail. */
export function agentSpeeds(data: SpeedBreakdown | undefined, agent: AgentId | null) {
  if (!data || !agent) return data;
  return {
    all: data.by_agent[agent] ?? null,
    by_agent: data.by_agent,
    models: data.models.filter(m => m.agent_id === agent),
  };
}

// Keep the model filter when a range or timing method has no samples for it.
// An empty detail page is more useful than suddenly showing fleet averages.
export function speedSelection(data?: SpeedBreakdown, selected?: SpeedTarget) {
  if (!selected) return data?.all ?? null;
  return data?.models.find(m =>
    m.model === selected.model && m.agent_id === selected.agent_id,
  )?.stats ?? null;
}

export function plotPoints(points: SpeedPoint[]) {
  const rates = points.map(pointRate);
  const peak = Math.max(...rates, 1);
  return rates.map((rate, i) => ({
    x: rates.length === 1 ? 50 : 100 * i / (rates.length - 1),
    y: 96 - 88 * rate / peak,
    rate,
  }));
}

// Work in local calendar days, never 24-hour offsets. Local noon is stable
// across both DST changes and UTC offsets around midnight.
export function dayKey(date: Date) {
  return [String(date.getFullYear()), String(date.getMonth() + 1).padStart(2, '0'), String(date.getDate()).padStart(2, '0')].join('-');
}

export function calendarSummary(days: SpeedDay[], nowMs: number, metric: 'output' | 'requests') {
  const today = new Date(nowMs);
  today.setHours(12, 0, 0, 0);
  const start = new Date(today);
  start.setDate(today.getDate() - (today.getDay() + 6) % 7 - 25 * 7);
  const byDay = new Map<string, SpeedDay[]>();
  for (const row of days) {
    const list = byDay.get(row.date) ?? [];
    list.push(row);
    byDay.set(row.date, list);
  }
  const cells = Array.from({ length: 182 }, (_, i) => {
    const stamp = new Date(start);
    stamp.setDate(start.getDate() + i);
    const date = dayKey(stamp);
    const future = stamp > today;
    const rows = future ? [] : byDay.get(date) ?? [];
    const value = rows.reduce((sum, row) => sum + row[metric], 0);
    return { date, stamp, future, rows, value };
  });
  const values = cells.map(c => c.value).filter(v => v > 0).sort((a, b) => a - b);
  const high = values[Math.ceil(values.length * .9) - 1] || 1;
  const level = (n: number) => n === 0 ? 0 : Math.min(4, Math.ceil(4 * n / high));
  let streak = 0, longest = 0;
  for (const cell of cells) {
    if (cell.future) break;
    streak = cell.value ? streak + 1 : 0;
    longest = Math.max(streak, longest);
  }
  return { cells, active: values.length, total: values.reduce((a, b) => a + b, 0), longest, level };
}

export function bandRate(band: TimeBand) {
  return band.duration_ms > 0 && band.count > 0 ? band.output * 1000 / band.duration_ms : null;
}
