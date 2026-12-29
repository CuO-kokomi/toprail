import { useTranslation } from 'react-i18next';
import { formatModelPoolShortLabel, quotaPeriod } from '@/lib/capsule';
import { formatQuotaResetParts } from '@/lib/format';
import type { QuotaWindow } from '@/types/protocol';

export function useQuotaLabels(nowMs: number) {
  const { t } = useTranslation();
  const formatWindowLabel = (w: QuotaWindow): string => {
    const period = quotaPeriod(w);
    if (period === '5h') return t('usage_cost.window_hours', { hours: 5 });
    if (period === '7d') return t('usage_cost.window_days', { days: 7 });
    switch (w.kind.kind) {
      case 'rolling_hours':
        return t('usage_cost.window_hours', { hours: w.kind.hours });
      case 'rolling_days':
        return t('usage_cost.window_days', { days: w.kind.days });
      case 'daily':
        return t('usage_cost.window_daily');
      case 'monthly':
        return t('usage_cost.window_monthly');
      case 'model_pool': {
        const key = w.kind.pool_key.toLowerCase();
        if (key === 'extra_credits') return t('usage_cost.window_extra');
        if (key === 'bonus_credits') return t('usage_cost.window_bonus');
        if (key === 'free_trial') return t('usage_cost.window_trial');
        if (key === 'on_demand') return t('usage_cost.window_on_demand');
        return formatModelPoolShortLabel(w.kind.pool_key);
      }
      case 'custom':
      default:
        return t('usage_cost.window_custom');
    }
  };

  const formatReset = (resetsAt: string | null): string => {
    const parts = formatQuotaResetParts(resetsAt, nowMs);
    switch (parts.kind) {
      case 'none':
        return '—';
      case 'soon':
        return t('usage_cost.reset_soon');
      case 'minutes':
        return t('usage_cost.reset_in_minutes', { minutes: parts.minutes });
      case 'hours':
        return t('usage_cost.reset_in_hours', { hours: parts.hours });
      case 'hours_minutes':
        return t('usage_cost.reset_in_hours_minutes', {
          hours: parts.hours,
          minutes: parts.minutes,
        });
      case 'days':
        return t('usage_cost.reset_in_days', { days: parts.days });
      case 'days_hours':
        return t('usage_cost.reset_in_days_hours', {
          days: parts.days,
          hours: parts.hours,
        });
    }
  };

  return { formatWindowLabel, formatReset };
}
