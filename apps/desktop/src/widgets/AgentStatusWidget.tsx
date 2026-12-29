import { canFocus, sessionKey } from '@/lib/activity';
import { useMemo, useState } from 'react';
import { ArrowUpRight, LayoutGrid, Pin, ShieldAlert } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { isHighRiskApproval } from '@/lib/approvalSafety';
import {
  AgentBadge,
  AgentBrandIcon,
  getAgentAccentColor,
  getAgentShortName,
} from '@/components/AgentIcons';
import {
  getContextPercentColor,
  getSessionStateColor,
  PromptCacheBar,
  StatusOrb,
} from '@/components/StatusVisuals';
import { WidgetCard, type WidgetChromeProps } from '@/components/WidgetCard';
import { getUsefulStatusDockAgents } from '@/lib/agentPriority';
import { formatElapsedCompact } from '@/lib/format';
import { useHudStore } from '@/stores/hudStore';
import type { AgentId, AgentSession, ApprovalRequest } from '@/types/protocol';

export type { WidgetChromeProps };

export function AgentStatusWidget(chrome: WidgetChromeProps) {
  const { t, i18n } = useTranslation();
  const {
    agents,
    costSummary,
    fleet,
    nowMs,
    pinnedSessionId, pinnedAgentId,
    setPinnedSessionId,
    selectedAgentFilter,
    setSelectedAgentFilter,
    resolveApproval,
    focusSession,
  } = useHudStore();
  const [jumpError, setJumpError] = useState(false);
  const jump = async (session: AgentSession) => {
    setJumpError(!await focusSession(session.id, session.agent_id));
  };
  const [hoveredId, setHoveredId] = useState<string | null>(null);

  const dockAgents = useMemo(() => {
    const useful = getUsefulStatusDockAgents({ agents, fleet, costSummary, nowMs });
    if (selectedAgentFilter && !useful.includes(selectedAgentFilter)) {
      return [selectedAgentFilter, ...useful];
    }
    return useful;
  }, [agents, costSummary, fleet, nowMs, selectedAgentFilter]);
  const isScrollableDock = dockAgents.length > 5;

  const pendingApproval: ApprovalRequest | undefined = fleet.pending_approvals[0];
  const highRiskApproval = isHighRiskApproval(pendingApproval);

  const filteredSessions = selectedAgentFilter
    ? fleet.sessions.filter((s) => s.agent_id === selectedAgentFilter)
    : fleet.sessions;

  const focusedSession: AgentSession | undefined =
    filteredSessions.find((s) => sessionKey(s) === hoveredId) ?? filteredSessions[0];

  const agentLabel = (id: AgentId): string => {
    const key = `agents.${id}`;
    const res = t(key);
    return res === key ? id : res;
  };

  // Equal-status concise title: uses selected filter, fleet, or focused session (never truncates).
  const baseTitle = selectedAgentFilter
    ? getAgentShortName(selectedAgentFilter)
    : filteredSessions.length >= 2
      ? new Set(filteredSessions.map((s) => s.agent_id)).size > 1
        ? t('agents.fleet')
        : getAgentShortName(filteredSessions[0].agent_id)
      : filteredSessions[0]
        ? getAgentShortName(filteredSessions[0].agent_id)
        : t('widgets.agent_status');

  const ctxPercent = focusedSession?.context
    ? Math.round(focusedSession.context.used_percent)
    : null;

  const headerRight =
    ctxPercent !== null && !pendingApproval ? (
      <span
        data-no-truncate-check="true"
        className="text-[11px] font-semibold tabular-nums whitespace-nowrap"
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
      return session.last_summary ?? t(`errors.${session.state.code}`);
    }
    return session.last_summary ?? t(`state_hints.${session.state.kind}`);
  };

  const sessionTooltip = (session: AgentSession): string => {
    const parts: string[] = [session.project_name ?? session.id];
    if (session.state.kind === 'error') {
      const errorLabel = t(`errors.${session.state.code}`);
      parts.push(errorLabel);
      if (session.last_summary && session.last_summary !== errorLabel) {
        parts.push(session.last_summary);
      }
    }
    if (session.subagents.length > 0) {
      parts.push(t('agent_status.subagents_badge', { count: session.subagents.length }));
    }
    return parts.join(' · ');
  };

  const compactRowStatus = (session: AgentSession, isHovered: boolean): string => {
    if (isHovered) return t('agent_status.focus_short');
    if (session.state.kind === 'running_tool' && session.active_tool) {
      const tool =
        session.active_tool.name.length > 8
          ? session.active_tool.name.slice(0, 7)
          : session.active_tool.name;
      return `${tool} ${formatElapsedCompact(session.active_tool.started_at, nowMs)}`;
    }
    return t(`states.${session.state.kind}`);
  };

  return (
    <WidgetCard
      title={pendingApproval ? t('approval.title') : baseTitle}
      icon={
        pendingApproval ? (
          <ShieldAlert className="w-3.5 h-3.5 text-amber-400" />
        ) : selectedAgentFilter ? (
          <AgentBrandIcon agentId={selectedAgentFilter} size={12} />
        ) : undefined
      }
      headerRight={headerRight}
      {...chrome}
    >
      {jumpError && !pendingApproval && <button type="button" role="alert" className="absolute inset-x-2 bottom-2 p-2 z-20 text-[11px] rounded-lg toprail-glass"
        onClick={() => setJumpError(false)}>{t('tasks.focusFailed')} ×</button>}
      {pendingApproval ? (
        <div className="flex flex-col justify-between h-full gap-1.5 text-start">
          <div className="flex items-start gap-2 min-w-0">
            <AgentBadge agentId={pendingApproval.agent_id} size={22} />
            <div className="min-w-0 flex-1">
              <div className="flex items-center gap-1.5 min-w-0">
                <span
                  className={`text-[12.5px] font-bold truncate ${
                    highRiskApproval ? 'text-rose-300' : 'text-amber-300'
                  }`}
                >
                  {fleet.pending_approvals.length > 1
                    ? t('approval.queued_suffix', {
                        tool: pendingApproval.tool_name,
                        count: fleet.pending_approvals.length - 1,
                      })
                    : pendingApproval.tool_name}
                </span>
                {highRiskApproval && (
                  <span className="px-1.5 py-[1px] rounded-full bg-rose-500/25 border border-rose-400/40 text-[9.5px] font-bold text-rose-200 shrink-0">
                    {t('approval.high_risk_badge')}
                  </span>
                )}
              </div>
              <p className="text-[11px] font-mono text-white/75 line-clamp-2 break-all leading-tight mt-0.5">
                {pendingApproval.summary ?? t('approval.awaiting_detail')}
              </p>
            </div>
          </div>

          <div className="flex flex-col gap-1 mt-auto">
            <div className="grid grid-cols-2 gap-1.5">
              <button
                type="button"
                onClick={() => void resolveApproval(pendingApproval.request_id, { decision: 'allow' })}
                aria-label={t('approval.allow_aria', { tool: pendingApproval.tool_name })}
                className="flex items-center justify-center gap-1 py-1 rounded-full bg-emerald-400 hover:bg-emerald-300 text-slate-950 text-[11.5px] font-bold transition-colors"
              >
                <span>{t('approval.allow')}</span>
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
                className="flex items-center justify-center gap-1 py-1 rounded-full bg-rose-400 hover:bg-rose-300 text-slate-950 text-[11.5px] font-bold transition-colors"
              >
                <span>{t('approval.deny')}</span>
              </button>
            </div>

            {pendingApproval.supports_always_allow && !highRiskApproval && (
              <button
                type="button"
                onClick={() =>
                  void resolveApproval(pendingApproval.request_id, {
                    decision: 'always_allow',
                  })
                }
                aria-label={t('approval.always_allow_aria', { tool: pendingApproval.tool_name })}
                className="flex items-center justify-center gap-1 py-1 rounded-full bg-amber-400/90 hover:bg-amber-300 text-slate-950 text-[11px] font-bold transition-colors"
              >
                <span>{t('approval.always_allow')}</span>
              </button>
            )}
          </div>
        </div>
      ) : (
        <div className="flex flex-col justify-between h-full gap-1 min-h-0">
          <div className="flex-1 min-h-0 flex flex-col justify-between overflow-hidden">
            {filteredSessions.length >= 2 ? (
              <div className="flex flex-col gap-0.5 flex-1 min-h-0">
                {filteredSessions.slice(0, 3).map((session) => {
                  const isHovered = canFocus(session) && hoveredId === sessionKey(session);
                  const isPinned = pinnedSessionId === session.id && (!pinnedAgentId || pinnedAgentId === session.agent_id);
                  const stateColor = getSessionStateColor(session.state);
                  const rowRight = compactRowStatus(session, isHovered);
                  const tooltip = sessionTooltip(session);
                  return (
                    <div
                      key={sessionKey(session)}
                      onMouseEnter={() => setHoveredId(sessionKey(session))}
                      onMouseLeave={() => setHoveredId(null)}
                      className="group flex items-center gap-0.5 rounded-lg hover:bg-white/10 transition-colors w-full min-w-0"
                    >
                      <button
                        type="button"
                        title={tooltip}
                        disabled={!canFocus(session)}
                        onClick={() => void jump(session)}
                        className="flex items-center gap-1 px-0.5 py-[3px] text-start flex-1 min-w-0"
                      >
                        <span
                          className="w-1.5 h-1.5 rounded-full shrink-0"
                          style={{ backgroundColor: stateColor }}
                        />
                        <AgentBrandIcon agentId={session.agent_id} size={11} />
                        <span className="text-[11.5px] font-semibold text-white/92 truncate flex-1 min-w-[40px]">
                          {session.project_name ?? session.id.slice(0, 8)}
                        </span>
                        <span
                          className="text-[10.5px] font-semibold tabular-nums whitespace-nowrap shrink-0"
                          style={{ color: isHovered ? 'var(--toprail-hover-ink)' : stateColor }}
                        >
                          {rowRight}
                        </span>
                      </button>
                      <button
                        type="button"
                        data-no-drag="true"
                        onClick={(e) => {
                          e.stopPropagation();
                          setPinnedSessionId(isPinned ? null : session.id, session.agent_id);
                        }}
                        title={isPinned ? t('agent_status.unpin_pill') : t('agent_status.pin_pill')}
                        aria-label={
                          isPinned ? t('agent_status.unpin_pill') : t('agent_status.pin_pill')
                        }
                        className={`p-0.5 rounded transition-opacity shrink-0 ${
                          isPinned
                            ? 'text-sky-300 opacity-100'
                            : 'text-white/40 hover:text-white/90 opacity-0 group-hover:opacity-100'
                        }`}
                      >
                        <Pin className={`w-2.5 h-2.5 ${isPinned ? 'fill-current' : ''}`} />
                      </button>
                    </div>
                  );
                })}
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
                    title={sessionTooltip(session)}
                    disabled={!canFocus(session)}
                    onClick={() => void jump(session)}
                    onMouseEnter={() => setHoveredId(sessionKey(session))}
                    onMouseLeave={() => setHoveredId(null)}
                    className="flex flex-col justify-between h-full w-full text-start rounded-xl p-1 -m-1 hover:bg-white/[0.06] transition-colors gap-1"
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      <div className="relative shrink-0">
                        <StatusOrb state={session.state} />
                        <AgentBadge
                          agentId={session.agent_id}
                          size={14}
                          className="absolute -bottom-0.5 -end-0.5"
                        />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1 min-w-0">
                          <span className="text-[14px] font-bold text-white truncate">
                            {stateTitle(session)}
                          </span>
                          {session.subagents.length > 0 && (
                            <span className="text-[10px] font-semibold px-1 py-0.5 rounded-full bg-white/12 text-white/80 shrink-0 tabular-nums">
                              +{session.subagents.length}
                            </span>
                          )}
                        </div>
                        <p className="text-[11px] text-white/65 truncate tabular-nums">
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
                      className="flex items-center gap-1 text-[11px] font-semibold truncate"
                      style={{
                        color: canFocus(session) && hoveredId === sessionKey(session) ? 'var(--toprail-hover-ink)' : stateColor,
                      }}
                    >
                      <span className="truncate">
                        {canFocus(session) && hoveredId === sessionKey(session)
                          ? t('agent_status.click_to_focus')
                          : (session.project_name ?? t(`state_hints.${session.state.kind}`))}
                      </span>
                      {canFocus(session) && hoveredId === sessionKey(session) && <ArrowUpRight className="w-3 h-3 shrink-0" />}
                    </div>
                  </button>
                );
              })()
            ) : (
              <div className="flex flex-col items-center justify-center flex-1 text-center gap-1 px-2">
                <StatusOrb state={{ kind: 'idle' }} compact />
                <p className="text-[11.5px] font-medium text-white/60">
                  {selectedAgentFilter
                    ? t('agent_status.no_agent_sessions', {
                        agent: agentLabel(selectedAgentFilter),
                      })
                    : t('agent_status.no_active_sessions')}
                </p>
              </div>
            )}
          </div>

          {/* Smart-prioritized All + useful agent filter dock (scrollable without shrinking if > 5) */}
          <div
            data-agent-status-dock="true"
            className={`flex items-center gap-1 shrink-0 pt-0.5 ${
              isScrollableDock ? 'overflow-x-auto toprail-scroll' : ''
            }`}
          >
            <button
              type="button"
              data-no-drag="true"
              onClick={() => setSelectedAgentFilter(null)}
              aria-label={t('agent_status.filter_all_aria')}
              title={t('agents.all_agents')}
              className={`h-[20px] rounded-full flex items-center justify-center transition-all border ${
                isScrollableDock ? 'w-[22px] shrink-0' : 'flex-1 min-w-0'
              } ${
                selectedAgentFilter === null
                  ? 'bg-white/22 border-white/40 text-white'
                  : 'bg-white/[0.06] border-transparent text-white/60 hover:bg-white/12'
              }`}
            >
              <LayoutGrid className="w-2.5 h-2.5" />
            </button>

            {dockAgents.map((agentId) => {
              const selected = selectedAgentFilter === agentId;
              const hasLive = fleet.sessions.some((s) => s.agent_id === agentId);
              const accent = getAgentAccentColor(agentId);
              return (
                <button
                  key={agentId}
                  type="button"
                  data-no-drag="true"
                  onClick={() => setSelectedAgentFilter(agentId)}
                  aria-label={t('agent_status.filter_agent_aria', { agent: agentLabel(agentId) })}
                  title={agentLabel(agentId)}
                  className={`relative h-[20px] rounded-full flex items-center justify-center transition-all border ${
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
                  <AgentBrandIcon agentId={agentId} size={11} dimmed={!selected && !hasLive} />
                  {hasLive && (
                    <span
                      className="absolute top-0.5 end-0.5 w-1 h-1 rounded-full"
                      style={{ backgroundColor: selected ? 'var(--toprail-dot-selected)' : accent }}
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
