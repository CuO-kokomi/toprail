// Run on Node 23+ with built-in TypeScript stripping; no browser or installer needed.
import test from 'node:test';
import assert from 'node:assert/strict';
import { defaultShortcuts, formatShortcutDisplay as show, shortcutFromKey } from '../apps/desktop/src/lib/shortcuts.ts';
import { hudTheme, themes, capsuleChoices, hasBlur } from '../apps/desktop/src/lib/appearance.ts';
import {
  REST_WIDTH, READABLE_WIDTH, MAX_READABLE_WIDTH, capsuleWidth, sideInset,
  labelOpacity, percentOpacity, periodOpacity, glyphScale, islandTransition,
} from '../apps/desktop/src/lib/islandMotion.ts';
import {
  availableHistory, canFocus, centreText, cleanLabel, cycleSession, estimateQuota, sessionKey,
  showPeriod, statusLabel, taskGroups,
} from '../apps/desktop/src/lib/activity.ts';
import { createDemoCostSummary } from '../apps/desktop/src/lib/demoUsage.ts';
import { createDemoSpeedReport } from '../apps/desktop/src/lib/demoSpeed.ts';
import {
  hitRatio, mergeProjects, rankUsage, rankValue, scopedSpend, usagePeriods,
  usageRows, usageTrend, usageWindow,
} from '../apps/desktop/src/lib/usage.ts';
import { agentSpeeds, speedSelection, pointRate, speedKey, plotPoints, bandRate, calendarSummary, dayKey } from '../apps/desktop/src/lib/speed.ts';
import { groupAgentsForDoctor, scoreAgentUsefulness, sumTokenTotals } from '../apps/desktop/src/lib/agentPriority.ts';
import {
  capsuleSession,
  liveSubscriptionWindows,
  longQuotaWindow,
  openCapsule,
  quotaAgentWhileIdle,
  quotaPeriod,
  reconcileAttention,
  resolveCollapsedBottleneckQuota,
  resolveCollapsedSecondaryQuota,
  resolveRightEarKind,
} from '../apps/desktop/src/lib/capsule.ts';
import { isHighRiskApproval } from '../apps/desktop/src/lib/approvalSafety.ts';
import { cliTranslationIssue } from '../apps/desktop/src/lib/translatorPrefs.ts';

test('CLI translation shows an actionable message, including for legacy exit 127', () => {
  assert.equal(cliTranslationIssue('io error: local_cli_exit_127'), 'translator.cli_dependency');
  assert.equal(cliTranslationIssue('io error: local_cli_node_missing'), 'translator.cli_node_missing');
  assert.equal(cliTranslationIssue('agent not installed: codex'), 'translator.cli_missing');
  assert.equal(cliTranslationIssue('io error: local_cli_login_required'), 'translator.cli_sign_in');
  assert.equal(cliTranslationIssue('io error: local_cli_exit_1270'), 'translator.cli_failed');
  assert.equal(cliTranslationIssue('unknown private message'), 'translator.cli_failed');
});

test('platform accelerators: labels do not leak into stored strings', () => {
  const values = Object.values(defaultShortcuts);
  assert.deepEqual(values.map(s => show(s, true)), ['⌥A', '⌥D', '⌥S', '⇧⌘K']);
  assert.deepEqual(values.map(s => show(s, false)), ['Alt+A', 'Alt+D', 'Alt+S', 'Ctrl+Shift+K']);
  assert.equal(show('Alt+A', true, true), '⌥ Option + A');
  assert.equal(show('Ctrl+Shift+KeyB', true), '⌃⇧B');
  assert.equal(show('cmdorctrl+Shift+K', true), show('Shift+Cmd+K', true));
  assert.equal(show('CommandOrCtrl+shift+keyk', true), '⇧⌘K');
  assert.equal(show('CmdOrControl+Shift+k', false), 'Ctrl+Shift+K');
  assert.equal(shortcutFromKey({ code: 'KeyA', key: 'å', altKey: true }, true), 'Alt+A');
  assert.equal(shortcutFromKey({ code: 'KeyK', metaKey: true, shiftKey: true }, true), 'Command+Shift+K');
  assert.equal(shortcutFromKey({ code: 'KeyK', ctrlKey: true, shiftKey: true }, false), 'Ctrl+Shift+K');
  assert.equal(shortcutFromKey({ code: 'KeyA' }, true), null);
  assert.equal(shortcutFromKey({ code: 'AltLeft', altKey: true }, true), null);
});

