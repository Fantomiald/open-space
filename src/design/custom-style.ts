import type { CustomStyle } from '../../shared/custom-style.ts';
import type { WindowStyle } from '../../shared/protocol.ts';
import { THEME_VARIABLES, THEMES, themeOf, themeVariables, type BuiltInStyle } from './themes.ts';

export const DEFAULT_CUSTOM_STYLE: CustomStyle = THEMES.classic;

export function applyCustomStyle(style: CustomStyle | null, target: HTMLElement = document.documentElement) {
  if (!style) {
    for (const name of THEME_VARIABLES) target.style.removeProperty(name);
    return;
  }
  for (const [name, value] of Object.entries(themeVariables(style))) target.style.setProperty(name, value);
}

export function showStyle(style: WindowStyle, colors: CustomStyle | null) {
  document.documentElement.dataset.windowStyle = style;
  const shown = themeOf(style, colors);
  document.documentElement.dataset.scheme = themeVariables(shown)['color-scheme'];
  applyCustomStyle(shown);
}

export const builtInColors = (style: BuiltInStyle): CustomStyle => THEMES[style] ?? THEMES.classic;
