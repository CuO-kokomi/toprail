import { showPeriod } from '@/lib/activity';
import { useLayoutEffect, useRef } from 'react';
import { motion, useIsPresent, useTransform, type MotionStyle, type MotionValue } from 'motion/react';
import { getAgentShortName } from '@/components/AgentIcons';
import { useTranslation } from 'react-i18next';
import {
  getSemanticKindColor,
  LeftEarAgentQuotaBadge,
  RightEarStatusIndicator,
  StatusOrb,
} from '@/components/StatusVisuals';
import {
  glyphScale, labelOpacity, percentOpacity, periodOpacity, READABLE_WIDTH, sideInset,
} from '@/lib/islandMotion';
import type { BottleneckQuota, RightEarSemanticKind } from '@/lib/capsule';
import type { AgentId, RightEarIconStyle } from '@/types/protocol';
import './capsule.css';

interface CapsuleRowProps {
  width: MotionValue<number>;
  readableWidth: number;
  lineWidth: number;
  onMeasure: (width: number) => void;
  agentId: AgentId | null;
  kind: RightEarSemanticKind;
  iconStyle: RightEarIconStyle;
  primary: BottleneckQuota | null;
  secondary: BottleneckQuota | null;
  showPercent: boolean;
  mode: 'rest' | 'notch' | 'compact-stretch' | 'standard' | 'review';
  detail?: string;
  flush?: boolean;
  customText?: string;
  onCycle?: (direction: number) => void;
  onCenter: () => void;
  onQuota: (windowId: string) => void;
}

/** The same two glyphs stay at the edges throughout the horizontal spring.
 * The OS notch and resting capsule reserve the entire middle; only the
 * readable states expose secondary actions for the individual windows. */
export function CapsuleRow({
  width, readableWidth, lineWidth, onMeasure, agentId, kind, iconStyle, primary, secondary,
  showPercent, mode, detail, flush = false, customText, onCycle, onCenter, onQuota,
}: CapsuleRowProps) {
  const { t } = useTranslation();
  const name = agentId ? t(`agents.${agentId}`, { defaultValue: agentId }) : t('app.name');
  const status = customText ?? (kind === 'waiting_approval' ? t('hud.review') : t(`states.${kind}`));
  const present = useIsPresent();
  const readable = mode !== 'rest' && mode !== 'notch';
  const leavingCompact = !present && !readable;
  const line = useRef<HTMLSpanElement>(null);
  const showNumbers = showPercent;
  const extra = readableWidth - READABLE_WIDTH;
  const lineAlpha = useTransform(width, w => labelOpacity(w - extra));
  const numberAlpha = useTransform(width, w => percentOpacity(w - extra));
  const periodAlpha = useTransform(width, periodOpacity);
  const scale = useTransform(width, glyphScale);
  const gesture = useRef({ last: 0, total: 0, changed: false });
  const notch = mode === 'notch';
  // Measure the intrinsic, unscaled line (including the dot and gaps), never
  // the animated shell. Font and locale changes therefore do not feed back
  // into layout. Scale only as a last resort for exceptionally wide text.
  useLayoutEffect(() => {
    const target = line.current;
    if (!target) return;
    const measure = () => onMeasure(target.offsetWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(target);
    return () => observer.disconnect();
  }, [notch, onMeasure]);
  const trackWidth = readableWidth - sideInset(showNumbers) * 2;
  const textScale = Math.min(1, (trackWidth - 1) / Math.max(1, lineWidth));
  const size = notch ? 26 : 28;
  const describe = (quota: BottleneckQuota) =>
    t('hud.quota_ring_tooltip', {
      agent: name,
      remaining: Math.round(quota.remainingPercent),
      window: quota.windowLabel,
    });
  const leftTitle = primary ? describe(primary) : name;
  const rightTitle = secondary ? `${status} · ${describe(secondary)}` : status;
  const label = `${name} · ${status}`;
  const side = (quota: BottleneckQuota | null, title: string, glyph: React.ReactNode) => {
    const canInspect = readable && quota;
    const period = showPeriod(flush, notch, quota?.period);
    return (
      <button
        type="button"
        className="tr-capsule-side"
        style={showNumbers && !notch ? { width: `clamp(28px, 50cqi - ${trackWidth / 2}px, 71px)` } : undefined}
        data-window={canInspect ? quota.windowId : undefined}
        title={title}
        tabIndex={canInspect ? 0 : -1}
        aria-label={canInspect ? `${title} · ${t('overlay.tabs.cost')}` : label}
        onClick={canInspect ? () => onQuota(quota.windowId) : onCenter}
      >
        <motion.span className="tr-capsule-glyph" data-period={period}
          style={{ scale: notch ? 1 : scale, '--tr-period': period ? periodAlpha : 0 } as MotionStyle}>
          {glyph}
          {period && <span className="tr-period" aria-hidden="true">{period}</span>}
        </motion.span>
        {!notch && showNumbers && quota && (
          <motion.span className="tr-remaining" aria-hidden={!readable} style={{ opacity: leavingCompact ? 0 : numberAlpha }}>
            {Math.round(quota.remainingPercent)}%
          </motion.span>
        )}
      </button>
    );
  };

  return (
    <div className="tr-capsule" inert={!present} data-mode={mode} data-numbers={showNumbers}
      onWheel={onCycle ? ev => {
        if (ev.ctrlKey || ev.metaKey || ev.altKey || ev.shiftKey || !present) return;
        const delta = Math.abs(ev.deltaX) > Math.abs(ev.deltaY) ? ev.deltaX : ev.deltaY;
        const g = gesture.current;
        // Inertial scrolling on trackpads must not skip several tasks.
        if (ev.timeStamp - g.last > 180) { g.total = 0; g.changed = false; }
        g.last = ev.timeStamp;
        g.total += delta * (ev.deltaMode === 0 ? 1 : 24);
        if (!g.changed && Math.abs(g.total) >= 22) {
          g.changed = true;
          onCycle(Math.sign(g.total));
        }
      } : undefined}>
      {side(primary, leftTitle, agentId ? (
        <LeftEarAgentQuotaBadge agentId={agentId} quota={primary} tooltip={leftTitle} size={size} />
      ) : (
        <StatusOrb state={{ kind: kind === 'completed' ? 'completed' : 'idle' }} compact completionCheck={kind === 'completed'} />
      ))}
      <button
        type="button"
        className="tr-capsule-center"
        data-pill-center-mode={mode}
        title={onCycle ? label + ' · ' + t('tasks.wheel') : detail ? name + ' · ' + detail : label}
        aria-label={`${label} · ${mode === 'review' ? t('common.close') : t('hud.expand_hint')}`}
        onClick={onCenter}
      >
        {!notch && (
          <motion.span ref={line} className="tr-capsule-line" aria-hidden={!readable}
            style={{ opacity: leavingCompact ? 0 : lineAlpha, scale: textScale }}>
            <i aria-hidden="true" style={{ backgroundColor: getSemanticKindColor(kind) }} />
            <strong>{showNumbers && agentId ? getAgentShortName(agentId) : name}</strong>
            <span key={kind}>{status}</span>
          </motion.span>
        )}
      </button>
      {side(secondary, rightTitle, (
        <RightEarStatusIndicator
          kind={kind} style={iconStyle} quota={secondary} tooltip={rightTitle} size={size}
        />
      ))}
    </div>
  );
}
