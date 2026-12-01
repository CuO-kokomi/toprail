import { ChevronRight, History, Play } from 'lucide-react';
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
    <WidgetCard
      title={t('widgets.session_history')}
      icon={<History className="w-3.5 h-3.5 text-violet-300" />}
      {...chrome}
    >
      <div className="flex flex-col justify-between h-full gap-1.5 min-h-0">
        {visible.length === 0 ? (
          <div className="flex flex-col items-center justify-center flex-1 text-center gap-1 px-2">
            <span className="text-[11px] font-medium text-white/65">{t('session_history.empty')}</span>
            <span className="text-[9.5px] text-white/45">{t('session_history.empty_hint')}</span>
          </div>
        ) : (
          <div className="flex flex-col gap-1.5 flex-1 min-h-0">
            {visible.map((entry) => {
              const dotColor = projectPastelColor(entry.project_name);
              return (
                <div
                  key={entry.id}
                  className="group/row flex flex-col gap-0.5 rounded-xl toprail-tile px-2.5 py-1.5 hover:bg-white/[0.12] transition-colors text-start"
                >
                  <div className="flex items-center justify-between gap-1.5 min-w-0">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <span
                        className="w-2 h-2 rounded-full shrink-0"
                        style={{ backgroundColor: dotColor }}
                      />
                      <AgentBrandIcon agentId={entry.agent_id} size={11} />
                      <span
                        className="text-[11px] font-semibold truncate"
                        style={{ color: dotColor }}
                      >
                        {entry.project_name}
                      </span>
                    </div>

                    <div className="flex items-center gap-1 shrink-0">
                      <span className="text-[10px] text-white/45 tabular-nums group-hover/row:hidden">
                        {formatRelativeTime(entry.updated_at, i18n.language, nowMs)}
                      </span>
                      {entry.resumable && (
                        <button
                          type="button"
                          onClick={() => void resumeSession(entry.id)}
                          aria-label={t('session_history.resume_aria', { title: entry.title })}
                          className="hidden group-hover/row:inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-full bg-[var(--toprail-accent)] text-slate-950 text-[9.5px] font-bold"
                        >
                          <Play className="w-2.5 h-2.5 fill-current" />
                          <span>{t('session_history.resume')}</span>
                        </button>
                      )}
                    </div>
                  </div>
                  <p className="text-[11px] font-medium text-white/85 truncate leading-tight">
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
          className="flex items-center justify-center gap-1 py-1 rounded-xl bg-white/[0.08] hover:bg-white/[0.15] text-[10.5px] font-semibold text-white/80 hover:text-white transition-colors shrink-0"
        >
          <span>{t('session_history.all_sessions', { count: recentSessions.length })}</span>
          <ChevronRight className="w-3 h-3" />
        </button>
      </div>
    </WidgetCard>
  );
}
