// Reveal information as space becomes available, not on a timer. A reversal
// halfway through a stretch should retrace the same frames in reverse.
export const REST_WIDTH = 78;
export const READABLE_WIDTH = 292;
// Keep the click targets and percentages at their original width. Only the
// centre grows for translated copy. Also used by HudEnvelope's drag clamp.
export const MAX_READABLE_WIDTH = 376;
export const sideInset = (numbers: boolean) => 8 + (numbers ? 71 : 28);

export function capsuleWidth(line: number, numbers: boolean, available: number) {
  return Math.min(
    MAX_READABLE_WIDTH, available,
    Math.max(READABLE_WIDTH, Math.ceil(line) + 2 * sideInset(numbers) + 4),
  );
}

function ramp(width: number, start: number, end: number) {
  const t = Math.max(0, Math.min(1, (width - start) / (end - start)));
  return t * t * (3 - 2 * t);
}

export const labelOpacity = (width: number) => ramp(width, 192, 268);
export const percentOpacity = (width: number) => ramp(width, 260, READABLE_WIDTH);
export const periodOpacity = (width: number) => ramp(width, 159, 248);
export const glyphScale = (width: number) => (26 + 2 * ramp(width, REST_WIDTH, 246)) / 28;

// Near-critical damping keeps the native blur mask and click region within
// the screen envelope even when a wide widget strip opens from a tiny pill.
export function islandTransition(phase: 'panel' | 'pill' | 'rest', reducedMotion: boolean) {
  if (reducedMotion) return { duration: 0 };
  // On a fast spring return the first 32px can disappear in a single frame.
  // Ease in on the last tuck so both fade-outs have time to read.
  if (phase === 'rest') {
    return { type: 'tween' as const, duration: 0.32, ease: [0.44, 0, 0.23, 1] as const };
  }
  const expanded = phase === 'panel';
  return {
    type: 'spring' as const,
    stiffness: expanded ? 400 : 500,
    damping: expanded ? 38 : 42.5,
    mass: 0.9,
    restDelta: 0.35,
    restSpeed: 8,
  };
}