test('every theme follows by default; every capsule override is independent of the expanded HUD', () => {
  assert.equal(themes.length, 6);
  assert.equal(capsuleChoices.length, 7);
  for (const glass_theme of themes) {
    assert.equal(hudTheme({ glass_theme }, false), glass_theme);
    for (const collapsed_glass_style of capsuleChoices) {
      const s = { glass_theme, collapsed_glass_style };
      assert.equal(hudTheme(s, true), glass_theme);
      const expected = collapsed_glass_style === 'auto' ? glass_theme : collapsed_glass_style;
      assert.equal(hudTheme(s, false), expected);
      assert.equal(hasBlur(expected), ['obsidian', 'frosted', 'ice', 'light'].includes(expected));
    }
  }
});

test('Hook Doctor never infers installation from residual config, costs or old sessions', () => {
  const agents = [
    { id: 'cursor', installed: false, integration_installed: true },
    { id: 'codex', installed: true, integration_installed: false },
    { id: 'kiro', installed: false, integration_installed: false },
    { id: 'claude_code', installed: true, integration_installed: true },
  ];
  const context = {
    agents, nowMs: Date.now(),
    fleet: { pending_approvals: [], pending_questions: [], sessions: [{ agent_id: 'kiro', state: { kind: 'idle' } }] },
    costSummary: { by_agent: { kiro: { cost_today_usd: 8 } } },
  };
  const grouped = groupAgentsForDoctor(agents, context);
  assert.deepEqual(grouped.installed.map(a => a.id), ['claude_code', 'codex']);
  assert.deepEqual(grouped.other.map(a => a.id), ['cursor', 'kiro']);
  assert.equal(scoreAgentUsefulness('cursor', context), 0);
});

const now = Date.parse('2026-04-01T00:00:00Z');
const five = { id: '5h', kind: { kind: 'rolling_hours', hours: 5 }, used_percent: 28, resets_at: null };
const week = { id: '7d', kind: { kind: 'rolling_days', days: 7 }, used_percent: 54, resets_at: null };
const usage = { agent_id: 'codex', windows: [week, five], cost_basis: 'subscription_quota' };

function quotas(windows, mode = 'five_hour', { agent = 'codex', model, enabled = true, ...other } = {}) {
  const args = [agent, model, { ...usage, windows, ...other }, now, enabled];
  const left = resolveCollapsedBottleneckQuota(...args, mode);
  const right = resolveCollapsedSecondaryQuota(...args, left?.windowId);
  return [left, right].map(q => q ? [q.windowId, q.remainingPercent] : null);
}

test('capsule labels are remaining quota, not used; bottleneck never repeats the weekly window', () => {
  for (const pair of [[five, week], [week, five]]) {
    assert.deepEqual(quotas(pair), [['5h', 72], ['7d', 46]]);
    assert.deepEqual(quotas(pair, 'bottleneck'), [['7d', 46], ['5h', 72]]);
  }
  assert.deepEqual(quotas([week, week]), [['7d', 46], null]);
  assert.deepEqual(quotas([{ ...five, used_percent: -54 }, { ...week, used_percent: 150 }]),
    [['5h', 100], ['7d', 0]]);
  const short = { ...five, id: '1h', kind: { kind: 'rolling_hours', hours: 1 }, used_percent: 98 };
  assert.deepEqual(quotas([short, week, five]), [['5h', 72], ['7d', 46]]);
});

