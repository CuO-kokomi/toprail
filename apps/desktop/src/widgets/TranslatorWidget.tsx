import { ArrowRight, ArrowUpRight, ClipboardPaste } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function TranslatorWidget(chrome: WidgetChromeProps) {
  const { t } = useTranslation();
  const { translations, translating, setTranslatorDraft, openFeatureView } = useHudStore();

  const latest = translations[0] ?? null;

  const handleOpenTranslator = () => {
    setTranslatorDraft(null);
    void openFeatureView('translator', false, { focusInput: true });
  };

  const handlePasteTranslate = async () => {
    const text = (await tauriBridge.readClipboardText()).trim();
    if (text) {
      setTranslatorDraft({ text, autoRun: true });
      await openFeatureView('translator', false, { draftText: text, autoRun: true });
    } else {
      setTranslatorDraft(null);
      await openFeatureView('translator', false, { focusInput: true });
    }
  };

  return (
    <WidgetCard
      title={t('widgets.translator')}
      headerRight={
        <button
          type="button"
          data-no-drag="true"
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
      <div className="flex flex-col justify-between h-full w-full min-w-0 gap-1.5 min-h-0 text-start">
        {latest ? (
          <button
            type="button"
            data-no-drag="true"
            onClick={handleOpenTranslator}
            className="flex flex-col gap-0.5 flex-1 min-h-0 w-full min-w-0 max-w-full rounded-xl toprail-tile hover:bg-white/[0.12] transition-colors p-2 overflow-hidden text-start"
          >
            <div className="flex items-center gap-1 text-[9px] font-bold uppercase text-indigo-300 shrink-0 max-w-full overflow-hidden">
              <span className="truncate">{latest.detected_source_lang ?? t('translator.langs.auto')}</span>
              <ArrowRight className="w-2.5 h-2.5 shrink-0" />
              <span className="truncate">{latest.target_lang}</span>
            </div>
            <p className="w-full max-w-full break-words text-[10px] text-white/55 line-clamp-1 leading-tight">
              {latest.source_text}
            </p>
            <p className="w-full max-w-full break-words text-[10.5px] font-semibold text-white/92 line-clamp-2 leading-snug">
              {latest.translated_text}
            </p>
          </button>
        ) : (
          <button
            type="button"
            data-no-drag="true"
            onClick={handleOpenTranslator}
            className="flex flex-col items-center justify-center flex-1 w-full min-w-0 max-w-full overflow-hidden text-center gap-1 px-1.5 py-1 rounded-xl hover:bg-white/[0.06] transition-colors"
          >
            <span className="w-full max-w-full truncate text-[11px] font-semibold text-white/82">
              {t('translator.empty_title')}
            </span>
            <p className="w-full max-w-full break-words px-0.5 text-[9.5px] leading-[1.35] text-white/50 line-clamp-2">
              {t('translator.empty_hint')}
            </p>
          </button>
        )}

        <button
          type="button"
          data-no-drag="true"
          disabled={translating}
          onClick={() => void handlePasteTranslate()}
          className="w-full min-w-0 max-w-full overflow-hidden inline-flex items-center justify-center gap-1.5 py-1 px-2 rounded-xl bg-indigo-400/22 hover:bg-indigo-400/32 border border-indigo-400/30 text-[10.5px] font-semibold text-indigo-200 transition-colors whitespace-nowrap shrink-0"
        >
          <ClipboardPaste className="w-3 h-3 shrink-0" />
          <span className="truncate">
            {translating ? t('translator.translating') : t('translator.paste_and_translate')}
          </span>
        </button>
      </div>
    </WidgetCard>
  );
}
