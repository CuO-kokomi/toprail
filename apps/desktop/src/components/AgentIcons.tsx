import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import agentAntigravityPng from '@/assets/agents/agent-antigravity.png';
import agentClaudePng from '@/assets/agents/agent-claude.png';
import agentCodexPng from '@/assets/agents/agent-codex.png';
import agentWorkbuddyPng from '@/assets/agents/agent-workbuddy.png';
import type { AgentId } from '@/types/protocol';

export const AGENT_ACCENT_HEX: Record<string, string> = {
  claude_code: 'var(--agent-claude)',
  codex: 'var(--agent-codex)',
  opencode: 'var(--agent-opencode)',
  gemini_cli: 'var(--agent-gemini)',
  antigravity: 'var(--agent-antigravity)',
  workbuddy: 'var(--agent-workbuddy)',
  cursor: 'var(--agent-cursor)',
  kiro: 'var(--agent-kiro)',
};

export function getAgentAccentColor(agentId: AgentId): string {
  return AGENT_ACCENT_HEX[agentId] ?? 'var(--toprail-accent)';
}

export const AGENT_SHORT_NAMES: Record<string, string> = {
  claude_code: 'Claude',
  codex: 'Codex',
  opencode: 'OpenCode',
  gemini_cli: 'Gemini',
  antigravity: 'AGY',
  workbuddy: 'WBuddy',
  cursor: 'Cursor',
  kiro: 'Kiro',
};

export function getAgentShortName(agentId: AgentId): string {
  return AGENT_SHORT_NAMES[agentId] ?? agentId;
}

export function useAgentDisplayName(agentId: AgentId): string {
  const { t } = useTranslation();
  const key = `agents.${agentId}`;
  const translated = t(key);
  return translated === key ? agentId : translated;
}

interface AgentIconProps {
  agentId: AgentId;
  size?: number;
  dimmed?: boolean;
  className?: string;
}