test('stretched icons name the actual period, including reversed bottlenecks and named pools', () => {
  const args = ['codex', null, usage, now, true];
  for (const [mode, expected] of [['five_hour', ['5h', '7d']], ['bottleneck', ['7d', '5h']]]) {
    const left = resolveCollapsedBottleneckQuota(...args, mode);
    const right = resolveCollapsedSecondaryQuota(...args, left.windowId);
    assert.deepEqual([left.period, right.period], expected);
  }
  assert.equal(quotaPeriod({ id: 'long', kind: { kind: 'rolling_hours', hours: 168 } }), '7d');
  assert.equal(quotaPeriod({ id: 'time', kind: { kind: 'custom', duration_secs: 18000 } }), '5h');
  const pool = key => ({ id: key, kind: { kind: 'model_pool', pool_key: key } });
  assert.equal(quotaPeriod(pool('3p-weekly')), '7d');
  assert.equal(quotaPeriod(pool('gemini_5h')), '5h');
  for (const key of ['15h', '17d', 'biweekly', 'extra_credits']) assert.equal(quotaPeriod(pool(key)), undefined);
  assert.equal(quotaPeriod({ ...week, kind: { kind: 'monthly' } }), undefined);
  assert.deepEqual(quotas([five, { ...five, id: 'other_short' }]), [['5h', 72], null]);
  assert.deepEqual(quotas([week, { ...week, id: 'other_week' }]), [['7d', 46], null]);
});

test('unavailable quotas leave original glyphs unnumbered, including expired/foreign windows', () => {
  assert.deepEqual(quotas([]), [null, null]);
  assert.deepEqual(quotas([five]), [['5h', 72], null]);
  assert.deepEqual(quotas([week, { ...five, resets_at: new Date(now - 90_000).toISOString() }]), [['7d', 46], null]);
  assert.deepEqual(quotas([five, { ...week, used_percent: NaN }]), [['5h', 72], null]);
  for (const reason of [{ enabled: false }, { agent: 'cursor' }, { cost_basis: 'api_equivalent' }]) {
    assert.deepEqual(quotas([five, week], 'five_hour', reason), [null, null]);
  }
});

test('secondary rings support monthly/extra credits and honor the active model pool', () => {
  const month = { ...five, id: 'monthly', kind: { kind: 'monthly' } };
  const extra = { ...week, id: 'extra_credits', kind: { kind: 'model_pool', pool_key: 'extra_credits' } };
  assert.deepEqual(quotas([extra, month]), [['monthly', 72], ['extra_credits', 46]]);
  const windows = [
    { ...five, id: 'gemini_5h', used_percent: 90 }, { ...week, id: 'gemini_7d' },
    { ...five, id: '3p_5h' }, { ...week, id: '3p_7d' },
  ];
  const agent = 'antigravity';
  assert.deepEqual(quotas(windows, 'five_hour', { agent, agent_id: agent, model: 'claude', active_model: 'gemini' }),
    [['3p_5h', 72], ['3p_7d', 46]]);
  // Quota detail must keep an explicitly selected ID after the user's model changes.
  assert.equal(liveSubscriptionWindows(agent, { ...usage, agent_id: agent, windows, active_model: 'gemini' }, now)
    .some(w => w.id === '3p_5h'), true);
});

const codex = { agent_id: 'codex', id: 'a', state: { kind: 'running_tool' } };
const other = { agent_id: 'claude_code', id: 'b', state: { kind: 'thinking' } };
const clear = { sessions: [codex, other], dominant_session_id: 'a', pending_approvals: [], pending_questions: [] };
const question = { ...clear, pending_questions: [{ session_id: 'b', agent_id: other.agent_id }] };
const approval = { ...question, pending_approvals: [{ session_id: 'a', agent_id: codex.agent_id }] };

test('the glyph, status and quota target belong to the same request even before a session arrives', () => {
  assert.equal(capsuleSession(clear, null).session, codex);
  assert.equal(capsuleSession(clear, 'b').session, other);
  assert.equal(capsuleSession(approval, 'b').session, codex);
  assert.equal(capsuleSession(question, 'a').session, other);
  assert.deepEqual(capsuleSession({ ...approval, sessions: [{ ...other, id: 'a' }] }, 'a'),
    { session: null, agentId: 'codex' });
  assert.equal(resolveRightEarKind(codex, { hasPendingApproval: true, completionFlash: true, hasPendingQuestion: true }), 'waiting_approval');
  assert.equal(resolveRightEarKind(null, { hasPendingQuestion: true, completionFlash: true }), 'waiting_answer');
  assert.equal(resolveRightEarKind({ ...codex, active_tool: { name: 'compact' } }), 'compacting');
  assert.equal(resolveRightEarKind(null), 'idle');
});

