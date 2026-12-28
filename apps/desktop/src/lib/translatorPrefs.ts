import type {
  OllamaModelInfo,
  TranslationEngineKind,
  TranslationRequest,
} from '@/types/protocol';

export type TranslatorGroupId = 'free' | 'local' | 'cloud';

export interface TranslatorProviderOption {
  id: string;
  group: TranslatorGroupId;
  engine: TranslationEngineKind;
  presetId: string;
  label?: string;
  labelKey?: string;
  chipLabel?: string;
  chipLabelKey?: string;
  defaultBaseUrl: string;
  defaultModel: string;
  needsKey: boolean;
  openAiPreset?: string;
  cliPreset?: string;
  legacy?: boolean;
}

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

export const LOCAL_CLI_PRESETS = ['local_claude', 'local_codex'] as const;

// Native CLI errors may be wrapped in a Rust I/O or Tauri error prefix.
// Only localize recognized failures; never render stderr from an agent.
export function cliTranslationIssue(error: string) {
  if (error.includes('agent not installed:')) return 'translator.cli_missing';
  if (error.includes('local_cli_node_missing')) return 'translator.cli_node_missing';
  if (error.includes('local_cli_login_required')) return 'translator.cli_sign_in';
  if (/local_cli_exit_127\b/.test(error)) return 'translator.cli_dependency';
  return 'translator.cli_failed';
}

export const DEFAULT_OLLAMA_BASE_URL = 'http://localhost:11434/v1';

export const OPENAI_COMPAT_PRESETS: ReadonlyArray<{
  id: string;
  label: string;
  baseUrl: string;
  model: string;
  needsKey: boolean;
}> = [
  { id: 'deepseek', label: 'DeepSeek', baseUrl: 'https://api.deepseek.com/v1', model: 'deepseek-chat', needsKey: true },
  { id: 'openai', label: 'OpenAI', baseUrl: 'https://api.openai.com/v1', model: 'gpt-4o-mini', needsKey: true },
  { id: 'openrouter', label: 'OpenRouter', baseUrl: 'https://openrouter.ai/api/v1', model: 'openai/gpt-4o-mini', needsKey: true },
  { id: 'siliconflow', label: 'SiliconFlow', baseUrl: 'https://api.siliconflow.cn/v1', model: 'Qwen/Qwen2.5-7B-Instruct', needsKey: true },
  { id: 'custom_openai', label: 'Custom OpenAI-Compatible', baseUrl: 'https://api.openai.com/v1', model: 'gpt-4o-mini', needsKey: true },
  { id: 'lm_studio', label: 'LM Studio', baseUrl: 'http://localhost:1234/v1', model: 'local-model', needsKey: false },
];

export const TRANSLATOR_GROUPS: readonly TranslatorGroupId[] = ['free', 'local', 'cloud'];

/**
 * Primary 3-group translator catalog:
 * 1. Free Instant (`instant_free`)
 * 2. Local Models (`ollama`, `lm_studio`, `local_claude`, `local_codex`)
 * 3. Cloud API (`deepseek`, `openai`, `gemini`, `openrouter`, `siliconflow`, `custom_openai`)
 */
