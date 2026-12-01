import { useState } from 'react';
import {
  ArrowLeftRight,
  Check,
  ClipboardPaste,
  Copy,
  Send,
  Volume2,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { TranslationEngineKind } from '@/types/protocol';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
}

const ENGINES: readonly TranslationEngineKind[] = [
  'ollama_local',
  'open_ai_compatible',
  'anthropic_api',
  'gemini_api',
  'deep_l',
  'libre_translate',
  'local_agent_cli',
];

const LANG_OPTIONS = [
  'en',
  'zh-CN',
  'zh-TW',
  'ja',
  'ko',
  'de',
  'fr',
  'es',
  'pt-BR',
  'ru',
] as const;

export function TranslatorView({ compact = false, onClose }: ViewProps) {
  const { t, i18n } = useTranslation();
  const { translations, translating, translate } = useHudStore();

  const [sourceLang, setSourceLang] = useState<string>('auto');
  const [targetLang, setTargetLang] = useState<string>(i18n.language === 'en' ? 'zh-CN' : 'en');
  const [engine, setEngine] = useState<TranslationEngineKind>('ollama_local');
  const [sourceText, setSourceText] = useState<string>(translations[0]?.source_text ?? '');
  const [outputText, setOutputText] = useState<string>(translations[0]?.translated_text ?? '');
  const [detectedLang, setDetectedLang] = useState<string | null>(
    translations[0]?.detected_source_lang ?? null,
  );
  const [copied, setCopied] = useState(false);

  const runTranslate = async (overrideText?: string) => {
    const text = (overrideText ?? sourceText).trim();
    if (!text) return;
    const res = await translate({
      text,
      source_lang: sourceLang === 'auto' ? null : sourceLang,
      target_lang: targetLang,
      engine,
      preset_id: null,
      base_url: null,
      model: null,
    });
    if (res) {
      setOutputText(res.translated_text);
      setDetectedLang(res.detected_source_lang);
    }
  };

  const handlePaste = async () => {
    const text = (await tauriBridge.readClipboardText()).trim();
    if (text) {
      setSourceText(text);
      void runTranslate(text);
    }
  };

  const handleSwap = () => {
    const nextSource = targetLang;
    const nextTarget = sourceLang === 'auto' ? detectedLang ?? 'en' : sourceLang;
    setSourceLang(nextSource);
    setTargetLang(nextTarget);
    if (outputText) {
      setSourceText(outputText);
      setOutputText(sourceText);
    }
  };

  const handleCopy = async () => {
    if (!outputText) return;
    await tauriBridge.copyText(outputText);
    setCopied(true);
    setTimeout(() => setCopied(false), 1200);
  };

  const handleSpeak = () => {
    if (!outputText || typeof window === 'undefined' || !('speechSynthesis' in window)) return;
    window.speechSynthesis.cancel();
    const utterance = new SpeechSynthesisUtterance(outputText);
    utterance.lang = targetLang;
    window.speechSynthesis.speak(utterance);
  };

  return (
    <div className={`flex flex-col h-full w-full text-start ${compact ? 'px-4 py-3 gap-2' : 'gap-3'}`}>
      {/* Controls bar */}
      <div className="flex flex-wrap items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-1.5">
          <select
            value={sourceLang}
            onChange={(e) => setSourceLang(e.target.value)}
            aria-label={t('translator.auto_detect')}
            className="bg-white/[0.08] border border-white/12 rounded-xl px-2.5 py-1 text-[11.5px] font-semibold text-white outline-none"
          >
            <option value="auto" className="bg-slate-900">
              {t('translator.auto_detect')}
            </option>
            {LANG_OPTIONS.map((code) => (
              <option key={code} value={code} className="bg-slate-900">
                {t(`translator.langs.${code}`)}
              </option>
            ))}
          </select>

          <button
            type="button"
            onClick={handleSwap}
            aria-label={t('translator.swap_languages')}
            title={t('translator.swap_languages')}
            className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/18 flex items-center justify-center text-white/80"
          >
            <ArrowLeftRight className="w-3.5 h-3.5" />
          </button>

          <select
            value={targetLang}
            onChange={(e) => setTargetLang(e.target.value)}
            aria-label={t('common.language')}
            className="bg-white/[0.08] border border-white/12 rounded-xl px-2.5 py-1 text-[11.5px] font-semibold text-white outline-none"
          >
            {LANG_OPTIONS.map((code) => (
              <option key={code} value={code} className="bg-slate-900">
                {t(`translator.langs.${code}`)}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center gap-1.5">
          <select
            value={engine}
            onChange={(e) => setEngine(e.target.value as TranslationEngineKind)}
            aria-label={t('translator.engine_label')}
            className="bg-white/[0.08] border border-white/12 rounded-xl px-2.5 py-1 text-[11px] font-semibold text-indigo-200 outline-none"
          >
            {ENGINES.map((eng) => (
              <option key={eng} value={eng} className="bg-slate-900">
                {t(`translator.engines.${eng}`)}
              </option>
            ))}
          </select>

          {compact && onClose && (
            <button
              type="button"
              onClick={onClose}
              aria-label={t('common.close')}
              className="w-6 h-6 rounded-full bg-white/10 hover:bg-white/20 flex items-center justify-center text-white/75"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </div>
      </div>

      {/* Side-by-side input / output */}
      <div className="grid grid-cols-2 gap-2.5 flex-1 min-h-0">
        <div className="flex flex-col rounded-xl toprail-tile p-2.5 gap-2 min-h-0">
          <textarea
            value={sourceText}
            onChange={(e) => setSourceText(e.target.value)}
            onKeyDown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
                e.preventDefault();
                void runTranslate();
              }
            }}
            placeholder={t('translator.source_placeholder')}
            className="flex-1 w-full bg-transparent text-[12.5px] text-white placeholder:text-white/35 resize-none outline-none leading-relaxed toprail-scroll"
          />
          <div className="flex items-center justify-between gap-2 shrink-0">
            <button
              type="button"
              onClick={() => void handlePaste()}
              className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 text-[11px] font-semibold text-white/80"
            >
              <ClipboardPaste className="w-3 h-3" />
              <span>{t('translator.paste_and_translate')}</span>
            </button>

            <button
              type="button"
              disabled={translating || !sourceText.trim()}
              onClick={() => void runTranslate()}
              className="inline-flex items-center gap-1 px-3 py-1 rounded-full bg-indigo-400 hover:bg-indigo-300 disabled:opacity-45 text-slate-950 text-[11px] font-bold transition-colors"
            >
              <Send className="w-3 h-3" />
              <span>{translating ? t('translator.translating') : t('translator.translate_action')}</span>
            </button>
          </div>
        </div>

        <div className="flex flex-col rounded-xl toprail-tile p-2.5 gap-2 min-h-0">
          <div className="flex-1 overflow-y-auto toprail-scroll text-[12.5px] text-white/95 leading-relaxed whitespace-pre-wrap select-text">
            {outputText || (
              <span className="text-white/35">{t('translator.result_placeholder')}</span>
            )}
          </div>

          <div className="flex items-center justify-between gap-2 shrink-0">
            <div>
              {detectedLang && (
                <span className="text-[10px] font-semibold text-indigo-300/90">
                  {t('translator.detected_badge', {
                    lang: t(`translator.langs.${detectedLang}`, { defaultValue: detectedLang }),
                  })}
                </span>
              )}
            </div>

            <div className="flex items-center gap-1.5">
              <button
                type="button"
                disabled={!outputText}
                onClick={handleSpeak}
                aria-label={t('translator.speak')}
                title={t('translator.speak')}
                className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/18 disabled:opacity-35 flex items-center justify-center text-white/80"
              >
                <Volume2 className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                disabled={!outputText}
                onClick={() => void handleCopy()}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 disabled:opacity-35 text-[11px] font-semibold text-white/85"
              >
                {copied ? <Check className="w-3 h-3 text-emerald-400" /> : <Copy className="w-3 h-3" />}
                <span>{copied ? t('common.copied') : t('common.copy')}</span>
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* Compact recent history pills */}
      {translations.length > 0 && (
        <div className="flex items-center gap-1.5 overflow-x-auto toprail-scroll shrink-0 pb-0.5">
          <span className="text-[10px] font-semibold text-white/45 shrink-0">
            {t('translator.recent_history')}:
          </span>
          {translations.slice(0, 5).map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => {
                setSourceText(item.source_text);
                setOutputText(item.translated_text);
                setDetectedLang(item.detected_source_lang);
              }}
              className="px-2 py-0.5 rounded-full bg-white/[0.07] hover:bg-white/[0.14] text-[10.5px] text-white/75 truncate max-w-[180px] shrink-0"
            >
              {item.source_text}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
