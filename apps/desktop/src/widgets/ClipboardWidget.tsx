import { useState } from 'react';
import {
  Check,
  Code2,
  ExternalLink,
  FolderOpen,
  Link2,
  Pin,
  Play,
  Search,
  ShieldCheck,
  Trash2,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

type ClipboardContentKind = 'url' | 'path' | 'code' | 'text';

function classifyClipboardText(raw: string): ClipboardContentKind {
  const trimmed = raw.trim();
  if (/^https?:\/\/\S+$/i.test(trimmed)) return 'url';
  if (
    !/\s/.test(trimmed) &&
    !trimmed.includes('://') &&
    (/^(\/|~\/|[a-zA-Z]:[\\/])/.test(trimmed) && trimmed.length >= 3)
  ) {
    return 'path';
  }
  if (
    trimmed.includes('\n') ||
    /(\b(const|let|var|function|import|export|class|def|fn|pub|struct|SELECT|FROM)\b|=>|\{\s*\n|<\/[a-z]+>)/i.test(
      trimmed,
    )
  ) {
    return 'code';
  }
  return 'text';
}

export function ClipboardWidget(chrome: WidgetChromeProps) {
  const { t } = useTranslation();
  const {
    settings,
    clipboard,
    setClipboardOptIn,
    setClipboardPaused,
    clearClipboard,
    toggleClipboardPin,
    deleteClipboardEntry,
    revealLocalPath,
    openUrl,
  } = useHudStore();

  const [query, setQuery] = useState('');
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [hoveredPreview, setHoveredPreview] = useState<string | null>(null);

  const enabled = settings.clipboard_opt_in && (clipboard?.enabled ?? settings.clipboard_opt_in);
  const paused = clipboard?.paused ?? false;
  const items = [...(clipboard?.items ?? [])]
    .filter((item) => {
      const q = query.trim().toLowerCase();
      return !q || item.text.toLowerCase().includes(q);
    })
    .sort((a, b) => Number(b.pinned) - Number(a.pinned));

  const handleCopy = async (id: string, text: string) => {
    await tauriBridge.writeClipboardText(text);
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
              title={t('clipboard.clear_unpinned_hint')}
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
        <div className="relative flex flex-col gap-1 h-full min-h-0">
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
              {items.map((item) => {
                const kind = classifyClipboardText(item.text);
                const isCopied = copiedId === item.id;
                return (
                  <div
                    key={item.id}
                    onMouseEnter={() => {
                      if (item.text.length > 26 || item.text.includes('\n')) {
                        setHoveredPreview(item.text);
                      }
                    }}
                    onMouseLeave={() => setHoveredPreview(null)}
                    className={`group flex items-center gap-1 rounded-lg toprail-tile px-1.5 py-1 text-start transition-colors ${
                      isCopied ? 'ring-1 ring-emerald-400/60 bg-emerald-400/12' : ''
                    }`}
                  >
                    {kind === 'url' && <Link2 className="w-2.5 h-2.5 text-sky-300/80 shrink-0" />}
                    {kind === 'path' && (
                      <FolderOpen className="w-2.5 h-2.5 text-amber-300/80 shrink-0" />
                    )}
                    {kind === 'code' && (
                      <Code2 className="w-2.5 h-2.5 text-violet-300/80 shrink-0" />
                    )}
                    <button
                      type="button"
                      data-no-drag="true"
                      onClick={() => void handleCopy(item.id, item.text)}
                      title={item.text}
                      className="flex-1 min-w-0 text-start"
                    >
                      <p className="text-[11px] font-mono text-white/85 truncate leading-tight">
                        {item.preview}
                      </p>
                    </button>

                    {isCopied ? (
                      <Check className="w-3 h-3 text-emerald-400 shrink-0" />
                    ) : (
                      <div className="flex items-center gap-0.5 shrink-0">
                        {kind === 'url' && (
                          <button
                            type="button"
                            data-no-drag="true"
                            onClick={(e) => {
                              e.stopPropagation();
                              void openUrl(item.text.trim());
                            }}
                            title={t('clipboard.open_url')}
                            aria-label={t('clipboard.open_url')}
                            className="p-0.5 rounded text-sky-300/75 hover:text-sky-200 opacity-0 group-hover:opacity-100 transition-opacity"
                          >
                            <ExternalLink className="w-2.5 h-2.5" />
                          </button>
                        )}
                        {kind === 'path' && (
                          <button
                            type="button"
                            data-no-drag="true"
                            onClick={(e) => {
                              e.stopPropagation();
                              void revealLocalPath(item.text.trim());
                            }}
                            title={t('clipboard.reveal_path')}
                            aria-label={t('clipboard.reveal_path')}
                            className="p-0.5 rounded text-amber-300/75 hover:text-amber-200 opacity-0 group-hover:opacity-100 transition-opacity"
                          >
                            <FolderOpen className="w-2.5 h-2.5" />
                          </button>
                        )}
                        <button
                          type="button"
                          data-no-drag="true"
                          onClick={() => void toggleClipboardPin(item.id)}
                          aria-label={
                            item.pinned ? t('clipboard.unpin_item') : t('clipboard.pin_item')
                          }
                          className={`p-0.5 rounded transition-colors ${
                            item.pinned ? 'text-amber-300' : 'text-white/35 hover:text-white/75'
                          }`}
                        >
                          <Pin className="w-2.5 h-2.5" />
                        </button>
                        <button
                          type="button"
                          data-no-drag="true"
                          onClick={(e) => {
                            e.stopPropagation();
                            void deleteClipboardEntry(item.id);
                          }}
                          title={t('clipboard.delete_item')}
                          aria-label={t('clipboard.delete_item')}
                          className="p-0.5 rounded text-white/35 hover:text-rose-400 opacity-0 group-hover:opacity-100 transition-opacity"
                        >
                          <X className="w-2.5 h-2.5" />
                        </button>
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}

          {hoveredPreview && (
            <div className="pointer-events-none absolute inset-x-0 bottom-0 z-20 rounded-lg bg-slate-950/92 border border-white/15 px-2 py-1.5 shadow-lg backdrop-blur-md">
              <p className="text-[10px] font-mono text-white/90 line-clamp-3 break-all leading-snug whitespace-pre-wrap">
                {hoveredPreview}
              </p>
            </div>
          )}
        </div>
      )}
    </WidgetCard>
  );
}
