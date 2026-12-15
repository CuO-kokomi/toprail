/**
 * Locale-aware formatting helpers powered strictly by the standard `Intl` API.
 * Zero hardcoded English date/currency strings.
 */

export function formatCurrencyUsd(amount: number, locale: string): string {
  try {
    return new Intl.NumberFormat(locale, {
      style: 'currency',
      currency: 'USD',
      minimumFractionDigits: amount < 10 ? 2 : 2,
      maximumFractionDigits: amount > 0 && amount < 0.01 ? 4 : 2,
    }).format(amount);
  } catch {
    return `$${amount.toFixed(2)}`;
  }
}

/**
 * Compact USD formatter for narrow ~46px HUD card tiles.
 * Always uses the narrow `$` symbol (never 3-char `US$`) and guarantees <= 5 chars
 * so cost tiles never truncate with `...` or overflow:
 * `$0.00`, `$1.25`, `$9.99`, `$12.4`, `$128`, `$1.9k`, `$12k`, `$1.2M`.
 */
export function formatUsdCompact(usd: number): string {
  const safe = Number.isFinite(usd) ? Math.max(0, usd) : 0;
  if (safe === 0) return '$0.00';
  if (safe >= 10_000_000) return `$${Math.round(safe / 1_000_000)}M`;
  if (safe >= 999_500) return `$${(safe / 1_000_000).toFixed(1)}M`;
  if (safe >= 9_950) return `$${Math.round(safe / 1000)}k`;
  if (safe >= 999.5) return `$${(safe / 1000).toFixed(1)}k`;
  if (safe >= 99.95) return `$${Math.round(safe)}`;
  if (safe >= 9.995) return `$${safe.toFixed(1)}`;
  return `$${safe.toFixed(2)}`;
}

export function formatCompactNumber(value: number, locale: string): string {
  try {
    return new Intl.NumberFormat(locale, {
      notation: 'compact',
      maximumFractionDigits: value >= 1_000_000 ? 1 : 0,
    }).format(value);
  } catch {
    return String(value);
  }
}

export function formatPercent(value: number, locale: string, fractionDigits = 0): string {
  const clamped = Math.max(0, Math.min(100, value));
  try {
    return new Intl.NumberFormat(locale, {
      style: 'percent',
      maximumFractionDigits: fractionDigits,
    }).format(clamped / 100);
  } catch {
    return `${Math.round(clamped)}%`;
  }
}

export function formatRelativeTime(isoDate: string, locale: string, nowMs = Date.now()): string {
  const targetMs = Date.parse(isoDate);
  if (Number.isNaN(targetMs)) {
    return '';
  }
  const diffSecs = Math.round((targetMs - nowMs) / 1000);
  const absSecs = Math.abs(diffSecs);

  try {
    const rtf = new Intl.RelativeTimeFormat(locale, { numeric: 'auto', style: 'narrow' });
    if (absSecs < 60) {
      return rtf.format(diffSecs, 'second');
    }
    const diffMins = Math.round(diffSecs / 60);
    if (Math.abs(diffMins) < 60) {
      return rtf.format(diffMins, 'minute');
    }
    const diffHours = Math.round(diffMins / 60);
    if (Math.abs(diffHours) < 24) {
      return rtf.format(diffHours, 'hour');
    }
    const diffDays = Math.round(diffHours / 24);
    if (Math.abs(diffDays) < 30) {
      return rtf.format(diffDays, 'day');
    }
    const diffMonths = Math.round(diffDays / 30);
    return rtf.format(diffMonths, 'month');
  } catch {
    const mins = Math.max(1, Math.round(absSecs / 60));
    return `${mins}m`;
  }
}

export type QuotaResetParts =
  | { kind: 'none' }
  | { kind: 'soon' }
  | { kind: 'minutes'; minutes: number }
  | { kind: 'hours'; hours: number }
  | { kind: 'hours_minutes'; hours: number; minutes: number }
  | { kind: 'days'; days: number }
  | { kind: 'days_hours'; days: number; hours: number };

/**
 * Decomposes a future quota reset ISO timestamp into compound countdown parts:
 * - `< 30s` (or invalid): `soon`
 * - `< 1h`: minutes only
 * - `1h .. < 24h`: hours + minutes (omitting minutes when 0)
 * - `>= 24h`: days + hours (omitting hours when 0)
 */
export function formatQuotaResetParts(
  resetsAt: string | null,
  nowMs = Date.now(),
): QuotaResetParts {
  if (!resetsAt) return { kind: 'none' };
  const targetMs = Date.parse(resetsAt);
  if (Number.isNaN(targetMs)) return { kind: 'soon' };
  const diffMs = targetMs - nowMs;
  if (diffMs <= 30_000) return { kind: 'soon' };

  const totalMinutes = Math.max(1, Math.round(diffMs / 60_000));
  if (totalMinutes < 60) {
    return { kind: 'minutes', minutes: totalMinutes };
  }

  if (totalMinutes < 24 * 60) {
    const hours = Math.floor(totalMinutes / 60);
    const minutes = totalMinutes % 60;
    return minutes === 0
      ? { kind: 'hours', hours }
      : { kind: 'hours_minutes', hours, minutes };
  }

  const totalHours = Math.round(totalMinutes / 60);
  const days = Math.floor(totalHours / 24);
  const hours = totalHours % 24;
  return hours === 0
    ? { kind: 'days', days }
    : { kind: 'days_hours', days, hours };
}

export function formatDateTime(isoDate: string, locale: string): string {
  const ms = Date.parse(isoDate);
  if (Number.isNaN(ms)) {
    return '';
  }
  try {
    return new Intl.DateTimeFormat(locale, {
      month: 'short',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
    }).format(new Date(ms));
  } catch {
    return isoDate;
  }
}

