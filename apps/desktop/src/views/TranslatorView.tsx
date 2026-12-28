import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  AppWindow,
  ArrowLeftRight,
  Check,
  ClipboardPaste,
  Cloud,
  Copy,
  Cpu,
  KeyRound,
  Loader2,
  PanelTop,
  RefreshCw,
  ScanText,
  Send,
  Settings2,
  Sparkles,
  Volume2,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { tauriBridge } from '@/lib/tauriBridge';
import {
  applyProviderSelection,
  DEFAULT_OLLAMA_BASE_URL,
  defaultProviderIdForGroup,
  formatOllamaModelLabel,
  getProviderBaseUrl,
  getProviderModel,
  getProvidersForGroup,
  LANG_OPTIONS,
  loadTranslatorPrefs,
  looksChinese,
  looksJapanese,
  looksKorean,
  pickBestOllamaModel,
  resolveActiveProvider,
  sanitizeEngineBaseUrl,
  saveTranslatorPrefs,
  setProviderBaseUrl,
  setProviderModel,
  TRANSLATOR_GROUPS,
  cliTranslationIssue,
  type StoredTranslatorPrefs,
  type TranslatorGroupId,
  type TranslatorProviderOption,
} from '@/lib/translatorPrefs';
import { useHudStore } from '@/stores/hudStore';
import type { OllamaModelInfo, TranslationEngineKind } from '@/types/protocol';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
}

const loadPrefs = loadTranslatorPrefs;
const savePrefs = saveTranslatorPrefs;

const GROUP_META: Record<
  TranslatorGroupId,
  { labelKey: string; Icon: typeof Sparkles }
> = {
  free: { labelKey: 'translator.group_free', Icon: Sparkles },
  local: { labelKey: 'translator.group_local', Icon: Cpu },
  cloud: { labelKey: 'translator.group_cloud', Icon: Cloud },
};