test('requests advance, dismiss remotely and never replace another workbench page', () => {
  assert.equal(openCapsule(approval), 'approval');
  assert.equal(openCapsule(question), 'question');
  assert.equal(openCapsule(clear), 'widgets');
  const state = { expanded: true, inlineMode: 'approval', locked: false, fleet: approval };
  assert.deepEqual(reconcileAttention(state, approval), {});
  assert.deepEqual(reconcileAttention(state, question), { expanded: true, inlineMode: 'question' });
  assert.deepEqual(reconcileAttention(state, clear), { expanded: false, inlineMode: 'widgets' });
  assert.deepEqual(reconcileAttention({ ...state, locked: true }, clear), { expanded: true, inlineMode: 'widgets' });
  for (const inlineMode of ['translator', 'cost', 'speed', 'settings', 'sessions', 'doctor']) {
    assert.deepEqual(reconcileAttention({ ...state, inlineMode, fleet: clear }, question), {});
  }
  assert.deepEqual(reconcileAttention({ ...state, expanded: false, fleet: clear }, approval), {});
});

test('review panel and widget recognize risk in both summaries and raw arguments', () => {
  const request = { tool_name: 'Shell', summary: 'npm run typecheck', supports_always_allow: true };
  assert.equal(isHighRiskApproval(request), false);
  assert.equal(isHighRiskApproval({ ...request, raw_args: { command: 'git reset --hard' } }), true);
  assert.equal(isHighRiskApproval({ ...request, summary: 'sudo some-tool' }), true);
});

test('idle capsule can retain genuine quota without claiming a running session', () => {
  const cursor = { ...usage, agent_id: 'cursor' };
  const paid = { ...usage, agent_id: 'api', cost_basis: 'api_equivalent' };
  assert.equal(quotaAgentWhileIdle('cursor', { codex: usage, cursor }, now), 'cursor');
  assert.equal(quotaAgentWhileIdle('api', { api: paid, codex: usage }, now), 'codex');
  assert.equal(quotaAgentWhileIdle('api', { api: paid }, now), null);
  assert.equal(quotaAgentWhileIdle('codex', undefined, now), null);
});

test('long localized single lines grow the capsule, not the quota tracks', () => {
  const english = capsuleWidth(146, true, 1024); // Codex · Waiting Input, 2% / 69%
  assert.equal(english, 308);
  assert.equal(english - sideInset(true) * 2, 150);
  assert.equal(capsuleWidth(105, true, 1024), READABLE_WIDTH);
  assert.equal(capsuleWidth(146, false, 1024), READABLE_WIDTH);
  assert.equal(capsuleWidth(400, true, 1024), MAX_READABLE_WIDTH);
  assert.equal(capsuleWidth(400, true, 340), 340);
});

test('capsule reveals are continuous, reversible and bounded throughout a stretch', () => {
  assert.equal(labelOpacity(REST_WIDTH), 0);
  assert.equal(percentOpacity(REST_WIDTH), 0);
  assert.equal(periodOpacity(REST_WIDTH), 0);
  assert.equal(glyphScale(REST_WIDTH) * 28, 26);
  for (const sample of [labelOpacity, percentOpacity, periodOpacity, glyphScale]) {
    let previous = sample(REST_WIDTH);
    for (let width = REST_WIDTH + 1; width <= READABLE_WIDTH; width++) {
      const next = sample(width);
      assert.ok(next >= previous && next - previous < .05);
      assert.ok(next >= 0 && next <= 1);
      assert.ok(labelOpacity(width) >= percentOpacity(width));
      previous = next;
    }
    assert.equal(sample(READABLE_WIDTH), 1);
    assert.equal(sample(392), 1);
  }
  assert.equal(percentOpacity(250), 0, 'no percentages before the side tracks fit');
  assert.ok(percentOpacity(276) > 0 && percentOpacity(276) < 1);
});

