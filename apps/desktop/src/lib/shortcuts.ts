// The persisted strings are global-hotkey accelerators. Never store display glyphs.
export const defaultShortcuts = {
  translator_shortcut: 'Alt+A',
  selection_translate_shortcut: 'Alt+D',
  screenshot_translate_shortcut: 'Alt+S',
  palette_shortcut: 'CommandOrControl+Shift+K',
} as const;
export type ShortcutName = keyof typeof defaultShortcuts;

export function isMacOS(): boolean {
  return typeof navigator !== 'undefined' && /mac/i.test(navigator.platform || navigator.userAgent);
}

const macModifier: Record<string, string> = {
  commandorcontrol: '⌘', cmdorctrl: '⌘', commandorctrl: '⌘', cmdorcontrol: '⌘',
  command: '⌘', cmd: '⌘', meta: '⌘', super: '⌘',
  alt: '⌥', option: '⌥', shift: '⇧', ctrl: '⌃', control: '⌃',
};
const pcModifier: Record<string, string> = {
  commandorcontrol: 'Ctrl', cmdorctrl: 'Ctrl', commandorctrl: 'Ctrl', cmdorcontrol: 'Ctrl',
  control: 'Ctrl', ctrl: 'Ctrl',
  option: 'Alt', alt: 'Alt', shift: 'Shift', meta: 'Super', super: 'Super', command: 'Super', cmd: 'Super',
};
const macLabels: Record<string, string> = { '⌘': 'Command', '⌥': 'Option', '⇧': 'Shift', '⌃': 'Control' };

export function formatShortcutDisplay(raw: string, mac = isMacOS(), verbose = false): string {
  const parts = raw.split('+').map((p) => p.trim()).filter(Boolean);
  const key = (parts.pop() ?? '')
    .replace(/^(?:Key)?([A-Z])$/i, (_, letter: string) => letter.toUpperCase())
    .replace(/^Digit(\d)$/i, '$1');
  const dict = mac ? macModifier : pcModifier;
  const mods = parts.map((p) => dict[p.toLowerCase()] ?? p);
  const order = mac ? ['⌃', '⌥', '⇧', '⌘'] : ['Ctrl', 'Alt', 'Shift', 'Super'];
  mods.sort((a, b) => order.indexOf(a) - order.indexOf(b));
  if (verbose && mac) {
    return [...mods.map((m) => macLabels[m] ? m + ' ' + macLabels[m] : m), key].join(' + ');
  }
  return [...mods, key].join(mac ? '' : '+');
}

type Chord = Pick<KeyboardEvent, 'altKey' | 'ctrlKey' | 'shiftKey' | 'metaKey' | 'code'>;

export function shortcutFromKey(e: Chord, mac = isMacOS()): string | null {
  // On macOS Option+A produces "å"; use the physical key, not the composed character.
  const key = e.code.replace(/^Key([A-Z])$/, '$1').replace(/^Digit(\d)$/, '$1');
  const fnKey = /^F([1-9]|1\d|2[0-4])$/.test(key);
  if (!fnKey && !/^(?:[A-Z0-9]|Arrow(?:Up|Down|Left|Right)|Space|Enter|Backspace|Delete|Home|End|PageUp|PageDown|Minus|Equal|Comma|Period|Slash|Backslash|BracketLeft|BracketRight|Semicolon|Quote|Backquote)$/.test(key)) return null;
  if (!e.ctrlKey && !e.metaKey && !e.altKey && !fnKey) return null;
  return [
    e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.metaKey && (mac ? 'Command' : 'Super'),
    e.shiftKey && 'Shift', key,
  ].filter(Boolean).join('+');
}
