import { unreadCount, useReviews } from '@/stores/reviewStore';
import type { MouseEventHandler } from 'react';
import {
  BookOpen, ChartNoAxesCombined, ChevronUp, Info, Languages, Layers3, Settings2, Wrench, X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import appIcon from '@/assets/toprail-app-icon.png';
import { isMacOS } from '@/lib/shortcuts';
import { useHudStore } from '@/stores/hudStore';
import type { OverlayTab } from '@/types/protocol';
import { AboutView } from '@/views/AboutView';
import { UsageView } from '@/views/UsageView';
import { GuideView } from '@/views/GuideView';
import { HookDoctorView } from '@/views/HookDoctorView';
import { SessionManagerView } from '@/views/SessionManagerView';
import { SettingsView } from '@/views/SettingsView';
import { TranslatorView } from '@/views/TranslatorView';
import './workbench.css';

// Keep the original #/overlay/speed link, but expose one analytics destination.
type RailTab = Exclude<OverlayTab, 'speed'>;
const tabs = {
  sessions: { Icon: Layers3, View: SessionManagerView },
  cost: { Icon: ChartNoAxesCombined, View: UsageView },
  translator: { Icon: Languages, View: TranslatorView },
  doctor: { Icon: Wrench, View: HookDoctorView },
  settings: { Icon: Settings2, View: SettingsView },
  guide: { Icon: BookOpen, View: GuideView },
  about: { Icon: Info, View: AboutView },
} satisfies Record<RailTab, unknown>;

interface WorkbenchProps {
  tab: OverlayTab;
  onSelect: (tab: OverlayTab) => void;
  onClose: () => void;
  onReview: (kind?: 'approval' | 'question') => void;
  onDrag?: MouseEventHandler<HTMLElement>;
  compact?: boolean;
  notchInset?: number;
}

/** A single navigation model for the floating window and the inline island. */
export function Workbench({ tab, onSelect, onClose, onReview, onDrag, compact = false, notchInset = 0 }: WorkbenchProps) {
  const { t } = useTranslation();
  const pending = useReviews(unreadCount);
  const focus = useHudStore((state) => state.quotaFocus);
  const usageOpen = useHudStore(state => state.usageOpenSeq);
  const active = tab === 'speed' ? 'cost' : tab;
  const { View } = tabs[active];
  const mac = !compact && isMacOS();
  const close = (
    <button
      type="button"
      className={compact ? 'tr-collapse' : mac ? 'tr-mac-close' : 'tr-window-close'}
      aria-label={t('overlay.close')}
      title={t('overlay.shortcut_hint')}
      onClick={onClose}
    >
      {compact ? <ChevronUp size={16} aria-hidden /> : <X size={mac ? 10 : 17} aria-hidden />}
    </button>
  );

  return (
    <div className="tr-workbench" data-compact={compact} style={{ paddingTop: notchInset }}>
      <aside className="tr-rail" onMouseDown={onDrag} data-draggable={!!onDrag}>
        <header dir="ltr">
          {mac && close}
          <img src={appIcon} alt="" width={26} height={26} draggable={false} />
          <strong>{t('app.name')}</strong>
          {compact && close}
        </header>
        <nav aria-label={t('overlay.workbench')} className="toprail-scroll">
          {(Object.keys(tabs) as RailTab[]).map((id) => {
            const { Icon } = tabs[id];
            const label = t(`overlay.tabs.${id}`);
            return (
              <button
                key={id}
                type="button"
                data-tab={id}
                aria-current={active === id ? 'page' : undefined}
                onClick={() => onSelect(id)}
                title={label}
                aria-label={label}
              >
                <Icon size={16} strokeWidth={1.85} aria-hidden />
                <span>{label}</span>
                {id === 'sessions' && pending > 0 && <b className="tr-queue-count">{pending > 99 ? '99+' : pending}</b>}
              </button>
            );
          })}
        </nav>
      </aside>
      {!compact && !mac && close}
      <main key={active} className="tr-page" data-page={active}
        data-draggable={!!onDrag} onMouseDown={onDrag ? event => {
          // The transparent Tauri window has no system titlebar. Let empty
          // space across the page header drag it, but never steal controls.
          const y = event.clientY - event.currentTarget.getBoundingClientRect().top;
          if (y >= 0 && y < 54) onDrag(event);
        } : undefined}>
        {active === 'cost' ? (
          <UsageView key={usageOpen} compact={compact} focus={focus} initialSpeed={tab === 'speed'} />
        ) : (
          <View compact={compact} onReview={onReview} />
        )}
      </main>
    </div>
  );
}