export const TRANSLATOR_PROVIDERS: ReadonlyArray<TranslatorProviderOption> = [
  // Group 1: Free Instant
  {
    id: 'instant_free',
    group: 'free',
    engine: 'free_instant',
    presetId: 'instant_free',
    labelKey: 'translator.provider_free_instant',
    chipLabelKey: 'translator.group_free',
    defaultBaseUrl: '',
    defaultModel: '',
    needsKey: false,
  },
  // Group 2: Local Models
  {
    id: 'ollama',
    group: 'local',
    engine: 'ollama_local',
    presetId: 'ollama',
    label: 'Ollama',
    chipLabel: 'Ollama',
    defaultBaseUrl: DEFAULT_OLLAMA_BASE_URL,
    defaultModel: 'qwen2.5:7b',
    needsKey: false,
  },
  {
    id: 'lm_studio',
    group: 'local',
    engine: 'open_ai_compatible',
    presetId: 'lm_studio',
    openAiPreset: 'lm_studio',
    label: 'LM Studio',
    chipLabel: 'LM Studio',
    defaultBaseUrl: 'http://localhost:1234/v1',
    defaultModel: 'local-model',
    needsKey: false,
  },
  {
    id: 'local_claude',
    group: 'local',
    engine: 'local_agent_cli',
    presetId: 'local_claude',
    cliPreset: 'local_claude',
    labelKey: 'translator.provider_local_claude',
    chipLabel: 'Claude',
    defaultBaseUrl: '',
    defaultModel: '',
    needsKey: false,
  },
  {
    id: 'local_codex',
    group: 'local',
    engine: 'local_agent_cli',
    presetId: 'local_codex',
    cliPreset: 'local_codex',
    labelKey: 'translator.provider_local_codex',
    chipLabel: 'Codex',
    defaultBaseUrl: '',
    defaultModel: '',
    needsKey: false,
  },
  // Group 3: Cloud API
  {
    id: 'deepseek',
    group: 'cloud',
    engine: 'open_ai_compatible',
    presetId: 'deepseek',
    openAiPreset: 'deepseek',
    label: 'DeepSeek',
    chipLabel: 'DeepSeek',
    defaultBaseUrl: 'https://api.deepseek.com/v1',
    defaultModel: 'deepseek-chat',
    needsKey: true,
  },
  {
    id: 'openai',
    group: 'cloud',
    engine: 'open_ai_compatible',
    presetId: 'openai',
    openAiPreset: 'openai',
    label: 'OpenAI',
    chipLabel: 'OpenAI',
    defaultBaseUrl: 'https://api.openai.com/v1',
    defaultModel: 'gpt-4o-mini',
    needsKey: true,
  },
  {
    id: 'gemini',
    group: 'cloud',
    engine: 'gemini_api',
    presetId: 'gemini',
    label: 'Gemini',
    chipLabel: 'Gemini',
    defaultBaseUrl: 'https://generativelanguage.googleapis.com',
    defaultModel: 'gemini-2.5-flash',
    needsKey: true,
  },
  {
    id: 'openrouter',
    group: 'cloud',
    engine: 'open_ai_compatible',
    presetId: 'openrouter',
    openAiPreset: 'openrouter',
    label: 'OpenRouter',
    chipLabel: 'OpenRouter',
    defaultBaseUrl: 'https://openrouter.ai/api/v1',
    defaultModel: 'openai/gpt-4o-mini',
    needsKey: true,
  },
  {
    id: 'siliconflow',
    group: 'cloud',
    engine: 'open_ai_compatible',
    presetId: 'siliconflow',
    openAiPreset: 'siliconflow',
    label: 'SiliconFlow',
    chipLabel: 'SiliconFlow',
    defaultBaseUrl: 'https://api.siliconflow.cn/v1',
    defaultModel: 'Qwen/Qwen2.5-7B-Instruct',
    needsKey: true,
  },
  {
    id: 'custom_openai',
    group: 'cloud',
    engine: 'open_ai_compatible',
    presetId: 'custom_openai',
    openAiPreset: 'custom_openai',
    labelKey: 'translator.provider_custom_openai',
    chipLabelKey: 'translator.provider_custom_short',
    defaultBaseUrl: 'https://api.openai.com/v1',
    defaultModel: 'gpt-4o-mini',
    needsKey: true,
  },
];

/**
 * Known legacy provider presets kept for seamless backward compatibility when a user's
 * saved settings already reference an older preset ID (`groq`, `xai`, `moonshot`, `anthropic`, etc.).
 */
const LEGACY_OPENAI_COMPAT_DEFAULTS: Record<
  string,
  { label: string; baseUrl: string; model: string }
> = {
  groq: {
    label: 'Groq',
    baseUrl: 'https://api.groq.com/openai/v1',
    model: 'llama-3.3-70b-versatile',
  },
  xai: {
    label: 'xAI',
    baseUrl: 'https://api.x.ai/v1',
    model: 'grok-2-latest',
  },
  moonshot: {
    label: 'Moonshot',
    baseUrl: 'https://api.moonshot.cn/v1',
    model: 'moonshot-v1-8k',
  },
  anthropic: {
    label: 'Anthropic',
    baseUrl: 'https://api.anthropic.com/v1',
    model: 'claude-3-5-haiku-latest',
  },
};

export interface StoredTranslatorPrefs {
  engine: TranslationEngineKind;
  openAiPreset: string;
  cliPreset: string;
  baseUrls: Partial<Record<TranslationEngineKind, string>>;
  models: Partial<Record<TranslationEngineKind, string>>;
  presetBaseUrls?: Record<string, string>;
  presetModels?: Record<string, string>;
}

