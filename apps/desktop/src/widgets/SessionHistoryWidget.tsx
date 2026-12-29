import { sessionKey } from '@/lib/activity';
import { useEffect, useMemo, useState } from 'react';
import { ChevronRight, LayoutGrid, Play } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { AgentBrandIcon, getAgentAccentColor } from '@/components/AgentIcons';
import { WidgetCard } from '@/components/WidgetCard';
import { getSessionAgentFilterIds } from '@/lib/agentPriority';
import { formatRelativeTime, projectPastelColor } from '@/lib/format';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId } from '@/types/protocol';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function SessionHistoryWidget(chrome: WidgetChromeProps) {
  const { t, i18n } = useTranslation();
  const { recentSessions, nowMs, resumeSession, openFeatureView } = useHudStore();
  const [resumeError, setResumeError] = useState(false);
  const [agentFilter, setAgentFilter] = useState<AgentId | null>(null);

  const sessionAgents = useMemo(
    () => getSessionAgentFilterIds(recentSessions),
    [recentSessions],
  );

  useEffect(() => {
    if (agentFilter && !sessionAgents.includes(agentFilter)) {
      setAgentFilter(null);
    }
  }, [agentFilter, sessionAgents]);

  const filteredSessions = useMemo(
    () =>
      agentFilter
        ? recentSessions.filter((entry) => entry.agent_id === agentFilter)
        : recentSessions,
    [agentFilter, recentSessions],
  );

  const visible = filteredSessions.slice(0, 2);
  const showFilterStrip = sessionAgents.length > 0;
  const isScrollableDock = sessionAgents.length > 5;

  const agentLabel = (id: AgentId): string => {
    const key = `agents.${id}`;
    const res = t(key);
    return res === key ? id : res;
  };

  return (
    <WidgetCard title={t('widgets.session_history')} {...chrome}>
      {resumeError && <button type="button" role="alert" className="absolute inset-x-2 bottom-2 p-2 z-20 text-[11px] rounded-lg toprail-glass"
        onClick={() => setResumeError(false)}>{t('tasks.resumeFailed')} ×</button>}
      <div className="flex flex-col justify-between h-full gap-1 min-h-0">
        {visible.length === 0 ? (
          <div className="flex flex-col items-center justify-center flex-1 text-center gap-1 px-2">
            <span className="text-[12px] font-medium text-white/65">{t('session_history.empty')}</span>
            <span className="text-[10.5px] text-white/45">{t('session_history.empty_hint')}</span>
          </div>
        ) : (
          <div className="flex flex-col gap-1 flex-1 min-h-0 overflow-hidden">
            {visible.map((entry) => {
              const dotColor = projectPastelColor(entry.project_name);
              return (
                <div
                  key={sessionKey(entry)}
                  className="group/row flex flex-col gap-0.5 rounded-xl toprail-tile px-2 py-1 hover:bg-white/[0.12] transition-colors text-start"
                >
                  <div className="flex items-center justify-between gap-1 min-w-0">
                    <div className="flex items-center gap-1 min-w-0">
                      <span
                        className="w-1.5 h-1.5 rounded-full shrink-0"
                        style={{ backgroundColor: dotColor }}
                      />
                      <AgentBrandIcon agentId={entry.agent_id} size={10} />
                      <span
                        className="text-[11px] font-semibold truncate"
                        style={{ color: dotColor }}
                      >
                        {entry.project_name}
                      </span>
                    </div>

                    <div className="flex items-center gap-1 shrink-0">
                      <span className="text-[10px] text-white/45 tabular-nums whitespace-nowrap group-hover/row:hidden">
                        {formatRelativeTime(entry.updated_at, i18n.language, nowMs)}
                      </span>
                      {entry.resumable && (
                        <button
                          type="button"
                          data-no-drag="true"
                          onClick={() => void resumeSession(entry.id, entry.agent_id).then(ok => setResumeError(!ok))}
                          aria-label={t('session_history.resume_aria', { title: entry.title })}
                          className="hidden group-hover/row:inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-full bg-[var(--toprail-accent)] text-slate-950 text-[9.5px] font-bold whitespace-nowrap"
                        >
                          <Play className="w-2 h-2 fill-current" />
                          <span>{t('session_history.resume')}</span>
                        </button>
                      )}
                    </div>
                  </div>
                  <p className="text-[11.5px] font-medium text-white/85 truncate leading-tight">
                    {entry.title}
                  </p>
                </div>
              );
            })}
          </div>
        )}

        <div className="flex flex-col gap-1 shrink-0">
          {showFilterStrip && (
            <div
              data-session-history-filter="true"
              className={`flex items-center gap-1 ${
                isScrollableDock ? 'overflow-x-auto toprail-scroll' : ''
              }`}
            >
              <button
                type="button"
                data-no-drag="true"
                onClick={() => setAgentFilter(null)}
                aria-label={t('agent_status.filter_all_aria')}
                title={t('common.all')}
                className={`h-[18px] rounded-full flex items-center justify-center transition-all border ${
                  isScrollableDock ? 'w-[22px] shrink-0' : 'flex-1 min-w-0'
                } ${
                  agentFilter === null
                    ? 'bg-white/22 border-white/40 text-white'
                    : 'bg-white/[0.06] border-transparent text-white/60 hover:bg-white/12'
                }`}
              >
                <LayoutGrid className="w-2.5 h-2.5" />
              </button>

              {sessionAgents.map((agentId) => {
                const selected = agentFilter === agentId;
                const accent = getAgentAccentColor(agentId);
                return (
                  <button
                    key={agentId}
                    type="button"
                    data-no-drag="true"
                    onClick={() => setAgentFilter(selected ? null : agentId)}
                    aria-label={t('agent_status.filter_agent_aria', { agent: agentLabel(agentId) })}
                    title={agentLabel(agentId)}
                    className={`h-[18px] rounded-full flex items-center justify-center transition-all border ${
                      isScrollableDock ? 'w-[22px] shrink-0' : 'flex-1 min-w-0'
                    }`}
                    style={{
                      backgroundColor: selected
                        ? `color-mix(in srgb, ${accent} 22%, transparent)`
                        : 'var(--toprail-dock-pill-bg)',
                      borderColor: selected
                        ? `color-mix(in srgb, ${accent} 58%, transparent)`
                        : 'transparent',
                    }}
                  >
                    <AgentBrandIcon
                      agentId={agentId}
                      size={11}
                      dimmed={!selected && agentFilter !== null}
                    />
                  </button>
                );
              })}
            </div>
          )}

          <button
            type="button"
            data-no-drag="true"
            onClick={() => void openFeatureView('sessions')}
            className="flex items-center justify-center gap-0.5 py-0.5 rounded-lg bg-white/[0.08] hover:bg-white/[0.15] text-[11px] font-semibold text-white/80 hover:text-white transition-colors shrink-0 whitespace-nowrap"
          >
            <span>{t('session_history.all_sessions', { count: filteredSessions.length })}</span>
            <ChevronRight className="w-3 h-3 shrink-0" />
          </button>
        </div>
      </div>
    </WidgetCard>
  );
}
