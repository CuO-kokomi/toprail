import type {
  OllamaModelInfo,
  TranslationEngineKind,
  TranslationRequest,
} from '@/types/protocol';

export const ENGINES: readonly TranslationEngineKind[] = [
  'free_instant',
  'open_ai_compatible',
  'anthropic_api',
  'gemini_api',
  'ollama_local',
  'deep_l',
  'libre_translate',
  'local_agent_cli',
];

export const LANG_OPTIONS = [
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

export const LOCAL_CLI_PRESETS = ['local_claude', 'local_codex', 'local_gemini'] as const;

export const OPENAI_COMPAT_PRESETS: ReadonlyArray<{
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

export interface StoredTranslatorPrefs {
  engine: TranslationEngineKind;
  openAiPreset: string;
  cliPreset: string;
  baseUrls: Partial<Record<TranslationEngineKind, string>>;
  models: Partial<Record<TranslationEngineKind, string>>;
}

export const PREFS_STORAGE_KEY_V1 = 'toprail_translator_prefs_v1';
export const PREFS_STORAGE_KEY = 'toprail_translator_prefs_v2';
export const DEFAULT_OLLAMA_BASE_URL = 'http://localhost:11434/v1';

export function loadTranslatorPrefs(): StoredTranslatorPrefs {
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

export function saveTranslatorPrefs(prefs: StoredTranslatorPrefs) {
  try {
    localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // ignore storage errors
  }
}

export function presetIdForEngine(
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

export function engineNeedsApiKey(engine: TranslationEngineKind, openAiPreset = 'openai'): boolean {
  if (engine === 'open_ai_compatible') {
    const found = OPENAI_COMPAT_PRESETS.find((p) => p.id === openAiPreset);
    return found ? found.needsKey : true;
  }
  return engine === 'anthropic_api' || engine === 'gemini_api' || engine === 'deep_l';
}

export function defaultBaseUrlHint(
  engine: TranslationEngineKind,
  openAiPreset = 'openai',
): string {
  switch (engine) {
    case 'free_instant':
      return '';
    case 'ollama_local':
      return DEFAULT_OLLAMA_BASE_URL;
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

export function defaultModelHint(engine: TranslationEngineKind, openAiPreset = 'openai'): string {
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

export function sanitizeEngineBaseUrl(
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

export function pickBestOllamaModel(models: OllamaModelInfo[]): string | null {
  if (models.length === 0) return null;
  const translationFocused = models.find((m) => /mt|translat/i.test(m.name));
  return translationFocused?.name ?? models[0].name;
}

export function formatOllamaModelLabel(model: OllamaModelInfo): string {
  const details = [model.parameter_size, model.quantization_level].filter(
    (s): s is string => Boolean(s && s.trim()),
  );
  return details.length > 0 ? `${model.name} (${details.join(' · ')})` : model.name;
}

export function looksChinese(text: string): boolean {
  const cjk = text.match(/[\u4e00-\u9fff]/g)?.length ?? 0;
  return cjk >= 1 && cjk / Math.max(1, text.replace(/\s+/g, '').length) >= 0.2;
}

export function looksJapanese(text: string): boolean {
  return /[\u3040-\u30ff]/.test(text);
}

export function looksKorean(text: string): boolean {
  return /[\uac00-\ud7af]/.test(text);
}

export function resolveInlineTargetLang(text: string, uiLocale: string): string {
  const normalizedUi = (LANG_OPTIONS as readonly string[]).includes(uiLocale)
    ? uiLocale
    : uiLocale.startsWith('zh')
      ? 'zh-CN'
      : 'en';

  if (looksChinese(text)) {
    return 'en';
  }
  if (looksJapanese(text)) {
    return normalizedUi.startsWith('zh') ? normalizedUi : 'en';
  }
  if (looksKorean(text)) {
    return normalizedUi.startsWith('zh') ? normalizedUi : 'en';
  }
  return normalizedUi === 'en' ? 'zh-CN' : normalizedUi;
}

/**
 * Builds a complete `TranslationRequest` synced with the user's persisted
 * `toprail_translator_prefs_v2` (e.g. local Ollama Hy-MT3 model or FreeInstant).
 */
export function buildQuickTranslationRequest(
  text: string,
  uiLocale: string,
  prefsOverride?: StoredTranslatorPrefs,
): TranslationRequest {
  const prefs = prefsOverride ?? loadTranslatorPrefs();
  const activeEngine = prefs.engine;
  const activePreset = presetIdForEngine(activeEngine, prefs.cliPreset, prefs.openAiPreset);
  const rawBaseUrl = prefs.baseUrls[activeEngine];

  let sanitizedBaseUrl: string | null = null;
  if (activeEngine !== 'free_instant' && activeEngine !== 'local_agent_cli') {
    if (rawBaseUrl && rawBaseUrl.trim()) {
      sanitizedBaseUrl = sanitizeEngineBaseUrl(activeEngine, rawBaseUrl, prefs.openAiPreset);
    } else if (activeEngine === 'ollama_local') {
      sanitizedBaseUrl = DEFAULT_OLLAMA_BASE_URL;
    }
  }

  return {
    text,
    source_lang: null,
    target_lang: resolveInlineTargetLang(text, uiLocale),
    engine: activeEngine,
    preset_id: activePreset,
    base_url: sanitizedBaseUrl,
    model: prefs.models[activeEngine]?.trim() || null,
  };
}