export function formatClockSecs(totalSecs: number): string {
  const safe = Math.max(0, Math.floor(totalSecs));
  const hours = Math.floor(safe / 3600);
  const mins = Math.floor((safe % 3600) / 60);
  const secs = safe % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  if (hours > 0) {
    return `${pad(hours)}:${pad(mins)}:${pad(secs)}`;
  }
  return `${pad(mins)}:${pad(secs)}`;
}

export function formatElapsedCompact(startedIso: string, nowMs = Date.now()): string {
  const startMs = Date.parse(startedIso);
  if (Number.isNaN(startMs)) {
    return '0s';
  }
  const secs = Math.max(0, Math.floor((nowMs - startMs) / 1000));
  if (secs < 60) {
    return `${secs}s`;
  }
  const mins = Math.floor(secs / 60);
  const remSecs = secs % 60;
  if (mins < 60) {
    return remSecs > 0 ? `${mins}m${String(remSecs).padStart(2, '0')}s` : `${mins}m`;
  }
  const hours = Math.floor(mins / 60);
  const remMins = mins % 60;
  return `${hours}h${String(remMins).padStart(2, '0')}m`;
}

export function formatBytes(bytes: number, locale: string): string {
  const safe = Math.max(0, bytes);
  const units: Array<{ unit: string; threshold: number }> = [
    { unit: 'terabyte', threshold: 1024 ** 4 },
    { unit: 'gigabyte', threshold: 1024 ** 3 },
    { unit: 'megabyte', threshold: 1024 ** 2 },
    { unit: 'kilobyte', threshold: 1024 },
  ];
  for (const { unit, threshold } of units) {
    if (safe >= threshold) {
      const value = safe / threshold;
      try {
        return new Intl.NumberFormat(locale, {
          style: 'unit',
          unit,
          unitDisplay: 'narrow',
          maximumFractionDigits: value >= 100 ? 0 : 1,
        }).format(value);
      } catch {
        return `${value.toFixed(1)}`;
      }
    }
  }
  try {
    return new Intl.NumberFormat(locale, {
      style: 'unit',
      unit: 'byte',
      unitDisplay: 'narrow',
      maximumFractionDigits: 0,
    }).format(safe);
  } catch {
    return `${Math.round(safe)}B`;
  }
}

/**
 * Compact HUD byte formatter matching the original notch density (`13.4G`, `32G`, `512M`, `34K`)
 * so 2x2 system tiles never clip with `...` in narrow cards.
 */
export function formatBytesCompact(bytes: number): string {
  const safe = Math.max(0, bytes);
  const fmt = (val: number, suffix: string) => {
    const rounded = val >= 100 || Math.abs(val - Math.round(val)) < 0.05 ? Math.round(val).toString() : val.toFixed(1);
    return `${rounded}${suffix}`;
  };
  if (safe >= 1024 ** 4) return fmt(safe / 1024 ** 4, 'T');
  if (safe >= 1024 ** 3) return fmt(safe / 1024 ** 3, 'G');
  if (safe >= 1024 ** 2) return fmt(safe / 1024 ** 2, 'M');
  if (safe >= 1024) return fmt(safe / 1024, 'K');
  return `${Math.round(safe)}B`;
}

/**
 * Compact network throughput formatter (`5K/s`, `148K/s`, `1.4M/s`) that stays crisp in 2x2 HUD tiles.
 */
export function formatBytesPerSecCompact(bytesPerSec: number): string {
  const safe = Math.max(0, bytesPerSec);
  const fmt = (val: number, suffix: string) => {
    const rounded = val >= 10 || Math.abs(val - Math.round(val)) < 0.05 ? Math.round(val).toString() : val.toFixed(1);
    return `${rounded}${suffix}/s`;
  };
  if (safe >= 1024 ** 3) return fmt(safe / 1024 ** 3, 'G');
  if (safe >= 1024 ** 2) return fmt(safe / 1024 ** 2, 'M');
  if (safe >= 1024) return fmt(safe / 1024, 'K');
  return `${Math.round(safe)}B/s`;
}

export function formatBytesPerSec(bytesPerSec: number, locale: string): string {
  const safe = Math.max(0, bytesPerSec);
  const unit =
    safe >= 1024 ** 3
      ? { name: 'gigabyte-per-second', div: 1024 ** 3 }
      : safe >= 1024 ** 2
        ? { name: 'megabyte-per-second', div: 1024 ** 2 }
        : safe >= 1024
          ? { name: 'kilobyte-per-second', div: 1024 }
          : { name: 'byte-per-second', div: 1 };
  const value = safe / unit.div;
  try {
    return new Intl.NumberFormat(locale, {
      style: 'unit',
      unit: unit.name,
      unitDisplay: 'narrow',
      maximumFractionDigits: value >= 10 ? 0 : 1,
    }).format(value);
  } catch {
    return `${value.toFixed(0)}/s`;
  }
}

const PROJECT_PASTELS = [
  '#67e8f9', // cyan
  '#6ee7b7', // emerald
  '#c4b5fd', // violet
  '#fda4af', // rose
  '#fcd34d', // amber
  '#93c5fd', // blue
  '#f9a8d4', // pink
  '#a7f3d0', // mint
];

export function projectPastelColor(projectName: string): string {
  let hash = 0;
  for (let i = 0; i < projectName.length; i += 1) {
    hash = (hash * 31 + projectName.charCodeAt(i)) | 0;
  }
  const idx = Math.abs(hash) % PROJECT_PASTELS.length;
  return PROJECT_PASTELS[idx] ?? PROJECT_PASTELS[0];
}