test('speed details never fall back to another agent or the global average on empty ranges', () => {
  const a = { agent_id: 'codex', model: 'shared', stats: { average: 120 } };
  const b = { agent_id: 'claude_code', model: 'shared', stats: { average: 30 } };
  const week = { all: { average: 70 }, models: [a, b] };
  const today = { all: b.stats, models: [b] };
  assert.notEqual(speedKey(a), speedKey(b));
  assert.equal(speedSelection(week, a), a.stats);
  assert.equal(speedSelection(week, b), b.stats);
  assert.equal(speedSelection(today, a), null);
  assert.equal(speedSelection(undefined, a), null);
  assert.equal(speedSelection(today), b.stats);
  assert.equal(speedSelection(week), week.all);
});

test('token rate uses seconds and a single request is plotted at the center', () => {
  const p = { output_tokens: 300, duration_ms: 2500 };
  assert.equal(pointRate(p), 120);
  assert.deepEqual(plotPoints([]), []);
  assert.deepEqual(plotPoints([p]), [{ x: 50, y: 8, rate: 120 }]);
  assert.deepEqual(plotPoints([p, { ...p, duration_ms: 5000 }]),
    [{ x: 0, y: 8, rate: 120 }, { x: 100, y: 52, rate: 60 }]);
});

test('a steady opening does not overshoot; reduced motion skips all size animation', () => {
  for (const phase of ['panel', 'pill', 'rest']) {
    assert.deepEqual(islandTransition(phase, true), { duration: 0 });
    const transition = islandTransition(phase, false);
    if (phase === 'rest') {
      assert.ok(transition.ease.every(n => n >= 0 && n <= 1));
    } else {
      assert.ok(transition.damping ** 2 >= 4 * transition.stiffness * transition.mass);
    }
  }
});

test('flush-top and notched capsules never replace their glyphs when stretched', () => {
  for (const period of ['5h', '7d']) {
    assert.equal(showPeriod(true, true, period), undefined);
    assert.equal(showPeriod(true, false, period), undefined);
    assert.equal(showPeriod(false, true, period), undefined);
    assert.equal(showPeriod(false, false, period), period);
  }
  assert.equal(showPeriod(false, false), undefined);
});

test('capsule aliases and metrics preserve approvals, errors and completions', () => {
  const s = { project_name: 'editor', model: 'm4' };
  const line = (mode, kind = 'thinking', rate = 57.9) => centreText(mode, s, kind, 'default', '00:07', rate);
  assert.equal(line('project'), 'editor');
  assert.equal(line('model'), 'm4');
  assert.equal(line('speed'), '≈58 tok/s');
  assert.equal(line('speed', 'thinking', null), 'default');
  assert.equal(line('elapsed'), '00:07');
  assert.equal(line('smart', 'thinking', null), '00:07');
  assert.equal(line('smart', 'running_tool'), 'default');
  for (const kind of ['waiting_approval','waiting_answer','error','completed','disconnected']) {
    for (const mode of ['speed', 'status', 'model', 'project', 'elapsed', 'smart']) {
      assert.equal(line(mode, kind), 'default');
    }
    assert.equal(statusLabel(kind, 'default', { [kind]: 'other' }), 'default');
  }
  assert.equal(statusLabel('thinking', 'Thinking', { thinking: ' 建模中 ' }), '建模中');
  assert.equal(statusLabel('idle', 'Idle', { idle: '  ' }), 'Idle');
  assert.equal(cleanLabel(' 🪄'.trim().repeat(14)), '🪄'.repeat(12));
  assert.equal(cleanLabel(' test\n\u202e '), 'test');
});

