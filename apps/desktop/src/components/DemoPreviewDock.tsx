import {
  Activity,
  ChartNoAxesCombined,
  CheckCircle2,
  HelpCircle,
  Maximize2,
  PanelTop,
  ShieldAlert,
  Sparkles,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { LOCALE_ENDONYMS, SUPPORTED_LOCALES } from '@/i18n';
import type { OverlayTab } from '@/types/protocol';
import { hudTheme } from '@/lib/appearance';
import { useHudStore } from '@/stores/hudStore';

interface DemoPreviewDockProps {
  previewShell: 'hud' | 'overlay';
  onSwitchShell: (shell: 'hud' | 'overlay', tab?: OverlayTab) => void;
}

/**
 * Interactive preview toolbar rendered ONLY in a regular web browser (`npm run dev`).
 * Never mounted inside the native Tauri desktop runtime.
 */
export function DemoPreviewDock({ previewShell, onSwitchShell }: DemoPreviewDockProps) {
  const { t } = useTranslation();
  const {
    expanded,
    settings,
    setLocale,
    updateSettings,
    setExpanded,
    simulateApproval,
    simulateQuestion,
    simulateCompletion,
    simulateStateChange,
  } = useHudStore();

  const panel = previewShell === 'overlay' || expanded;
  const theme = hudTheme(settings, panel);
  const separate = !panel && (settings.collapsed_glass_style ?? 'auto') !== 'auto';

  return (
    <div className="tr-demo-dock relative flex-none mb-4 mt-2 flex justify-center flex-wrap items-center gap-2 pointer-events-none z-50 px-3">
      <div role="group" aria-label={t(separate ? 'settings_view.collapsed_glass_style_label' : 'settings_view.glass_label')}
        className="tr-demo-materials pointer-events-auto relative flex items-center gap-1 rounded-full toprail-glass">
        {(['obsidian', 'frosted', 'ice', 'light'] as const).map((id) => {
          const label = t('settings_view.glass_' + id);
          return (
            <button
              type="button" key={id} data-demo-theme={id} aria-pressed={theme === id} title={label}
              onClick={() => void updateSettings(separate ? { collapsed_glass_style: id } : { glass_theme: id })}
            >
              <span aria-hidden="true" className="tr-swatch" data-swatch={id} />
              {label.split(/[（(]/)[0].trim()}
            </button>
          );
        })}
      </div>
      <div className="pointer-events-auto relative flex flex-wrap justify-center items-center gap-1.5 px-3 py-1.5 rounded-3xl toprail-glass text-[11px] font-semibold">
        <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-[var(--toprail-accent)]/20 text-[var(--toprail-accent)] text-[10px] font-bold">
          <Sparkles className="w-3 h-3" />
          <span>{t('demo.badge')}</span>
        </span>

        <div className="h-3.5 w-px bg-white/15 mx-0.5" />
        <select className="tr-demo-locale" aria-label={t('common.language')} value={settings.locale}
          onChange={event => void setLocale(event.target.value)}>
          {SUPPORTED_LOCALES.map(code => (
            <option key={code} value={code}>{LOCALE_ENDONYMS[code]}</option>
          ))}
        </select>

        <button
          type="button"
          onClick={() => onSwitchShell(previewShell === 'hud' ? 'overlay' : 'hud')}
          className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 text-white/90 transition-colors"
        >
          <PanelTop className="w-3 h-3 text-sky-300" />
          <span>{previewShell === 'hud' ? t('overlay.workbench') : t('demo.view_hud')}</span>
        </button>

        {previewShell === 'hud' && (
          <>
            <button type="button" data-demo-speed onClick={() => onSwitchShell('overlay', 'speed')}
              className="inline-flex items-center gap-1 rounded-full px-2.5 py-1 font-semibold text-[var(--toprail-accent)] bg-[var(--toprail-accent)]/10">
              <ChartNoAxesCombined size={14} aria-hidden />{t('overlay.tabs.speed')}
            </button>
            <button
              type="button"
              onClick={() => setExpanded(!expanded)}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 text-white/90 transition-colors"
            >
              <Maximize2 className="w-3 h-3 text-white/75" />
              <span>{t('demo.toggle_expand')}</span>
            </button>

            <button
              type="button"
              data-demo-action="simulate-state-change"
              onClick={simulateStateChange}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-violet-400/20 hover:bg-violet-400/30 text-violet-200 transition-colors"
            >
              <Activity className="w-3 h-3" />
              <span>{t('demo.simulate_state_change')}</span>
            </button>

            <button
              type="button"
              onClick={simulateApproval}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-amber-400/20 hover:bg-amber-400/30 text-amber-200 transition-colors"
            >
              <ShieldAlert className="w-3 h-3" />
              <span>{t('demo.simulate_approval')}</span>
            </button>

            <button
              type="button"
              onClick={simulateQuestion}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-pink-400/20 hover:bg-pink-400/30 text-pink-200 transition-colors"
            >
              <HelpCircle className="w-3 h-3" />
              <span>{t('demo.simulate_question')}</span>
            </button>

            <button
              type="button"
              onClick={simulateCompletion}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-emerald-400/20 hover:bg-emerald-400/30 text-emerald-200 transition-colors"
            >
              <CheckCircle2 className="w-3 h-3" />
              <span>{t('demo.simulate_done')}</span>
            </button>
          </>
        )}
      </div>
    </div>
  );
}
