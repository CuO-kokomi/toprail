import type { AppSettings, CollapsedGlassStyle, GlassTheme } from '@/types/protocol';

export const themes: readonly GlassTheme[] = ['obsidian', 'frosted', 'ice', 'light', 'pure_black', 'clear'];
export const capsuleChoices: readonly CollapsedGlassStyle[] = ['auto', ...themes];

// One resolver for the WebView root, the capsule icons and native backdrop reporting.
export function hudTheme(settings: Pick<AppSettings, 'glass_theme' | 'collapsed_glass_style'>, expanded: boolean): GlassTheme {
  const capsule = settings.collapsed_glass_style ?? 'auto';
  return expanded || capsule === 'auto' ? settings.glass_theme : capsule;
}

export function hasBlur(theme: GlassTheme): boolean {
  return theme !== 'clear' && theme !== 'pure_black';
}
