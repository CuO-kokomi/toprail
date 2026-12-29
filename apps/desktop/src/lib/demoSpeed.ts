import { dayKey, pointRate, type SpeedDay, type SpeedPoint, type SpeedRange, type SpeedReport, type SpeedStats } from './speed.ts';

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
  const waits = points.flatMap(p => p.first_ms == null ? [] : [p.first_ms]).sort((a, b) => a - b);
  const paired = waits.length;
  const bands = Array.from({ length: 4 }, () => ({ output: 0, duration_ms: 0, count: 0 }));
  for (const p of points) {
    const band = bands[Math.floor(new Date(p.at_ms).getHours() / 6)];
    band.output += p.output_tokens;
    band.duration_ms += p.duration_ms;
    band.count++;
  }
  return {
    bands, paired,
    p10: values[Math.ceil(count * .1) - 1],
    first_ms: paired ? (waits[Math.floor(paired / 2)] + waits[Math.floor((paired - 1) / 2)]) / 2 : null,
    average: 1000 * output / time, count, output_tokens: output,
    median: (values[Math.floor(count / 2)] + values[Math.floor((count - 1) / 2)]) / 2,
    p90: values[Math.ceil(count * .9) - 1],
    recent: points.slice(-24),
  };
}

export function createDemoSpeedReport(range: SpeedRange, now = Date.now()): SpeedReport {
  const counts = { today: 13, week: 109, month: 386, calendar: 386 };
  const daily = new Map<string, SpeedDay>();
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
      const at_ms = now - Math.round(age(j));
      const first_ms = profile === 4 ? null : 620 + 97 * (j % 23);
      points.push({ at_ms, agent_id, model, duration_ms, output_tokens, first_ms });
      const date = dayKey(new Date(at_ms));
      const key = date + model;
      const row: SpeedDay = daily.get(key) ?? { date, agent_id, model, requests: 0, output: 0 };
      if (includeWait) {
        row.output += output_tokens;
        row.requests++;
      }
      if (range !== 'calendar') {
        const clock = includeWait ? 'request' : 'generation';
        const band = row[clock] ??= { output: 0, duration_ms: 0, count: 0 };
        band.output += output_tokens;
        band.duration_ms += duration_ms;
        band.count++;
      }
      daily.set(key, row);
    }
    if (range === 'calendar') return { all: null, models: [], by_agent: {} };
    const models = profiles.flatMap(([agent_id, model]) => {
      const matching = points.filter(p => p.agent_id === agent_id && p.model === model);
      return matching.length ? [{ agent_id, model, stats: summarize(matching) }] : [];
    }).sort((a, b) => b.stats.average - a.stats.average);
    const by_agent = Object.fromEntries([...new Set(points.map(p => p.agent_id))]
      .map(id => [id, summarize(points.filter(p => p.agent_id === id))]));
    return { all: summarize(points), by_agent, models };
  };
  const generation = build(false), request = build(true);
  if (range === 'calendar') {
    const oldest = [...daily.values()].map(d => d.date).sort()[0];
    for (let n = 30; n < 183; n++) {
      const d = new Date(now);
      d.setDate(d.getDate() - n);
      const date = dayKey(d);
      if (date >= oldest || n % 9 === 2 || (d.getDay() === 0 && n % 3 !== 1)) continue;
      profiles.forEach(([agent_id, model], i) => {
        const requests = (n * 17 + i * 23 + n * i) % 21 - 8;
        if (requests > 0) daily.set(date + model, { agent_id, model, date, requests, output: requests * (350 + (n * 216 + i * 733) % 2060) });
      });
    }
  }
  return { generation, request, updated_at_ms: now, skipped_files: 0, days: [...daily.values()] };
}
