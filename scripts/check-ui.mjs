// Run on Node 23+ with built-in TypeScript stripping; no browser or installer needed.
import test from 'node:test';
import assert from 'node:assert/strict';
import { defaultShortcuts, formatShortcutDisplay as show, shortcutFromKey } from '../apps/desktop/src/lib/shortcuts.ts';
import { hudTheme, themes, capsuleChoices, hasBlur } from '../apps/desktop/src/lib/appearance.ts';
import { groupAgentsForDoctor, scoreAgentUsefulness } from '../apps/desktop/src/lib/agentPriority.ts';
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
  assert.equal(themes.length, 5);
  assert.equal(capsuleChoices.length, 6);
  for (const glass_theme of themes) {
    assert.equal(hudTheme({ glass_theme }, false), glass_theme);
    for (const collapsed_glass_style of capsuleChoices) {
      const s = { glass_theme, collapsed_glass_style };
      assert.equal(hudTheme(s, true), glass_theme);
      const expected = collapsed_glass_style === 'auto' ? glass_theme : collapsed_glass_style;
      assert.equal(hudTheme(s, false), expected);
      assert.equal(hasBlur(expected), ['obsidian', 'frosted', 'light'].includes(expected));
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
