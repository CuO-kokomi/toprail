import { ArrowRight, ArrowUpRight, ClipboardPaste, Languages } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function TranslatorWidget(chrome: WidgetChromeProps) {
  const { t, i18n } = useTranslation();
  const { translations, translating, translate, openFeatureView } = useHudStore();

  const latest = translations[0] ?? null;

  const handlePasteTranslate = async () => {
    const text = (await tauriBridge.readClipboardText()).trim();
    const targetLang = i18n.language === 'en' ? 'zh-CN' : 'en';
    const sampleFallback = text || t('translator.demo_sample_text');
    await translate({
      text: sampleFallback,
      source_lang: null,
      target_lang: targetLang,
      engine: 'ollama_local',
      preset_id: null,
      base_url: null,
      model: null,
    });
  };

  return (
    <WidgetCard
      title={t('widgets.translator')}
      icon={<Languages className="w-3.5 h-3.5 text-indigo-400" />}
      headerRight={
        <button
          type="button"
          onClick={() => void openFeatureView('translator')}
          aria-label={t('translator.open_full')}
          title={t('translator.open_full')}
          className="p-0.5 text-white/55 hover:text-white transition-colors"
        >
          <ArrowUpRight className="w-3.5 h-3.5" />
        </button>
      }
      {...chrome}
    >
      <div className="flex flex-col justify-between h-full gap-1.5 min-h-0 text-start">
        {latest ? (
          <div className="flex flex-col gap-1 flex-1 min-h-0 rounded-xl toprail-tile p-2 overflow-hidden">
            <div className="flex items-center gap-1 text-[9.5px] font-bold uppercase text-indigo-300 shrink-0">
              <span>{latest.detected_source_lang ?? t('translator.langs.auto')}</span>
              <ArrowRight className="w-2.5 h-2.5" />
              <span>{latest.target_lang}</span>
            </div>
            <p className="text-[10.5px] text-white/55 line-clamp-1 leading-tight">
              {latest.source_text}
            </p>
            <p className="text-[11px] font-semibold text-white/92 line-clamp-2 leading-snug">
              {latest.translated_text}
            </p>
          </div>
        ) : (
          <div className="flex flex-col items-center justify-center flex-1 text-center gap-0.5 px-1">
            <span className="text-[11px] font-semibold text-white/75">
              {t('translator.empty_title')}
            </span>
            <span className="text-[9.5px] text-white/45">{t('translator.empty_hint')}</span>
          </div>
        )}

        <div className="grid grid-cols-2 gap-1.5 shrink-0">
          <button
            type="button"
            disabled={translating}
            onClick={() => void handlePasteTranslate()}
            className="inline-flex items-center justify-center gap-1 py-1 rounded-xl bg-indigo-400/22 hover:bg-indigo-400/32 border border-indigo-400/35 text-[10px] font-semibold text-indigo-200 transition-colors truncate px-1.5"
          >
            <ClipboardPaste className="w-3 h-3 shrink-0" />
            <span className="truncate">
              {translating ? t('translator.translating') : t('translator.paste_and_translate')}
            </span>
          </button>
          <button
            type="button"
            onClick={() => void openFeatureView('translator')}
            className="inline-flex items-center justify-center gap-1 py-1 rounded-xl bg-white/10 hover:bg-white/16 text-[10px] font-semibold text-white/85 transition-colors truncate px-1.5"
          >
            <span className="truncate">{t('translator.open_full')}</span>
          </button>
        </div>
      </div>
    </WidgetCard>
  );
}
