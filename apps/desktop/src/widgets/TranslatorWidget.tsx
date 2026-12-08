import { type KeyboardEvent, useRef, useState } from 'react';
import {
  ArrowRight,
  ArrowUpRight,
  Check,
  ClipboardPaste,
  Copy,
  CornerDownLeft,
  Loader2,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { WidgetCard } from '@/components/WidgetCard';
import { tauriBridge } from '@/lib/tauriBridge';
import { buildQuickTranslationRequest } from '@/lib/translatorPrefs';
import { useHudStore } from '@/stores/hudStore';
import type { WidgetChromeProps } from '@/widgets/AgentStatusWidget';

export function TranslatorWidget(chrome: WidgetChromeProps) {
  const { t, i18n } = useTranslation();
  const {
    translations,
    translating,
    translationError,
    translate,
    setTranslatorDraft,
    clearTranslationError,
    openFeatureView,
  } = useHudStore();

  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const isComposingRef = useRef(false);

  const [draft, setDraft] = useState('');
  const [dismissedResultId, setDismissedResultId] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);

  const latest = translations[0] ?? null;
  const activeResult = latest && latest.id !== dismissedResultId ? latest : null;

  const handleOpenTranslator = () => {
    const trimmed = draft.trim();
    if (trimmed) {
      setTranslatorDraft({ text: trimmed, autoRun: false });
      void openFeatureView('translator', false, { draftText: trimmed, focusInput: true });
    } else {
      setTranslatorDraft(null);
      void openFeatureView('translator', false, { focusInput: true });
    }
  };

  const runInlineTranslate = async (rawText: string) => {
    const text = rawText.trim();
    if (!text || translating) return;
    clearTranslationError();
    const request = buildQuickTranslationRequest(text, i18n.language);
    const res = await translate(request);
    if (res) {
      setDismissedResultId(null);
      setDraft('');
    }
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    const composing =
      isComposingRef.current || e.nativeEvent.isComposing || e.keyCode === 229;
    if (e.key === 'Enter' && !e.shiftKey && !composing) {
      e.preventDefault();
      void runInlineTranslate(draft);
    }
  };

  const handlePasteTranslate = async () => {
    if (translating) return;
    const clip = (await tauriBridge.readClipboardText()).trim();
    if (clip) {
      setDraft(clip);
      await runInlineTranslate(clip);
      return;
    }
    if (draft.trim()) {
      await runInlineTranslate(draft);
      return;
    }
    if (latest) {
      setDismissedResultId(latest.id);
    }
    requestAnimationFrame(() => inputRef.current?.focus());
  };

  const handleCopyResult = async () => {
    if (!activeResult) return;
    await tauriBridge.copyText(activeResult.translated_text);
    setCopied(true);
    setTimeout(() => setCopied(false), 1200);
  };

  const handleNewInput = () => {
    if (latest) {
      setDismissedResultId(latest.id);
    }
    setDraft('');
    setCopied(false);
    clearTranslationError();
    requestAnimationFrame(() => inputRef.current?.focus());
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
        {activeResult ? (
          <div
            data-no-drag="true"
            data-translator-state="result"
            className="flex flex-col gap-1 flex-1 min-h-0 w-full min-w-0 max-w-full rounded-xl toprail-tile border border-white/[0.08] p-1.5 overflow-hidden text-start"
          >
            <div className="flex items-center justify-between gap-1 shrink-0">
              <div className="flex items-center gap-0.5 text-[9px] font-bold uppercase text-indigo-300/95 min-w-0 overflow-hidden">
                <span className="truncate">
                  {activeResult.detected_source_lang ?? t('translator.langs.auto')}
                </span>
                <ArrowRight className="w-2.5 h-2.5 shrink-0 opacity-75" />
                <span className="truncate">{activeResult.target_lang}</span>
              </div>

              <div className="flex items-center gap-0.5 shrink-0">
                <button
                  type="button"
                  data-no-drag="true"
                  data-translator-copy="true"
                  onClick={() => void handleCopyResult()}
                  aria-label={copied ? t('common.copied') : t('common.copy')}
                  title={copied ? t('common.copied') : t('common.copy')}
                  className={`w-4 h-4 rounded-md flex items-center justify-center transition-colors ${
                    copied
                      ? 'bg-emerald-400/25 text-emerald-300'
                      : 'bg-white/[0.07] hover:bg-white/[0.16] text-white/65 hover:text-white'
                  }`}
                >
                  {copied ? <Check className="w-2.5 h-2.5" /> : <Copy className="w-2.5 h-2.5" />}
                </button>
                <button
                  type="button"
                  data-no-drag="true"
                  data-translator-clear="true"
                  onClick={handleNewInput}
                  aria-label={t('translator.new_input')}
                  title={t('translator.new_input')}
                  className="w-4 h-4 rounded-md bg-white/[0.07] hover:bg-white/[0.16] text-white/65 hover:text-white flex items-center justify-center transition-colors"
                >
                  <X className="w-2.5 h-2.5" />
                </button>
              </div>
            </div>

            <div className="flex-1 min-h-0 overflow-y-auto toprail-scroll pe-0.5 flex flex-col gap-0.5 select-text">
              <p className="w-full max-w-full break-words text-[9.5px] text-white/48 line-clamp-1 leading-tight shrink-0">
                {activeResult.source_text}
              </p>
              <p
                data-translator-result="true"
                className="w-full max-w-full break-words text-[11px] font-medium text-white/95 leading-[1.35]"
              >
                {activeResult.translated_text}
              </p>
            </div>
          </div>
        ) : (
          <div
            data-no-drag="true"
            data-translator-state="input"
            className="flex flex-col flex-1 min-h-0 w-full min-w-0 max-w-full rounded-xl toprail-tile border border-white/[0.09] focus-within:border-indigo-400/55 focus-within:bg-white/[0.10] transition-colors overflow-hidden"
          >
            <textarea
              ref={inputRef}
              data-no-drag="true"
              data-translator-inline-input="true"
              value={draft}
              onChange={(e) => {
                setDraft(e.target.value);
                if (translationError) clearTranslationError();
              }}
              onCompositionStart={() => {
                isComposingRef.current = true;
              }}
              onCompositionEnd={() => {
                isComposingRef.current = false;
              }}
              onKeyDown={handleKeyDown}
              disabled={translating}
              placeholder={t('translator.inline_placeholder')}
              aria-label={t('translator.inline_placeholder')}
              className="flex-1 min-h-0 w-full resize-none bg-transparent px-2 pt-1.5 pb-1 text-[11px] leading-[1.35] text-white/92 placeholder:text-white/38 outline-none toprail-scroll select-text"
            />

            {(translationError || draft.trim().length > 0) && (
              <div className="flex items-center justify-between gap-1 px-1.5 pb-1 shrink-0">
                {translationError ? (
                  <span
                    title={translationError}
                    className="text-[9px] text-rose-300 truncate flex-1"
                  >
                    {translationError}
                  </span>
                ) : (
                  <button
                    type="button"
                    data-no-drag="true"
                    onClick={() => {
                      setDraft('');
                      inputRef.current?.focus();
                    }}
                    aria-label={t('translator.clear_input')}
                    title={t('translator.clear_input')}
                    className="w-4 h-4 rounded-md bg-white/[0.06] hover:bg-white/[0.15] text-white/50 hover:text-white flex items-center justify-center transition-colors"
                  >
                    <X className="w-2.5 h-2.5" />
                  </button>
                )}

                {draft.trim().length > 0 && (
                  <button
                    type="button"
                    data-no-drag="true"
                    data-translator-submit="true"
                    disabled={translating}
                    onClick={() => void runInlineTranslate(draft)}
                    aria-label={t('translator.translate_action')}
                    title={t('translator.translate_action')}
                    className="inline-flex items-center gap-0.5 px-1.5 py-0.5 rounded-md bg-indigo-400/28 hover:bg-indigo-400/42 text-indigo-100 text-[9.5px] font-semibold transition-colors shrink-0"
                  >
                    {translating ? (
                      <Loader2 className="w-2.5 h-2.5 animate-spin" />
                    ) : (
                      <CornerDownLeft className="w-2.5 h-2.5" />
                    )}
                    <span>{t('translator.translate_action')}</span>
                  </button>
                )}
              </div>
            )}
          </div>
        )}

        <button
          type="button"
          data-no-drag="true"
          data-translator-paste="true"
          disabled={translating}
          onClick={() => void handlePasteTranslate()}
          className="w-full min-w-0 max-w-full overflow-hidden inline-flex items-center justify-center gap-1.5 py-1 px-2 rounded-xl bg-indigo-400/22 hover:bg-indigo-400/32 disabled:opacity-60 border border-indigo-400/30 text-[10.5px] font-semibold text-indigo-200 transition-colors whitespace-nowrap shrink-0"
        >
          {translating ? (
            <Loader2 className="w-3 h-3 shrink-0 animate-spin" />
          ) : (
            <ClipboardPaste className="w-3 h-3 shrink-0" />
          )}
          <span className="truncate">
            {translating ? t('translator.translating') : t('translator.paste_and_translate')}
          </span>
        </button>
      </div>
    </WidgetCard>
  );
}
