import {
  Activity,
  Bot,
  Box,
  Check,
  ClipboardList,
  Cpu,
  GitBranch,
  History,
  Languages,
  Network,
  Rocket,
  RotateCcw,
  Timer,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetId, WidgetTier } from '@/types/protocol';

interface WidgetMeta {
  id: WidgetId;
  tier: WidgetTier;
  accentClass: string;
  Icon: typeof Bot;
}

export const WIDGET_CATALOG: readonly WidgetMeta[] = [
  { id: 'agent_status', tier: 'core', accentClass: 'text-teal-300', Icon: Bot },
  { id: 'usage_cost', tier: 'core', accentClass: 'text-sky-400', Icon: Activity },
  { id: 'session_history', tier: 'core', accentClass: 'text-violet-400', Icon: History },
  { id: 'git_status', tier: 'companion', accentClass: 'text-orange-400', Icon: GitBranch },
  { id: 'system_stats', tier: 'companion', accentClass: 'text-sky-400', Icon: Cpu },
  { id: 'port_monitor', tier: 'companion', accentClass: 'text-emerald-400', Icon: Network },
  { id: 'docker', tier: 'companion', accentClass: 'text-blue-400', Icon: Box },
  { id: 'focus_timer', tier: 'companion', accentClass: 'text-pink-400', Icon: Timer },
  { id: 'clipboard', tier: 'utility', accentClass: 'text-amber-400', Icon: ClipboardList },
  { id: 'translator', tier: 'utility', accentClass: 'text-indigo-300', Icon: Languages },
  { id: 'quick_launch', tier: 'utility', accentClass: 'text-emerald-400', Icon: Rocket },
];

export function WidgetManagerDrawer({ onDone }: { onDone: () => void }) {
  const { t } = useTranslation();
  const { settings, toggleWidget, resetDefaultWidgets } = useHudStore();

  const enabledSet = new Set(
    settings.active_widgets.filter((w) => w.enabled).map((w) => w.id),
  );
  const activeCount = enabledSet.size;
  const tiers: WidgetTier[] = ['core', 'companion', 'utility'];

  return (
    <div className="flex flex-col h-full w-full px-4 py-3 gap-2.5 text-start">
      <div className="flex items-center justify-between gap-2 shrink-0">
        <div>
          <h2 className="text-[14px] font-bold text-white">{t('widget_manager.title')}</h2>
          <p className="text-[12px] text-white/55">
            {t('widget_manager.subtitle', {
              active: activeCount,
              total: WIDGET_CATALOG.length,
            })}
          </p>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => void resetDefaultWidgets()}
            className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[12px] font-medium bg-white/8 hover:bg-white/14 text-white/75 transition-colors"
          >
            <RotateCcw className="w-3 h-3" />
            <span>{t('common.reset')}</span>
          </button>
          <button
            type="button"
            onClick={onDone}
            className="inline-flex items-center gap-1 px-3 py-1 rounded-full text-[12.5px] font-bold bg-[var(--toprail-accent)] hover:brightness-110 text-slate-950 transition-all"
          >
            <Check className="w-3.5 h-3.5 stroke-[2.8]" />
            <span>{t('common.done')}</span>
          </button>
        </div>
      </div>

      <div className="grid grid-cols-3 gap-3 flex-1 min-h-0 overflow-y-auto toprail-scroll pe-1">
        {tiers.map((tier) => (
          <div key={tier} className="flex flex-col gap-1.5">
            <span className="text-[11px] font-bold uppercase tracking-wider text-white/45">
              {t(`widget_tiers.${tier}`)}
            </span>
            <div className="flex flex-col gap-1.5">
              {WIDGET_CATALOG.filter((item) => item.tier === tier).map(({ id, accentClass, Icon }) => {
                const active = enabledSet.has(id);
                const disabled = (active && activeCount <= 2) || (!active && activeCount >= 9);
                return (
                  <button
                    key={id}
                    type="button"
                    aria-pressed={active}
                    disabled={disabled}
                    onClick={() => void toggleWidget(id)}
                    className={`flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-xl border text-start transition-all ${
                      active
                        ? 'bg-white/14 border-white/25 text-white'
                        : 'bg-white/[0.04] border-white/8 text-white/60 hover:bg-white/[0.09] hover:text-white/85'
                    } ${disabled ? 'opacity-45 cursor-not-allowed' : ''}`}
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      <Icon className={`w-3.5 h-3.5 shrink-0 ${accentClass}`} />
                      <span className="text-[12.5px] font-semibold truncate">
                        {t(`widgets.${id}`)}
                      </span>
                    </span>
                    <span
                      className={`w-4 h-4 rounded-full flex items-center justify-center shrink-0 transition-colors ${
                        active
                          ? 'bg-[var(--toprail-accent)] text-slate-950'
                          : 'bg-white/10 text-transparent'
                      }`}
                    >
                      <Check className="w-2.5 h-2.5 stroke-[3]" />
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
