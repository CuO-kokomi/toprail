import { useState } from 'react';
import { ArrowUpRight, ClipboardPaste, Loader2 } from 'lucide-react';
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
  const [opening, setOpening] = useState(false);

  const isMac =
    typeof navigator !== 'undefined' && /mac/i.test(navigator.platform || navigator.userAgent);
  const shortcutHints = [
    formatShortcutBadge(settings.translator_shortcut || 'Alt+A', isMac),
    formatShortcutBadge(settings.selection_translate_shortcut || 'Alt+D', isMac),
    formatShortcutBadge(settings.screenshot_translate_shortcut || 'Alt+S', isMac),
  ].filter(Boolean);
  const shortcutLabel = shortcutHints.join(' / ') || (isMac ? '⌥A / ⌥D / ⌥S' : 'Alt+A');

  const handleOpenTranslator = () => {
    setTranslatorDraft(null);
    void openFeatureView('translator', false, { focusInput: true });
  };

  const handlePasteTranslate = async () => {
    if (opening) return;
    setOpening(true);
    try {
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
          title={t('translator.open_full')}
          className="p-0.5 text-white/55 hover:text-white transition-colors"
        >
          <ArrowUpRight className="w-3.5 h-3.5" />
        </button>
      }
      {...chrome}
    >
      <div className="flex flex-1 min-h-0 w-full min-w-0 pt-0.5">
        <button
          type="button"
          data-no-drag="true"
          data-translator-paste="true"
          disabled={opening}
          onClick={() => void handlePasteTranslate()}
          aria-label={t('translator.paste_and_translate')}
          className="group/btn flex-1 w-full h-full rounded-2xl flex flex-col items-center justify-center gap-2 px-2 bg-gradient-to-b from-indigo-400/24 to-indigo-500/12 hover:from-indigo-400/34 hover:to-indigo-500/20 active:scale-[0.98] disabled:opacity-65 border border-indigo-300/28 hover:border-indigo-300/45 shadow-[inset_0_1px_0_rgba(255,255,255,0.16)] transition-all cursor-pointer"
        >
          <span className="w-10 h-10 rounded-xl bg-indigo-400/22 border border-indigo-300/28 flex items-center justify-center text-indigo-100 shadow-[0_4px_14px_rgba(99,102,241,0.22)] group-hover/btn:scale-105 transition-transform">
            {opening ? (
              <Loader2 className="w-5 h-5 animate-spin" />
            ) : (
              <ClipboardPaste className="w-5 h-5 stroke-[2.1]" />
            )}
          </span>

          <span className="text-[13.5px] font-bold tracking-tight text-white leading-tight text-center">
            {t('translator.paste_and_translate')}
          </span>

          <span className="px-2 py-0.5 rounded-full bg-white/[0.08] border border-white/[0.11] text-[10.5px] font-mono font-medium text-white/65 tracking-wide leading-none">
            {shortcutLabel}
          </span>
        </button>
      </div>
    </WidgetCard>
  );
}
