import type { CustomStyle } from '../../shared/custom-style.ts';
import type { WindowStyle } from '../../shared/protocol.ts';
import { veilOf } from '../lib/wallpaper-light.ts';
import { wallpaperNow } from '../state/wallpaper.ts';
import { THEME_VARIABLES, themeColors, THEMES, themeOf, themeVariables, type BuiltInStyle } from './themes.ts';

export const DEFAULT_CUSTOM_STYLE: CustomStyle = THEMES.classic;

export function applyCustomStyle(style: CustomStyle | null, target: HTMLElement = document.documentElement, behind: string[] = []) {
  if (!style) {
    for (const name of THEME_VARIABLES) target.style.removeProperty(name);
    return;
  }
  for (const [name, value] of Object.entries(themeVariables(style, behind))) target.style.setProperty(name, value);
}

export function showStyle(style: WindowStyle, colors: CustomStyle | null) {
  document.documentElement.dataset.windowStyle = style;
  const shown = themeOf(style, colors);
  document.documentElement.dataset.scheme = themeVariables(shown)['color-scheme'];
  const { shown: wallpaper, opacity } = wallpaperNow();
  const { veil, grounds } = veilOf(wallpaper?.light ?? null, opacity, themeColors(shown));
  applyCustomStyle(shown, document.documentElement, grounds);
  document.documentElement.style.setProperty('--veil', `${Math.round(veil * 100)}%`);
}

export const builtInColors = (style: BuiltInStyle): CustomStyle => THEMES[style] ?? THEMES.classic;
