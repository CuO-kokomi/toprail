import { useMemo } from 'react';
import { ChevronDown } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { sumTokenTotals } from '@/lib/agentPriority';
import { formatCompactNumber } from '@/lib/format';
import { hitRatio, type Spend } from '@/lib/usage';

export function useUsageFormat() {
  const { i18n } = useTranslation();
  const locale = i18n.language;
  return useMemo(() => {
    const price = (digits: number, compact = false) => new Intl.NumberFormat(locale, {
      style: 'currency', currency: 'USD', currencyDisplay: 'narrowSymbol',
      notation: compact ? 'compact' : 'standard',
      minimumFractionDigits: compact ? 0 : 2, maximumFractionDigits: digits,
    });
    const usd = price(2), tiny = price(4), large = price(1, true);
    const percent = new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: 1 });
    const speed = new Intl.NumberFormat(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
    return {
      amount: (value?: number) => {
        if (value == null || !Number.isFinite(value)) return '—';
        if (value > 0 && value < .0001) return '<' + tiny.format(.0001);
        return (value > 0 && value < .01 ? tiny : value >= 10000 ? large : usd).format(value);
      },
      count: (n: number) => n.toLocaleString(locale),
      ratio: (r: number | null) => r == null ? '—' : percent.format(r),
      compact: (n?: number) => n == null ? '—' : formatCompactNumber(n, locale),
      rate: (v?: number) => v == null ? '—' : v < .05 ? '<' + speed.format(.1) : speed.format(v),
    };
  }, [locale]);
}

const parts = [
  ['input_tokens', 'usage.input'],
  ['output_tokens', 'speed.output'],
  ['cache_read_tokens', 'cost_view.col_cache_read'],
  ['cache_write_tokens', 'usage.write'],
  ['reasoning_tokens', 'usage.reasoning'],
] as const;

export function TokenMix({ spend, burn }: { spend: Spend; burn?: number }) {
  const { t } = useTranslation();
  const { amount, count, ratio, compact } = useUsageFormat();
  const total = sumTokenTotals(spend.tokens);
  return (
    <div className="tr-token-mix">
      <div className="tr-token-bar" aria-hidden>
        {parts.map(([key], i) => <i key={key} data-part={i} style={{ flexGrow: spend.tokens[key] }} />)}
      </div>
      <dl>
        {parts.map(([key, text], i) => (
          <div key={key} title={count(spend.tokens[key])}>
            <dt><i data-part={i} />{t(text)}</dt>
            <dd>{compact(spend.tokens[key])}</dd>
          </div>
        ))}
      </dl>
      <footer>
        <span>{count(total)} tok</span>
        <span>{t('cost_view.col_sessions')} · {count(spend.session_count)}</span>
        <span>{t('usage.cache')} · {ratio(hitRatio(spend.tokens))}</span>
        {burn != null && <span>{t('usage_cost.burn_rate', { rate: amount(burn) })}</span>}
      </footer>
      {spend.unpriced && <small>{t('usage.partial')}</small>}
    </div>
  );
}

/** The same cost context follows a model into the timing view. */
export function SpendDetails({ spend }: { spend: Spend }) {
  const { t } = useTranslation();
  const { amount, compact } = useUsageFormat();
  return (
    <details className="tr-model-spend">
      <summary>
        <span>{t('usage.spend')} <b>{amount(spend.unpriced && !spend.cost_usd ? undefined : spend.cost_usd)}{spend.unpriced && '*'}</b></span>
        <span>{t('cost_view.col_tokens')} <b>{compact(sumTokenTotals(spend.tokens))}</b></span>
        <span>{t('cost_view.col_sessions')} <b>{spend.session_count}</b></span>
        <ChevronDown size={14} aria-hidden />
      </summary>
      <TokenMix spend={spend} />
    </details>
  );
}
