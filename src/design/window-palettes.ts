// The colors of each window style (Preferences.windowStyle) as plain values, for the clients that cannot read
// tokens.css (the native mobile app). tokens.css stays the source for the page: window-palettes.test.ts checks that
// this table says the same, style by style. No DOM here.
import type { CustomStyle, SavedStyle } from '../../shared/custom-style.ts';
import type { Preferences, WindowStyle } from '../../shared/protocol.ts';
import { customStyleVariables } from './custom-style.ts';

export interface WindowPalette {
  bg: string; surface: string; raised: string; sunken: string; border: string; borderStrong: string;
  text: string; muted: string; accent: string; accentText: string; accentSoft: string;
  permission: string; permissionSoft: string; reply: string; work: string; error: string; bubbleMine: string;
}

export type BuiltInStyle = Exclude<WindowStyle, 'custom'>;

export const WINDOW_PALETTES: Record<BuiltInStyle, WindowPalette> = {
  classic: { bg: '#0d0f13', surface: '#14171d', raised: '#1b1f26', sunken: '#0a0c10', border: '#252a33', borderStrong: '#2f343e', text: '#e7e9ec', muted: '#8a9099', accent: '#9aa8ff', accentText: '#0d1230', accentSoft: 'rgba(154, 168, 255, 0.28)', permission: '#ffb866', permissionSoft: '#3a2812', reply: '#6fdc9b', work: '#8cc2ff', error: '#ff8f8a', bubbleMine: 'rgba(154, 168, 255, 0.22)' },
  terminal: { bg: '#141518', surface: '#1a1b1f', raised: '#1b1f26', sunken: '#101114', border: '#2c2e33', borderStrong: '#44464d', text: '#e4e4e4', muted: '#8f9198', accent: '#e58f78', accentText: '#1e100b', accentSoft: 'rgba(229, 143, 120, 0.24)', permission: '#ffb866', permissionSoft: '#3a2812', reply: '#6fdc9b', work: '#8cc2ff', error: '#ff8f8a', bubbleMine: 'rgba(255, 255, 255, 0.1)' },
  catppuccin: { bg: '#1e1e2e', surface: '#252534', raised: '#2c2c3b', sunken: '#151520', border: '#313244', borderStrong: '#464657', text: '#cdd6f4', muted: '#7f849c', accent: '#cba6f7', accentText: '#1e1e2e', accentSoft: 'rgba(203, 166, 247, 0.22)', permission: '#f9e2af', permissionSoft: '#413d43', reply: '#a6e3a1', work: '#89b4fa', error: '#f38ba8', bubbleMine: 'rgba(203, 166, 247, 0.14)' },
  dracula: { bg: '#21222c', surface: '#282932', raised: '#2e2f39', sunken: '#17181f', border: '#44475a', borderStrong: '#57596a', text: '#f8f8f2', muted: '#7a86b8', accent: '#bd93f9', accentText: '#21222c', accentSoft: 'rgba(189, 147, 249, 0.22)', permission: '#f1fa8c', permissionSoft: '#42453b', reply: '#50fa7b', work: '#8be9fd', error: '#ff5555', bubbleMine: 'rgba(189, 147, 249, 0.14)' },
  tokyonight: { bg: '#1a1b26', surface: '#21222d', raised: '#282933', sunken: '#12131b', border: '#292e42', borderStrong: '#3e4355', text: '#c0caf5', muted: '#737aa2', accent: '#7aa2f7', accentText: '#1a1b26', accentSoft: 'rgba(122, 162, 247, 0.22)', permission: '#e0af68', permissionSoft: '#3a3331', reply: '#9ece6a', work: '#7dcfff', error: '#f7768e', bubbleMine: 'rgba(122, 162, 247, 0.14)' },
  nord: { bg: '#2e3440', surface: '#343a46', raised: '#3b404b', sunken: '#20242d', border: '#434c5e', borderStrong: '#565e6e', text: '#eceff4', muted: '#8b97ad', accent: '#88c0d0', accentText: '#2e3440', accentSoft: 'rgba(136, 192, 208, 0.22)', permission: '#ebcb8b', permissionSoft: '#4c4c4c', reply: '#a3be8c', work: '#81a1c1', error: '#bf616a', bubbleMine: 'rgba(136, 192, 208, 0.14)' },
  gruvbox: { bg: '#1d2021', surface: '#242728', raised: '#2b2d2e', sunken: '#141617', border: '#3c3836', borderStrong: '#504c4a', text: '#ebdbb2', muted: '#a89984', accent: '#fabd2f', accentText: '#1d2021', accentSoft: 'rgba(250, 189, 47, 0.22)', permission: '#fe8019', permissionSoft: '#412f20', reply: '#b8bb26', work: '#83a598', error: '#fb4934', bubbleMine: 'rgba(250, 189, 47, 0.14)' },
  rosepine: { bg: '#191724', surface: '#201e2b', raised: '#272531', sunken: '#121019', border: '#26233a', borderStrong: '#3c394e', text: '#e0def4', muted: '#908caa', accent: '#c4a7e7', accentText: '#191724', accentSoft: 'rgba(196, 167, 231, 0.22)', permission: '#f6c177', permissionSoft: '#3c3231', reply: '#9ccfd8', work: '#9ccfd8', error: '#eb6f92', bubbleMine: 'rgba(196, 167, 231, 0.14)' },
  nightowl: { bg: '#011627', surface: '#091d2d', raised: '#102434', sunken: '#010f1b', border: '#1d3b53', borderStrong: '#344f64', text: '#d6deeb', muted: '#89a4bb', accent: '#82aaff', accentText: '#011627', accentSoft: 'rgba(130, 170, 255, 0.22)', permission: '#ecc48d', permissionSoft: '#273237', reply: '#addb67', work: '#7fdbca', error: '#ef5350', bubbleMine: 'rgba(130, 170, 255, 0.14)' },
  onedark: { bg: '#282c34', surface: '#2e323a', raised: '#353940', sunken: '#1c1f24', border: '#3e4451', borderStrong: '#515762', text: '#abb2bf', muted: '#7f848e', accent: '#61afef', accentText: '#282c34', accentSoft: 'rgba(97, 175, 239, 0.22)', permission: '#e5c07b', permissionSoft: '#46443f', reply: '#98c379', work: '#56b6c2', error: '#e06c75', bubbleMine: 'rgba(97, 175, 239, 0.14)' },
  github: { bg: '#0d1117', surface: '#14181e', raised: '#1c1f25', sunken: '#090c10', border: '#30363d', borderStrong: '#454a50', text: '#e6edf3', muted: '#8d96a0', accent: '#2f81f7', accentText: '#ffffff', accentSoft: 'rgba(47, 129, 247, 0.22)', permission: '#d29922', permissionSoft: '#2d2719', reply: '#3fb950', work: '#58a6ff', error: '#f85149', bubbleMine: 'rgba(47, 129, 247, 0.14)' },
  monokai: { bg: '#272822', surface: '#2d2e29', raised: '#34352f', sunken: '#1b1c18', border: '#49483e', borderStrong: '#5b5a51', text: '#f8f8f2', muted: '#a59f85', accent: '#a6e22e', accentText: '#272822', accentSoft: 'rgba(166, 226, 46, 0.22)', permission: '#e6db74', permissionSoft: '#46452f', reply: '#a6e22e', work: '#66d9ef', error: '#f92672', bubbleMine: 'rgba(166, 226, 46, 0.14)' },
  hacker: { bg: '#060a08', surface: '#0b110e', raised: '#121a15', sunken: '#040705', border: '#1c2a22', borderStrong: '#2a3f32', text: '#d6f5df', muted: '#84a591', accent: '#5ff08f', accentText: '#04140a', accentSoft: 'rgba(95, 240, 143, 0.22)', permission: '#ffb866', permissionSoft: '#3a2812', reply: '#6fdc9b', work: '#8cc2ff', error: '#ff8f8a', bubbleMine: 'rgba(95, 240, 143, 0.16)' },
};

