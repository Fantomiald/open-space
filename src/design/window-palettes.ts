// The colors of each window style (Preferences.windowStyle) as plain values, for the clients that cannot read the
// page's CSS variables (the native mobile app). They come from the same themes as the page (themes.ts), through the
// same computation (themeVariables): no second table to keep in step. No DOM here.
import type { CustomStyle } from '../../shared/custom-style.ts';
import type { Preferences } from '../../shared/protocol.ts';
import { THEMES, themeOf, themeVariables, type BuiltInStyle } from './themes.ts';

export type { BuiltInStyle };

export interface WindowPalette {
  bg: string; surface: string; raised: string; sunken: string; border: string; borderStrong: string;
  text: string; muted: string; accent: string; accentText: string; accentSoft: string;
  permission: string; permissionSoft: string; reply: string; work: string; error: string; bubbleMine: string;
}

/** The CSS variable each color of a palette is read from. */
export const PALETTE_VARIABLES: Readonly<Record<keyof WindowPalette, string>> = {
  bg: '--color-bg', surface: '--color-surface', raised: '--color-surface-raised', sunken: '--color-surface-sunken',
  border: '--color-border', borderStrong: '--color-border-strong', text: '--color-text', muted: '--color-text-muted',
  accent: '--color-accent', accentText: '--color-accent-text', accentSoft: '--color-accent-soft',
  permission: '--tone-permission', permissionSoft: '--tone-permission-soft', reply: '--tone-reply', work: '--tone-work',
  error: '--tone-error', bubbleMine: '--bubble-mine',
};

const RGB_SLASH = /^rgb\((\d+) (\d+) (\d+) \/ ([\d.]+)\)$/;

/** A CSS color as every client reads it: `rgb(r g b / a)` written `rgba(r, g, b, a)`, anything else as it is. */
export const plainColor = (value: string) => value.replace(RGB_SLASH, 'rgba($1, $2, $3, $4)');

/** The palette of a theme, as the page computes its variables. */
export function paletteOfTheme(theme: CustomStyle): WindowPalette {
  const variables = themeVariables(theme);
  const entries = Object.entries(PALETTE_VARIABLES).map(([key, variable]) => [key, plainColor(variables[variable] ?? '')]);
  return Object.fromEntries(entries) as unknown as WindowPalette;
}

export const WINDOW_PALETTES: Readonly<Record<BuiltInStyle, WindowPalette>> = Object.fromEntries(
  (Object.keys(THEMES) as BuiltInStyle[]).map((style) => [style, paletteOfTheme(THEMES[style])]),
) as Record<BuiltInStyle, WindowPalette>;

type StylePreferences = Pick<Preferences, 'windowStyle'> & Partial<Pick<Preferences, 'customStyles' | 'customStyleId' | 'styleOverrides'>>;

/**
 * The colors these settings show, as the page shows them: a built-in style (retouched when the user changed it), or
 * the user's saved style picked; the classic style for anything unknown.
 */
export function paletteOf(preferences: StylePreferences): WindowPalette {
  const { windowStyle } = preferences;
  if (windowStyle === 'custom') {
    const saved = preferences.customStyles?.find((style) => style.id === preferences.customStyleId);
    return saved ? paletteOfTheme(themeOf('custom', saved.colors)) : WINDOW_PALETTES.classic;
  }
  if (!Object.hasOwn(THEMES, windowStyle)) return WINDOW_PALETTES.classic;
  const override = preferences.styleOverrides?.[windowStyle];
  return override ? paletteOfTheme(themeOf(windowStyle, override)) : WINDOW_PALETTES[windowStyle];
}
