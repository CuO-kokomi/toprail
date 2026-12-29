import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';
import en from '@/locales/en.json';

export const SUPPORTED_LOCALES = [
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

export type SupportedLocale = (typeof SUPPORTED_LOCALES)[number];

/**
 * Native endonyms for language switcher display (intentionally self-named per BCP 47).
 */
export const LOCALE_ENDONYMS: Record<SupportedLocale, string> = {
  en: 'English',
  'zh-CN': '简体中文',
  'zh-TW': '繁體中文',
  ja: '日本語',
  ko: '한국어',
  de: 'Deutsch',
  fr: 'Français',
  es: 'Español',
  'pt-BR': 'Português (BR)',
  ru: 'Русский',
};

const localeModules = import.meta.glob<Record<string, unknown>>([
  '../locales/*.json',
  '!../locales/en.json',
]);

function detectInitialLocale(): SupportedLocale {
  if (typeof window === 'undefined') {
    return 'en';
  }
  let stored: string | null = null;
  try {
    stored = window.localStorage.getItem('toprail.locale');
  } catch {
    // Opaque origins (e.g. an offline preview) may not expose local storage.
  }
  if (stored && (SUPPORTED_LOCALES as readonly string[]).includes(stored)) {
    return stored as SupportedLocale;
  }
  const nav = window.navigator.language || 'en';
  if ((SUPPORTED_LOCALES as readonly string[]).includes(nav)) {
    return nav as SupportedLocale;
  }
  const prefix = nav.split('-')[0];
  const matched = SUPPORTED_LOCALES.find(
    (code) => code === prefix || code.toLowerCase().startsWith(`${prefix.toLowerCase()}-`),
  );
  return matched ?? 'en';
}

let localeRequest = 0;
export async function loadAndSetLocale(locale: string): Promise<void> {
  const request = ++localeRequest;
  const normalized: SupportedLocale = (SUPPORTED_LOCALES as readonly string[]).includes(locale)
    ? (locale as SupportedLocale)
    : 'en';

  if (normalized !== 'en' && !i18n.hasResourceBundle(normalized, 'translation')) {
    const loader = localeModules[`../locales/${normalized}.json`];
    if (loader) {
      try {
        const mod = await loader();
        const data = 'default' in mod ? (mod.default as Record<string, unknown>) : mod;
        i18n.addResourceBundle(normalized, 'translation', data, true, true);
      } catch {
        // Fallback cleanly to canonical English bundle if locale chunk is absent.
      }
    }
  }

  // A late browser-locale import must not override hydrated settings or a newer choice.
  if (request !== localeRequest) return;
  await i18n.changeLanguage(normalized);
  if (request !== localeRequest) return;
  if (typeof document !== 'undefined') {
    document.documentElement.lang = normalized;
    document.documentElement.dir = 'ltr';
  }
  if (typeof window !== 'undefined') {
    try {
      window.localStorage.setItem('toprail.locale', normalized);
    } catch {
      // Ignore storage quota / privacy mode errors.
    }
  }
}

void i18n.use(initReactI18next).init({
  resources: {
    en: { translation: en },
  },
  lng: 'en',
  fallbackLng: 'en',
  interpolation: {
    escapeValue: false,
  },
});

export const initialLocale = detectInitialLocale();
if (initialLocale !== 'en') {
  void loadAndSetLocale(initialLocale);
}

export default i18n;
