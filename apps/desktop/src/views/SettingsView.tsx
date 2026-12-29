import { cleanLabel, editableStates } from '@/lib/activity';
import { ShortcutEditor } from '@/components/ShortcutEditor';
import {
  Check,
  Keyboard,
  Link2,
  Unlink,
  RotateCcw,
  ShieldCheck,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { RightEarStatusIndicator } from '@/components/StatusVisuals';
import { WIDGET_CATALOG } from '@/components/WidgetManagerDrawer';
import { LOCALE_ENDONYMS, SUPPORTED_LOCALES } from '@/i18n';
import { themes } from '@/lib/appearance';
import { useHudStore } from '@/stores/hudStore';
import type {
  CollapsedGlassStyle,
  CollapsedQuotaRingMode,
  OverlayMode,
  PlacementMode,
  RightEarIconStyle,
} from '@/types/protocol';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
}

const TERMINALS = [
  'Terminal',
  'iTerm2',
  'Ghostty',
  'Kitty',
  'Alacritty',
  'WezTerm',
  'Windows Terminal',
  'PowerShell',
];
const EDITORS = ['VS Code', 'Cursor', 'Zed', 'Neovim', 'IntelliJ IDEA'];

function ToggleRow({
  label,
  description,
  checked,
  onChange,
  testId,
}: {
  label: string;
  description: string;
  checked: boolean;
  onChange: (val: boolean) => void;
  testId?: string;
}) {
  return (
    <div className="flex items-center justify-between gap-3 rounded-xl toprail-tile px-3 py-2">
      <div className="min-w-0">
        <div className="text-[13px] font-semibold text-white">{label}</div>
        <div className="text-[12px] text-white/55 leading-snug">{description}</div>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        data-setting-toggle={testId}
        onClick={() => onChange(!checked)}
        className={`relative w-9 h-5 rounded-full transition-colors shrink-0 ${
          checked ? 'bg-[var(--toprail-accent)]' : 'bg-white/16'
        }`}
      >
        <span
          className={`absolute top-0.5 start-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform ${
            checked ? 'ltr:translate-x-4 rtl:-translate-x-4' : 'translate-x-0'
          }`}
        />
      </button>
    </div>
  );
}

