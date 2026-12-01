import { useState } from 'react';
import { ArrowUpRight, LayoutGrid, ShieldAlert } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import {
  AgentBadge,
  AgentBrandIcon,
  getAgentAccentColor,
} from '@/components/AgentIcons';
import {
  getContextPercentColor,
  getSessionStateColor,
  PromptCacheBar,
  StatusOrb,
} from '@/components/StatusVisuals';
import { WidgetCard } from '@/components/WidgetCard';
import { formatElapsedCompact } from '@/lib/format';
import { PRIMARY_AGENT_IDS } from '@/lib/mockData';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId, AgentSession, ApprovalRequest } from '@/types/protocol';

export interface WidgetChromeProps {
  draggable?: boolean;
  isDragTarget?: boolean;
  canRemove?: boolean;
  onRemove?: () => void;
  onDragStart?: () => void;
  onDragOver?: (e: React.DragEvent) => void;
  onDrop?: () => void;
  onDragEnd?: () => void;
}

export function AgentStatusWidget(chrome: WidgetChromeProps) {
  const { t, i18n } = useTranslation();
  const {
    fleet,
    nowMs,
    selectedAgentFilter,
    setSelectedAgentFilter,
    resolveApproval,
    focusSession,
  } = useHudStore();
  const [hoveredId, setHoveredId] = useState<string | null>(null);

  const pendingApproval: ApprovalRequest | undefined = fleet.pending_approvals[0];

  const filteredSessions = selectedAgentFilter
    ? fleet.sessions.filter((s) => s.agent_id === selectedAgentFilter)
    : fleet.sessions;

  const focusedSession: AgentSession | undefined =
    filteredSessions.find((s) => s.id === hoveredId) ?? filteredSessions[0];

  const agentLabel = (id: AgentId): string => {
    const key = `agents.${id}`;
    const res = t(key);
    return res === key ? id : res;
  };

  // Equal-status title: NEVER defaults to Claude — uses selected filter, fleet, or focused session.
  const baseTitle = selectedAgentFilter
    ? agentLabel(selectedAgentFilter)
    : filteredSessions.length >= 2
      ? new Set(filteredSessions.map((s) => s.agent_id)).size > 1
        ? t('agents.fleet')
        : agentLabel(filteredSessions[0].agent_id)
      : filteredSessions[0]
        ? agentLabel(filteredSessions[0].agent_id)
        : t('widgets.agent_status');

  const ctxPercent = focusedSession?.context
    ? Math.round(focusedSession.context.used_percent)
    : null;

  const headerRight =
    ctxPercent !== null && !pendingApproval ? (
      <span
        className="text-[10.5px] font-semibold tabular-nums"
        style={{ color: getContextPercentColor(ctxPercent) }}
      >
        {t('agent_status.context_inline', { percent: ctxPercent })}
      </span>
    ) : null;

  const stateTitle = (session: AgentSession): string => {
    if (session.state.kind === 'error') {
      return t(`errors.${session.state.code}`);
    }
    return t(`states.${session.state.kind}`);
  };

  const sessionDetailLine = (session: AgentSession): string => {
    if (session.state.kind === 'running_tool' && session.active_tool) {
      const elapsed = formatElapsedCompact(session.active_tool.started_at, nowMs);
      const target = session.active_tool.target ? ` · ${session.active_tool.target}` : '';
      return `${session.active_tool.name}${target} · ${elapsed}`;
    }
    if (session.state.kind === 'error') {
      return t(`errors.${session.state.code}`);
    }
    return session.last_summary ?? t(`state_hints.${session.state.kind}`);
  };

  return (
    <WidgetCard
      title={pendingApproval ? t('approval.title') : baseTitle}
      icon={
        pendingApproval ? (
          <ShieldAlert className="w-3.5 h-3.5 text-amber-400" />
        ) : selectedAgentFilter ? (
          <AgentBrandIcon agentId={selectedAgentFilter} size={13} />
        ) : undefined
      }
      headerRight={headerRight}
      {...chrome}
    >
      {pendingApproval ? (
        <div className="flex flex-col justify-between h-full gap-1.5 text-start">
          <div className="flex items-start gap-2 min-w-0">
            <AgentBadge agentId={pendingApproval.agent_id} size={24} />
            <div className="min-w-0 flex-1">
              <div className="text-[12px] font-bold text-amber-300 truncate">
                {fleet.pending_approvals.length > 1
                  ? t('approval.queued_suffix', {
                      tool: pendingApproval.tool_name,
                      count: fleet.pending_approvals.length - 1,
                    })
                  : pendingApproval.tool_name}
              </div>
              <p className="text-[10.5px] font-mono text-white/75 line-clamp-2 break-all leading-tight mt-0.5">
                {pendingApproval.summary ?? t('approval.awaiting_detail')}
              </p>
            </div>
          </div>

          <div className="flex flex-col gap-1.5 mt-auto">
            <div className="grid grid-cols-2 gap-1.5">
              <button
                type="button"
                onClick={() => void resolveApproval(pendingApproval.request_id, { decision: 'allow' })}
                aria-label={t('approval.allow_aria', { tool: pendingApproval.tool_name })}
                className="flex items-center justify-center gap-1 py-1 rounded-full bg-emerald-400 hover:bg-emerald-300 text-slate-950 text-[11px] font-bold transition-colors"
              >
                <span>{t('approval.allow')}</span>
                <kbd className="text-[9px] px-1 rounded bg-black/15 font-mono">
                  {t('approval.shortcut_allow')}
                </kbd>
              </button>
              <button
                type="button"
                onClick={() =>
                  void resolveApproval(pendingApproval.request_id, {
                    decision: 'deny',
                    reason: null,
                  })
                }
                aria-label={t('approval.deny_aria', { tool: pendingApproval.tool_name })}
                className="flex items-center justify-center gap-1 py-1 rounded-full bg-rose-400 hover:bg-rose-300 text-slate-950 text-[11px] font-bold transition-colors"
              >
                <span>{t('approval.deny')}</span>
                <kbd className="text-[9px] px-1 rounded bg-black/15 font-mono">
                  {t('approval.shortcut_deny')}
                </kbd>
              </button>
            </div>

            {pendingApproval.supports_always_allow && (
              <button
                type="button"
                onClick={() =>
                  void resolveApproval(pendingApproval.request_id, {
                    decision: 'always_allow',
                  })
                }
                aria-label={t('approval.always_allow_aria', { tool: pendingApproval.tool_name })}
                className="flex items-center justify-center gap-1 py-1 rounded-full bg-amber-400/90 hover:bg-amber-300 text-slate-950 text-[10.5px] font-bold transition-colors"
              >
                <span>{t('approval.always_allow')}</span>
                <kbd className="text-[9px] px-1 rounded bg-black/15 font-mono">
                  {t('approval.shortcut_always')}
                </kbd>
              </button>
            )}
          </div>
        </div>
      ) : (
        <div className="flex flex-col justify-between h-full gap-1.5 min-h-0">
          <div className="flex-1 min-h-0 flex flex-col justify-start overflow-hidden">
            {filteredSessions.length >= 2 ? (
              <div className="flex flex-col gap-1">
                {filteredSessions.slice(0, 3).map((session) => {
                  const isHovered = hoveredId === session.id;
                  const stateColor = getSessionStateColor(session.state);
                  const rowRight = isHovered
                    ? t('agent_status.focus_short')
                    : session.state.kind === 'running_tool' && session.active_tool
                      ? `${session.active_tool.name} · ${formatElapsedCompact(session.active_tool.started_at, nowMs)}`
                      : t(`states.${session.state.kind}`);
                  return (
                    <button
                      key={session.id}
                      type="button"
                      onClick={() => void focusSession(session.id)}
                      onMouseEnter={() => setHoveredId(session.id)}
                      onMouseLeave={() => setHoveredId(null)}
                      className="flex items-center gap-1.5 px-1.5 py-1 rounded-lg hover:bg-white/10 transition-colors text-start w-full min-w-0"
                    >
                      <span
                        className="w-1.5 h-1.5 rounded-full shrink-0"
                        style={{ backgroundColor: stateColor }}
                      />
                      <AgentBrandIcon agentId={session.agent_id} size={12} />
                      <span className="text-[11.5px] font-semibold text-white/92 truncate flex-1">
                        {session.project_name ?? session.id.slice(0, 8)}
                      </span>
                      {session.subagents.length > 0 && (
                        <span className="text-[9.5px] px-1 rounded bg-white/10 text-white/70 tabular-nums shrink-0">
                          {t('hud.subagent_count', { count: session.subagents.length })}
                        </span>
                      )}
                      <span
                        className="text-[10.5px] font-semibold tabular-nums truncate max-w-[78px] shrink-0"
                        style={{ color: isHovered ? '#ffffff' : stateColor }}
                      >
                        {rowRight}
                      </span>
                    </button>
                  );
                })}
                {filteredSessions.length > 3 && (
                  <span className="text-[10px] text-white/50 ps-1.5">
                    {t('agent_status.more_sessions', { count: filteredSessions.length - 3 })}
                  </span>
                )}
                {focusedSession?.prompt_cache && (
                  <div className="mt-auto pt-0.5 px-1">
                    <PromptCacheBar
                      cache={focusedSession.prompt_cache}
                      nowMs={nowMs}
                      locale={i18n.language}
                    />
                  </div>
                )}
              </div>
            ) : filteredSessions.length === 1 ? (
              (() => {
                const session = filteredSessions[0];
                const stateColor = getSessionStateColor(session.state);
                return (
                  <button
                    type="button"
                    onClick={() => void focusSession(session.id)}
                    onMouseEnter={() => setHoveredId(session.id)}
                    onMouseLeave={() => setHoveredId(null)}
                    className="flex flex-col justify-between h-full w-full text-start rounded-xl p-1 -m-1 hover:bg-white/[0.06] transition-colors gap-1.5"
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      <div className="relative shrink-0">
                        <StatusOrb state={session.state} />
                        <AgentBadge
                          agentId={session.agent_id}
                          size={15}
                          className="absolute -bottom-0.5 -end-0.5"
                        />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5">
                          <span className="text-[13.5px] font-bold text-white truncate">
                            {stateTitle(session)}
                          </span>
                          {session.subagents.length > 0 && (
                            <span className="text-[9.5px] font-semibold px-1.5 py-0.5 rounded-full bg-white/12 text-white/80 shrink-0">
                              {t('agent_status.subagents_badge', {
                                count: session.subagents.length,
                              })}
                            </span>
                          )}
                        </div>
                        <p className="text-[10.5px] text-white/65 truncate tabular-nums">
                          {sessionDetailLine(session)}
                        </p>
                      </div>
                    </div>

                    {session.prompt_cache && (
                      <PromptCacheBar
                        cache={session.prompt_cache}
                        nowMs={nowMs}
                        locale={i18n.language}
                      />
                    )}

                    <div
                      className="flex items-center gap-1 text-[10.5px] font-semibold truncate"
                      style={{ color: hoveredId === session.id ? '#ffffff' : stateColor }}
                    >
                      <span className="truncate">
                        {hoveredId === session.id
                          ? t('agent_status.click_to_focus')
                          : session.project_name ?? t(`state_hints.${session.state.kind}`)}
                      </span>
                      {hoveredId === session.id && <ArrowUpRight className="w-3 h-3 shrink-0" />}
                    </div>
                  </button>
                );
              })()
            ) : (
              <div className="flex flex-col items-center justify-center flex-1 text-center gap-1 px-2">
                <StatusOrb state={{ kind: 'idle' }} compact />
                <p className="text-[11px] font-medium text-white/60">
                  {selectedAgentFilter
                    ? t('agent_status.no_agent_sessions', {
                        agent: agentLabel(selectedAgentFilter),
                      })
                    : t('agent_status.no_active_sessions')}
                </p>
              </div>
            )}
          </div>

          {/* Equal-status All + 5 Agent filter pills */}
          <div className="grid grid-cols-6 gap-1 shrink-0 pt-1">
            <button
              type="button"
              onClick={() => setSelectedAgentFilter(null)}
              aria-label={t('agent_status.filter_all_aria')}
              title={t('agents.all_agents')}
              className={`h-[22px] rounded-full flex items-center justify-center transition-all border ${
                selectedAgentFilter === null
                  ? 'bg-white/22 border-white/45 text-white'
                  : 'bg-white/[0.06] border-transparent text-white/60 hover:bg-white/12'
              }`}
            >
              <LayoutGrid className="w-3 h-3" />
            </button>

            {PRIMARY_AGENT_IDS.map((agentId) => {
              const selected = selectedAgentFilter === agentId;
              const hasLive = fleet.sessions.some((s) => s.agent_id === agentId);
              const accent = getAgentAccentColor(agentId);
              return (
                <button
                  key={agentId}
                  type="button"
                  onClick={() => setSelectedAgentFilter(agentId)}
                  aria-label={t('agent_status.filter_agent_aria', { agent: agentLabel(agentId) })}
                  title={agentLabel(agentId)}
                  className="relative h-[22px] rounded-full flex items-center justify-center transition-all border"
                  style={{
                    backgroundColor: selected ? `${accent}36` : 'rgba(255,255,255,0.06)',
                    borderColor: selected ? `${accent}95` : 'transparent',
                  }}
                >
                  <AgentBrandIcon agentId={agentId} size={12} dimmed={!selected && !hasLive} />
                  {hasLive && (
                    <span
                      className="absolute top-0.5 end-1 w-1.5 h-1.5 rounded-full"
                      style={{ backgroundColor: selected ? '#ffffff' : accent }}
                    />
                  )}
                </button>
              );
            })}
          </div>
        </div>
      )}
    </WidgetCard>
  );
}