export function TranslatorView({ compact = false, onClose }: ViewProps) {
  const { t, i18n } = useTranslation();
  const {
    settings,
    translations,
    translating,
    translationError,
    translatorDraft,
    translatorFocusSeq,
    translate,
    deleteTranslationEntry,
    setTranslatorDraft,
    clearTranslationError,
    updateSettings,
    openFeatureView,
  } = useHudStore();

  const initialPrefs = useRef<StoredTranslatorPrefs>(loadPrefs());
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const isComposingRef = useRef(false);

  const primaryLocaleTarget = i18n.language.startsWith('zh') ? i18n.language : 'zh-CN';
  const [sourceLang, setSourceLang] = useState<string>('auto');
  const [targetLang, setTargetLang] = useState<string>(
    i18n.language.startsWith('zh') ? 'en' : 'zh-CN',
  );
  const [prefs, setPrefs] = useState<StoredTranslatorPrefs>(initialPrefs.current);
  const [sourceText, setSourceText] = useState<string>(
    translatorDraft?.text ?? translations[0]?.source_text ?? '',
  );
  const [outputText, setOutputText] = useState<string>(
    translatorDraft?.text ? '' : (translations[0]?.translated_text ?? ''),
  );
  const [detectedLang, setDetectedLang] = useState<string | null>(
    translatorDraft?.text ? null : (translations[0]?.detected_source_lang ?? null),
  );
  const [copied, setCopied] = useState(false);
  const [capturingOcr, setCapturingOcr] = useState(false);
  const [configOpen, setConfigOpen] = useState(false);
  const [hasKey, setHasKey] = useState(false);
  const [keyDraft, setKeyDraft] = useState('');
  const [keySavedFlash, setKeySavedFlash] = useState(false);
  const [ollamaModels, setOllamaModels] = useState<OllamaModelInfo[]>([]);
  const [ollamaLoading, setOllamaLoading] = useState(false);
  const [ollamaFetched, setOllamaFetched] = useState(false);
  const [customOllamaModel, setCustomOllamaModel] = useState(false);
  const ollamaFetchSeqRef = useRef(0);

  const activeProvider = resolveActiveProvider(prefs);
  const engine = activeProvider.engine;
  const presetId = activeProvider.presetId;
  const needsKey = activeProvider.needsKey;
  const ollamaBaseUrl = sanitizeEngineBaseUrl('ollama_local', prefs.baseUrls.ollama_local);
  const currentOllamaModel = prefs.models.ollama_local?.trim() || '';
  const currentBaseUrlValue = getProviderBaseUrl(prefs, activeProvider);
  const currentModelValue = getProviderModel(prefs, activeProvider);

  const getOptionLabel = useCallback(
    (opt: TranslatorProviderOption) => {
      if (opt.labelKey) return t(opt.labelKey);
      return opt.label ?? opt.id;
    },
    [t],
  );

  const getChipLabel = useCallback(
    (opt: TranslatorProviderOption) => {
      if (opt.chipLabelKey) return t(opt.chipLabelKey);
      if (opt.chipLabel) return opt.chipLabel;
      return getOptionLabel(opt);
    },
    [getOptionLabel, t],
  );

  // Auto-focus source textarea cleanly when opened or re-triggered via global shortcut (Alt+A).
  useEffect(() => {
    if (configOpen) return;
    const id = requestAnimationFrame(() => {
      inputRef.current?.focus();
    });
    return () => cancelAnimationFrame(id);
  }, [configOpen, translatorFocusSeq]);

  // Query OS keyring presence whenever active provider changes.
  useEffect(() => {
    if (!needsKey) {
      setHasKey(true);
      return;
    }
    let cancelled = false;
    void tauriBridge.hasTranslatorApiKey(presetId).then((present) => {
      if (!cancelled) setHasKey(present);
    });
    return () => {
      cancelled = true;
    };
  }, [needsKey, presetId]);

  const updatePrefs = useCallback(
    (updater: (prev: StoredTranslatorPrefs) => StoredTranslatorPrefs) => {
      setPrefs((prev) => {
        const next = updater(prev);
        savePrefs(next);
        return next;
      });
    },
    [],
  );

  const handleSelectProvider = useCallback(
    (providerId: string, autoOpenConfigIfMissingKey = false) => {
      const { nextPrefs, provider } = applyProviderSelection(prefs, providerId);
      setPrefs(nextPrefs);
      savePrefs(nextPrefs);
      void updateSettings({ translator_preset: provider.presetId });
      clearTranslationError();
      setKeyDraft('');
      if (autoOpenConfigIfMissingKey && provider.needsKey) {
        void tauriBridge.hasTranslatorApiKey(provider.presetId).then((present) => {
          if (!present) setConfigOpen(true);
        });
      }
    },
    [clearTranslationError, prefs, updateSettings],
  );

  const handleSelectGroup = useCallback(
    (group: TranslatorGroupId) => {
      if (activeProvider.group === group) return;
      const targetId = defaultProviderIdForGroup(group, prefs);
      handleSelectProvider(targetId, false);
    },
    [activeProvider.group, handleSelectProvider, prefs],
  );

  const refreshOllamaModels = useCallback(
    async (overrideBaseUrl?: string, allowAutoPick = true) => {
      const seq = ++ollamaFetchSeqRef.current;
      const targetUrl = (overrideBaseUrl ?? ollamaBaseUrl).trim() || DEFAULT_OLLAMA_BASE_URL;
      setOllamaLoading(true);
      try {
        const models = await tauriBridge.listOllamaModels(targetUrl);
        if (seq !== ollamaFetchSeqRef.current) return;
        setOllamaModels(models);
        setOllamaFetched(true);
        if (allowAutoPick && models.length > 0 && !customOllamaModel) {
          updatePrefs((prev) => {
            const saved = prev.models.ollama_local?.trim() ?? '';
            const exists = saved.length > 0 && models.some((m) => m.name === saved);
            if (exists) return prev;
            const best = pickBestOllamaModel(models);
            if (!best) return prev;
            return {
              ...prev,
              models: { ...prev.models, ollama_local: best },
            };
          });
        }
      } finally {
        if (seq === ollamaFetchSeqRef.current) {
          setOllamaLoading(false);
        }
      }
    },
    [customOllamaModel, ollamaBaseUrl, updatePrefs],
  );

  // Auto-fill/repair editable Ollama Base URL and auto-discover local models whenever Ollama is active.
  useEffect(() => {
    if (engine !== 'ollama_local') return;
    const rawSaved = prefs.baseUrls.ollama_local ?? '';
    const sanitized = sanitizeEngineBaseUrl('ollama_local', rawSaved);
    if (rawSaved !== sanitized) {
      updatePrefs((prev) => {
        const current = prev.baseUrls.ollama_local ?? '';
        const repaired = sanitizeEngineBaseUrl('ollama_local', current);
        if (current === repaired) return prev;
        return {
          ...prev,
          baseUrls: { ...prev.baseUrls, ollama_local: repaired },
        };
      });
    }
    void refreshOllamaModels(sanitized, true);
    // Re-run only when switching into Ollama engine; URL edits trigger refresh on blur/Enter.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [engine]);

  // Compute smart effective target when source is auto-detect (auto-reverse matching pairs).
  const resolveEffectiveTarget = useCallback(
    (text: string): string => {
      if (sourceLang !== 'auto') return targetLang;
      if (looksChinese(text) && targetLang.startsWith('zh')) {
        return 'en';
      }
      if (looksJapanese(text) && targetLang === 'ja') {
        return 'en';
      }
      if (looksKorean(text) && targetLang === 'ko') {
        return 'en';
      }
      if (
        !looksChinese(text) &&
        !looksJapanese(text) &&
        !looksKorean(text) &&
        /[a-zA-Z]{2,}/.test(text) &&
        targetLang === 'en'
      ) {
        return primaryLocaleTarget;
      }
      return targetLang;
    },
    [primaryLocaleTarget, sourceLang, targetLang],
  );

  const runTranslate = useCallback(
    async (
      overrideText?: string,
      overrideEngine?: TranslationEngineKind,
      overrideBaseUrl?: string | null,
      overridePresetId?: string,
    ) => {
      const text = (overrideText ?? sourceText).trim();
      if (!text) return;
      const effectiveProvider =
        overrideEngine !== undefined
          ? resolveActiveProvider({
              ...prefs,
              engine: overrideEngine,
              cliPreset:
                overrideEngine === 'local_agent_cli' && overridePresetId
                  ? overridePresetId
                  : prefs.cliPreset,
              openAiPreset:
                overrideEngine === 'open_ai_compatible' && overridePresetId
                  ? overridePresetId
                  : prefs.openAiPreset,
            })
          : activeProvider;

      const activeEngine = effectiveProvider.engine;
      const activePreset = overridePresetId ?? effectiveProvider.presetId;
      const effTarget = resolveEffectiveTarget(text);
      if (effTarget !== targetLang) {
        setTargetLang(effTarget);
      }

      const rawBaseUrl =
        overrideBaseUrl !== undefined
          ? overrideBaseUrl
          : getProviderBaseUrl(prefs, effectiveProvider);

      let sanitizedBaseUrl: string | null = null;
      if (activeEngine !== 'free_instant' && activeEngine !== 'local_agent_cli') {
        if (rawBaseUrl && rawBaseUrl.trim()) {
          sanitizedBaseUrl = sanitizeEngineBaseUrl(activeEngine, rawBaseUrl, activePreset);
        } else if (activeEngine === 'ollama_local') {
          sanitizedBaseUrl = DEFAULT_OLLAMA_BASE_URL;
        } else if (activeEngine === 'open_ai_compatible' && effectiveProvider.defaultBaseUrl) {
          sanitizedBaseUrl = effectiveProvider.defaultBaseUrl;
        }
      }

      if (
        overrideBaseUrl === undefined &&
        sanitizedBaseUrl &&
        (rawBaseUrl ?? '') !== sanitizedBaseUrl &&
        (activeEngine === 'ollama_local' || Boolean(rawBaseUrl?.trim()))
      ) {
        updatePrefs((prev) => setProviderBaseUrl(prev, effectiveProvider, sanitizedBaseUrl!));
      }

      const rawModel = getProviderModel(prefs, effectiveProvider).trim();
      const effectiveModel =
        activeEngine === 'free_instant' || activeEngine === 'local_agent_cli'
          ? null
          : rawModel ||
            (activeEngine === 'open_ai_compatible' ? effectiveProvider.defaultModel || null : null);

      const res = await translate({
        text,
        source_lang: sourceLang === 'auto' ? null : sourceLang,
        target_lang: effTarget,
        engine: activeEngine,
        preset_id: activePreset,
        base_url: sanitizedBaseUrl,
        model: effectiveModel,
      });
      if (res) {
        setOutputText(res.translated_text);
        setDetectedLang(res.detected_source_lang);
        if (res.target_lang && res.target_lang !== targetLang) {
          setTargetLang(res.target_lang);
        }
        if (settings.translator_auto_copy && res.translated_text.trim()) {
          void tauriBridge.copyText(res.translated_text);
          setCopied(true);
          setTimeout(() => setCopied(false), 1400);
        }
      }
    },
    [
      activeProvider,
      prefs,
      resolveEffectiveTarget,
      settings.translator_auto_copy,
      sourceLang,
      sourceText,
      targetLang,
      translate,
      updatePrefs,
    ],
  );

  // Consume any draft injected by TranslatorWidget's "Paste & Translate" button.
  useEffect(() => {
    if (!translatorDraft) return;
    const { text, autoRun } = translatorDraft;
    setTranslatorDraft(null);
    setSourceText(text);
    setOutputText('');
    setDetectedLang(null);
    clearTranslationError();
    if (autoRun && text.trim()) {
      void runTranslate(text);
    }
  }, [clearTranslationError, runTranslate, setTranslatorDraft, translatorDraft]);

  const handlePaste = async () => {
    const text = (await tauriBridge.readClipboardText()).trim();
    if (text) {
      setSourceText(text);
      clearTranslationError();
      void runTranslate(text);
    } else {
      inputRef.current?.focus();
    }
  };

  const handleScreenshotOcr = async () => {
    if (capturingOcr) return;
    setCapturingOcr(true);
    try {
      const recognized = (await tauriBridge.captureScreenshotOcr())?.trim() ?? '';
      if (recognized) {
        setSourceText(recognized);
        setOutputText('');
        setDetectedLang(null);
        clearTranslationError();
        void runTranslate(recognized);
      } else {
        inputRef.current?.focus();
      }
    } finally {
      setCapturingOcr(false);
    }
  };

  const handleClear = () => {
    setSourceText('');
    setOutputText('');
    setDetectedLang(null);
    clearTranslationError();
    inputRef.current?.focus();
  };

  const handleSwap = () => {
    const nextSource = targetLang;
    const nextTarget =
      sourceLang === 'auto'
        ? (detectedLang ?? (targetLang === 'en' ? 'zh-CN' : 'en'))
        : sourceLang;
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

  const handleSaveApiKey = async () => {
    await tauriBridge.setTranslatorApiKey(presetId, keyDraft.trim());
    const present = await tauriBridge.hasTranslatorApiKey(presetId);
    setHasKey(present);
    setKeyDraft('');
    setKeySavedFlash(true);
    clearTranslationError();
    setTimeout(() => setKeySavedFlash(false), 1200);
  };

  const handleTogglePlacement = async () => {
    const nextMode =
      settings.overlay_mode === 'centered_overlay' ? 'inline_island' : 'centered_overlay';
    await updateSettings({ overlay_mode: nextMode });
    if (nextMode === 'centered_overlay') {
      await openFeatureView('translator', false);
    } else {
      await tauriBridge.toggleOverlayWindow(false);
      await openFeatureView('translator', true);
    }
  };

  const handleResetBaseUrlAndRetry = () => {
    const defaultUrl = activeProvider.defaultBaseUrl;
    updatePrefs((prev) =>
      setProviderBaseUrl(
        prev,
        activeProvider,
        engine === 'ollama_local' ? DEFAULT_OLLAMA_BASE_URL : defaultUrl,
      ),
    );
    clearTranslationError();
    if (engine === 'ollama_local') {
      void refreshOllamaModels(DEFAULT_OLLAMA_BASE_URL, true);
    }
    if (sourceText.trim()) {
      void runTranslate(sourceText, engine, defaultUrl || null, presetId);
    }
  };

  const isOverlayMode = settings.overlay_mode === 'centered_overlay';
  const isInvalidBaseUrlError = Boolean(
    translationError && translationError.includes('invalid_translation_base_url'),
  );
  const activeGroupProviders = getProvidersForGroup(activeProvider.group, activeProvider);

  return (
    <div
      className={`flex flex-col h-full w-full text-start ${compact ? 'px-4 py-3 gap-2' : 'gap-3'}`}
    >
      {/* Header controls bar */}
      <div className="flex flex-wrap items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-1.5">
          <select
            value={sourceLang}
            onChange={(e) => setSourceLang(e.target.value)}
            aria-label={t('translator.auto_detect')}
            className="bg-white/[0.08] border border-white/12 rounded-xl px-2.5 py-1 text-[13px] font-semibold text-white outline-none"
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
            className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/18 flex items-center justify-center text-white/80 transition-colors"
          >
            <ArrowLeftRight className="w-3.5 h-3.5" />
          </button>

          <select
            value={targetLang}
            onChange={(e) => setTargetLang(e.target.value)}
            aria-label={t('common.language')}
            className="bg-white/[0.08] border border-white/12 rounded-xl px-2.5 py-1 text-[13px] font-semibold text-white outline-none"
          >
            {LANG_OPTIONS.map((code) => (
              <option key={code} value={code} className="bg-slate-900">
                {t(`translator.langs.${code}`)}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center gap-1.5">
          {/* 3-Group Provider Selector */}
          <select
            value={activeProvider.id}
            onChange={(e) => handleSelectProvider(e.target.value, true)}
            aria-label={t('translator.engine_label')}
            data-translator-provider-select="true"
            className="bg-white/[0.08] border border-white/12 rounded-xl px-2.5 py-1 text-[12.5px] font-semibold text-indigo-200 outline-none max-w-[215px] truncate"
          >
            {TRANSLATOR_GROUPS.map((groupId) => {
              const options = getProvidersForGroup(groupId, activeProvider);
              return (
                <optgroup
                  key={groupId}
                  label={t(GROUP_META[groupId].labelKey)}
                  className="bg-slate-900"
                >
                  {options.map((opt) => (
                    <option key={opt.id} value={opt.id} className="bg-slate-900">
                      {getOptionLabel(opt)}
                    </option>
                  ))}
                </optgroup>
              );
            })}
          </select>

          <button
            type="button"
            onClick={() => void handleTogglePlacement()}
            title={
              isOverlayMode
                ? t('translator.placement_inline')
                : t('translator.placement_overlay')
            }
            className={`inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[12px] font-semibold transition-colors ${
              isOverlayMode
                ? 'bg-teal-400/18 text-teal-200 border border-teal-400/30'
                : 'bg-white/10 hover:bg-white/18 text-white/75'
            }`}
          >
            {isOverlayMode ? (
              <AppWindow className="w-3 h-3 shrink-0" />
            ) : (
              <PanelTop className="w-3 h-3 shrink-0" />
            )}
            <span className="whitespace-nowrap">
              {isOverlayMode
                ? t('translator.placement_overlay')
                : t('translator.placement_inline')}
            </span>
          </button>

          <button
            type="button"
            onClick={() => setConfigOpen((v) => !v)}
            aria-label={t('translator.engine_settings')}
            title={t('translator.engine_settings')}
            className={`relative w-7 h-7 rounded-full flex items-center justify-center transition-colors ${
              configOpen
                ? 'bg-indigo-400/25 text-indigo-200 border border-indigo-400/40'
                : 'bg-white/10 hover:bg-white/18 text-white/75'
            }`}
          >
            <Settings2 className="w-3.5 h-3.5" />
            {needsKey && !hasKey && (
              <span className="absolute top-0.5 end-0.5 w-1.5 h-1.5 rounded-full bg-amber-400" />
            )}
          </button>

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

      {/* Compact 1-click Local Ollama model picker & status bar */}
      {engine === 'ollama_local' && (
        <div
          data-ollama-bar="true"
          className="flex flex-wrap items-center justify-between gap-2 px-2.5 py-1.5 rounded-xl bg-white/[0.05] border border-white/10 shrink-0 text-[12px]"
        >
          <div className="flex items-center gap-1.5 min-w-0 flex-1">
            <span
              className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                ollamaLoading
                  ? 'bg-indigo-300 animate-pulse'
                  : ollamaModels.length > 0
                    ? 'bg-emerald-400'
                    : 'bg-amber-400/70'
              }`}
            />
            <span
              className={`text-[11.5px] font-semibold whitespace-nowrap ${
                ollamaModels.length > 0 ? 'text-emerald-300/90' : 'text-white/55'
              }`}
            >
              {ollamaLoading
                ? t('translator.ollama_loading')
                : ollamaModels.length > 0
                  ? t('translator.ollama_models_found', { count: ollamaModels.length })
                  : ollamaFetched
                    ? t('translator.ollama_offline_hint')
                    : t('translator.ollama_loading')}
            </span>

            {ollamaModels.length > 0 && !customOllamaModel && (
              <select
                value={currentOllamaModel || ollamaModels[0].name}
                onChange={(e) => {
                  const chosen = e.target.value;
                  updatePrefs((prev) => ({
                    ...prev,
                    models: { ...prev.models, ollama_local: chosen },
                  }));
                  clearTranslationError();
                }}
                aria-label={t('translator.model_label')}
                className="flex-1 min-w-[140px] max-w-[320px] bg-white/[0.08] border border-white/12 rounded-lg px-2 py-0.5 text-[12px] font-medium text-white outline-none truncate"
              >
                {ollamaModels.map((m) => (
                  <option key={m.name} value={m.name} className="bg-slate-900">
                    {formatOllamaModelLabel(m)}
                  </option>
                ))}
              </select>
            )}

            {customOllamaModel && currentOllamaModel && (
              <span className="text-[11.5px] text-indigo-200/90 font-mono truncate max-w-[200px]">
                {currentOllamaModel}
              </span>
            )}
          </div>

          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onClick={() => setConfigOpen((v) => !v)}
              title={t('translator.base_url_label')}
              className="px-2 py-0.5 rounded-md bg-white/[0.06] hover:bg-white/[0.12] text-[11px] font-mono text-white/60 hover:text-white/85 transition-colors truncate max-w-[185px]"
            >
              {ollamaBaseUrl.replace(/^https?:\/\//i, '')}
            </button>
            <button
              type="button"
              disabled={ollamaLoading}
              onClick={() => void refreshOllamaModels(ollamaBaseUrl, true)}
              aria-label={t('translator.ollama_refresh_models')}
              title={t('translator.ollama_refresh_models')}
              className="w-6 h-6 rounded-full bg-white/10 hover:bg-white/18 disabled:opacity-50 flex items-center justify-center text-white/75 hover:text-white transition-colors"
            >
              <RefreshCw className={`w-3 h-3 ${ollamaLoading ? 'animate-spin' : ''}`} />
            </button>
          </div>
        </div>
      )}

      {/* Collapsible 3-Group Engine / Provider / Keyring Config Panel */}
      {configOpen && (
        <div
          data-translator-config="true"
          className="rounded-xl toprail-tile p-2.5 flex flex-col gap-2.5 shrink-0 text-[12px]"
        >
          {/* Row 1: 3-Group Segmented Switcher + Provider Chips */}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div
              role="tablist"
              aria-label={t('translator.engine_label')}
              data-translator-group-tabs="true"
              className="inline-flex items-center gap-0.5 p-0.5 rounded-lg bg-white/[0.06] border border-white/10"
            >
              {TRANSLATOR_GROUPS.map((groupId) => {
                const { labelKey, Icon } = GROUP_META[groupId];
                const isActive = activeProvider.group === groupId;
                return (
                  <button
                    key={groupId}
                    type="button"
                    role="tab"
                    aria-selected={isActive}
                    data-translator-group={groupId}
                    onClick={() => handleSelectGroup(groupId)}
                    className={`inline-flex items-center gap-1 px-2.5 py-1 rounded-md text-[11.5px] font-semibold transition-all whitespace-nowrap ${
                      isActive
                        ? 'bg-[var(--toprail-accent)] text-slate-950 shadow-sm'
                        : 'text-white/70 hover:text-white hover:bg-white/10'
                    }`}
                  >
                    <Icon className="w-3 h-3 shrink-0" />
                    <span>{t(labelKey)}</span>
                  </button>
                );
              })}
            </div>

            {activeProvider.group !== 'free' && (
              <div
                data-translator-provider-chips="true"
                className="flex flex-wrap items-center gap-1"
              >
                {activeGroupProviders.map((opt) => {
                  const selected = opt.id === activeProvider.id;
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      aria-pressed={selected}
                      data-translator-provider-chip={opt.id}
                      onClick={() => handleSelectProvider(opt.id, false)}
                      className={`inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11.5px] font-semibold border transition-colors whitespace-nowrap ${
                        selected
                          ? 'bg-white/16 border-white/25 text-white shadow-sm'
                          : 'bg-white/[0.04] border-white/10 text-white/65 hover:text-white hover:bg-white/10'
                      }`}
                    >
                      {selected && (
                        <span
                          aria-hidden="true"
                          className="w-1.5 h-1.5 rounded-full bg-[var(--toprail-accent)] shrink-0"
                        />
                      )}
                      <span>{getChipLabel(opt)}</span>
                      {opt.legacy && (
                        <span className="text-[10px] font-medium text-white/50">
                          · {t('translator.legacy_preset_badge')}
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>
            )}
          </div>

          {/* Row 2: Contextual Settings for the Active Provider */}
          {engine === 'free_instant' ? (
            <div className="flex items-center gap-2 text-[12px] text-emerald-200/90 py-0.5">
              <span className="w-2 h-2 rounded-full bg-emerald-400 shrink-0" />
              <span>{t('translator.free_instant_note')}</span>
            </div>
          ) : engine === 'local_agent_cli' ? (
            <div className="flex items-center gap-2 text-[12px] text-white/75 py-0.5">
              <span className="w-2 h-2 rounded-full bg-emerald-400 shrink-0" />
              <span>
                {t('translator.local_agent_note', { agent: getChipLabel(activeProvider) })}
              </span>
            </div>
          ) : (
            <div className="flex flex-wrap items-end gap-2">
              {needsKey && (
                <div className="flex flex-col gap-1 flex-1 min-w-[200px]">
                  <div className="flex items-center justify-between gap-2">
                    <span className="inline-flex items-center gap-1 text-[11.5px] font-semibold text-white/60">
                      <KeyRound className="w-3 h-3 text-indigo-300" />
                      {t('translator.api_key_label')}
                    </span>
                    <span
                      className={`text-[11px] font-bold ${
                        hasKey ? 'text-emerald-300' : 'text-amber-300'
                      }`}
                    >
                      {hasKey ? t('translator.api_key_saved') : t('translator.api_key_missing')}
                    </span>
                  </div>
                  <div className="flex items-center gap-1">
                    <input
                      type="password"
                      value={keyDraft}
                      onChange={(e) => setKeyDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' && keyDraft.trim()) {
                          e.preventDefault();
                          void handleSaveApiKey();
                        }
                      }}
                      placeholder={t('translator.api_key_placeholder')}
                      className="flex-1 min-w-0 bg-white/[0.07] border border-white/12 rounded-lg px-2 py-1 text-[12px] text-white placeholder:text-white/35 outline-none"
                    />
                    <button
                      type="button"
                      disabled={!keyDraft.trim()}
                      onClick={() => void handleSaveApiKey()}
                      className="px-2.5 py-1 rounded-lg bg-indigo-400 hover:bg-indigo-300 disabled:opacity-40 text-slate-950 text-[12px] font-bold whitespace-nowrap"
                    >
                      {keySavedFlash ? t('common.copied') : t('translator.save_key')}
                    </button>
                  </div>
                </div>
              )}

              <label className="flex flex-col gap-1 flex-1 min-w-[160px]">
                <span className="text-[11.5px] font-semibold text-white/55">
                  {t('translator.base_url_label')}
                </span>
                <input
                  type="text"
                  value={currentBaseUrlValue}
                  onChange={(e) =>
                    updatePrefs((prev) => setProviderBaseUrl(prev, activeProvider, e.target.value))
                  }
                  onBlur={(e) => {
                    const raw = e.target.value;
                    if (engine === 'ollama_local') {
                      const sanitized = sanitizeEngineBaseUrl('ollama_local', raw);
                      if (raw !== sanitized) {
                        updatePrefs((prev) => setProviderBaseUrl(prev, activeProvider, sanitized));
                      }
                      void refreshOllamaModels(sanitized, true);
                    } else if (raw.trim()) {
                      const sanitized = sanitizeEngineBaseUrl(engine, raw, presetId);
                      if (raw !== sanitized) {
                        updatePrefs((prev) => setProviderBaseUrl(prev, activeProvider, sanitized));
                      }
                    }
                  }}
                  onKeyDown={(e) => {
                    if (engine === 'ollama_local' && e.key === 'Enter') {
                      e.preventDefault();
                      const raw = e.currentTarget.value;
                      const sanitized = sanitizeEngineBaseUrl('ollama_local', raw);
                      if (raw !== sanitized) {
                        updatePrefs((prev) => setProviderBaseUrl(prev, activeProvider, sanitized));
                      }
                      void refreshOllamaModels(sanitized, true);
                    }
                  }}
                  placeholder={activeProvider.defaultBaseUrl}
                  className="bg-white/[0.07] border border-white/12 rounded-lg px-2 py-1 text-[12px] text-white placeholder:text-white/35 outline-none"
                />
              </label>

              {engine === 'ollama_local' ? (
                <div className="flex flex-col gap-1 flex-1 min-w-[190px]">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[11.5px] font-semibold text-white/55">
                      {t('translator.model_label')}
                    </span>
                    <div className="flex items-center gap-1.5">
                      {ollamaModels.length > 0 && (
                        <button
                          type="button"
                          onClick={() => setCustomOllamaModel((v) => !v)}
                          className="text-[11px] font-semibold text-indigo-300 hover:text-indigo-200 transition-colors"
                        >
                          {customOllamaModel
                            ? t('translator.ollama_pick_detected')
                            : t('translator.ollama_custom_model')}
                        </button>
                      )}
                      <button
                        type="button"
                        disabled={ollamaLoading}
                        onClick={() => void refreshOllamaModels(ollamaBaseUrl, true)}
                        aria-label={t('translator.ollama_refresh_models')}
                        title={t('translator.ollama_refresh_models')}
                        className="inline-flex items-center justify-center w-4 h-4 rounded text-white/65 hover:text-white disabled:opacity-45"
                      >
                        <RefreshCw className={`w-3 h-3 ${ollamaLoading ? 'animate-spin' : ''}`} />
                      </button>
                    </div>
                  </div>
                  {ollamaModels.length > 0 && !customOllamaModel ? (
                    <select
                      value={currentOllamaModel || ollamaModels[0].name}
                      onChange={(e) =>
                        updatePrefs((prev) => ({
                          ...prev,
                          models: { ...prev.models, ollama_local: e.target.value },
                        }))
                      }
                      className="bg-white/[0.08] border border-white/12 rounded-lg px-2 py-1 text-[12px] text-white outline-none"
                    >
                      {ollamaModels.map((m) => (
                        <option key={m.name} value={m.name} className="bg-slate-900">
                          {formatOllamaModelLabel(m)}
                        </option>
                      ))}
                    </select>
                  ) : (
                    <input
                      type="text"
                      value={prefs.models.ollama_local ?? ''}
                      onChange={(e) =>
                        updatePrefs((prev) => ({
                          ...prev,
                          models: { ...prev.models, ollama_local: e.target.value },
                        }))
                      }
                      placeholder={t('translator.ollama_model_placeholder')}
                      className="bg-white/[0.07] border border-white/12 rounded-lg px-2 py-1 text-[12px] text-white placeholder:text-white/35 outline-none"
                    />
                  )}
                </div>
              ) : (
                activeProvider.defaultModel && (
                  <label className="flex flex-col gap-1 min-w-[140px]">
                    <span className="text-[11.5px] font-semibold text-white/55">
                      {t('translator.model_label')}
                    </span>
                    <input
                      type="text"
                      value={currentModelValue}
                      onChange={(e) =>
                        updatePrefs((prev) => setProviderModel(prev, activeProvider, e.target.value))
                      }
                      placeholder={activeProvider.defaultModel}
                      className="bg-white/[0.07] border border-white/12 rounded-lg px-2 py-1 text-[12px] text-white placeholder:text-white/35 outline-none"
                    />
                  </label>
                )
              )}
            </div>
          )}
        </div>
      )}

      {/* Side-by-side input / output */}
      <div className="grid grid-cols-2 gap-2.5 flex-1 min-h-0">
        <div className="flex flex-col rounded-xl toprail-tile p-2.5 gap-2 min-h-0">
          <textarea
            ref={inputRef}
            data-translator-input="true"
            value={sourceText}
            onChange={(e) => {
              setSourceText(e.target.value);
              if (translationError) clearTranslationError();
            }}
            onCompositionStart={() => {
              isComposingRef.current = true;
            }}
            onCompositionEnd={() => {
              isComposingRef.current = false;
            }}
            onKeyDown={(e) => {
              if (e.key === 'Escape' && compact && onClose) {
                e.preventDefault();
                onClose();
                return;
              }
              const nativeComposing =
                e.nativeEvent.isComposing || isComposingRef.current || e.keyCode === 229;
              if (e.key === 'Enter' && !e.shiftKey && !nativeComposing) {
                e.preventDefault();
                void runTranslate();
              }
            }}
            placeholder={t('translator.source_placeholder')}
            className="flex-1 w-full bg-transparent text-[14.5px] text-white placeholder:text-white/35 resize-none outline-none leading-relaxed toprail-scroll"
          />
          <div className="flex items-center justify-between gap-1.5 shrink-0">
            <div className="flex items-center gap-1 min-w-0">
              <button
                type="button"
                onClick={() => void handlePaste()}
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 text-[12px] font-semibold text-white/80 whitespace-nowrap"
              >
                <ClipboardPaste className="w-3 h-3 shrink-0" />
                <span>{t('translator.paste_and_translate')}</span>
              </button>
              <button
                type="button"
                disabled={capturingOcr}
                onClick={() => void handleScreenshotOcr()}
                aria-label={t('translator.screenshot_ocr')}
                title={t('translator.screenshot_ocr')}
                data-translator-ocr="true"
                className="w-6 h-6 rounded-full bg-white/10 hover:bg-white/18 disabled:opacity-50 flex items-center justify-center text-white/80 hover:text-white transition-colors shrink-0"
              >
                {capturingOcr ? (
                  <Loader2 className="w-3 h-3 animate-spin" />
                ) : (
                  <ScanText className="w-3.5 h-3.5" />
                )}
              </button>
              {sourceText.length > 0 && (
                <button
                  type="button"
                  onClick={handleClear}
                  aria-label={t('translator.clear_input')}
                  title={t('translator.clear_input')}
                  className="w-6 h-6 rounded-full bg-white/[0.08] hover:bg-white/16 flex items-center justify-center text-white/60 hover:text-white shrink-0"
                >
                  <X className="w-3 h-3" />
                </button>
              )}
              <span className="text-[11px] text-white/35 tabular-nums truncate hidden sm:inline">
                {t('translator.enter_hint')}
              </span>
            </div>

            <button
              type="button"
              disabled={translating || !sourceText.trim()}
              onClick={() => void runTranslate()}
              className="inline-flex items-center gap-1 px-3 py-1 rounded-full bg-indigo-400 hover:bg-indigo-300 disabled:opacity-45 text-slate-950 text-[12.5px] font-bold transition-colors whitespace-nowrap shrink-0"
            >
              <Send className="w-3 h-3 shrink-0" />
              <span>
                {translating ? t('translator.translating') : t('translator.translate_action')}
              </span>
            </button>
          </div>
        </div>

        <div className="flex flex-col rounded-xl toprail-tile p-2.5 gap-2 min-h-0">
          <div className="flex-1 overflow-y-auto toprail-scroll text-[14.5px] leading-relaxed">
            {translationError ? (
              <div
                data-translator-error="true"
                role="alert"
                className="flex flex-col gap-2 rounded-lg bg-amber-400/10 border border-amber-400/25 p-2 text-[12.5px] text-amber-200"
              >
                <div className="flex items-start gap-1.5">
                  <AlertTriangle className="w-3.5 h-3.5 text-amber-300 shrink-0 mt-0.5" />
                  <span className="break-words">
                    {engine === 'local_agent_cli'
                      ? t(cliTranslationIssue(translationError), { agent: getChipLabel(activeProvider) })
                      : isInvalidBaseUrlError
                        ? t('translator.invalid_base_url_hint')
                        : translationError}
                  </span>
                </div>
                <div className="flex flex-wrap items-center gap-1.5">
                  {engine === 'local_agent_cli' && (
                    <button
                      type="button"
                      disabled={translating || !sourceText.trim()}
                      onClick={() => void runTranslate()}
                      className="px-2 py-0.5 rounded-full bg-indigo-400/25 hover:bg-indigo-400/35 text-indigo-100 text-[11.5px] font-semibold disabled:opacity-50"
                    >
                      {t('translator.cli_retry', { agent: getChipLabel(activeProvider) })}
                    </button>
                  )}
                  {isInvalidBaseUrlError && (
                    <button
                      type="button"
                      onClick={handleResetBaseUrlAndRetry}
                      className="px-2 py-0.5 rounded-full bg-indigo-400/25 hover:bg-indigo-400/35 text-indigo-100 text-[11.5px] font-semibold"
                    >
                      {t('translator.reset_base_url_retry')}
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => setConfigOpen(true)}
                    className="px-2 py-0.5 rounded-full bg-amber-400/20 hover:bg-amber-400/30 text-amber-100 text-[11.5px] font-semibold"
                  >
                    {t('translator.engine_settings')}
                  </button>
                  {engine !== 'free_instant' && (
                    <button
                      type="button"
                      onClick={() => {
                        handleSelectProvider('instant_free', false);
                        void runTranslate(sourceText, 'free_instant', null, 'instant_free');
                      }}
                      className="px-2 py-0.5 rounded-full bg-emerald-400/20 hover:bg-emerald-400/30 text-emerald-100 text-[11.5px] font-semibold"
                    >
                      {t('translator.switch_to_free')}
                    </button>
                  )}
                  {engine !== 'local_agent_cli' && (
                    <button
                      type="button"
                      onClick={() => {
                        const targetCli = prefs.cliPreset || 'local_claude';
                        handleSelectProvider(targetCli, false);
                        void runTranslate(sourceText, 'local_agent_cli', null, targetCli);
                      }}
                      className="px-2 py-0.5 rounded-full bg-white/12 hover:bg-white/20 text-white/90 text-[11.5px] font-semibold"
                    >
                      {t('translator.switch_to_cli')}
                    </button>
                  )}
                </div>
              </div>
            ) : outputText ? (
              <button
                type="button"
                onClick={() => void handleCopy()}
                title={t('translator.click_to_copy')}
                className="w-full text-start text-white/95 hover:text-white whitespace-pre-wrap select-text transition-colors"
              >
                {outputText}
              </button>
            ) : (
              <span className="text-white/35">{t('translator.result_placeholder')}</span>
            )}
          </div>

          <div className="flex items-center justify-between gap-2 shrink-0">
            <div className="min-w-0">
              {detectedLang && (
                <span className="text-[11.5px] font-semibold text-indigo-300/90 truncate">
                  {t('translator.detected_badge', {
                    lang: t(`translator.langs.${detectedLang}`, { defaultValue: detectedLang }),
                  })}
                </span>
              )}
            </div>

            <div className="flex items-center gap-1.5 shrink-0">
              <button
                type="button"
                onClick={() =>
                  void updateSettings({ translator_auto_copy: !settings.translator_auto_copy })
                }
                title={t('translator.auto_copy_hint')}
                className={`inline-flex items-center gap-1 px-2 py-1 rounded-full text-[11.5px] font-semibold transition-colors whitespace-nowrap ${
                  settings.translator_auto_copy
                    ? 'bg-emerald-400/20 text-emerald-200 border border-emerald-400/35'
                    : 'bg-white/8 text-white/60 hover:text-white/90 hover:bg-white/14'
                }`}
              >
                <Check className="w-2.5 h-2.5" />
                <span>{t('translator.auto_copy')}</span>
              </button>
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
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 disabled:opacity-35 text-[12.5px] font-semibold text-white/85 whitespace-nowrap"
              >
                {copied ? (
                  <Check className="w-3 h-3 text-emerald-400" />
                ) : (
                  <Copy className="w-3 h-3" />
                )}
                <span>{copied ? t('common.copied') : t('common.copy')}</span>
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* Clickable recent history pills */}
      {translations.length > 0 && (
        <div className="flex items-center gap-1.5 overflow-x-auto toprail-scroll shrink-0 pb-0.5">
          <span className="text-[11.5px] font-semibold text-white/45 shrink-0">
            {t('translator.recent_history')}:
          </span>
          {translations.slice(0, 6).map((item) => (
            <div
              key={item.id}
              className="group inline-flex items-center gap-1 pl-2 pr-1 py-0.5 rounded-full bg-white/[0.07] hover:bg-white/[0.14] text-[12px] text-white/75 shrink-0 max-w-[200px]"
            >
              <button
                type="button"
                onClick={() => {
                  setSourceText(item.source_text);
                  setOutputText(item.translated_text);
                  setDetectedLang(item.detected_source_lang);
                  setTargetLang(item.target_lang);
                  clearTranslationError();
                }}
                className="truncate text-start"
              >
                {item.source_text}
              </button>
              <button
                type="button"
                onClick={() => deleteTranslationEntry(item.id)}
                aria-label={t('common.delete')}
                className="p-0.5 rounded-full text-white/35 hover:text-rose-300 opacity-60 group-hover:opacity-100 transition-opacity shrink-0"
              >
                <X className="w-2.5 h-2.5" />
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
