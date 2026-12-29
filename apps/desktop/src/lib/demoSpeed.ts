import { pointRate, type SpeedPoint, type SpeedRange, type SpeedReport, type SpeedStats } from './speed';

// Browser preview only. These are synthetic response timings; native IPC
// errors and empty local logs must never fall back to these values.
const profiles = [
  ['codex', 'gpt-5.4', [65, 71, 63, 56, 64, 78, 81, 69, 80, 72, 87, 76]],
  ['claude_code', 'claude-sonnet-4-6', [87, 98, 105, 81, 76, 85, 117, 92, 114, 101, 87, 93]],
  ['claude_code', 'claude-opus-4-6', [39, 51, 55, 49, 47, 61, 69, 63, 54, 50, 52, 60]],
  ['codex', 'gpt-5.3-codex', [91, 98, 86, 90, 73, 76, 72, 90, 104, 102, 96, 93]],
  ['claude_code', 'claude-haiku-4-5', [93, 121, 134, 108, 104, 117, 99, 119]],
] as const;

function summarize(points: SpeedPoint[]): SpeedStats {
  const count = points.length;
  const values = points.map(pointRate).sort((a, b) => a - b);
  const output = points.reduce((n, p) => n + p.output_tokens, 0);
  const time = points.reduce((n, p) => n + p.duration_ms, 0);
  return {
    average: 1000 * output / time, count, output_tokens: output,
    median: (values[Math.floor(count / 2)] + values[Math.floor((count - 1) / 2)]) / 2,
    p90: values[Math.ceil(count * .9) - 1],
    recent: points.slice(-24),
  };
}

export function createDemoSpeedReport(range: SpeedRange): SpeedReport {
  const now = Date.now();
  const counts = { today: 13, week: 109, month: 386 };
  const elapsed = now - new Date(now).setHours(0, 0, 0, 0);
  const day = 86_400_000;
  // Switching ranges should extend the same timeline, not reshuffle today's points.
  const age = (j: number) => {
    if (j < counts.today) return elapsed * (j + .04) / counts.today;
    if (j < counts.week) return elapsed + (7 * day - elapsed) * (j - counts.today + .5) / (counts.week - counts.today);
    return 7 * day + 23 * day * (j - counts.week + .5) / (counts.month - counts.week);
  };
  const build = (includeWait: boolean) => {
    const points: SpeedPoint[] = [];
    for (let j = counts[range] - 1; j >= 0; j--) {
      let profile = [0, 0, 0, 1, 1, 2, 2, 3, 3, 1, 0][j % 11];
      // Include both empty model details and older request-only logs in the demo.
      if (j < counts.today && profile === 3) profile = 0;
      if (j >= counts.week && j % 19 === 0) profile = 4;
      if (profile === 4 && !includeWait) continue;
      const [agent_id, model, rates] = profiles[profile];
      const rate = rates[(j + Math.floor(j / 7) * 3) % rates.length];
      const output_tokens = 320 + (j * 547 + 950) % 2100;
      const duration_ms = Math.round(output_tokens / rate * 1000) + (includeWait ? 620 + 97 * (j % 23) : 0);
      points.push({ at_ms: now - Math.round(age(j)), agent_id, model, duration_ms, output_tokens });
    }
    const models = profiles.flatMap(([agent_id, model]) => {
      const matching = points.filter(p => p.agent_id === agent_id && p.model === model);
      return matching.length ? [{ agent_id, model, stats: summarize(matching) }] : [];
    }).sort((a, b) => b.stats.average - a.stats.average);
    return { all: summarize(points), models };
  };
  return { generation: build(false), request: build(true), updated_at_ms: now, skipped_files: 0 };
}
