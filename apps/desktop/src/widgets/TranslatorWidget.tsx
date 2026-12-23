import { useRef, useState } from 'react';
import { ArrowUpRight, ClipboardPaste, Loader2, Send } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

function formatShortcutBadge(raw: string, isMac: boolean): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  if (!isMac) return trimmed;
  return trimmed
    .replace(/CommandOrControl\+/gi, '⌘')
    .replace(/Command\+|Cmd\+|Meta\+/gi, '⌘')
    .replace(/Control\+|Ctrl\+/gi, '⌃')
    .replace(/Alt\+|Option\+/gi, '⌥')
    .replace(/Shift\+/gi, '⇧');
}

export function TranslatorWidget(chrome: WidgetChromeProps) {
  const { t } = useTranslation();
  const { settings, setTranslatorDraft, openFeatureView } = useHudStore();
  const [draft, setDraft] = useState('');
  const [opening, setOpening] = useState(false);
  const composingRef = useRef(false);

  const isMac =
    typeof navigator !== 'undefined' && /mac/i.test(navigator.platform || navigator.userAgent);
  const shortcutHints = [
    formatShortcutBadge(settings.translator_shortcut || 'Alt+A', isMac),
    formatShortcutBadge(settings.selection_translate_shortcut || 'Alt+D', isMac),
    formatShortcutBadge(settings.screenshot_translate_shortcut || 'Alt+S', isMac),
  ].filter(Boolean);
  const shortcutLabel = shortcutHints.join(' / ') || (isMac ? '⌥A / ⌥D / ⌥S' : 'Alt+A');

  const handleOpenTranslator = () => {
    const trimmed = draft.trim();
    if (trimmed) {
      setTranslatorDraft({ text: trimmed, autoRun: false });
      void openFeatureView('translator', false, {
        draftText: trimmed,
        autoRun: false,
        focusInput: true,
      });
      return;
    }
    setTranslatorDraft(null);
    void openFeatureView('translator', false, { focusInput: true });
  };

  const handleAction = async () => {
    if (opening) return;
    setOpening(true);
    try {
      const typed = draft.trim();
      if (typed) {
        setDraft('');
        setTranslatorDraft({ text: typed, autoRun: true });
        await openFeatureView('translator', false, {
          draftText: typed,
          autoRun: true,
          focusInput: true,
        });
        return;
      }

      const clip = (await tauriBridge.readClipboardText()).trim();
      if (clip) {
        setTranslatorDraft({ text: clip, autoRun: true });
        await openFeatureView('translator', false, {
          draftText: clip,
          autoRun: true,
          focusInput: true,
        });
      } else {
        setTranslatorDraft(null);
        await openFeatureView('translator', false, {
          draftText: null,
          autoRun: false,
          focusInput: true,
        });
      }
    } finally {
      setOpening(false);
    }
  };

  const hasDraft = draft.trim().length > 0;

  return (
    <WidgetCard
      title={t('widgets.translator')}
      headerRight={
        <button
          type="button"
          data-no-drag="true"
          data-translator-open="true"
          onClick={handleOpenTranslator}
          aria-label={t('translator.open_full')}
          title={`${t('translator.open_full')} (${shortcutLabel})`}
          className="p-0.5 text-white/55 hover:text-white transition-colors"
        >
          <ArrowUpRight className="w-3.5 h-3.5" />
        </button>
      }
      {...chrome}
    >
      <div className="flex flex-col flex-1 min-h-0 w-full min-w-0 gap-1.5 pt-0.5">
        <textarea
          data-no-drag="true"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onCompositionStart={() => {
            composingRef.current = true;
          }}
          onCompositionEnd={() => {
            composingRef.current = false;
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && !e.shiftKey && !composingRef.current) {
              e.preventDefault();
              void handleAction();
            }
          }}
          placeholder={t('translator.inline_placeholder')}
          title={shortcutLabel}
          className="flex-1 min-h-0 w-full resize-none rounded-xl bg-white/[0.07] border border-white/12 focus:border-indigo-300/45 px-2 py-1.5 text-[11.5px] leading-snug text-white placeholder:text-white/40 outline-none toprail-scroll"
        />

        <button
          type="button"
          data-no-drag="true"
          data-translator-paste="true"
          disabled={opening}
          onClick={() => void handleAction()}
          aria-label={
            hasDraft ? t('translator.translate_action') : t('translator.paste_and_translate')
          }
          className="shrink-0 h-8 w-full rounded-xl flex items-center justify-center gap-1.5 px-2 bg-gradient-to-b from-indigo-400/30 to-indigo-500/18 hover:from-indigo-400/42 hover:to-indigo-500/28 active:scale-[0.98] disabled:opacity-65 border border-indigo-300/30 hover:border-indigo-300/50 shadow-[inset_0_1px_0_rgba(255,255,255,0.16)] text-[12px] font-bold text-white transition-all cursor-pointer"
        >
          {opening ? (
            <Loader2 className="w-3.5 h-3.5 animate-spin shrink-0" />
          ) : hasDraft ? (
            <Send className="w-3.5 h-3.5 shrink-0" />
          ) : (
            <ClipboardPaste className="w-3.5 h-3.5 shrink-0" />
          )}
          <span className="truncate">
            {hasDraft ? t('translator.translate_action') : t('translator.paste_and_translate')}
          </span>
        </button>
      </div>
    </WidgetCard>
  );
}
