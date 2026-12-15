import { useState } from 'react';
import {
  Check,
  Pin,
  Play,
  Search,
  ShieldCheck,
  Trash2,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function ClipboardWidget(chrome: WidgetChromeProps) {
  const { t } = useTranslation();
  const {
    settings,
    clipboard,
    setClipboardOptIn,
    setClipboardPaused,
    clearClipboard,
    toggleClipboardPin,
  } = useHudStore();

  const [query, setQuery] = useState('');
  const [copiedId, setCopiedId] = useState<string | null>(null);

  const enabled = settings.clipboard_opt_in && (clipboard?.enabled ?? settings.clipboard_opt_in);
  const paused = clipboard?.paused ?? false;
  const items = (clipboard?.items ?? []).filter((item) => {
    const q = query.trim().toLowerCase();
    return !q || item.text.toLowerCase().includes(q);
  });

  const handleCopy = async (id: string, text: string) => {
    await tauriBridge.copyText(text);
    setCopiedId(id);
    setTimeout(() => setCopiedId((prev) => (prev === id ? null : prev)), 1200);
  };

  return (
    <WidgetCard
      title={t('widgets.clipboard')}
      headerRight={
        enabled ? (
          <div className="flex items-center gap-1">
            <button
              type="button"
              data-no-drag="true"
              onClick={() => void setClipboardPaused(!paused)}
              aria-label={paused ? t('clipboard.resume') : t('clipboard.pause')}
              title={paused ? t('clipboard.resume') : t('clipboard.pause')}
              className={`p-0.5 rounded transition-colors ${
                paused ? 'text-amber-300' : 'text-white/55 hover:text-white'
              }`}
            >
              {paused ? (
                <Play className="w-3 h-3 fill-current" />
              ) : (
                <svg
                  viewBox="0 0 14 14"
                  className="w-3 h-3"
                  data-clipboard-pause-icon="true"
                  aria-hidden="true"
                >
                  <rect x="3" y="2.2" width="2.4" height="9.6" rx="1" fill="currentColor" />
                  <rect x="8.6" y="2.2" width="2.4" height="9.6" rx="1" fill="currentColor" />
                </svg>
              )}
            </button>
            <button
              type="button"
              data-no-drag="true"
              onClick={() => void clearClipboard()}
              aria-label={t('clipboard.clear_all')}
              title={t('clipboard.clear_all')}
              className="p-0.5 rounded text-white/55 hover:text-rose-400 transition-colors"
            >
              <Trash2 className="w-3 h-3" />
            </button>
          </div>
        ) : null
      }
      {...chrome}
    >
      {!enabled ? (
        <div className="flex flex-col items-center justify-between h-full text-center px-1 gap-1">
          <div className="flex flex-col items-center gap-1">
            <div className="w-7 h-7 rounded-full bg-emerald-400/18 text-emerald-300 flex items-center justify-center">
              <ShieldCheck className="w-3.5 h-3.5" />
            </div>
            <span className="text-[12px] font-bold text-white leading-tight">
              {t('clipboard.shield_title')}
            </span>
            <p className="text-[10.5px] text-white/58 leading-snug line-clamp-2">
              {t('clipboard.shield_desc')}
            </p>
          </div>
          <button
            type="button"
            data-no-drag="true"
            onClick={() => void setClipboardOptIn(true)}
            className="w-full py-1 px-2 rounded-full bg-emerald-400/90 hover:bg-emerald-300 text-slate-950 text-[11px] font-bold transition-colors whitespace-nowrap"
          >
            {t('clipboard.enable_cta')}
          </button>
        </div>
      ) : (
        <div className="flex flex-col gap-1 h-full min-h-0">
          <div className="flex items-center gap-1 shrink-0">
            <div className="relative flex-1 min-w-0">
              <Search className="w-2.5 h-2.5 text-white/40 absolute start-2 top-1/2 -translate-y-1/2 pointer-events-none" />
              <input
                type="text"
                data-no-drag="true"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={t('clipboard.search_placeholder')}
                className="w-full bg-white/[0.07] border border-white/10 focus:border-white/25 rounded-lg ps-6 pe-2 py-0.5 text-[11px] text-white placeholder:text-white/40 outline-none"
              />
            </div>
            {(clipboard?.skipped_secret_count ?? 0) > 0 && (
              <span
                title={t('clipboard.secrets_scrubbed', {
                  count: clipboard?.skipped_secret_count ?? 0,
                })}
                className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-full bg-emerald-400/16 text-emerald-300 text-[10px] font-bold shrink-0 tabular-nums"
              >
                <ShieldCheck className="w-2.5 h-2.5" />
                <span>{clipboard?.skipped_secret_count}</span>
              </span>
            )}
          </div>

          {items.length === 0 ? (
            <div className="flex items-center justify-center flex-1 text-[11.5px] text-white/50">
              {t('clipboard.empty')}
            </div>
          ) : (
            <div className="flex flex-col gap-1 flex-1 min-h-0 overflow-y-auto toprail-scroll pe-0.5">
              {items.map((item) => (
                <div
                  key={item.id}
                  className="flex items-center gap-1 rounded-lg toprail-tile px-2 py-1 text-start"
                >
                  <button
                    type="button"
                    data-no-drag="true"
                    onClick={() => void handleCopy(item.id, item.text)}
                    title={t('clipboard.copy_item')}
                    className="flex-1 min-w-0 text-start"
                  >
                    <p className="text-[11px] font-mono text-white/85 truncate leading-tight">
                      {item.preview}
                    </p>
                  </button>
                  {copiedId === item.id ? (
                    <Check className="w-3 h-3 text-emerald-400 shrink-0" />
                  ) : (
                    <button
                      type="button"
                      data-no-drag="true"
                      onClick={() => void toggleClipboardPin(item.id)}
                      aria-label={item.pinned ? t('clipboard.unpin_item') : t('clipboard.pin_item')}
                      className={`p-0.5 rounded shrink-0 transition-colors ${
                        item.pinned ? 'text-amber-300' : 'text-white/35 hover:text-white/75'
                      }`}
                    >
                      <Pin className="w-2.5 h-2.5" />
                    </button>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </WidgetCard>
  );
}
