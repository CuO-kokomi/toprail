import {
  Activity,
  CheckCircle2,
  HelpCircle,
  Maximize2,
  PanelTop,
  ShieldAlert,
  Sparkles,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useHudStore } from '@/stores/hudStore';

interface DemoPreviewDockProps {
  previewShell: 'hud' | 'overlay';
  onSwitchShell: (shell: 'hud' | 'overlay') => void;
}

/**
 * Interactive preview toolbar rendered ONLY in a regular web browser (`npm run dev`).
 * Never mounted inside the native Tauri desktop runtime.
 */
export function DemoPreviewDock({ previewShell, onSwitchShell }: DemoPreviewDockProps) {
  const { t } = useTranslation();
  const {
    expanded,
    setExpanded,
    simulateApproval,
    simulateQuestion,
    simulateCompletion,
    simulateStateChange,
  } = useHudStore();

  return (
    <div className="fixed bottom-4 inset-x-0 flex justify-center pointer-events-none z-50 px-4">
      <div className="pointer-events-auto relative flex flex-wrap items-center gap-1.5 px-3 py-1.5 rounded-full toprail-glass text-[11px] font-semibold">
        <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-[var(--toprail-accent)]/20 text-[var(--toprail-accent)] text-[10px] font-bold">
          <Sparkles className="w-3 h-3" />
          <span>{t('demo.badge')}</span>
        </span>

        <div className="h-3.5 w-px bg-white/15 mx-0.5" />

        <button
          type="button"
          onClick={() => onSwitchShell(previewShell === 'hud' ? 'overlay' : 'hud')}
          className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 text-white/90 transition-colors"
        >
          <PanelTop className="w-3 h-3 text-sky-300" />
          <span>{previewShell === 'hud' ? t('demo.view_overlay') : t('demo.view_hud')}</span>
        </button>

        {previewShell === 'hud' && (
          <>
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