export const PREFS_STORAGE_KEY_V1 = 'toprail_translator_prefs_v1';
export const PREFS_STORAGE_KEY = 'toprail_translator_prefs_v2';

export function loadTranslatorPrefs(): StoredTranslatorPrefs {
  try {
    const raw = localStorage.getItem(PREFS_STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<StoredTranslatorPrefs>;
      return {
        engine:
          parsed.engine && ENGINES.includes(parsed.engine) ? parsed.engine : 'free_instant',
        openAiPreset: parsed.openAiPreset || 'deepseek',
        cliPreset: parsed.cliPreset || 'local_claude',
        baseUrls: parsed.baseUrls ?? {},
        models: parsed.models ?? {},
        presetBaseUrls: parsed.presetBaseUrls ?? {},
        presetModels: parsed.presetModels ?? {},
      };
    }
    // Migrate custom baseUrls/models from v1 while upgrading default engine to zero-config free_instant.
    const legacyRaw = localStorage.getItem(PREFS_STORAGE_KEY_V1);
    if (legacyRaw) {
      const legacy = JSON.parse(legacyRaw) as Partial<StoredTranslatorPrefs>;
      const migrated: StoredTranslatorPrefs = {
        engine: 'free_instant',
        openAiPreset: 'deepseek',
        cliPreset:
          legacy.cliPreset && legacy.cliPreset.startsWith('local_')
            ? legacy.cliPreset
            : 'local_claude',
        baseUrls: legacy.baseUrls ?? {},
        models: legacy.models ?? {},
        presetBaseUrls: {},
        presetModels: {},
      };
      localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(migrated));
      return migrated;
    }
  } catch {
    // ignore storage errors in restricted contexts
  }
  return {
    engine: 'free_instant',
    openAiPreset: 'deepseek',
    cliPreset: 'local_claude',
    baseUrls: {},
    models: {},
    presetBaseUrls: {},
    presetModels: {},
  };
}