const RGB_SLASH = /^rgb\((\d+) (\d+) (\d+) \/ ([\d.]+)\)$/;

/** A CSS color as every client reads it: `rgb(r g b / a)` written `rgba(r, g, b, a)`, anything else as it is. */
export const plainColor = (value: string) => value.replace(RGB_SLASH, 'rgba($1, $2, $3, $4)');

/** A palette whose six base colors are the user's own (a saved style, or a built-in one retouched), the tones of `base`. */
function retouched(base: WindowPalette, colors: CustomStyle): WindowPalette {
  const vars = customStyleVariables(colors);
  return {
    ...base,
    bg: colors.bg, surface: colors.surface, border: colors.border, text: colors.text, muted: colors.muted, accent: colors.accent,
    raised: vars['--color-surface-raised']!, sunken: vars['--color-surface-sunken']!, borderStrong: vars['--color-border-strong']!,
    accentText: vars['--color-accent-text']!, accentSoft: plainColor(vars['--color-accent-soft']!), bubbleMine: plainColor(vars['--bubble-mine']!),
  };
}

type StylePreferences = Pick<Preferences, 'windowStyle'> & Partial<Pick<Preferences, 'customStyles' | 'customStyleId' | 'styleOverrides'>>;

/**
 * The colors these settings show, as the page shows them: a built-in style (retouched when the user changed it), or
 * the user's saved style picked; the classic style for anything unknown.
 */
export function paletteOf(preferences: StylePreferences): WindowPalette {
  const { windowStyle } = preferences;
  if (windowStyle === 'custom') {
    const saved: SavedStyle | undefined = preferences.customStyles?.find((style) => style.id === preferences.customStyleId);
    return saved ? retouched(WINDOW_PALETTES.classic, saved.colors) : WINDOW_PALETTES.classic;
  }
  const base = WINDOW_PALETTES[windowStyle] ?? WINDOW_PALETTES.classic;
  const override = preferences.styleOverrides?.[windowStyle];
  return override ? retouched(base, override) : base;
}
