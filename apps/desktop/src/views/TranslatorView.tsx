import { useCallback, useEffect, useRef, useState } from 'react';
import {
  AlertTriangle,
  AppWindow,
  ArrowLeftRight,
  Check,
  ClipboardPaste,
  Copy,
  KeyRound,
  PanelTop,
  RefreshCw,
  Send,
  Settings2,
  Volume2,
  X,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { tauriBridge } from '@/lib/tauriBridge';
import { useHudStore } from '@/stores/hudStore';
import type { OllamaModelInfo, TranslationEngineKind } from '@/types/protocol';

interface ViewProps {
  compact?: boolean;
  onClose?: () => void;
}

const ENGINES: readonly TranslationEngineKind[] = [
  'free_instant',
  'open_ai_compatible',
  'anthropic_api',
  'gemini_api',
  'ollama_local',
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

const LOCAL_CLI_PRESETS = ['local_claude', 'local_codex', 'local_gemini'] as const;

const OPENAI_COMPAT_PRESETS: ReadonlyArray<{
  id: string;
  label: string;
  baseUrl: string;
  model: string;
  needsKey: boolean;
}> = [
  { id: 'openai', label: 'OpenAI', baseUrl: 'https://api.openai.com/v1', model: 'gpt-4o-mini', needsKey: true },
  { id: 'deepseek', label: 'DeepSeek', baseUrl: 'https://api.deepseek.com/v1', model: 'deepseek-chat', needsKey: true },
  { id: 'openrouter', label: 'OpenRouter', baseUrl: 'https://openrouter.ai/api/v1', model: 'openai/gpt-4o-mini', needsKey: true },
  { id: 'lm_studio', label: 'LM Studio', baseUrl: 'http://localhost:1234/v1', model: 'local-model', needsKey: false },
];

interface StoredTranslatorPrefs {
  engine: TranslationEngineKind;
  openAiPreset: string;
  cliPreset: string;
  baseUrls: Partial<Record<TranslationEngineKind, string>>;
  models: Partial<Record<TranslationEngineKind, string>>;
}

const PREFS_STORAGE_KEY_V1 = 'toprail_translator_prefs_v1';
const PREFS_STORAGE_KEY = 'toprail_translator_prefs_v2';

function loadPrefs(): StoredTranslatorPrefs {
  try {
    const raw = localStorage.getItem(PREFS_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<StoredTranslatorPrefs>;
      return {
        engine:
          parsed.engine && ENGINES.includes(parsed.engine) ? parsed.engine : 'free_instant',
        openAiPreset: parsed.openAiPreset || 'openai',
        cliPreset: parsed.cliPreset || 'local_claude',
        baseUrls: parsed.baseUrls ?? {},
        models: parsed.models ?? {},
      };
    }
    // Migrate custom baseUrls/models from v1 while upgrading default engine to zero-config free_instant.
    const legacyRaw = localStorage.getItem(PREFS_STORAGE_KEY_V1);
    if (legacyRaw) {
      const legacy = JSON.parse(legacyRaw) as Partial<StoredTranslatorPrefs>;
      const migrated: StoredTranslatorPrefs = {
        engine: 'free_instant',
        openAiPreset: 'openai',
        cliPreset:
          legacy.cliPreset && legacy.cliPreset.startsWith('local_')
            ? legacy.cliPreset
            : 'local_claude',
        baseUrls: legacy.baseUrls ?? {},
        models: legacy.models ?? {},
      };
      localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(migrated));
      return migrated;
    }
  } catch {
    // ignore storage errors in restricted contexts
  }
  return {
    engine: 'free_instant',
    openAiPreset: 'openai',
    cliPreset: 'local_claude',
    baseUrls: {},
    models: {},
  };
}

function savePrefs(prefs: StoredTranslatorPrefs) {
  try {
    localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // ignore storage errors
  }
}

function presetIdForEngine(
  engine: TranslationEngineKind,
  cliPreset: string,
  openAiPreset = 'openai',
): string {
  switch (engine) {
    case 'free_instant':
      return 'instant_free';
    case 'open_ai_compatible':
      return openAiPreset || 'openai';
    case 'anthropic_api':
      return 'anthropic';
    case 'gemini_api':
      return 'gemini';
    case 'ollama_local':
      return 'ollama';
    case 'deep_l':
      return 'deepl';
    case 'libre_translate':
      return 'libretranslate';
    case 'local_agent_cli':
      return cliPreset || 'local_claude';
  }
}

function engineNeedsApiKey(engine: TranslationEngineKind, openAiPreset = 'openai'): boolean {
  if (engine === 'open_ai_compatible') {
    const found = OPENAI_COMPAT_PRESETS.find((p) => p.id === openAiPreset);
    return found ? found.needsKey : true;
  }
  return (
    engine === 'anthropic_api' ||
    engine === 'gemini_api' ||
    engine === 'deep_l'
  );
}

function defaultBaseUrlHint(engine: TranslationEngineKind, openAiPreset = 'openai'): string {
  switch (engine) {
    case 'free_instant':
      return '';
    case 'ollama_local':
      return 'http://localhost:11434/v1';
    case 'open_ai_compatible':
      return (
        OPENAI_COMPAT_PRESETS.find((p) => p.id === openAiPreset)?.baseUrl ??
        'https://api.openai.com/v1'
      );
    case 'anthropic_api':
      return 'https://api.anthropic.com';
    case 'gemini_api':
      return 'https://generativelanguage.googleapis.com';
    case 'deep_l':
      return 'https://api-free.deepl.com/v2';
    case 'libre_translate':
      return 'http://localhost:5000';
    case 'local_agent_cli':
      return '';
  }
}

function defaultModelHint(engine: TranslationEngineKind, openAiPreset = 'openai'): string {
  switch (engine) {
    case 'ollama_local':
      return 'qwen2.5:7b';
    case 'open_ai_compatible':
      return OPENAI_COMPAT_PRESETS.find((p) => p.id === openAiPreset)?.model ?? 'gpt-4o-mini';
    case 'anthropic_api':
      return 'claude-3-5-haiku-latest';
    case 'gemini_api':
      return 'gemini-2.5-flash';
    default:
      return '';
  }
}

const DEFAULT_OLLAMA_BASE_URL = 'http://localhost:11434/v1';

function sanitizeEngineBaseUrl(
  engine: TranslationEngineKind,
  rawUrl: string | undefined | null,
  openAiPreset = 'openai',
): string {
  const fallback = defaultBaseUrlHint(engine, openAiPreset);
  if (!fallback) return '';

  const trimmed = (rawUrl ?? '').trim();
  if (!trimmed) return fallback;

  // Reject whitespace or ASCII control characters (e.g. accidental sentence or multiline paste).
  // eslint-disable-next-line no-control-regex
  if (/[\s\x00-\x1f\x7f]/.test(trimmed)) {
    return fallback;
  }

  let candidate: string;
  const schemeMatch = /^([a-zA-Z][a-zA-Z0-9+.-]*):\/\//.exec(trimmed);
  if (schemeMatch) {
    const scheme = schemeMatch[1].toLowerCase();
    if (scheme !== 'http' && scheme !== 'https') {
      return fallback;
    }
    candidate = `${scheme}://${trimmed.slice(schemeMatch[0].length)}`;
  } else if (engine === 'ollama_local' && trimmed.startsWith(':')) {
    candidate = `http://127.0.0.1${trimmed}`;
  } else {
    const hostPart = trimmed.split('/')[0] ?? '';
    const looksLikeHost =
      hostPart.length > 0 &&
      (hostPart.includes('.') ||
        hostPart.includes(':') ||
        hostPart.toLowerCase() === 'localhost');
    if (!looksLikeHost) {
      return fallback;
    }

    const lower = trimmed.toLowerCase();
    const isLocalOrPrivate =
      lower === 'localhost' ||
      lower.startsWith('localhost:') ||
      lower.startsWith('localhost/') ||
      lower.startsWith('127.') ||
      lower === '::1' ||
      lower.startsWith('::1/') ||
      lower.startsWith('[::1]') ||
      lower === '0.0.0.0' ||
      lower.startsWith('0.0.0.0:') ||
      lower.startsWith('0.0.0.0/') ||
      lower.startsWith('192.168.') ||
      lower.startsWith('10.');

    if (lower === '::1') {
      candidate = 'http://[::1]';
    } else if (lower.startsWith('::1/')) {
      candidate = `http://[::1]${trimmed.slice(3)}`;
    } else {
      candidate = `${isLocalOrPrivate ? 'http://' : 'https://'}${trimmed}`;
    }
  }

  try {
    const parsed = new URL(candidate);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
      return fallback;
    }
    const host = parsed.hostname.toLowerCase();
    if (!host) {
      return fallback;
    }
    // Guard against accidentally pasting a HuggingFace GGUF model tag into Ollama's Base URL.
    if (engine === 'ollama_local' && host === 'hf.co') {
      return fallback;
    }
    const validHost =
      host === 'localhost' ||
      host.endsWith('.localhost') ||
      host.includes('.') ||
      host.includes(':');
    if (!validHost) {
      return fallback;
    }
    return candidate.replace(/\/+$/, '');
  } catch {
    return fallback;
  }
}

