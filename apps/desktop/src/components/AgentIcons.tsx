import { useId } from 'react';
import { useTranslation } from 'react-i18next';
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
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          className={`shrink-0 ${opacityClass} ${className}`}
        >
          {/* Coral starburst emblem */}
          <path
            d="M12 2.2v6.1M12 15.7v6.1M2.2 12h6.1M15.7 12h6.1M5.1 5.1l4.3 4.3M14.6 14.6l4.3 4.3M18.9 5.1l-4.3 4.3M9.4 14.6l-4.3 4.3"
            stroke="#d97757"
            strokeWidth="2.3"
            strokeLinecap="round"
          />
          <circle cx="12" cy="12" r="2.2" fill="#f09a7d" />
        </svg>
      );

    case 'codex':
      return (
        <svg
          width={size}
          height={size}
          viewBox="0 0 24 24"
          fill="none"
          aria-hidden="true"
          className={`shrink-0 ${opacityClass} ${className}`}
        >
          {/* Silver interlocking hexagonal knot */}
          <path
            d="M12 3.2L19.2 7.3v9.4L12 20.8 4.8 16.7V7.3L12 3.2z"
            stroke="#c7d2fe"
            strokeWidth="1.8"
            strokeLinejoin="round"
          />
          <path
            d="M12 3.2l3.8 6.6H8.2L12 20.8M4.8 7.3l7.2 4.7 7.2-4.7M4.8 16.7l7.2-4.7 7.2 4.7"
            stroke="#e0e7ff"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
            opacity="0.9"
          />
        </svg>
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
          {/* Emerald geometric open-frame badge */}
          <rect
            x="3.2"
            y="3.2"
            width="17.6"
            height="17.6"
            rx="4.5"
            stroke="#34d399"
            strokeWidth="2"
          />
          <path
            d="M8.5 8.8L12.2 12l-3.7 3.2M13.2 15.2h3.4"
            stroke="#6ee7b7"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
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
            <linearGradient id={`gem-${uid}`} x1="3" y1="3" x2="21" y2="21" gradientUnits="userSpaceOnUse">
              <stop offset="0%" stopColor="#93c5fd" />
              <stop offset="55%" stopColor="#60a5fa" />
              <stop offset="100%" stopColor="#3b82f6" />
            </linearGradient>
          </defs>
          {/* Four-point sparkling diamond star */}
          <path
            d="M12 2.2C13.1 7.6 16.4 10.9 21.8 12 16.4 13.1 13.1 16.4 12 21.8 10.9 16.4 7.6 13.1 2.2 12 7.6 10.9 10.9 7.6 12 2.2Z"
            fill={`url(#gem-${uid})`}
          />
        </svg>
      );

    case 'antigravity':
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
            <linearGradient id={`agy-${uid}`} x1="4" y1="20" x2="20" y2="4" gradientUnits="userSpaceOnUse">
              <stop offset="0%" stopColor="#4285f4" />
              <stop offset="35%" stopColor="#ea4335" />
              <stop offset="68%" stopColor="#fbbc05" />
              <stop offset="100%" stopColor="#34a853" />
            </linearGradient>
          </defs>
          {/* Four-color floating arch A */}
          <path
            d="M4.8 19.6C7.6 10.8 9.9 4.4 12 4.4c2.1 0 4.4 6.4 7.2 15.2"
            stroke={`url(#agy-${uid})`}
            strokeWidth="3.1"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M8.5 14.8c2.2-1.1 4.8-1.1 7 0"
            stroke={`url(#agy-${uid})`}
            strokeWidth="2.3"
            strokeLinecap="round"
          />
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
      className={`inline-flex items-center justify-center rounded-full bg-black/60 ring-1 ring-white/15 shrink-0 ${className}`}
      style={{ width: size, height: size }}
    >
      <AgentBrandIcon agentId={agentId} size={Math.round(size * 0.72)} />
    </span>
  );
}
