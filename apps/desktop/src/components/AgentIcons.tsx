import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import agentAntigravityPng from '@/assets/agents/agent-antigravity.png';
import agentClaudePng from '@/assets/agents/agent-claude.png';
import agentCodexPng from '@/assets/agents/agent-codex.png';
import type { AgentId } from '@/types/protocol';

export const AGENT_ACCENT_HEX: Record<string, string> = {
  claude_code: '#d97757',
  codex: '#c7d2fe',
  opencode: '#34d399',
  gemini_cli: '#60a5fa',
  antigravity: '#818cf8',
  cursor: '#a78bfa',
  copilot_cli: '#38bdf8',
  cline: '#f472b6',
  roo_code: '#fb923c',
  aider: '#4ade80',
};

export function getAgentAccentColor(agentId: AgentId): string {
  return AGENT_ACCENT_HEX[agentId] ?? '#2dd4bf';
}

export const AGENT_SHORT_NAMES: Record<string, string> = {
  claude_code: 'Claude',
  codex: 'Codex',
  opencode: 'OpenCode',
  gemini_cli: 'Gemini',
  antigravity: 'AGY',
  cursor: 'Cursor',
  copilot_cli: 'Copilot',
  cline: 'Cline',
  roo_code: 'Roo',
  aider: 'Aider',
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
          className={`shrink-0 ${opacityClass} ${className}`}
        >
          {/* Official OpenCode (opencode.ai/brand) geometric two-tone block mark */}
          <rect x="8" y="10" width="8" height="8" fill="#5A5858" />
          <path
            fillRule="evenodd"
            clipRule="evenodd"
            d="M16 6H8v12h8V6Zm4 16H4V2h16v20Z"
            fill="#F1ECEC"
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
          width={size}
          height={size}
          draggable={false}
          style={{ width: size, height: size }}
          className={`shrink-0 object-contain select-none pointer-events-none ${opacityClass} ${className}`}
        />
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
      className={`inline-flex items-center justify-center rounded-full bg-black/60 ring-1 ring-white/15 shrink-0 ${className}`}
      style={{ width: size, height: size }}
    >
      <AgentBrandIcon agentId={agentId} size={Math.round(size * 0.72)} />
    </span>
  );
}