test('task center keeps same-ID agents, limits focus to live processes, and cycles in stable order', () => {
  const session = (agent_id, kind, cwd, pid = 100) => ({
    agent_id, id: 'same', state: { kind }, project_name: 'web', cwd, pid, updated_at: '2026-01-01T12:00:00Z',
  });
  const c = session('codex', 'thinking', '/one/web');
  const a = session('claude_code', 'running_tool', '/one/web');
  const b = session('opencode', 'waiting_approval', '/two/web', null);
  const d = session('gemini_cli', 'waiting_user', '/two/web');
  const sessions = [c, a, b, d];
  assert.notEqual(sessionKey(c), sessionKey(a));
  assert.equal(availableHistory(sessions, 'codex', 'same'), c);
  assert.equal(availableHistory(sessions, 'cursor', 'same'), undefined);
  assert.deepEqual(taskGroups(sessions), [['/two/web', [b]], ['/one/web', [c, a]]]);
  assert.equal(canFocus(c), true);
  for (const s of [b, undefined, session('codex', 'disconnected', '', 32), { ...a, pid: 0 }]) assert.equal(canFocus(s), false);
  const fleet = { sessions, dominant_session_id: 'same', dominant_agent_id: 'claude_code', pending_approvals: [], pending_questions: [] };
  assert.equal(capsuleSession(fleet, null).session, a);
  assert.equal(capsuleSession(fleet, 'same', 'opencode').session, b);
  assert.equal(cycleSession([a, d], d, 1), null);
  assert.equal(cycleSession([a, c], a, -1), c);
  const next = cycleSession(sessions, c, 1);
  assert.equal(cycleSession([...sessions].reverse(), next, -1), c);
});

test('forecast needs fresh independent increases, excludes reset boundaries, counter drops, long gaps and cached data', () => {
  const now = Date.parse('2026-06-01T12:00:00Z');
  const hour = 3600000;
  const reset = now + 2 * hour;
  const sample = (minutes, used, cycle = reset) => ({ at: now - minutes * 60000, used, reset: cycle });
  const good = [sample(30, 70), sample(20, 74), sample(10, 78), sample(0, 80)];
  const estimate = (rows, last=80) => estimateQuota(rows, last, reset, now);
  const result = estimate(good);
  assert.equal(result.perHour, 20);
  assert.equal(result.remainingMs, hour);
  assert.equal(result.marginMs, hour);
  assert.equal(estimate([sample(30, 78), sample(15, 79), sample(0, 80)]).marginMs < 0, true);
  for (const bad of [
    [], good.slice(2), [sample(9, 70), sample(6, 75), sample(0, 80)],
    [sample(30, 60), sample(25, 70), sample(20, 80)],
    [sample(30, 60), sample(15, 60), sample(0, 80)],
    [sample(30, 88), sample(20, 92), sample(15, 75), sample(0, 80)],
    [sample(55, 60), sample(50, 75), sample(0, 80)],
    [sample(35, 60), sample(25, 70, reset - hour), sample(0, 80)],
    [sample(30, 60), sample(15, 70), sample(0, 78)],
    [sample(30, 60, null), sample(15, 70, null), sample(0, 80, null)],
  ]) assert.equal(estimate(bad), null);
  assert.equal(estimateQuota(good, 80, now - 1, now), null);
  assert.equal(estimateQuota(good, 80, reset, now, true), null);
  assert.equal(estimateQuota([sample(180, 68), sample(90, 74), sample(0, 80)], 80, reset, now, true).perHour, 4);
  assert.equal(estimate(good, 100), null);
});

test('26-week local calendar aligns weekdays through DST, excludes future rows and merges models', () => {
  const now = new Date(2026, 11, 29, 0, 1);
  const days = [
    ['2026-12-26', 'a', 100], ['2026-12-28', 'a', 420],
    ['2026-12-29', 'a', 100], ['2026-12-29', 'b', 55],
    ['2026-12-30', 'c', 1000], ['2025-12-29', 'c', 1000],
  ].map(([date, model, output]) => ({ date, model, output, requests: 1 }));
  const cal = calendarSummary(days, +now, 'output');
  assert.equal(dayKey(now), '2026-12-29');
  assert.equal(cal.cells.length, 182);
  assert.equal(cal.cells[0].stamp.getDay(), 1);
  assert.equal(cal.cells.at(-1).stamp.getDay(), 0);
  assert.equal(new Set(cal.cells.map(c => c.date)).size, 182);
  assert.equal(cal.total, 675);
  assert.equal(cal.longest, 2);
  assert.equal(cal.active, 3);
  assert.equal(cal.level(0), 0);
  assert.equal(cal.level(420), 4);
  assert.equal(calendarSummary(days, +now, 'requests').total, 4);
  assert.equal(calendarSummary([], +now, 'requests').active, 0);
  assert.equal(bandRate({ count: 2, output: 1200, duration_ms: 15000 }), 80);
  assert.equal(bandRate({ count: 0, output: 0, duration_ms: 0 }), null);
});

