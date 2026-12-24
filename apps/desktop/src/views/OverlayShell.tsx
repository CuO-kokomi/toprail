import { useCallback, useEffect, type MouseEvent } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import {
  Activity,
  BookOpen,
  History,
  Info,
  Languages,
  Settings,
  Wrench,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { UpdatePromptModal } from '@/components/UpdatePromptModal';
import { isTauriRuntime, tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { OverlayTab } from '@/types/protocol';
import { AboutView } from '@/views/AboutView';
import { CostDashboardView } from '@/views/CostDashboardView';
import { GuideView } from '@/views/GuideView';
import { HookDoctorView } from '@/views/HookDoctorView';
import { SessionManagerView } from '@/views/SessionManagerView';
import { SettingsView } from '@/views/SettingsView';
import { TranslatorView } from '@/views/TranslatorView';

interface OverlayShellProps {
  initialTab?: OverlayTab;
  onClosePreview?: () => void;
}

const TABS: Array<{ id: OverlayTab; Icon: typeof History }> = [
  { id: 'sessions', Icon: History },
  { id: 'cost', Icon: Activity },
  { id: 'translator', Icon: Languages },
  { id: 'doctor', Icon: Wrench },
  { id: 'settings', Icon: Settings },
  { id: 'guide', Icon: BookOpen },
  { id: 'about', Icon: Info },
];

export function OverlayShell({ initialTab, onClosePreview }: OverlayShellProps) {
  const { t } = useTranslation();
  const { overlayTab, setOverlayTab } = useHudStore();

  useEffect(() => {
    if (initialTab) {
      setOverlayTab(initialTab);
    }
  }, [initialTab, setOverlayTab]);

  const handleClose = useCallback(() => {
    if (onClosePreview) {
      onClosePreview();
      return;
    }
    void tauriBridge.toggleOverlayWindow(false);
  }, [onClosePreview]);

  useEffect(() => {
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') {
        handleClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [handleClose]);

  const isPreview = Boolean(onClosePreview);

  const handleHeaderMouseDown = (ev: MouseEvent<HTMLElement>) => {
    if (ev.button !== 0 || isPreview || !isTauriRuntime()) {
      return;
    }
    const target = ev.target as HTMLElement | null;
    if (target?.closest('button, a, input, textarea, select, [data-no-drag="true"]')) {
      return;
    }
    ev.preventDefault();
    void getCurrentWindow().startDragging().catch(() => undefined);
  };

  return (
    <div
      data-preview={isPreview ? 'true' : 'false'}
      className={`toprail-overlay-frame flex w-full h-full items-center justify-center ${isPreview ? 'p-3' : 'p-0'}`}
    >
      <div
        className={`toprail-overlay-shell relative flex flex-col w-full h-full rounded-[24px] toprail-glass overflow-hidden text-white ${
          isPreview ? 'max-w-[860px] max-h-[520px]' : ''
        }`}
      >
        {/* Spotlight Header & Tab Switcher — drag handled solely by onMouseDown (no duplicate data-tauri-drag-region) */}
        <header
          onMouseDown={handleHeaderMouseDown}
          className="flex items-center justify-between gap-3 px-4 py-2.5 border-b border-white/10 shrink-0 cursor-grab active:cursor-grabbing select-none"
        >
          <div className="flex items-center gap-2 shrink-0 pointer-events-none">
            <span className="w-2.5 h-2.5 rounded-full bg-[var(--toprail-accent)]" />
            <span className="text-[14.5px] font-bold tracking-tight text-white">
              {t('overlay.title')}
            </span>
          </div>

          <nav className="flex items-center gap-1 overflow-x-auto toprail-scroll" aria-label={t('overlay.title')}>
            {TABS.map(({ id, Icon }) => {
              const active = overlayTab === id;
              return (
                <button
                  key={id}
                  type="button"
                  data-no-drag="true"
                  onClick={() => setOverlayTab(id)}
                  className={`inline-flex items-center gap-1.5 px-3 py-1 rounded-full text-[12.5px] font-semibold transition-colors shrink-0 cursor-pointer ${
                    active
                      ? 'bg-[var(--toprail-accent)] text-slate-950'
                      : 'bg-white/[0.06] text-white/70 hover:bg-white/12 hover:text-white'
                  }`}
                >
                  <Icon className="w-3.5 h-3.5" />
                  <span>{t(`overlay.tabs.${id}`)}</span>
                </button>
              );
            })}
          </nav>

          <button
            type="button"
            data-no-drag="true"
            onClick={handleClose}
            aria-label={t('overlay.close')}
            title={t('overlay.shortcut_hint')}
            className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/20 flex items-center justify-center text-white/75 hover:text-white transition-colors shrink-0 cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </header>

        {/* Active View Content */}
        <main className="flex-1 min-h-0 p-4 overflow-hidden">
          {overlayTab === 'sessions' && <SessionManagerView />}
          {overlayTab === 'cost' && <CostDashboardView />}
          {overlayTab === 'translator' && <TranslatorView />}
          {overlayTab === 'doctor' && <HookDoctorView />}
          {overlayTab === 'settings' && <SettingsView />}
          {overlayTab === 'guide' && <GuideView />}
          {overlayTab === 'about' && <AboutView />}
        </main>

        {/* Update Available Modal (Update Now / Remind Me Later / Skip This Version) */}
        <UpdatePromptModal onDismissOverlay={handleClose} />
      </div>
    </div>
  );
}