export function AgentBrandIcon({
  agentId,
  size = 16,
  dimmed = false,
  className = '',
}: AgentIconProps) {
  const uid = useId();
  const opacityClass = dimmed ? 'opacity-45' : 'opacity-100';

  switch (agentId) {
    case 'claude_code':
      return (
        <img
          src={agentClaudePng}
          alt=""
          aria-hidden="true"
          data-agent-icon="claude_code"
          width={size}
          height={size}
          draggable={false}
          style={{ width: size, height: size }}
          className={`shrink-0 object-contain select-none pointer-events-none ${opacityClass} ${className}`}
        />
      );

    case 'codex':
      return (
        <img
          src={agentCodexPng}
          alt=""
          aria-hidden="true"
          data-agent-icon="codex"
          width={size}
          height={size}
          draggable={false}
          style={{ width: size, height: size }}
          className={`shrink-0 object-contain select-none pointer-events-none ${opacityClass} ${className}`}
        />
      );

    case 'opencode':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-agent-icon="opencode"
          className={`shrink-0 ${opacityClass} ${className}`}
        >
          {/* Official OpenCode (opencode.ai/brand) geometric two-tone block mark */}
          <rect x="8" y="10" width="8" height="8" fill="var(--agent-opencode-inner, #5A5858)" />
          <path
            fillRule="evenodd"
            clipRule="evenodd"
            d="M16 6H8v12h8V6Zm4 16H4V2h16v20Z"
            fill="var(--agent-opencode-outer, #F1ECEC)"
          />
        </svg>
      );

    case 'gemini_cli':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-agent-icon="gemini_cli"
          className={`shrink-0 ${opacityClass} ${className}`}
        >
          <defs>
            <linearGradient
              id={`gem-${uid}`}
              x1="2"
              y1="2"
              x2="22"
              y2="22"
              gradientUnits="userSpaceOnUse"
            >
              <stop offset="0%" stopColor="#4285F4" />
              <stop offset="45%" stopColor="#7C6BF5" />
              <stop offset="78%" stopColor="#C86AB2" />
              <stop offset="100%" stopColor="#E66B6F" />
            </linearGradient>
          </defs>
          {/* Official Google Gemini 4-point bezier spark mark */}
          <path
            d="M12 1C12 7.075 7.075 12 1 12c6.075 0 11 4.925 11 11 0-6.075 4.925-11 11-11-6.075 0-11-4.925-11-11Z"
            fill={`url(#gem-${uid})`}
          />
        </svg>
      );

    case 'antigravity':
      return (
        <img
          src={agentAntigravityPng}
          alt=""
          aria-hidden="true"
          data-agent-icon="antigravity"
          width={size}
          height={size}
          draggable={false}
          style={{ width: size, height: size }}
          className={`shrink-0 object-contain select-none pointer-events-none ${opacityClass} ${className}`}
        />
      );

    case 'workbuddy':
      return (
        <img
          src={agentWorkbuddyPng}
          alt=""
          aria-hidden="true"
          data-agent-icon="workbuddy"
          width={size}
          height={size}
          draggable={false}
          style={{ width: size, height: size }}
          className={`shrink-0 object-contain select-none pointer-events-none ${opacityClass} ${className}`}
        />
      );

    case 'cursor':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-agent-icon="cursor"
          className={`shrink-0 ${opacityClass} ${className}`}
        >
          <defs>
            <linearGradient
              id={`cur-top-${uid}`}
              x1="12"
              y1="2"
              x2="12"
              y2="12"
              gradientUnits="userSpaceOnUse"
            >
              <stop offset="0%" stopColor="var(--agent-cursor-top1, #FFFFFF)" />
              <stop offset="100%" stopColor="var(--agent-cursor-top2, #CBD5E1)" />
            </linearGradient>
            <linearGradient
              id={`cur-left-${uid}`}
              x1="3"
              y1="7"
              x2="12"
              y2="22"
              gradientUnits="userSpaceOnUse"
            >
              <stop offset="0%" stopColor="var(--agent-cursor-left1, #94A3B8)" />
              <stop offset="100%" stopColor="var(--agent-cursor-left2, #475569)" />
            </linearGradient>
            <linearGradient
              id={`cur-right-${uid}`}
              x1="21"
              y1="7"
              x2="12"
              y2="22"
              gradientUnits="userSpaceOnUse"
            >
              <stop offset="0%" stopColor="var(--agent-cursor-right1, #E2E8F0)" />
              <stop offset="100%" stopColor="var(--agent-cursor-right2, #64748B)" />
            </linearGradient>
          </defs>
          {/* Iconic Cursor 3D isometric cube with luminous pointer wedge */}
          <path d="M12 2L20.8 7V17L12 22L3.2 17V7L12 2Z" fill={`url(#cur-left-${uid})`} />
          <path d="M12 2L20.8 7L12 12L3.2 7L12 2Z" fill={`url(#cur-top-${uid})`} />
          <path d="M20.8 7V17L12 22V12L20.8 7Z" fill={`url(#cur-right-${uid})`} />
          <path
            d="M12 12L20.8 7L12 22L12 12Z"
            fill="var(--agent-cursor-wedge, #FFFFFF)"
            fillOpacity="0.9"
          />
          <path
            d="M12 12L3.2 7L12 22V12Z"
            fill="var(--agent-cursor-shade, #1E293B)"
            fillOpacity="0.45"
          />
        </svg>
      );

    case 'kiro':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          data-agent-icon="kiro"
          className={`shrink-0 ${opacityClass} ${className}`}
        >
          <defs>
            <linearGradient
              id={`kiro-body-${uid}`}
              x1="4"
              y1="2"
              x2="20"
              y2="22"
              gradientUnits="userSpaceOnUse"
            >
              <stop offset="0%" stopColor="var(--agent-kiro-stop1, #F5F3FF)" />
              <stop offset="55%" stopColor="var(--agent-kiro-stop2, #DDD6FE)" />
              <stop offset="100%" stopColor="var(--agent-kiro-stop3, #A855F7)" />
            </linearGradient>
          </defs>
          {/* Iconic Kiro playful ghost/spark mascot emblem */}
          <path
            d="M12 2.4C7.35 2.4 4.2 5.75 4.2 10.6V18.7C4.2 20.1 5.75 20.95 6.9 20.15L9.1 18.6C9.65 18.22 10.38 18.25 10.9 18.68L11.4 19.1C11.75 19.38 12.25 19.38 12.6 19.1L13.1 18.68C13.62 18.25 14.35 18.22 14.9 18.6L17.1 20.15C18.25 20.95 19.8 20.1 19.8 18.7V10.6C19.8 5.75 16.65 2.4 12 2.4Z"
            fill={`url(#kiro-body-${uid})`}
            stroke="var(--agent-kiro-stroke, transparent)"
            strokeWidth="0.9"
          />
          <ellipse cx="9.6" cy="10.4" rx="1.35" ry="2.2" fill="var(--agent-kiro-eye, #3B0764)" />
          <ellipse cx="14.4" cy="10.4" rx="1.35" ry="2.2" fill="var(--agent-kiro-eye, #3B0764)" />
          <circle cx="9.2" cy="9.5" r="0.45" fill="#FFFFFF" />
          <circle cx="14.0" cy="9.5" r="0.45" fill="#FFFFFF" />
        </svg>
      );

    default:
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          className={`shrink-0 ${opacityClass} ${className}`}
        >
          <circle cx="12" cy="12" r="8" stroke={getAgentAccentColor(agentId)} strokeWidth="2" />
          <circle cx="12" cy="12" r="3" fill={getAgentAccentColor(agentId)} />
        </svg>
      );
  }
}

export function AgentBadge({
  agentId,
  size = 18,
  className = '',
}: {
  agentId: AgentId;
  size?: number;
  className?: string;
}) {
  return (
    <span
      data-dark-surface="true"
      className={`inline-flex items-center justify-center rounded-full bg-black/60 ring-1 ring-white/15 shrink-0 ${className}`}
      style={{ width: size, height: size }}
    >
      <AgentBrandIcon agentId={agentId} size={Math.round(size * 0.72)} />
    </span>
  );
}