test('usage: quota windows encoded as hours, model pools or custom seconds use weekly safeguards', () => {
  const window = (kind, id = 'other') => ({ id, kind });
  assert.ok(longQuotaWindow(window({ kind: 'model_pool', pool_key: 'claude_7d' })));
  assert.ok(longQuotaWindow(window({ kind: 'rolling_hours', hours: 168 })));
  assert.ok(longQuotaWindow(window({ kind: 'custom', duration_secs: 604800 })));
  assert.ok(longQuotaWindow(window({ kind: 'monthly' })));
  assert.equal(longQuotaWindow(window({ kind: 'rolling_days', days: 1 })), false);
  assert.equal(longQuotaWindow(window({ kind: 'model_pool', pool_key: 'gemini_5h' })), false);
});

test('usage: outer join on agent and exact model keeps spend-only and speed-only rows separate', () => {
  const costs = {
    by_model: [
      { agent_id: 'aaa', model: 'shared', cost_usd: 1 },
      { agent_id: 'bbb', model: 'shared', cost_usd: 3 },
      { agent_id: 'aaa', model: 'unknown', cost_usd: 0, unpriced: true },
    ],
  };
  const report = { models: [
    { agent_id: 'bbb', model: 'shared', stats: { average: 90 } },
    { agent_id: 'bbb', model: 'unbilled', stats: { average: 105 } },
  ] };
  const rows = usageRows('model', null, costs, report);
  assert.equal(rows.length, 4);
  const a = usageRows('model', 'aaa', costs, report);
  assert.equal(a.length, 2);
  assert.ok(a.every(r => !r.speed));
  assert.equal(rankValue(a.find(r => r.model.model === 'unknown'), 'cost'), undefined);
  const b = usageRows('model', 'bbb', costs, report);
  assert.equal(b[0].spend.cost_usd, 3);
  assert.equal(b[0].speed.average, 90);
  assert.equal(b[1].spend, undefined);
  for (const asc of [false, true]) {
    const ranked = rankUsage(rows, 'rate', asc);
    assert.equal(ranked[0].speed.average, asc ? 90 : 105);
    assert.ok(ranked.slice(-2).every(r => !r.speed));
    assert.ok(rankUsage(rows, 'cost', asc).slice(-2).every(r => rankValue(r, 'cost') == null));
  }
});

test('usage: filters never substitute another agent, fleet totals or 30d project history', () => {
  const reference = new Date(2026, 3, 12, 17).getTime();
  const demo = createDemoCostSummary(reference);
  const { generation } = createDemoSpeedReport('week', reference);
  const weekCost = usageWindow(demo, 'week');
  assert.equal(scopedSpend(weekCost, 'codex').cost_usd, 24.8);
  assert.equal(scopedSpend(weekCost, 'kiro'), undefined);
  assert.equal(scopedSpend(undefined, null), undefined);
  assert.equal(usageWindow({ ...demo, last_30d_breakdown: undefined }, 'month'), undefined);
  assert.equal(usageRows('project', null, undefined, generation).length, 0);
  assert.equal(usageRows('project', 'kiro', weekCost, generation).length, 0);
  const empty = agentSpeeds(generation, 'kiro');
  assert.equal(empty.all, null);
  assert.equal(empty.models.length, 0);
  const filtered = agentSpeeds(generation, 'codex');
  assert.equal(filtered.all, generation.by_agent.codex);
  assert.ok(filtered.models.every(row => row.agent_id === 'codex'));
  assert.equal(hitRatio(), null);
  assert.equal(hitRatio({ input_tokens: 0, cache_read_tokens: 0, cache_write_tokens: 0 }), null);
  assert.equal(hitRatio({ input_tokens: 2, cache_read_tokens: 7, cache_write_tokens: 1 }), .7);
  assert.equal(hitRatio({ input_tokens: 8, cache_read_tokens: 0, cache_write_tokens: 0 }), 0);
});

