import { ChevronRight, Play } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon } from '@/components/AgentIcons';
import { WidgetCard } from '@/components/WidgetCard';
import { formatRelativeTime, projectPastelColor } from '@/lib/format';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function SessionHistoryWidget(chrome: WidgetChromeProps) {
  const { t, i18n } = useTranslation();
  const { recentSessions, nowMs, resumeSession, openFeatureView } = useHudStore();

  const visible = recentSessions.slice(0, 2);

  return (
    <WidgetCard title={t('widgets.session_history')} {...chrome}>
      <div className="flex flex-col justify-between h-full gap-1.5 min-h-0">
        {visible.length === 0 ? (
          <div className="flex flex-col items-center justify-center flex-1 text-center gap-1 px-2">
            <span className="text-[12px] font-medium text-white/65">{t('session_history.empty')}</span>
            <span className="text-[10.5px] text-white/45">{t('session_history.empty_hint')}</span>
          </div>
        ) : (
          <div className="flex flex-col gap-1.5 flex-1 min-h-0">
            {visible.map((entry) => {
              const dotColor = projectPastelColor(entry.project_name);
              return (
                <div
                  key={entry.id}
                  className="group/row flex flex-col gap-0.5 rounded-xl toprail-tile px-2 py-1.5 hover:bg-white/[0.12] transition-colors text-start"
                >
                  <div className="flex items-center justify-between gap-1 min-w-0">
                    <div className="flex items-center gap-1 min-w-0">
                      <span
                        className="w-1.5 h-1.5 rounded-full shrink-0"
                        style={{ backgroundColor: dotColor }}
                      />
                      <AgentBrandIcon agentId={entry.agent_id} size={10} />
                      <span
                        className="text-[11.5px] font-semibold truncate"
                        style={{ color: dotColor }}
                      >
                        {entry.project_name}
                      </span>
                    </div>

                    <div className="flex items-center gap-1 shrink-0">
                      <span className="text-[10.5px] text-white/45 tabular-nums whitespace-nowrap group-hover/row:hidden">
                        {formatRelativeTime(entry.updated_at, i18n.language, nowMs)}
                      </span>
                      {entry.resumable && (
                        <button
                          type="button"
                          onClick={() => void resumeSession(entry.id)}
                          aria-label={t('session_history.resume_aria', { title: entry.title })}
                          className="hidden group-hover/row:inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-full bg-[var(--toprail-accent)] text-slate-950 text-[10px] font-bold whitespace-nowrap"
                        >
                          <Play className="w-2 h-2 fill-current" />
                          <span>{t('session_history.resume')}</span>
                        </button>
                      )}
                    </div>
                  </div>
                  <p className="text-[12px] font-medium text-white/85 truncate leading-tight">
                    {entry.title}
                  </p>
                </div>
              );
            })}
          </div>
        )}

        <button
          type="button"
          onClick={() => void openFeatureView('sessions')}
          className="flex items-center justify-center gap-0.5 py-1 rounded-lg bg-white/[0.08] hover:bg-white/[0.15] text-[11.5px] font-semibold text-white/80 hover:text-white transition-colors shrink-0 whitespace-nowrap"
        >
          <span>{t('session_history.all_sessions', { count: recentSessions.length })}</span>
          <ChevronRight className="w-3 h-3 shrink-0" />
        </button>
      </div>
    </WidgetCard>
  );
}
