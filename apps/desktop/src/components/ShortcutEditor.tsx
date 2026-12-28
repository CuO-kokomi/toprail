import { useState } from 'react';
import { RotateCcw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { defaultShortcuts, formatShortcutDisplay, isMacOS, shortcutFromKey, type ShortcutName } from '@/lib/shortcuts';
import { useHudStore } from '@/stores/hudStore';

const fields = [
  ['translator_shortcut', 'shortcut_translator_label'],
  ['selection_translate_shortcut', 'shortcut_selection_label'],
  ['screenshot_translate_shortcut', 'shortcut_screenshot_label'],
  ['palette_shortcut', 'shortcut_palette_label'],
] as const;

export function ShortcutEditor() {
  const { t } = useTranslation();
  const settings = useHudStore((s) => s.settings);
  const update = useHudStore((s) => s.updateSettings);
  const [editing, edit] = useState<ShortcutName | null>(null);
  const [error, setError] = useState('');
  const mac = isMacOS();
  const display = (name: ShortcutName) => formatShortcutDisplay(settings[name] || defaultShortcuts[name], mac);

  const save = (name: ShortcutName, value: string) => {
    const next = formatShortcutDisplay(value, mac);
    if (fields.some(([other]) => other !== name && display(other) === next)) {
      setError(t('settings_view.shortcut_duplicate'));
      return;
    }
    edit(null);
    setError('');
    if (next !== display(name)) void update({ [name]: value });
  };

  return (
    <div className="flex flex-col gap-2">
      <div className="grid grid-cols-1 sm:grid-cols-2 gap-x-4 gap-y-2">
        {fields.map(([name, labelKey]) => {
          const label = t('settings_view.' + labelKey);
          const active = editing === name;
          const value = settings[name] || defaultShortcuts[name];
          const hint = formatShortcutDisplay(value, mac, true);
          return (
            <div key={name} className="flex flex-col gap-1 min-w-0">
              <span className="text-[11.5px] font-semibold text-white/65">{label}</span>
              <div className="flex gap-1.5 items-center">
                <button
                  type="button"
                  data-shortcut={name}
                  aria-label={label + ': ' + hint}
                  aria-pressed={active}
                  title={hint}
                  className="flex-1 min-w-0 rounded-lg bg-white/10 border border-white/15 px-2 py-1.5 text-start text-[12px] font-semibold text-white hover:bg-white/15 focus-visible:outline-2 focus-visible:outline-[var(--toprail-accent)] aria-pressed:border-[var(--toprail-accent)]"
                  onClick={(e) => {
                    // Do not rely on a mouse click focusing a button in WKWebView.
                    if (!active) e.currentTarget.focus({ preventScroll: true });
                    setError('');
                    edit(active ? null : name);
                  }}
                  onBlur={() => { edit(null); setError(''); }}
                  onKeyDown={(e) => {
                    if (!active || e.key === 'Tab') return;
                    e.preventDefault();
                    e.stopPropagation();
                    if (e.key === 'Escape') { edit(null); setError(''); return; }
                    if (e.repeat || e.nativeEvent.isComposing) return;
                    const chord = shortcutFromKey(e, mac);
                    if (chord) save(name, chord);
                  }}
                >
                  {active ? <span className="text-[var(--toprail-accent)]">{t('settings_view.shortcut_record')}</span> :
                    <kbd className="font-sans tracking-wide">{hint}</kbd>}
                </button>
                {display(name) !== formatShortcutDisplay(defaultShortcuts[name], mac) && (
                  <button type="button" title={t('settings_view.shortcut_reset')}
                    aria-label={t('settings_view.shortcut_reset') + ': ' + label}
                    className="rounded-md p-1.5 text-white/60 hover:bg-white/10"
                    onClick={() => save(name, defaultShortcuts[name])}>
                    <RotateCcw className="size-3.5" />
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>
      {error && <p role="alert" className="text-[12px] text-rose-300">{error}</p>}
    </div>
  );
}