test('usage: project aggregation uses full directory identity, retains partial pricing and does not mutate inputs', () => {
  const tokens = { input_tokens: 5, cache_read_tokens: 2, cache_write_tokens: 0, output_tokens: 1, reasoning_tokens: 0 };
  const project = { project_name: 'api', cwd: '/a/api', tokens, session_count: 1, cost_usd: 20 };
  const input = { one: [project], two: [{ ...project, unpriced: true, cost_usd: 0 }, { ...project, cwd: '/b/api' }] };
  const rows = mergeProjects(input, null);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].unpriced, true);
  assert.equal(rows[0].session_count, 2);
  assert.equal(rows[0].cost_usd, 20);
  assert.equal(rows[0].tokens.input_tokens, 10);
  assert.equal(mergeProjects(input, 'one')[0].tokens.input_tokens, 5);
  assert.equal(input.one[0].unpriced, undefined);
});

test('usage: daily cost and speed stay independent, weighted by measured time and not by calendar output', () => {
  const reference = new Date(2026, 2, 11, 2, 5).getTime();
  const date = dayKey(new Date(reference));
  const spend = { by_time: { codex: { [date]: { cost_usd: 10, tokens: 60, unpriced: false } } } };
  const days = [
    { date, agent_id: 'codex', output: 2000, generation: { output: 100, duration_ms: 1000, count: 1 } },
    { date, agent_id: 'codex', output: 4000, generation: { output: 200, duration_ms: 3000, count: 1 } },
    { date, agent_id: 'claude_code', output: 42 },
  ];
  const gen = usageTrend('week', reference, null, spend, days, 'generation');
  assert.equal(gen.at(-1).cost, 10);
  assert.equal(gen.at(-1).rate, 75);
  assert.equal(gen.at(-1).samples, 2);
  assert.ok(gen.slice(0, -1).every(p => p.cost == null && p.rate == null));
  assert.equal(usageTrend('week', reference, null, spend, days, 'request').at(-1).rate, undefined);
  assert.equal(usageTrend('week', reference, 'claude_code', spend, days, 'generation').at(-1).cost, undefined);
  assert.equal(usagePeriods('today', reference).filter(p => !p.future).length, 1);
  const daysInMonth = usagePeriods('month', reference);
  assert.equal(new Set(daysInMonth.map(p => p.key)).size, daysInMonth.length);
  assert.equal(daysInMonth[0].key, dayKey(new Date(reference - 30 * 86400000)));
  assert.equal(daysInMonth.at(-1).key, date);
});

test('usage: all drill-downs and time series reconcile for every range, agent and timing choice', () => {
  const reference = new Date(2026, 10, 3, 19, 30).getTime();
  const demo = createDemoCostSummary(reference);
  for (const range of ['today', 'week', 'month']) {
    const costs = usageWindow(demo, range);
    const speed = createDemoSpeedReport(range, reference);
    for (const agent of [null, ...Object.keys(demo.by_agent)]) {
      const spend = scopedSpend(costs, agent);
      for (const dimension of ['agent', 'model', 'project']) {
        const rows = usageRows(dimension, agent, costs, speed.request);
        const sum = by => rows.reduce((n, r) => n + (rankValue(r, by) ?? 0), 0);
        assert.ok(Math.abs(sum('cost') - spend.cost_usd) < 1e-8);
        assert.equal(sum('tokens'), sumTokenTotals(spend.tokens));
        assert.equal(sum('sessions'), spend.session_count);
      }
      for (const mode of ['generation', 'request']) {
        const stats = agentSpeeds(speed[mode], agent).all;
        const points = usageTrend(range, reference, agent, costs, speed.days, mode, stats);
        assert.ok(Math.abs(points.reduce((n, b) => n + (b.cost ?? 0), 0) - spend.cost_usd) < 1e-8);
        assert.equal(points.reduce((n, b) => n + (b.tokens ?? 0), 0), sumTokenTotals(spend.tokens));
        assert.equal(points.reduce((n, b) => n + b.samples, 0), stats?.count ?? 0);
      }
    }
  }
  const calendar = createDemoSpeedReport('calendar', reference);
  assert.ok(calendar.days.length > 180 && calendar.days.every(d => !d.generation && !d.request));
  assert.equal(calendar.request.all, null);
});