function pickBestOllamaModel(models: OllamaModelInfo[]): string | null {
  if (models.length === 0) return null;
  const translationFocused = models.find((m) => /mt|translat/i.test(m.name));
  return translationFocused?.name ?? models[0].name;
}

function formatOllamaModelLabel(model: OllamaModelInfo): string {
  const details = [model.parameter_size, model.quantization_level].filter(
    (s): s is string => Boolean(s && s.trim()),
  );
  return details.length > 0 ? `${model.name} (${details.join(' · ')})` : model.name;
}

function looksChinese(text: string): boolean {
  const cjk = text.match(/[\u4e00-\u9fff]/g)?.length ?? 0;
  return cjk >= 1 && cjk / Math.max(1, text.replace(/\s+/g, '').length) >= 0.2;
}

function looksJapanese(text: string): boolean {
  return /[\u3040-\u30ff]/.test(text);
}

function looksKorean(text: string): boolean {
  return /[\uac00-\ud7af]/.test(text);
}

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
  const [configOpen, setConfigOpen] = useState(false);
  const [hasKey, setHasKey] = useState(false);
  const [keyDraft, setKeyDraft] = useState('');
  const [keySavedFlash, setKeySavedFlash] = useState(false);
  const [ollamaModels, setOllamaModels] = useState<OllamaModelInfo[]>([]);
  const [ollamaLoading, setOllamaLoading] = useState(false);
  const [ollamaFetched, setOllamaFetched] = useState(false);
  const [customOllamaModel, setCustomOllamaModel] = useState(false);
  const ollamaFetchSeqRef = useRef(0);

  const engine = prefs.engine;
  const presetId = presetIdForEngine(engine, prefs.cliPreset, prefs.openAiPreset);
  const needsKey = engineNeedsApiKey(engine, prefs.openAiPreset);
  const ollamaBaseUrl = sanitizeEngineBaseUrl('ollama_local', prefs.baseUrls.ollama_local);
  const currentOllamaModel = prefs.models.ollama_local?.trim() || '';

  // Auto-focus source textarea cleanly when opened or re-triggered via global shortcut (Alt+A).
  useEffect(() => {
    if (configOpen) return;
    const id = requestAnimationFrame(() => {
      inputRef.current?.focus();
    });
    return () => cancelAnimationFrame(id);
  }, [configOpen, translatorFocusSeq]);

  // Query OS keyring presence whenever active engine or preset changes.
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

  const updatePrefs = useCallback((updater: (prev: StoredTranslatorPrefs) => StoredTranslatorPrefs) => {
    setPrefs((prev) => {
      const next = updater(prev);
      savePrefs(next);
      return next;
    });
  }, []);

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
    ) => {
      const text = (overrideText ?? sourceText).trim();
      if (!text) return;
      const activeEngine = overrideEngine ?? engine;
      const activePreset = presetIdForEngine(activeEngine, prefs.cliPreset, prefs.openAiPreset);
      const effTarget = resolveEffectiveTarget(text);
      if (effTarget !== targetLang) {
        setTargetLang(effTarget);
      }
      const rawBaseUrl =
        overrideBaseUrl !== undefined ? overrideBaseUrl : prefs.baseUrls[activeEngine];
      let sanitizedBaseUrl: string | null = null;
      if (activeEngine !== 'free_instant' && activeEngine !== 'local_agent_cli') {
        if (rawBaseUrl && rawBaseUrl.trim()) {
          sanitizedBaseUrl = sanitizeEngineBaseUrl(activeEngine, rawBaseUrl, prefs.openAiPreset);
        } else if (activeEngine === 'ollama_local') {
          sanitizedBaseUrl = DEFAULT_OLLAMA_BASE_URL;
        }
      }
      if (
        overrideBaseUrl === undefined &&
        sanitizedBaseUrl &&
        (rawBaseUrl ?? '') !== sanitizedBaseUrl &&
        (activeEngine === 'ollama_local' || Boolean(rawBaseUrl?.trim()))
      ) {
        updatePrefs((prev) => ({
          ...prev,
          baseUrls: { ...prev.baseUrls, [activeEngine]: sanitizedBaseUrl },
        }));
      }
      const res = await translate({
        text,
        source_lang: sourceLang === 'auto' ? null : sourceLang,
        target_lang: effTarget,
        engine: activeEngine,
        preset_id: activePreset,
        base_url: sanitizedBaseUrl,
        model: prefs.models[activeEngine]?.trim() || null,
      });
      if (res) {
        setOutputText(res.translated_text);
        setDetectedLang(res.detected_source_lang);
        if (res.target_lang && res.target_lang !== targetLang) {
          setTargetLang(res.target_lang);
        }
      }
    },
    [
      engine,
      prefs.baseUrls,
      prefs.cliPreset,
      prefs.models,
      prefs.openAiPreset,
      resolveEffectiveTarget,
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

  const handleClear = () => {
    setSourceText('');
    setOutputText('');
    setDetectedLang(null);
    clearTranslationError();
    inputRef.current?.focus();
  };

  const handleSwap = () => {
    const nextSource = targetLang;
    const nextTarget = sourceLang === 'auto' ? (detectedLang ?? (targetLang === 'en' ? 'zh-CN' : 'en')) : sourceLang;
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
    const defaultUrl = defaultBaseUrlHint(engine, prefs.openAiPreset);
    updatePrefs((prev) => ({
      ...prev,
      baseUrls: {
        ...prev.baseUrls,
        [engine]: engine === 'ollama_local' ? DEFAULT_OLLAMA_BASE_URL : defaultUrl,
      },
    }));
    clearTranslationError();
    if (engine === 'ollama_local') {
      void refreshOllamaModels(DEFAULT_OLLAMA_BASE_URL, true);
    }
    if (sourceText.trim()) {
      void runTranslate(sourceText, engine, defaultUrl || null);
    }
  };

  const isOverlayMode = settings.overlay_mode === 'centered_overlay';
  const isInvalidBaseUrlError = Boolean(
    translationError && translationError.includes('invalid_translation_base_url'),
  );

  return (
    <div className={`flex flex-col h-full w-full text-start ${compact ? 'px-4 py-3 gap-2' : 'gap-3'}`}>
      {/* Header controls bar */}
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
            className="w-7 h-7 rounded-full bg-white/10 hover:bg-white/18 flex items-center justify-center text-white/80 transition-colors"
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
            onChange={(e) => {
              const next = e.target.value as TranslationEngineKind;
              const nextPreset = presetIdForEngine(next, prefs.cliPreset, prefs.openAiPreset);
              updatePrefs((prev) => ({ ...prev, engine: next }));
              void updateSettings({ translator_preset: nextPreset });
              clearTranslationError();
            }}
            aria-label={t('translator.engine_label')}
            className="bg-white/[0.08] border border-white/12 rounded-xl px-2.5 py-1 text-[11px] font-semibold text-indigo-200 outline-none"
          >
            {ENGINES.map((eng) => (
              <option key={eng} value={eng} className="bg-slate-900">
                {t(`translator.engines.${eng}`)}
              </option>
            ))}
          </select>

          <button
            type="button"
            onClick={() => void handleTogglePlacement()}
            title={
              isOverlayMode
                ? t('translator.placement_inline')
                : t('translator.placement_overlay')
            }
            className={`inline-flex items-center gap-1 px-2 py-1 rounded-full text-[10.5px] font-semibold transition-colors ${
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
          className="flex flex-wrap items-center justify-between gap-2 px-2.5 py-1.5 rounded-xl bg-white/[0.05] border border-white/10 shrink-0 text-[11px]"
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
              className={`text-[10.5px] font-semibold whitespace-nowrap ${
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
                className="flex-1 min-w-[140px] max-w-[320px] bg-white/[0.08] border border-white/12 rounded-lg px-2 py-0.5 text-[11px] font-medium text-white outline-none truncate"
              >
                {ollamaModels.map((m) => (
                  <option key={m.name} value={m.name} className="bg-slate-900">
                    {formatOllamaModelLabel(m)}
                  </option>
                ))}
              </select>
            )}

            {customOllamaModel && currentOllamaModel && (
              <span className="text-[10.5px] text-indigo-200/90 font-mono truncate max-w-[200px]">
                {currentOllamaModel}
              </span>
            )}
          </div>

          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onClick={() => setConfigOpen((v) => !v)}
              title={t('translator.base_url_label')}
              className="px-2 py-0.5 rounded-md bg-white/[0.06] hover:bg-white/[0.12] text-[10px] font-mono text-white/60 hover:text-white/85 transition-colors truncate max-w-[185px]"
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

      {/* Collapsible inline Engine / Free Instant / BYOK Keyring / Ollama / Local CLI config panel */}
      {configOpen && (
        <div
          data-translator-config="true"
          className="rounded-xl bg-white/[0.06] border border-white/12 p-2.5 flex flex-wrap items-end gap-2 shrink-0 text-[11px]"
        >
          {engine === 'free_instant' ? (
            <div className="flex items-center gap-2 text-[11px] text-emerald-200/90 py-0.5">
              <span className="w-2 h-2 rounded-full bg-emerald-400 shrink-0" />
              <span>{t('translator.free_instant_note')}</span>
            </div>
          ) : engine === 'local_agent_cli' ? (
            <label className="flex flex-col gap-1 min-w-[140px]">
              <span className="text-[10px] font-semibold text-white/55">
                {t('translator.cli_tool_label')}
              </span>
              <select
                value={prefs.cliPreset}
                onChange={(e) => {
                  const cliPreset = e.target.value;
                  updatePrefs((prev) => ({ ...prev, cliPreset }));
                  void updateSettings({ translator_preset: cliPreset });
                }}
                className="bg-white/[0.08] border border-white/12 rounded-lg px-2 py-1 text-[11px] text-white outline-none"
              >
                {LOCAL_CLI_PRESETS.map((cli) => (
                  <option key={cli} value={cli} className="bg-slate-900">
                    {cli.replace(/^local_/, '')}
                  </option>
                ))}
              </select>
            </label>
          ) : (
            <>
              {engine === 'open_ai_compatible' && (
                <label className="flex flex-col gap-1 min-w-[125px]">
                  <span className="text-[10px] font-semibold text-white/55">
                    {t('translator.preset_label')}
                  </span>
                  <select
                    value={prefs.openAiPreset}
                    onChange={(e) => {
                      const nextPreset = e.target.value;
                      updatePrefs((prev) => ({ ...prev, openAiPreset: nextPreset }));
                      void updateSettings({ translator_preset: nextPreset });
                    }}
                    className="bg-white/[0.08] border border-white/12 rounded-lg px-2 py-1 text-[11px] text-white outline-none"
                  >
                    {OPENAI_COMPAT_PRESETS.map((p) => (
                      <option key={p.id} value={p.id} className="bg-slate-900">
                        {p.label}
                      </option>
                    ))}
                  </select>
                </label>
              )}

              {needsKey && (
                <div className="flex flex-col gap-1 flex-1 min-w-[200px]">
                  <div className="flex items-center justify-between gap-2">
                    <span className="inline-flex items-center gap-1 text-[10px] font-semibold text-white/60">
                      <KeyRound className="w-3 h-3 text-indigo-300" />
                      {t('translator.api_key_label')}
                    </span>
                    <span
                      className={`text-[9.5px] font-bold ${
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
                      className="flex-1 min-w-0 bg-white/[0.07] border border-white/12 rounded-lg px-2 py-1 text-[11px] text-white placeholder:text-white/35 outline-none"
                    />
                    <button
                      type="button"
                      disabled={!keyDraft.trim()}
                      onClick={() => void handleSaveApiKey()}
                      className="px-2.5 py-1 rounded-lg bg-indigo-400 hover:bg-indigo-300 disabled:opacity-40 text-slate-950 text-[10.5px] font-bold whitespace-nowrap"
                    >
                      {keySavedFlash ? t('common.copied') : t('translator.save_key')}
                    </button>
                  </div>
                </div>
              )}

              <label className="flex flex-col gap-1 flex-1 min-w-[160px]">
                <span className="text-[10px] font-semibold text-white/55">
                  {t('translator.base_url_label')}
                </span>
                <input
                  type="text"
                  value={prefs.baseUrls[engine] ?? ''}
                  onChange={(e) =>
                    updatePrefs((prev) => ({
                      ...prev,
                      baseUrls: { ...prev.baseUrls, [engine]: e.target.value },
                    }))
                  }
                  onBlur={(e) => {
                    const raw = e.target.value;
                    if (engine === 'ollama_local') {
                      const sanitized = sanitizeEngineBaseUrl('ollama_local', raw);
                      if (raw !== sanitized) {
                        updatePrefs((prev) => ({
                          ...prev,
                          baseUrls: { ...prev.baseUrls, ollama_local: sanitized },
                        }));
                      }
                      void refreshOllamaModels(sanitized, true);
                    } else if (raw.trim()) {
                      const sanitized = sanitizeEngineBaseUrl(engine, raw, prefs.openAiPreset);
                      if (raw !== sanitized) {
                        updatePrefs((prev) => ({
                          ...prev,
                          baseUrls: { ...prev.baseUrls, [engine]: sanitized },
                        }));
                      }
                    }
                  }}
                  onKeyDown={(e) => {
                    if (engine === 'ollama_local' && e.key === 'Enter') {
                      e.preventDefault();
                      const raw = e.currentTarget.value;
                      const sanitized = sanitizeEngineBaseUrl('ollama_local', raw);
                      if (raw !== sanitized) {
                        updatePrefs((prev) => ({
                          ...prev,
                          baseUrls: { ...prev.baseUrls, ollama_local: sanitized },
                        }));
                      }
                      void refreshOllamaModels(sanitized, true);
                    }
                  }}
                  placeholder={defaultBaseUrlHint(engine, prefs.openAiPreset)}
                  className="bg-white/[0.07] border border-white/12 rounded-lg px-2 py-1 text-[11px] text-white placeholder:text-white/35 outline-none"
                />
              </label>

              {engine === 'ollama_local' ? (
                <div className="flex flex-col gap-1 flex-1 min-w-[190px]">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[10px] font-semibold text-white/55">
                      {t('translator.model_label')}
                    </span>
                    <div className="flex items-center gap-1.5">
                      {ollamaModels.length > 0 && (
                        <button
                          type="button"
                          onClick={() => setCustomOllamaModel((v) => !v)}
                          className="text-[9.5px] font-semibold text-indigo-300 hover:text-indigo-200 transition-colors"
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
                      className="bg-white/[0.08] border border-white/12 rounded-lg px-2 py-1 text-[11px] text-white outline-none"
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
                      className="bg-white/[0.07] border border-white/12 rounded-lg px-2 py-1 text-[11px] text-white placeholder:text-white/35 outline-none"
                    />
                  )}
                </div>
              ) : (
                defaultModelHint(engine, prefs.openAiPreset) && (
                  <label className="flex flex-col gap-1 min-w-[130px]">
                    <span className="text-[10px] font-semibold text-white/55">
                      {t('translator.model_label')}
                    </span>
                    <input
                      type="text"
                      value={prefs.models[engine] ?? ''}
                      onChange={(e) =>
                        updatePrefs((prev) => ({
                          ...prev,
                          models: { ...prev.models, [engine]: e.target.value },
                        }))
                      }
                      placeholder={defaultModelHint(engine, prefs.openAiPreset)}
                      className="bg-white/[0.07] border border-white/12 rounded-lg px-2 py-1 text-[11px] text-white placeholder:text-white/35 outline-none"
                    />
                  </label>
                )
              )}
            </>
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
            className="flex-1 w-full bg-transparent text-[12.5px] text-white placeholder:text-white/35 resize-none outline-none leading-relaxed toprail-scroll"
          />
          <div className="flex items-center justify-between gap-1.5 shrink-0">
            <div className="flex items-center gap-1 min-w-0">
              <button
                type="button"
                onClick={() => void handlePaste()}
                className="inline-flex items-center gap-1 px-2 py-1 rounded-full bg-white/10 hover:bg-white/18 text-[10.5px] font-semibold text-white/80 whitespace-nowrap"
              >
                <ClipboardPaste className="w-3 h-3 shrink-0" />
                <span>{t('translator.paste_and_translate')}</span>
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
              <span className="text-[9.5px] text-white/35 tabular-nums truncate hidden sm:inline">
                {t('translator.enter_hint')}
              </span>
            </div>

            <button
              type="button"
              disabled={translating || !sourceText.trim()}
              onClick={() => void runTranslate()}
              className="inline-flex items-center gap-1 px-3 py-1 rounded-full bg-indigo-400 hover:bg-indigo-300 disabled:opacity-45 text-slate-950 text-[11px] font-bold transition-colors whitespace-nowrap shrink-0"
            >
              <Send className="w-3 h-3 shrink-0" />
              <span>
                {translating ? t('translator.translating') : t('translator.translate_action')}
              </span>
            </button>
          </div>
        </div>

        <div className="flex flex-col rounded-xl toprail-tile p-2.5 gap-2 min-h-0">
          <div className="flex-1 overflow-y-auto toprail-scroll text-[12.5px] leading-relaxed">
            {translationError ? (
              <div
                data-translator-error="true"
                className="flex flex-col gap-2 rounded-lg bg-amber-400/10 border border-amber-400/25 p-2 text-[11px] text-amber-200"
              >
                <div className="flex items-start gap-1.5">
                  <AlertTriangle className="w-3.5 h-3.5 text-amber-300 shrink-0 mt-0.5" />
                  <span className="break-words">
                    {isInvalidBaseUrlError
                      ? t('translator.invalid_base_url_hint')
                      : translationError}
                  </span>
                </div>
                <div className="flex flex-wrap items-center gap-1.5">
                  {isInvalidBaseUrlError && (
                    <button
                      type="button"
                      onClick={handleResetBaseUrlAndRetry}
                      className="px-2 py-0.5 rounded-full bg-indigo-400/25 hover:bg-indigo-400/35 text-indigo-100 text-[10px] font-semibold"
                    >
                      {t('translator.reset_base_url_retry')}
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => setConfigOpen(true)}
                    className="px-2 py-0.5 rounded-full bg-amber-400/20 hover:bg-amber-400/30 text-amber-100 text-[10px] font-semibold"
                  >
                    {t('translator.engine_settings')}
                  </button>
                  {engine !== 'free_instant' && (
                    <button
                      type="button"
                      onClick={() => {
                        updatePrefs((prev) => ({ ...prev, engine: 'free_instant' }));
                        void updateSettings({ translator_preset: 'instant_free' });
                        clearTranslationError();
                        void runTranslate(sourceText, 'free_instant');
                      }}
                      className="px-2 py-0.5 rounded-full bg-emerald-400/20 hover:bg-emerald-400/30 text-emerald-100 text-[10px] font-semibold"
                    >
                      {t('translator.switch_to_free')}
                    </button>
                  )}
                  {engine !== 'local_agent_cli' && (
                    <button
                      type="button"
                      onClick={() => {
                        updatePrefs((prev) => ({ ...prev, engine: 'local_agent_cli' }));
                        void updateSettings({ translator_preset: prefs.cliPreset });
                        clearTranslationError();
                        void runTranslate(sourceText, 'local_agent_cli');
                      }}
                      className="px-2 py-0.5 rounded-full bg-white/12 hover:bg-white/20 text-white/90 text-[10px] font-semibold"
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
                <span className="text-[10px] font-semibold text-indigo-300/90 truncate">
                  {t('translator.detected_badge', {
                    lang: t(`translator.langs.${detectedLang}`, { defaultValue: detectedLang }),
                  })}
                </span>
              )}
            </div>

            <div className="flex items-center gap-1.5 shrink-0">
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
                className="inline-flex items-center gap-1 px-2.5 py-1 rounded-full bg-white/10 hover:bg-white/18 disabled:opacity-35 text-[11px] font-semibold text-white/85 whitespace-nowrap"
              >
                {copied ? <Check className="w-3 h-3 text-emerald-400" /> : <Copy className="w-3 h-3" />}
                <span>{copied ? t('common.copied') : t('common.copy')}</span>
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* Clickable recent history pills */}
      {translations.length > 0 && (
        <div className="flex items-center gap-1.5 overflow-x-auto toprail-scroll shrink-0 pb-0.5">
          <span className="text-[10px] font-semibold text-white/45 shrink-0">
            {t('translator.recent_history')}:
          </span>
          {translations.slice(0, 6).map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => {
                setSourceText(item.source_text);
                setOutputText(item.translated_text);
                setDetectedLang(item.detected_source_lang);
                setTargetLang(item.target_lang);
                clearTranslationError();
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
