/**
 * Exact mathematical SVG paths for the flush-top HUD island with subtle Apple MacBook Notch
 * outward concave top ears. Mirrors `MacOsWindowController::build_rounded_mask_bitmap` in
 * `crates/toprail-platform/src/macos.rs` pixel-for-pixel.
 */

function clampRadii(totalW: number, height: number, bottomR: number, earR: number) {
  const w = Math.max(2, totalW);
  const h = Math.max(2, height);
  const e = Math.max(0, Math.min(earR, w / 2 - 1, h / 2));
  const bodyW = Math.max(0, w - 2 * e);
  const r = Math.max(0, Math.min(bottomR, bodyW / 2, e > 0 ? h - e : h / 2));
  return { w, h, e, r };
}

function fmt(n: number): string {
  return Number(n.toFixed(2)).toString();
}

/**
 * Closed silhouette path for CSS `clip-path: path(...)`:
 * - Top edge: (0, 0) -> (W, 0)
 * - Top-right concave quarter-circle arc (center (W, e), radius e): (W, 0) -> (W - e, e)
 * - Right vertical side: (W - e, e) -> (W - e, H - r)
 * - Bottom-right convex arc (radius r): (W - e, H - r) -> (W - e - r, H)
 * - Bottom edge: (W - e - r, H) -> (e + r, H)
 * - Bottom-left convex arc (radius r): (e + r, H) -> (e, H - r)
 * - Left vertical side: (e, H - r) -> (e, e)
 * - Top-left concave quarter-circle arc (center (0, e), radius e): (e, e) -> (0, 0)
 */
export function buildFlushEarSilhouettePath(
  totalW: number,
  height: number,
  bottomR: number,
  earR: number,
): string {
  const { w, h, e, r } = clampRadii(totalW, height, bottomR, earR);

  if (e <= 0) {
    return [
      `M 0 0`,
      `L ${fmt(w)} 0`,
      `L ${fmt(w)} ${fmt(h - r)}`,
      r > 0 ? `A ${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(w - r)} ${fmt(h)}` : `L ${fmt(w)} ${fmt(h)}`,
      `L ${fmt(r)} ${fmt(h)}`,
      r > 0 ? `A ${fmt(r)} ${fmt(r)} 0 0 1 0 ${fmt(h - r)}` : `L 0 ${fmt(h)}`,
      `Z`,
    ].join(' ');
  }

  return [
    `M 0 0`,
    `L ${fmt(w)} 0`,
    `A ${fmt(e)} ${fmt(e)} 0 0 0 ${fmt(w - e)} ${fmt(e)}`,
    `L ${fmt(w - e)} ${fmt(h - r)}`,
    r > 0
      ? `A ${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(w - e - r)} ${fmt(h)}`
      : `L ${fmt(w - e)} ${fmt(h)}`,
    `L ${fmt(e + r)} ${fmt(h)}`,
    r > 0 ? `A ${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(e)} ${fmt(h - r)}` : `L ${fmt(e)} ${fmt(h)}`,
    `L ${fmt(e)} ${fmt(e)}`,
    `A ${fmt(e)} ${fmt(e)} 0 0 0 0 0`,
    `Z`,
  ].join(' ');
}

/**
 * Open-top border path following the exact concave ears + sides + rounded bottom,
 * leaving ZERO stroke across the flush top edge y = 0.
 */
export function buildFlushEarBorderPath(
  totalW: number,
  height: number,
  bottomR: number,
  earR: number,
): string {
  const { w, h, e, r } = clampRadii(totalW, height, bottomR, earR);

  if (e <= 0) {
    return [
      `M ${fmt(w)} 0`,
      `L ${fmt(w)} ${fmt(h - r)}`,
      r > 0 ? `A ${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(w - r)} ${fmt(h)}` : `L ${fmt(w)} ${fmt(h)}`,
      `L ${fmt(r)} ${fmt(h)}`,
      r > 0 ? `A ${fmt(r)} ${fmt(r)} 0 0 1 0 ${fmt(h - r)}` : `L 0 ${fmt(h)}`,
      `L 0 0`,
    ].join(' ');
  }

  return [
    `M ${fmt(w)} 0`,
    `A ${fmt(e)} ${fmt(e)} 0 0 0 ${fmt(w - e)} ${fmt(e)}`,
    `L ${fmt(w - e)} ${fmt(h - r)}`,
    r > 0
      ? `A ${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(w - e - r)} ${fmt(h)}`
      : `L ${fmt(w - e)} ${fmt(h)}`,
    `L ${fmt(e + r)} ${fmt(h)}`,
    r > 0 ? `A ${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(e)} ${fmt(h - r)}` : `L ${fmt(e)} ${fmt(h)}`,
    `L ${fmt(e)} ${fmt(e)}`,
    `A ${fmt(e)} ${fmt(e)} 0 0 0 0 0`,
  ].join(' ');
}
