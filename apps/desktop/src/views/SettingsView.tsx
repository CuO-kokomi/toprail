import { useEffect, useState } from 'react';
import {
  Check,
  Download,
  ExternalLink,
  Keyboard,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WIDGET_CATALOG } from '@/components/WidgetManagerDrawer';
import { LOCALE_ENDONYMS, SUPPORTED_LOCALES } from '@/i18n';
import { useHudStore } from '@/stores/hudStore';
import type {
  CollapsedGlassStyle,
  CollapsedQuotaRingMode,
  GlassTheme,
  OverlayMode,
  PlacementMode,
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

const GLASS_THEME_OPTIONS: ReadonlyArray<{
  id: GlassTheme;
  swatchBackground: string;
  swatchShadow: string;
}> = [
  {
    id: 'obsidian',
    swatchBackground: 'linear-gradient(145deg, #222738 0%, #0c0e15 100%)',
    swatchShadow: 'inset 0 1px 0 rgba(255,255,255,0.22), inset 0 0 0 1px rgba(255,255,255,0.16)',
  },
  {
    id: 'frosted',
    swatchBackground: 'linear-gradient(145deg, #5c6882 0%, #272f42 100%)',
    swatchShadow: 'inset 0 1px 0 rgba(255,255,255,0.34), inset 0 0 0 1px rgba(255,255,255,0.24)',
  },
  {
    id: 'light',
    swatchBackground: 'linear-gradient(145deg, #ffffff 0%, #dbeafe 100%)',
    swatchShadow: 'inset 0 1px 0 rgba(255,255,255,0.98), inset 0 0 0 1px rgba(15,23,42,0.18)',
  },
  {
    id: 'pure_black',
    swatchBackground: 'linear-gradient(180deg, #1b1e26 0%, #030406 48%, #000000 100%)',
    swatchShadow: 'inset 0 1px 0 rgba(255,255,255,0.58), inset 0 0 0 1px rgba(255,255,255,0.26)',
  },
  {
    id: 'clear',
    swatchBackground:
      'linear-gradient(135deg, rgba(148,163,184,0.36) 0%, rgba(15,23,42,0.22) 52%, rgba(255,255,255,0.28) 100%)',
    swatchShadow: 'inset 0 0 0 1px rgba(148,163,184,0.45)',
  },
];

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
    updateStatus,
    checkForUpdates,
    installAvailableUpdate,
    openUrl,
  } = useHudStore();

  const enabledSet = new Set(settings.active_widgets.filter((w) => w.enabled).map((w) => w.id));
  const [translatorSc, setTranslatorSc] = useState(settings.translator_shortcut);
  const [selectionSc, setSelectionSc] = useState(settings.selection_translate_shortcut);
  const [screenshotSc, setScreenshotSc] = useState(settings.screenshot_translate_shortcut);
  const [paletteSc, setPaletteSc] = useState(settings.palette_shortcut);

  useEffect(() => {
    setTranslatorSc(settings.translator_shortcut);
    setSelectionSc(settings.selection_translate_shortcut);
    setScreenshotSc(settings.screenshot_translate_shortcut);
    setPaletteSc(settings.palette_shortcut);
  }, [
    settings.translator_shortcut,
    settings.selection_translate_shortcut,
    settings.screenshot_translate_shortcut,
    settings.palette_shortcut,
  ]);

  const commitShortcuts = () => {
    const nextTranslator = translatorSc.trim() || 'Alt+A';
    const nextSelection = selectionSc.trim() || 'Alt+D';
    const nextScreenshot = screenshotSc.trim() || 'Alt+S';
    const nextPalette = paletteSc.trim() || 'CommandOrControl+Shift+K';
    if (
      nextTranslator !== settings.translator_shortcut ||
      nextSelection !== settings.selection_translate_shortcut ||
      nextScreenshot !== settings.screenshot_translate_shortcut ||
      nextPalette !== settings.palette_shortcut
    ) {
      void updateSettings({
        translator_shortcut: nextTranslator,
        selection_translate_shortcut: nextSelection,
        screenshot_translate_shortcut: nextScreenshot,
        palette_shortcut: nextPalette,
      });
    }
  };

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

            {/* Glass Theme — full-width 5-option picker with material swatches */}
            <div className="col-span-2 rounded-xl toprail-tile px-3 py-2.5 flex flex-col gap-2">
              <span className="text-[13px] font-semibold text-white">
                {t('settings_view.glass_label')}
              </span>
              <div className="grid grid-cols-2 sm:grid-cols-5 gap-1.5">
                {GLASS_THEME_OPTIONS.map(({ id: theme, swatchBackground, swatchShadow }) => {
                  const active = settings.glass_theme === theme;
                  return (
                    <button
                      key={theme}
                      type="button"
                      data-setting-glass-theme={theme}
                      aria-pressed={active}
                      onClick={() => void updateSettings({ glass_theme: theme })}
                      className={`flex flex-col items-center justify-center gap-1.5 py-2 px-2 rounded-xl text-[11.5px] font-semibold leading-snug text-center transition-all border ${
                        active
                          ? 'bg-[var(--toprail-accent)] text-slate-950 border-transparent shadow-sm'
                          : 'bg-white/8 text-white/80 hover:bg-white/14 hover:text-white border-white/10'
                      }`}
                    >
                      <span
                        aria-hidden="true"
                        className="w-8 h-3.5 rounded-full shrink-0"
                        style={{
                          background: swatchBackground,
                          boxShadow: swatchShadow,
                        }}
                      />
                      <span className="whitespace-normal break-words">
                        {t(`settings_view.glass_${theme}`)}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Collapsed Pill Background Style */}
            <div className="rounded-xl toprail-tile px-3 py-2 flex flex-col gap-1">
              <span className="text-[13px] font-semibold text-white">
                {t('settings_view.collapsed_glass_style_label')}
              </span>
              <div className="grid grid-cols-3 gap-1">
                {(['auto', 'glass', 'solid'] as CollapsedGlassStyle[]).map((style) => (
                  <button
                    key={style}
                    type="button"
                    data-setting-collapsed-glass={style}
                    onClick={() => void updateSettings({ collapsed_glass_style: style })}
                    className={`py-1 px-2 rounded-lg text-[12px] font-semibold transition-colors truncate ${
                      (settings.collapsed_glass_style ?? 'auto') === style
                        ? 'bg-[var(--toprail-accent)] text-slate-950'
                        : 'bg-white/8 text-white/70 hover:text-white'
                    }`}
                  >
                    {t(`settings_view.collapsed_glass_style_${style}`)}
                  </button>
                ))}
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
              <div className="grid grid-cols-2 gap-2">
                <label className="flex flex-col gap-1">
                  <span className="text-[11.5px] font-semibold text-white/55">
                    {t('settings_view.shortcut_translator_label')}
                  </span>
                  <input
                    type="text"
                    value={translatorSc}
                    onChange={(e) => setTranslatorSc(e.target.value)}
                    onBlur={commitShortcuts}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.currentTarget.blur();
                      }
                    }}
                    placeholder="Alt+A"
                    className="bg-white/10 border border-white/12 rounded-lg px-2 py-1 text-[12.5px] font-mono text-white outline-none focus:border-white/30"
                  />
                </label>

                <label className="flex flex-col gap-1">
                  <span className="text-[11.5px] font-semibold text-white/55">
                    {t('settings_view.shortcut_selection_label')}
                  </span>
                  <input
                    type="text"
                    value={selectionSc}
                    onChange={(e) => setSelectionSc(e.target.value)}
                    onBlur={commitShortcuts}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.currentTarget.blur();
                      }
                    }}
                    placeholder="Alt+D"
                    className="bg-white/10 border border-white/12 rounded-lg px-2 py-1 text-[12.5px] font-mono text-white outline-none focus:border-white/30"
                  />
                </label>

                <label className="flex flex-col gap-1">
                  <span className="text-[11.5px] font-semibold text-white/55">
                    {t('settings_view.shortcut_screenshot_label')}
                  </span>
                  <input
                    type="text"
                    value={screenshotSc}
                    onChange={(e) => setScreenshotSc(e.target.value)}
                    onBlur={commitShortcuts}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.currentTarget.blur();
                      }
                    }}
                    placeholder="Alt+S"
                    className="bg-white/10 border border-white/12 rounded-lg px-2 py-1 text-[12.5px] font-mono text-white outline-none focus:border-white/30"
                  />
                </label>

                <label className="flex flex-col gap-1">
                  <span className="text-[11.5px] font-semibold text-white/55">
                    {t('settings_view.shortcut_palette_label')}
                  </span>
                  <input
                    type="text"
                    value={paletteSc}
                    onChange={(e) => setPaletteSc(e.target.value)}
                    onBlur={commitShortcuts}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.currentTarget.blur();
                      }
                    }}
                    placeholder="CommandOrControl+Shift+K"
                    className="bg-white/10 border border-white/12 rounded-lg px-2 py-1 text-[12.5px] font-mono text-white outline-none focus:border-white/30"
                  />
                </label>
              </div>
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

        {/* Updates (GitHub Releases) */}
        <section className="flex flex-col gap-2">
          <h3 className="text-[12px] font-bold uppercase tracking-wider text-white/45">
            {t('settings_view.section_updates')}
          </h3>
          <div className="rounded-xl toprail-tile px-3 py-2.5 flex flex-col gap-2.5">
            <div className="flex items-center justify-between gap-2 flex-wrap">
              <div className="flex flex-col gap-0.5 min-w-0">
                <span className="text-[13px] font-semibold text-white">
                  {t('settings_view.current_version', {
                    version: updateStatus?.current_version ?? '1.1.0',
                  })}
                </span>
                <span className="text-[12px] text-white/60 truncate">
                  {(() => {
                    const phase = updateStatus?.phase ?? 'idle';
                    if (phase === 'checking') return t('settings_view.update_status_checking');
                    if (phase === 'up_to_date') {
                      return t('settings_view.update_status_up_to_date', {
                        version: updateStatus?.current_version ?? '1.1.0',
                      });
                    }
                    if (phase === 'available' && updateStatus?.latest_version) {
                      return t('settings_view.update_status_available', {
                        version: updateStatus.latest_version,
                      });
                    }
                    if (phase === 'downloading') {
                      return t('settings_view.update_status_downloading', {
                        percent: updateStatus?.progress_percent ?? 0,
                      });
                    }
                    if (phase === 'verifying') return t('settings_view.update_status_verifying');
                    if (phase === 'installing') return t('settings_view.update_status_installing');
                    if (phase === 'ready_to_restart') return t('settings_view.update_status_ready');
                    if (phase === 'error') {
                      return t('settings_view.update_status_error', {
                        error: updateStatus?.error ?? 'unknown',
                      });
                    }
                    return 'GitHub · CuO-kokomi/toprail';
                  })()}
                </span>
              </div>

              <div className="flex items-center gap-1.5 shrink-0">
                {updateStatus?.release_url && (
                  <button
                    type="button"
                    onClick={() => void openUrl(updateStatus.release_url!)}
                    className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-white/8 hover:bg-white/15 text-[12px] font-semibold text-white/75 hover:text-white transition-colors"
                  >
                    <ExternalLink className="w-3 h-3" />
                    <span>{t('settings_view.view_release_notes')}</span>
                  </button>
                )}

                {updateStatus?.phase === 'available' && updateStatus.latest_version ? (
                  <button
                    type="button"
                    data-update-install-btn="true"
                    onClick={() => void installAvailableUpdate()}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[var(--toprail-accent)] text-slate-950 hover:opacity-90 text-[12px] font-bold transition-opacity"
                  >
                    <Download className="w-3.5 h-3.5" />
                    <span>
                      {t('settings_view.install_update_btn', {
                        version: updateStatus.latest_version,
                      })}
                    </span>
                  </button>
                ) : (
                  <button
                    type="button"
                    data-update-check-btn="true"
                    disabled={
                      updateStatus?.phase === 'checking' ||
                      updateStatus?.phase === 'downloading' ||
                      updateStatus?.phase === 'verifying' ||
                      updateStatus?.phase === 'installing'
                    }
                    onClick={() => void checkForUpdates()}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/12 hover:bg-white/18 disabled:opacity-50 text-[12px] font-semibold text-white transition-colors"
                  >
                    <RefreshCw
                      className={`w-3.5 h-3.5 ${
                        updateStatus?.phase === 'checking' ? 'animate-spin' : ''
                      }`}
                    />
                    <span>{t('settings_view.check_updates_btn')}</span>
                  </button>
                )}
              </div>
            </div>

            {(updateStatus?.phase === 'downloading' ||
              updateStatus?.phase === 'verifying' ||
              updateStatus?.phase === 'installing') && (
              <div className="w-full h-1.5 rounded-full bg-white/10 overflow-hidden">
                <div
                  className="h-full rounded-full bg-[var(--toprail-accent)] transition-all duration-200"
                  style={{ width: `${updateStatus?.progress_percent ?? 100}%` }}
                />
              </div>
            )}

            <div className="grid grid-cols-2 gap-2">
              <ToggleRow
                label={t('settings_view.auto_check_updates_label')}
                description={t('settings_view.auto_check_updates_desc')}
                checked={settings.auto_check_updates}
                testId="auto_check_updates"
                onChange={(val) => void updateSettings({ auto_check_updates: val })}
              />
              <ToggleRow
                label={t('settings_view.auto_install_updates_label')}
                description={t('settings_view.auto_install_updates_desc')}
                checked={settings.auto_install_updates}
                testId="auto_install_updates"
                onChange={(val) =>
                  void updateSettings({
                    auto_install_updates: val,
                    auto_check_updates: val ? true : settings.auto_check_updates,
                  })
                }
              />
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
            {WIDGET_CATALOG.map(({ id, accent, Icon }) => {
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
                  <Icon className="w-3 h-3" style={{ color: accent }} />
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
