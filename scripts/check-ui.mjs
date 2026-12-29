// Run on Node 23+ with built-in TypeScript stripping; no browser or installer needed.
import test from 'node:test';
import assert from 'node:assert/strict';
import { defaultShortcuts, formatShortcutDisplay as show, shortcutFromKey } from '../apps/desktop/src/lib/shortcuts.ts';
import { hudTheme, themes, capsuleChoices, hasBlur } from '../apps/desktop/src/lib/appearance.ts';
import {
  REST_WIDTH, READABLE_WIDTH, MAX_READABLE_WIDTH, capsuleWidth, sideInset,
  labelOpacity, percentOpacity, periodOpacity, glyphScale, islandTransition,
} from '../apps/desktop/src/lib/islandMotion.ts';
import { speedSelection, pointRate, speedKey, plotPoints } from '../apps/desktop/src/lib/speed.ts';
import { groupAgentsForDoctor, scoreAgentUsefulness } from '../apps/desktop/src/lib/agentPriority.ts';
import {
  capsuleSession,
  liveSubscriptionWindows,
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
