import type { CostSummary, CostWindowBreakdown, ProjectBreakdown, SpendBucket, TokenTotals } from '@/types/protocol';
import { sumTokenTotals } from './agentPriority.ts';
import { addTokens, mergeProjects, usagePeriods } from './usage.ts';

// Generate every drill-down from the same demo rows so filtering by model,
// project or agent reconciles with the header. These never feed native IPC.
export function createDemoCostSummary(now = Date.now()): CostSummary {
  const nowIso = (offset = 0) => new Date(now + offset * 1000).toISOString();
  const updated = nowIso();
  const snapshots: CostSummary['by_agent'] = {
    claude_code: {
      agent_id: 'claude_code',
      windows: [
        { id: '5h', kind: { kind: 'rolling_hours', hours: 5 }, used_percent: 38, resets_at: nowIso(9420) },
        { id: '7d', kind: { kind: 'rolling_days', days: 7 }, used_percent: 24, resets_at: nowIso(388800) },
      ],
      tokens_today: {
        input_tokens: 410_000,
        output_tokens: 82_000,
        cache_read_tokens: 3_150_000,
        cache_write_tokens: 190_000,
        reasoning_tokens: 18_000,
      },
      cost_today_usd: 5.18,
      cost_basis: 'subscription_quota',
      plan_tier: 'Max 5x',
      active_model: 'claude-sonnet-4-6',
      source: 'statusline',
      updated_at: updated,
    },
    codex: {
      agent_id: 'codex',
      windows: [
        { id: '5h', kind: { kind: 'rolling_hours', hours: 5 }, used_percent: 98, resets_at: nowIso(12100) },
        { id: '7d', kind: { kind: 'rolling_days', days: 7 }, used_percent: 31, resets_at: nowIso(275000) },
      ],
      tokens_today: {
        input_tokens: 365_000,
        output_tokens: 74_000,
        cache_read_tokens: 2_210_000,
        cache_write_tokens: 110_000,
        reasoning_tokens: 54_000,
      },
      cost_today_usd: 4.12,
      cost_basis: 'subscription_quota',
      plan_tier: 'Pro',
      active_model: 'gpt-5.3-codex',
      source: 'local_logs',
      updated_at: updated,
    },
    opencode: {
      agent_id: 'opencode',
      windows: [],
      tokens_today: {
        input_tokens: 215_000,
        output_tokens: 49_000,
        cache_read_tokens: 1_120_000,
        cache_write_tokens: 68_000,
        reasoning_tokens: 36_000,
      },
      cost_today_usd: 1.94,
      cost_basis: 'api_equivalent',
      plan_tier: 'BYOK',
      active_model: 'deepseek-r1',
      source: 'local_sqlite',
      updated_at: updated,
    },
    gemini_cli: {
      agent_id: 'gemini_cli',
      windows: [
        { id: 'daily', kind: { kind: 'daily' }, used_percent: 16, resets_at: nowIso(31200) },
        { id: '7d', kind: { kind: 'rolling_days', days: 7 }, used_percent: 19, resets_at: nowIso(410000) },
      ],
      tokens_today: {
        input_tokens: 248_000,
        output_tokens: 44_000,
        cache_read_tokens: 1_410_000,
        cache_write_tokens: 78_000,
        reasoning_tokens: 21_000,
      },
      cost_today_usd: 2.08,
      cost_basis: 'api_equivalent',
      plan_tier: 'AI Pro',
      active_model: 'gemini-2.5-pro',
      source: 'local_logs',
      updated_at: updated,
    },
    antigravity: {
      agent_id: 'antigravity',
      windows: [
        { id: 'gemini_5h', kind: { kind: 'model_pool', pool_key: 'gemini_5h' }, used_percent: 28, resets_at: nowIso(11400) },
        { id: 'gemini_7d', kind: { kind: 'model_pool', pool_key: 'gemini_7d' }, used_percent: 14, resets_at: nowIso(462000) },
        { id: 'claude_5h', kind: { kind: 'model_pool', pool_key: 'claude_5h' }, used_percent: 76, resets_at: nowIso(5200) },
        { id: 'claude_7d', kind: { kind: 'model_pool', pool_key: 'claude_7d' }, used_percent: 52, resets_at: nowIso(320000) },
      ],
      tokens_today: {
        input_tokens: 182_000,
        output_tokens: 37_000,
        cache_read_tokens: 1_050_000,
        cache_write_tokens: 64_000,
        reasoning_tokens: 13_000,
      },
      cost_today_usd: 1.54,
      cost_basis: 'subscription_quota',
      plan_tier: 'Ultra',
      active_model: 'gemini-2.5-pro',
      source: 'local_logs',
      updated_at: updated,
    },
  };
  const breakdown = (period: 0 | 1 | 2, prior?: CostWindowBreakdown): CostWindowBreakdown => {
    const series: Record<string, Record<string, SpendBucket>> = {};
    const periods = usagePeriods((['today', 'week', 'month'] as const)[period], now).filter(p => !p.future);
    const empty: TokenTotals = { input_tokens: 0, output_tokens: 0, cache_read_tokens: 0, cache_write_tokens: 0, reasoning_tokens: 0 };
    const result: CostWindowBreakdown = { total_usd: 0, tokens: empty, by_agent: [], by_model: [] };
    const projects: Record<string, ProjectBreakdown[]> = {};
    const add = (id: string, name: string, costs: number[], sessions: number[], split: Array<[string, number]>) => {
      const snap = snapshots[id];
      const cost = costs[period];
      const scale = cost / snap.cost_today_usd!;
      const scaleTokens = (ratio: number) => {
        const tokens = { ...snap.tokens_today };
        for (const key of Object.keys(tokens) as (keyof TokenTotals)[]) {
          tokens[key] = Math.round(tokens[key] * scale * ratio);
        }
        return tokens;
      };
      let tokens = empty, cents = 0, count = 0;
      for (const [i, [model, weight]] of split.entries()) {
        if (!weight) continue;
        const part = scaleTokens(weight);
        const last = i === split.length - 1;
        const amount = last ? Math.round(cost * 100) - cents : Math.round(cost * 100 * weight);
        const n = last ? sessions[period] - count : Math.round(sessions[period] * weight);
        result.by_model.push({ agent_id: id, model, cost_usd: amount / 100, tokens: part, session_count: n });
        const project_name = i ? 'toprail' : name;
        (projects[id] ??= []).push({ project_name, cwd: '/demo/' + project_name, cost_usd: amount / 100, tokens: part, session_count: n });
        cents += amount;
        count += n;
        tokens = addTokens(tokens, part);
      }
      result.by_agent.push({ agent_id: id, cost_usd: cost, tokens, session_count: count });
      result.tokens = addTokens(result.tokens, tokens);
      // The longer preview periods extend (rather than regenerate) the
      // shorter one. Preserve cents and integer token totals after rounding.
      const history: Record<string, SpendBucket> = {};
      const prev = prior?.by_agent.find(a => a.agent_id === id);
      if (prev) {
        if (period === 1) history[periods[periods.length - 1].key] = {
          cost_usd: prev.cost_usd, tokens: sumTokenTotals(prev.tokens), unpriced: false,
        };
        else Object.assign(history, prior?.by_time?.[id]);
      }
      const rest = periods.filter(p => !history[p.key]);
      const weights = rest.map((_, i) => 2 + (i * 13 + count + i * count) % 19);
      let weight = weights.reduce((a, b) => a + b, 0);
      let usd = cents - Math.round((prev?.cost_usd ?? 0) * 100);
      let remaining = sumTokenTotals(tokens) - sumTokenTotals(prev?.tokens);
      rest.forEach(({ key }, i) => {
        const portion = weights[i] / weight;
        const subtotal = Math.round(usd * portion), quantity = Math.round(remaining * portion);
        history[key] = { cost_usd: subtotal / 100, tokens: quantity, unpriced: false };
        usd -= subtotal;
        remaining -= quantity;
        weight -= weights[i];
      });
      series[id] = history;
      result.total_usd += cost;
    };
    add('claude_code', 'edge-gateway', [5.18, 31.4, 118.5], [7, 42, 146], [
      ['claude-sonnet-4-6', .66], ...(period === 2 ? [['claude-haiku-4-5', .06] as [string, number]] : []),
      ['claude-opus-4-6', period === 2 ? .28 : .34],
    ]);
    add('codex', 'desktop', [4.12, 24.8, 88.25], [6, 31, 108], period === 0
      ? [['gpt-5.4', 1]] : [['gpt-5.4', .76], ['gpt-5.3-codex', .24]]);
    add('gemini_cli', 'ml-pipeline', [2.08, 12.6, 46.2], [3, 19, 72], [['gemini-2.5-pro', 1]]);
    add('opencode', 'design-system', [1.94, 10.22, 34.8], [4, 22, 68], [['deepseek-r1', 1]]);
    add('antigravity', 'toprail', [1.54, 7.4, 25], [2, 14, 53], [['gemini-2.5-pro', 1]]);
    result.by_time = series;
    result.projects_by_agent = projects;
    result.total_usd = Math.round(result.total_usd * 100) / 100;
    return result;
  };
  const today = breakdown(0), week = breakdown(1, today), month = breakdown(2, week);
  return {
    by_agent: snapshots, by_model: month.by_model,
    by_project: mergeProjects(month.projects_by_agent!, null).sort((a, b) => b.cost_usd - a.cost_usd),
    today_usd: today.total_usd, last_7d_usd: week.total_usd, last_30d_usd: month.total_usd,
    today_tokens: today.tokens, last_7d_tokens: week.tokens,
    today_breakdown: today, last_7d_breakdown: week, last_30d_breakdown: month,
    pricing_updated_at: nowIso(-3600), updated_at: updated, hourly_burn_rate_usd: 2.35,
  };
}