export function SettingsView({ compact = false, onClose }: ViewProps) {
  const { t } = useTranslation();
  const {
    settings,
    updateSettings,
    setLocale,
    toggleWidget,
    resetDefaultWidgets,
  } = useHudStore();

  const capsule = settings.collapsed_glass_style ?? 'auto';
  const enabledSet = new Set(settings.active_widgets.filter((w) => w.enabled).map((w) => w.id));
  return (
    <div className={`flex flex-col h-full w-full text-start ${compact ? 'px-4 py-3 gap-2' : 'gap-3'}`}>
      <div className="flex items-center justify-between gap-2 shrink-0">
        <h2 className="text-[15.5px] font-bold text-white">{t('settings_view.title')}</h2>
        {compact && onClose && (
          <button
            type="button"
            onClick={onClose}
            aria-label={t('common.close')}
            className="w-6 h-6 rounded-full bg-white/10 hover:bg-white/20 flex items-center justify-center text-white/75"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        )}
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto toprail-scroll pe-1 flex flex-col gap-3.5">
        {/* Appearance & Language */}
        <section className="flex flex-col gap-2">
          <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/45">
            {t('settings_view.section_appearance')}
          </h3>

          <div className="grid grid-cols-2 gap-2">
            {/* 10-Language Selector */}
            <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-1">
              <label className="text-[13px] font-semibold text-white">
                {t('settings_view.language_label')}
              </label>
              <select
                value={settings.locale}
                onChange={(e) => void setLocale(e.target.value)}
                aria-label={t('settings_view.language_label')}
                className="bg-white/10 border border-white/12 rounded-lg px-2 py-1 text-[13px] font-medium text-white outline-none"
              >
                {SUPPORTED_LOCALES.map((code) => (
                  <option key={code} value={code} className="bg-slate-900">
                    {LOCALE_ENDONYMS[code]} ({code})
                  </option>
                ))}
              </select>
            </div>

            {/* Placement */}
            <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-1">
              <span className="text-[13px] font-semibold text-white">
                {t('settings_view.placement_label')}
              </span>
              <div className="grid grid-cols-2 gap-1">
                {(['flush_top', 'floating_top'] as PlacementMode[]).map((mode) => (
                  <button
                    key={mode}
                    type="button"
                    onClick={() => void updateSettings({ placement: mode })}
                    className={`py-1 px-2 rounded-lg text-[12px] font-semibold transition-colors truncate ${
                      settings.placement === mode
                        ? 'bg-[var(--toprail-accent)] text-slate-950'
                        : 'bg-white/8 text-white/70 hover:text-white'
                    }`}
                  >
                    {t(`settings_view.placement_${mode}`)}
                  </button>
                ))}
              </div>
            </div>

            {/* Theme and its only exception live together, rather than in separate sections. */}
            <div className="col-span-2 rounded-xl toprail-tile px-3 py-2.5 flex flex-col gap-2.5">
              <span className="text-[13px] font-semibold text-white">{t('settings_view.glass_label')}</span>
              <div className="tr-theme-options grid grid-cols-3 gap-1.5">
                {themes.map((id) => {
                  const active = settings.glass_theme === id;
                  const label = t('settings_view.glass_' + id);
                  return (
                    <button type="button" key={id} data-setting-glass-theme={id}
                      aria-pressed={active} title={label}
                      onClick={() => void updateSettings({ glass_theme: id })}
                      className={`relative flex flex-col items-center gap-1.5 p-2 rounded-xl text-[11.5px] font-semibold leading-tight transition-colors border ${active
                        ? 'bg-[var(--toprail-accent)]/10 border-[var(--toprail-accent)] text-[var(--toprail-accent)]'
                        : 'bg-white/8 text-white/80 hover:bg-white/14 border-white/10'}`}
                    >
                      <span aria-hidden="true" className="tr-swatch" data-swatch={id}>
                        <span className="w-2.5 h-2.5 rounded-full border-[1.5px] border-current border-b-transparent rotate-45" />
                        <span className="flex items-center gap-0.5">
                          {[0, 1, 2].map(n => <span key={n} className="size-[3px] rounded-full bg-current" />)}
                        </span>
                      </span>
                      <span className="whitespace-normal break-words">{label.split(/[（(]/)[0].trim()}</span>
                      {active && <Check className="absolute top-1 end-1 size-3" />}
                    </button>
                  );
                })}
              </div>
              <div className="flex flex-wrap items-center gap-2 pt-2 border-t border-white/10">
                {capsule === 'auto' ? <Link2 aria-hidden className="size-4 text-[var(--toprail-accent)]" /> : <Unlink aria-hidden className="size-4 text-white/60" />}
                <label htmlFor="capsule-theme" className="text-[12px] font-semibold text-white/85 flex-1">
                  {t('settings_view.collapsed_glass_style_label')}
                </label>
                <select id="capsule-theme" data-setting-collapsed-glass={capsule}
                  value={capsule}
                  onChange={(e) => void updateSettings({ collapsed_glass_style: e.target.value as CollapsedGlassStyle })}
                  className="max-w-[65%] rounded-lg bg-white/10 border border-white/15 px-2 py-1 text-[12px] font-semibold text-white">
                  <option value="auto">{t('settings_view.collapsed_glass_style_auto')}</option>
                  {themes.map((id) => (
                    <option key={id} value={id}>{t('settings_view.glass_' + id)}</option>
                  ))}
                </select>
              </div>
            </div>

            {/* Right-Ear Status Icon Style (Minimal Symbols vs Solid Badges) with live previews */}
            <div className="col-span-2 rounded-xl toprail-tile px-3 py-2.5 flex flex-col gap-2">
              <div className="min-w-0">
                <div className="text-[13px] font-semibold text-white">
                  {t('settings_view.right_ear_style_label')}
                </div>
                <div className="text-[12px] text-white/55 leading-snug">
                  {t('settings_view.right_ear_style_desc')}
                </div>
              </div>
              <div className="grid grid-cols-2 gap-2">
                {(['minimal', 'solid'] as RightEarIconStyle[]).map((styleOption) => {
                  const active = (settings.right_ear_icon_style ?? 'minimal') === styleOption;
                  return (
                    <button
                      key={styleOption}
                      type="button"
                      data-setting-right-ear-style={styleOption}
                      aria-pressed={active}
                      onClick={() => void updateSettings({ right_ear_icon_style: styleOption })}
                      className={`flex items-center justify-between gap-2 px-3 py-2 rounded-xl border transition-all text-start cursor-pointer ${
                        active
                          ? 'bg-[var(--toprail-accent)]/16 border-[var(--toprail-accent)]/70 text-white shadow-sm'
                          : 'bg-white/[0.06] border-white/10 text-white/75 hover:bg-white/12 hover:text-white'
                      }`}
                    >
                      <div className="flex items-center gap-1.5 min-w-0">
                        <span className="text-[12.5px] font-semibold truncate">
                          {t(`settings_view.right_ear_style_${styleOption}`)}
                        </span>
                        {active && (
                          <Check className="w-3.5 h-3.5 text-[var(--toprail-accent)] shrink-0" />
                        )}
                      </div>
                      <span className="inline-flex items-center gap-1 shrink-0" aria-hidden="true">
                        <RightEarStatusIndicator
                          kind="thinking"
                          style={styleOption}
                          quota={{
                            remainingPercent: 74,
                            usedPercent: 26,
                            windowLabel: '7d',
                            windowId: '7d',
                          }}
                          size={24}
                        />
                        <RightEarStatusIndicator
                          kind="running_tool"
                          style={styleOption}
                          quota={{
                            remainingPercent: 32,
                            usedPercent: 68,
                            windowLabel: '7d',
                            windowId: '7d',
                          }}
                          size={24}
                        />
                        <RightEarStatusIndicator
                          kind="completed"
                          style={styleOption}
                          size={24}
                        />
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Overlay presentation */}
            <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-1">
              <span className="text-[13px] font-semibold text-white">
                {t('settings_view.overlay_mode_label')}
              </span>
              <div className="grid grid-cols-2 gap-1">
                {(
                  [
                    { id: 'centered_overlay', key: 'overlay_centered' },
                    { id: 'inline_island', key: 'overlay_inline' },
                  ] as Array<{ id: OverlayMode; key: string }>
                ).map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => void updateSettings({ overlay_mode: item.id })}
                    className={`py-1 px-2 rounded-lg text-[12px] font-semibold transition-colors truncate ${
                      settings.overlay_mode === item.id
                        ? 'bg-[var(--toprail-accent)] text-slate-950'
                        : 'bg-white/8 text-white/70 hover:text-white'
                    }`}
                  >
                    {t(`settings_view.${item.key}`)}
                  </button>
                ))}
              </div>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2">
            <ToggleRow
              label={t('settings_view.peek_label')}
              description={t('settings_view.peek_desc')}
              checked={settings.peek_on_status_change}
              testId="peek_on_status_change"
              onChange={(val) =>
                void updateSettings({ peek_on_status_change: val, peek_notifications: val })
              }
            />
            <div className="flex flex-col justify-between gap-2 rounded-xl toprail-tile px-3 py-2">
              <div className="flex items-center justify-between gap-3">
                <div className="min-w-0">
                  <div className="text-[13px] font-semibold text-white">
                    {t('settings_view.collapsed_quota_ring_label')}
                  </div>
                  <div className="text-[12px] text-white/55 leading-snug">
                    {t('settings_view.collapsed_quota_ring_desc')}
                  </div>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={settings.show_collapsed_quota_ring}
                  aria-label={t('settings_view.collapsed_quota_ring_label')}
                  data-setting-toggle="show_collapsed_quota_ring"
                  onClick={() =>
                    void updateSettings({
                      show_collapsed_quota_ring: !settings.show_collapsed_quota_ring,
                    })
                  }
                  className={`relative w-9 h-5 rounded-full transition-colors shrink-0 ${
                    settings.show_collapsed_quota_ring ? 'bg-[var(--toprail-accent)]' : 'bg-white/16'
                  }`}
                >
                  <span
                    className={`absolute top-0.5 start-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform ${
                      settings.show_collapsed_quota_ring
                        ? 'ltr:translate-x-4 rtl:-translate-x-4'
                        : 'translate-x-0'
                    }`}
                  />
                </button>
              </div>
              <div
                className={`grid grid-cols-2 gap-1 transition-opacity ${
                  settings.show_collapsed_quota_ring
                    ? 'opacity-100'
                    : 'opacity-40 pointer-events-none'
                }`}
              >
                {(['five_hour', 'bottleneck'] as CollapsedQuotaRingMode[]).map((mode) => (
                  <button
                    key={mode}
                    type="button"
                    disabled={!settings.show_collapsed_quota_ring}
                    data-setting-quota-ring-mode={mode}
                    onClick={() => void updateSettings({ collapsed_quota_ring_mode: mode })}
                    className={`py-1 px-2 rounded-lg text-[11.5px] font-semibold transition-colors truncate ${
                      (settings.collapsed_quota_ring_mode ?? 'five_hour') === mode
                        ? 'bg-[var(--toprail-accent)] text-slate-950'
                        : 'bg-white/8 text-white/70 hover:text-white'
                    }`}
                  >
                    {t(`settings_view.collapsed_quota_ring_mode_${mode}`)}
                  </button>
                ))}
              </div>
              <label className="flex items-center gap-2 text-[12px] text-white/80 has-disabled:opacity-40">
                <input
                  type="checkbox"
                  data-setting-toggle="show_collapsed_quota_percent"
                  className="accent-[var(--toprail-accent)]"
                  checked={settings.show_collapsed_quota_percent}
                  disabled={!settings.show_collapsed_quota_ring}
                  onChange={(ev) =>
                    void updateSettings({ show_collapsed_quota_percent: ev.target.checked })
                  }
                />
                {t('settings_view.collapsed_quota_percent_label')}
              </label>
            </div>
            <div className="col-span-full rounded-xl toprail-tile px-3 py-2">
              <label className="flex items-center justify-between gap-3">
                <span className="text-[13px] font-semibold">{t('tasks.center')}</span>
                <select className="rounded-lg px-2 py-1 bg-white/10 text-xs max-w-[46%] shrink-0"
                  data-setting="capsule_text" value={settings.capsule_text}
                  onChange={ev => void updateSettings({ capsule_text: ev.target.value as typeof settings.capsule_text })}>
                  {(['status', 'project', 'model', 'elapsed', 'speed', 'smart'] as const).map(mode =>
                    <option key={mode} value={mode}>{t('tasks.modes.' + mode)}</option>)}
                </select>
              </label>
              <small className="block text-[11.5px] text-white/60 mt-1">{t('tasks.centerHint')}</small>
              <details className="mt-1.5 text-[11.5px]">
                <summary className="text-[var(--tr-link)] cursor-pointer">{t('tasks.aliases')}</summary>
                <div className="grid grid-cols-2 gap-2 mt-2">
                  {editableStates.map(kind => (
                    <label className="grid gap-0.5" key={kind}>
                      <span>{t('states.' + kind)}</span>
                      <input className="rounded-lg px-2 py-1 bg-white/10 text-xs min-w-0"
                        type="text" maxLength={24} placeholder={t('states.' + kind)}
                        key={kind + (settings.capsule_labels?.[kind] ?? '')} defaultValue={settings.capsule_labels?.[kind] ?? ''}
                        onKeyDown={ev => {
                          if (ev.key === 'Enter' && !ev.nativeEvent.isComposing) ev.currentTarget.blur();
                        }}
                        onBlur={ev => {
                          const value = cleanLabel(ev.target.value);
                          ev.target.value = value;
                          const labels = useHudStore.getState().settings.capsule_labels ?? {};
                          if (value !== (labels[kind] ?? '')) void updateSettings({ capsule_labels: { ...labels, [kind]: value } });
                        }} />
                    </label>
                  ))}
                </div>
              </details>
            </div>
            <ToggleRow
              label={t('settings_view.collapsed_top_rounding_label')}
              description={t('settings_view.collapsed_top_rounding_desc')}
              checked={settings.flush_collapsed_top_rounded}
              testId="flush_collapsed_top_rounded"
              onChange={(val) => void updateSettings({ flush_collapsed_top_rounded: val })}
            />
            <ToggleRow
              label={t('settings_view.compact_collapsed_pill_label')}
              description={t('settings_view.compact_collapsed_pill_desc')}
              checked={settings.compact_collapsed_pill}
              testId="compact_collapsed_pill"
              onChange={(val) => void updateSettings({ compact_collapsed_pill: val })}
            />
            <ToggleRow
              label={t('settings_view.desktop_notif_label')}
              description={t('settings_view.desktop_notif_desc')}
              checked={settings.desktop_notifications}
              onChange={(val) => void updateSettings({ desktop_notifications: val })}
            />
            <ToggleRow
              label={t('settings_view.sound_label')}
              description={t('settings_view.sound_desc')}
              checked={settings.sound_effects}
              onChange={(val) => void updateSettings({ sound_effects: val })}
            />
            <ToggleRow
              label={t('settings_view.launch_login_label')}
              description={t('settings_view.launch_login_desc')}
              checked={settings.launch_at_login}
              onChange={(val) => void updateSettings({ launch_at_login: val })}
            />
            <ToggleRow
              label={t('settings_view.auto_install_hooks_label')}
              description={t('settings_view.auto_install_hooks_desc')}
              checked={settings.auto_install_hooks}
              testId="auto_install_hooks"
              onChange={(val) => void updateSettings({ auto_install_hooks: val })}
            />
          </div>
        </section>

        {/* Privacy & Opt-In Permissions */}
        <section className="flex flex-col gap-2">
          <h3 className="text-[12px] font-bold uppercase tracking-wider text-emerald-300/80 flex items-center gap-1.5">
            <ShieldCheck className="w-3.5 h-3.5" />
            <span>{t('settings_view.section_privacy')}</span>
          </h3>
          <div className="grid grid-cols-2 gap-2">
            <ToggleRow
              label={t('settings_view.clipboard_opt_in_label')}
              description={t('settings_view.clipboard_opt_in_desc')}
              checked={settings.clipboard_opt_in}
              onChange={(val) => void updateSettings({ clipboard_opt_in: val })}
            />
            <ToggleRow
              label={t('settings_view.shortcuts_opt_in_label')}
              description={t('settings_view.shortcuts_opt_in_desc')}
              checked={settings.global_shortcuts_enabled}
              testId="global_shortcuts_enabled"
              onChange={(val) =>
                void updateSettings({
                  global_shortcuts_enabled: val,
                  global_shortcuts_opt_in: val,
                })
              }
            />
          </div>

          {settings.global_shortcuts_enabled && (
            <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-2">
              <div className="flex items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 text-[12.5px] font-semibold text-white/85">
                  <Keyboard className="w-3.5 h-3.5 text-[var(--toprail-accent)]" />
                  <span>{t('settings_view.shortcuts_hint')}</span>
                </span>
              </div>
              <ShortcutEditor />
            </div>
          )}
        </section>

        {/* Environment */}
        <section className="flex flex-col gap-2">
          <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/45">
            {t('settings_view.section_environment')}
          </h3>
          <div className="grid grid-cols-2 gap-2">
            <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-1">
              <label className="text-[13px] font-semibold text-white">
                {t('settings_view.terminal_label')}
              </label>
              <select
                value={settings.preferred_terminal ?? ''}
                onChange={(e) =>
                  void updateSettings({ preferred_terminal: e.target.value || null })
                }
                aria-label={t('settings_view.terminal_label')}
                className="bg-white/10 border border-white/12 rounded-lg px-2 py-1 text-[13px] text-white outline-none"
              >
                <option value="" className="bg-slate-900">
                  {t('settings_view.terminal_auto')}
                </option>
                {TERMINALS.map((term) => (
                  <option key={term} value={term} className="bg-slate-900">
                    {term}
                  </option>
                ))}
              </select>
            </div>

            <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-1">
              <label className="text-[13px] font-semibold text-white">
                {t('settings_view.editor_label')}
              </label>
              <select
                value={settings.preferred_editor ?? ''}
                onChange={(e) => void updateSettings({ preferred_editor: e.target.value || null })}
                aria-label={t('settings_view.editor_label')}
                className="bg-white/10 border border-white/12 rounded-lg px-2 py-1 text-[13px] text-white outline-none"
              >
                <option value="" className="bg-slate-900">
                  {t('settings_view.editor_auto')}
                </option>
                {EDITORS.map((ed) => (
                  <option key={ed} value={ed} className="bg-slate-900">
                    {ed}
                  </option>
                ))}
              </select>
            </div>
          </div>
        </section>

        {/* Active Widgets Quick Grid */}
        <section className="flex flex-col gap-2">
          <div className="flex items-center justify-between">
            <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/45">
              {t('settings_view.section_widgets')}
            </h3>
            <button
              type="button"
              onClick={() => void resetDefaultWidgets()}
              className="inline-flex items-center gap-1 text-[12px] font-semibold text-white/65 hover:text-white"
            >
              <RotateCcw className="w-3 h-3" />
              <span>{t('settings_view.reset_widgets')}</span>
            </button>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {WIDGET_CATALOG.map(({ id, accentClass, Icon }) => {
              const active = enabledSet.has(id);
              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => void toggleWidget(id)}
                  className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[12.5px] font-semibold border transition-colors ${
                    active
                      ? 'bg-white/15 border-white/30 text-white'
                      : 'bg-white/[0.04] border-white/8 text-white/55 hover:text-white'
                  }`}
                >
                  <Icon className={`w-3 h-3 ${accentClass}`} />
                  <span>{t(`widgets.${id}`)}</span>
                  {active && <Check className="w-3 h-3 text-[var(--toprail-accent)]" />}
                </button>
              );
            })}
          </div>
        </section>
      </div>
    </div>
  );
}