export function saveTranslatorPrefs(prefs: StoredTranslatorPrefs) {
  try {
    localStorage.setItem(PREFS_STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // ignore storage errors
  }
}

export function resolveActiveProvider(prefs: StoredTranslatorPrefs): TranslatorProviderOption {
  const { engine, openAiPreset, cliPreset } = prefs;

  if (engine === 'free_instant') {
    return TRANSLATOR_PROVIDERS[0];
  }
  if (engine === 'ollama_local') {
    return TRANSLATOR_PROVIDERS.find((p) => p.id === 'ollama')!;
  }
  if (engine === 'gemini_api') {
    return TRANSLATOR_PROVIDERS.find((p) => p.id === 'gemini')!;
  }
  if (engine === 'local_agent_cli') {
    const normalizedCli = (cliPreset || 'local_claude').trim();
    const matched = TRANSLATOR_PROVIDERS.find((p) => p.id === normalizedCli);
    if (matched) return matched;
    // Gracefully preserve legacy local CLI presets (e.g. local_gemini) without crashing.
    const readableName = normalizedCli
      .replace(/^local_/, '')
      .replace(/^./, (c) => c.toUpperCase());
    return {
      id: normalizedCli,
      group: 'local',
      engine: 'local_agent_cli',
      presetId: normalizedCli,
      cliPreset: normalizedCli,
      label: readableName,
      chipLabel: readableName,
      defaultBaseUrl: '',
      defaultModel: '',
      needsKey: false,
      legacy: true,
    };
  }
  if (engine === 'open_ai_compatible') {
    const normalizedPreset = (openAiPreset || 'openai').trim();
    const matched = TRANSLATOR_PROVIDERS.find(
      (p) => p.engine === 'open_ai_compatible' && p.id === normalizedPreset,
    );
    if (matched) return matched;
    // Backward-compatible mapping for older saved OpenAI-compatible presets (groq, xai, moonshot, etc.).
    const knownLegacy = LEGACY_OPENAI_COMPAT_DEFAULTS[normalizedPreset.toLowerCase()];
    const displayName =
      knownLegacy?.label ??
      normalizedPreset
        .replace(/[_-]+/g, ' ')
        .replace(/\b\w/g, (c) => c.toUpperCase());
    return {
      id: normalizedPreset,
      group: 'cloud',
      engine: 'open_ai_compatible',
      presetId: normalizedPreset,
      openAiPreset: normalizedPreset,
      label: `${displayName}`,
      chipLabel: displayName,
      defaultBaseUrl: knownLegacy?.baseUrl ?? 'https://api.openai.com/v1',
      defaultModel: knownLegacy?.model ?? 'gpt-4o-mini',
      needsKey: true,
      legacy: true,
    };
  }
  if (engine === 'anthropic_api') {
    return {
      id: 'anthropic',
      group: 'cloud',
      engine: 'anthropic_api',
      presetId: 'anthropic',
      label: 'Anthropic',
      chipLabel: 'Anthropic',
      defaultBaseUrl: 'https://api.anthropic.com',
      defaultModel: 'claude-3-5-haiku-latest',
      needsKey: true,
      legacy: true,
    };
  }
  if (engine === 'deep_l') {
    return {
      id: 'deepl',
      group: 'cloud',
      engine: 'deep_l',
      presetId: 'deepl',
      label: 'DeepL',
      chipLabel: 'DeepL',
      defaultBaseUrl: 'https://api-free.deepl.com/v2',
      defaultModel: '',
      needsKey: true,
      legacy: true,
    };
  }
  // libre_translate (legacy local engine)
  return {
    id: 'libretranslate',
    group: 'local',
    engine: 'libre_translate',
    presetId: 'libretranslate',
    label: 'LibreTranslate',
    chipLabel: 'LibreTranslate',
    defaultBaseUrl: 'http://localhost:5000',
    defaultModel: '',
    needsKey: false,
    legacy: true,
  };
}

export function getProvidersForGroup(
  group: TranslatorGroupId,
  activeProvider: TranslatorProviderOption,
): TranslatorProviderOption[] {
  const list = TRANSLATOR_PROVIDERS.filter((p) => p.group === group);
  if (activeProvider.legacy && activeProvider.group === group) {
    return [...list, activeProvider];
  }
  return list;
}

export function applyProviderSelection(
  prefs: StoredTranslatorPrefs,
  providerId: string,
): { nextPrefs: StoredTranslatorPrefs; provider: TranslatorProviderOption } {
  const found = TRANSLATOR_PROVIDERS.find((p) => p.id === providerId);
  if (found) {
    const nextPrefs: StoredTranslatorPrefs = {
      ...prefs,
      engine: found.engine,
      openAiPreset: found.openAiPreset ?? prefs.openAiPreset,
      cliPreset: found.cliPreset ?? prefs.cliPreset,
    };
    return { nextPrefs, provider: found };
  }

  // Fallback for legacy IDs if re-selected from the active select option.
  if (providerId === 'anthropic') {
    const nextPrefs: StoredTranslatorPrefs = { ...prefs, engine: 'anthropic_api' };
    return { nextPrefs, provider: resolveActiveProvider(nextPrefs) };
  }
  if (providerId === 'deepl') {
    const nextPrefs: StoredTranslatorPrefs = { ...prefs, engine: 'deep_l' };
    return { nextPrefs, provider: resolveActiveProvider(nextPrefs) };
  }
  if (providerId === 'libretranslate') {
    const nextPrefs: StoredTranslatorPrefs = { ...prefs, engine: 'libre_translate' };
    return { nextPrefs, provider: resolveActiveProvider(nextPrefs) };
  }
  if (providerId.startsWith('local_')) {
    const nextPrefs: StoredTranslatorPrefs = {
      ...prefs,
      engine: 'local_agent_cli',
      cliPreset: providerId,
    };
    return { nextPrefs, provider: resolveActiveProvider(nextPrefs) };
  }

  const nextPrefs: StoredTranslatorPrefs = {
    ...prefs,
    engine: 'open_ai_compatible',
    openAiPreset: providerId || 'custom_openai',
  };
  return { nextPrefs, provider: resolveActiveProvider(nextPrefs) };
}

export function defaultProviderIdForGroup(
  group: TranslatorGroupId,
  prefs: StoredTranslatorPrefs,
): string {
  const current = resolveActiveProvider(prefs);
  if (current.group === group) return current.id;
  if (group === 'free') return 'instant_free';
  if (group === 'local') return 'ollama';
  // For Cloud, restore previously chosen cloud OpenAI-compatible preset if it's a cloud preset.
  const prevCloud = TRANSLATOR_PROVIDERS.find(
    (p) => p.group === 'cloud' && p.id === prefs.openAiPreset,
  );
  return prevCloud?.id ?? 'deepseek';
}

export function getProviderBaseUrl(
  prefs: StoredTranslatorPrefs,
  provider: TranslatorProviderOption,
): string {
  if (provider.engine === 'ollama_local') {
    return prefs.baseUrls.ollama_local ?? '';
  }
  const perPreset = prefs.presetBaseUrls?.[provider.presetId];
  if (perPreset !== undefined) return perPreset;
  if (
    provider.engine !== 'open_ai_compatible' ||
    provider.presetId === 'openai' ||
    provider.presetId === 'custom_openai' ||
    provider.legacy
  ) {
    return prefs.baseUrls[provider.engine] ?? '';
  }
  return '';
}

export function getProviderModel(
  prefs: StoredTranslatorPrefs,
  provider: TranslatorProviderOption,
): string {
  if (provider.engine === 'ollama_local') {
    return prefs.models.ollama_local ?? '';
  }
  const perPreset = prefs.presetModels?.[provider.presetId];
  if (perPreset !== undefined) return perPreset;
  if (
    provider.engine !== 'open_ai_compatible' ||
    provider.presetId === 'openai' ||
    provider.presetId === 'custom_openai' ||
    provider.legacy
  ) {
    return prefs.models[provider.engine] ?? '';
  }
  return '';
}

export function setProviderBaseUrl(
  prefs: StoredTranslatorPrefs,
  provider: TranslatorProviderOption,
  value: string,
): StoredTranslatorPrefs {
  if (provider.engine === 'ollama_local') {
    return {
      ...prefs,
      baseUrls: { ...prefs.baseUrls, ollama_local: value },
    };
  }
  return {
    ...prefs,
    baseUrls:
      provider.engine === 'open_ai_compatible'
        ? prefs.baseUrls
        : { ...prefs.baseUrls, [provider.engine]: value },
    presetBaseUrls: { ...(prefs.presetBaseUrls ?? {}), [provider.presetId]: value },
  };
}

export function setProviderModel(
  prefs: StoredTranslatorPrefs,
  provider: TranslatorProviderOption,
  value: string,
): StoredTranslatorPrefs {
  if (provider.engine === 'ollama_local') {
    return {
      ...prefs,
      models: { ...prefs.models, ollama_local: value },
    };
  }
  return {
    ...prefs,
    models:
      provider.engine === 'open_ai_compatible'
        ? prefs.models
        : { ...prefs.models, [provider.engine]: value },
    presetModels: { ...(prefs.presetModels ?? {}), [provider.presetId]: value },
  };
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
        LEGACY_OPENAI_COMPAT_DEFAULTS[openAiPreset.toLowerCase()]?.baseUrl ??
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
      return (
        OPENAI_COMPAT_PRESETS.find((p) => p.id === openAiPreset)?.model ??
        LEGACY_OPENAI_COMPAT_DEFAULTS[openAiPreset.toLowerCase()]?.model ??
        'gpt-4o-mini'
      );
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
 * `toprail_translator_prefs_v2` (e.g. local Ollama model, LM Studio, Cloud API, or FreeInstant).
 */
export function buildQuickTranslationRequest(
  text: string,
  uiLocale: string,
  prefsOverride?: StoredTranslatorPrefs,
): TranslationRequest {
  const prefs = prefsOverride ?? loadTranslatorPrefs();
  const provider = resolveActiveProvider(prefs);
  const activeEngine = provider.engine;
  const rawBaseUrl = getProviderBaseUrl(prefs, provider);
  const rawModel = getProviderModel(prefs, provider);

  let sanitizedBaseUrl: string | null = null;
  if (activeEngine !== 'free_instant' && activeEngine !== 'local_agent_cli') {
    if (rawBaseUrl.trim()) {
      sanitizedBaseUrl = sanitizeEngineBaseUrl(activeEngine, rawBaseUrl, provider.presetId);
    } else if (activeEngine === 'ollama_local') {
      sanitizedBaseUrl = DEFAULT_OLLAMA_BASE_URL;
    } else if (activeEngine === 'open_ai_compatible' && provider.defaultBaseUrl) {
      sanitizedBaseUrl = provider.defaultBaseUrl;
    }
  }

  const effectiveModel =
    activeEngine === 'free_instant' || activeEngine === 'local_agent_cli'
      ? null
      : rawModel.trim() ||
        (activeEngine === 'open_ai_compatible' ? provider.defaultModel || null : null);

  return {
    text,
    source_lang: null,
    target_lang: resolveInlineTargetLang(text, uiLocale),
    engine: activeEngine,
    preset_id: provider.presetId,
    base_url: sanitizedBaseUrl,
    model: effectiveModel,
  };
}
