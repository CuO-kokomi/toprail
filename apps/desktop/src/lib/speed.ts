import type { AgentId } from '@/types/protocol';

// Mirrors toprail_adapters::speed. All times are milliseconds. A point is
// a completed request, never a whole session or a token-count snapshot.
export type SpeedRange = 'today' | 'week' | 'month';
export type SpeedMode = 'generation' | 'request';

export interface SpeedPoint {
  at_ms: number;
  agent_id: AgentId;
  model: string;
  output_tokens: number;
  duration_ms: number;
}

export interface SpeedStats {
  count: number;
  output_tokens: number;
  average: number;
  median: number;
  p90: number;
  recent: SpeedPoint[];
}

export interface SpeedModel {
  agent_id: AgentId;
  model: string;
  stats: SpeedStats;
}

export interface SpeedBreakdown {
  all: SpeedStats | null;
  models: SpeedModel[];
}

export interface SpeedReport {
  generation: SpeedBreakdown;
  request: SpeedBreakdown;
  updated_at_ms: number;
  skipped_files: number;
}

export type SpeedTarget = Pick<SpeedModel, 'agent_id' | 'model'>;

export const speedKey = (model: SpeedTarget) =>
  JSON.stringify([model.agent_id, model.model]);

export const pointRate = (point: SpeedPoint) => 1000 * point.output_tokens / point.duration_ms;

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
