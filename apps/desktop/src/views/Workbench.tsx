import type { MouseEventHandler } from 'react';
import {
  Activity, BookOpen, ChevronUp, Gauge, Info, Languages, MessagesSquare, Settings2, Wrench, X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import appIcon from '@/assets/toprail-app-icon.png';
import { useHudStore } from '@/stores/hudStore';
import type { OverlayTab } from '@/types/protocol';
import { AboutView } from '@/views/AboutView';
import { CostDashboardView } from '@/views/CostDashboardView';
import { GuideView } from '@/views/GuideView';
import { HookDoctorView } from '@/views/HookDoctorView';
import { QuotaView } from '@/views/QuotaView';
import { SessionManagerView } from '@/views/SessionManagerView';
import { SettingsView } from '@/views/SettingsView';
import { TokenSpeedView } from '@/views/TokenSpeedView';
import { TranslatorView } from '@/views/TranslatorView';
import './workbench.css';

const tabs = {
  sessions: { Icon: MessagesSquare, View: SessionManagerView },
  cost: { Icon: Gauge, View: CostDashboardView },
  speed: { Icon: Activity, View: TokenSpeedView },
  translator: { Icon: Languages, View: TranslatorView },
  doctor: { Icon: Wrench, View: HookDoctorView },
  settings: { Icon: Settings2, View: SettingsView },
  guide: { Icon: BookOpen, View: GuideView },
  about: { Icon: Info, View: AboutView },
} satisfies Record<OverlayTab, unknown>;

interface WorkbenchProps {
  tab: OverlayTab;
  onSelect: (tab: OverlayTab) => void;
  onClose: () => void;
  onReview: () => void;
  onDrag?: MouseEventHandler<HTMLElement>;
  compact?: boolean;
  notchInset?: number;
}

/** A single navigation model for the floating window and the inline island. */
export function Workbench({ tab, onSelect, onClose, onReview, onDrag, compact = false, notchInset = 0 }: WorkbenchProps) {
  const { t } = useTranslation();
  const focus = useHudStore((state) => state.quotaFocus);
  const { View } = tabs[tab];
  const Close = compact ? ChevronUp : X;

  return (
    <div className="tr-workbench" data-compact={compact} style={{ paddingTop: notchInset }}>
      <aside className="tr-rail" onMouseDown={onDrag} data-draggable={!!onDrag}>
        <header>
          <img src={appIcon} alt="" width={26} height={26} draggable={false} />
          <strong>{t('app.name')}</strong>
          <button
            type="button"
            aria-label={t('overlay.close')}
            title={t('overlay.shortcut_hint')}
            onClick={onClose}
          >
            <Close size={16} aria-hidden />
          </button>
        </header>
        <nav aria-label={t('overlay.workbench')} className="toprail-scroll">
          {(Object.keys(tabs) as OverlayTab[]).map((id) => {
            const { Icon } = tabs[id];
            const label = t(`overlay.tabs.${id}`);
            return (
              <button
                key={id}
                type="button"
                data-tab={id}
                aria-current={tab === id ? 'page' : undefined}
                onClick={() => onSelect(id)}
                title={label}
                aria-label={label}
              >
                <Icon size={16} strokeWidth={1.85} aria-hidden />
                <span>{label}</span>
              </button>
            );
          })}
        </nav>
      </aside>
      <main key={tab === 'cost' && focus ? 'quota' : tab} className="tr-page" data-page={tab}>
        {tab === 'cost' && focus ? (
          <QuotaView focus={focus} onDetails={() => onSelect('cost')} />
        ) : (
          <View compact={compact} onReview={onReview} />
        )}
      </main>
    </div>
  );
}
