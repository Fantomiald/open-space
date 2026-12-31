import { ACCOUNT_COLORS, type AccountColor } from '../../shared/account-colors.ts';
import type { CustomStyle, MoreStyleKey } from '../../shared/custom-style.ts';
import type { WindowStyle } from '../../shared/protocol.ts';

export type BuiltInStyle = Exclude<WindowStyle, 'custom'>;

export const THEMES: Record<BuiltInStyle, CustomStyle> = {
  classic: { bg: '#07080b', surface: '#171a20', border: '#262a33', text: '#eceef2', muted: '#8d93a0', accent: '#e8e9ee' },
  light: { bg: '#eeeef0', surface: '#ffffff', border: '#e4e4e7', text: '#18181b', muted: '#6e6e77', accent: '#18181b', more: { node: '#f7f7f8', canvas: '#f9f9fa', nav: '#f7f7f8' } },
  githublight: { bg: '#eff2f5', surface: '#ffffff', border: '#d1d9e0', text: '#1f2328', muted: '#59636e', accent: '#0969da', more: { nav: '#f6f8fa', canvas: '#f6f8fa', node: '#f6f8fa', permission: '#865900', reply: '#177131', working: '#085fc4', error: '#ba202a', idle: '#59636e', peer: '#a93279', compact: '#743ddc' } },
  latte: { bg: '#dce0e8', surface: '#eff1f5', border: '#ccd0da', text: '#3b3e56', muted: '#6c6f85', accent: '#8839ef', more: { nav: '#e6e9ef', secondary: '#4b4e66', permission: '#7e5010', reply: '#29661b', working: '#094cd1', error: '#ae0c2f', idle: '#7c7f93', peer: '#a0197c', compact: '#6f13e6' } },
  dawn: { bg: '#f2e9e1', surface: '#fffaf3', border: '#dfdad9', text: '#3f3b58', muted: '#797593', accent: '#907aa9', more: { nav: '#faf4ed', permission: '#89550e', reply: '#3c686f', working: '#286881', error: '#ab3451', idle: '#797593', peer: '#93447b', compact: '#6e5888', secondary: '#524e6d' } },
  gruvboxlight: { bg: '#ebdbb2', surface: '#f9f5d7', border: '#d5c4a1', text: '#3c3836', muted: '#7c6f64', accent: '#b57614', more: { nav: '#fbf1c7', secondary: '#504945', permission: '#9b3303', reply: '#5e5a0b', working: '#075f70', error: '#9d0006', idle: '#7c6f64', peer: '#883c6b', compact: '#346045' } },
  terminal: { bg: '#0b0c0e', surface: '#18191c', border: '#2a2c31', text: '#e6e6e6', muted: '#9a9ca3', accent: '#e58f78' },
  catppuccin: { bg: '#11111b', surface: '#1e1e2e', border: '#313244', text: '#cdd6f4', muted: '#9399b2', accent: '#cba6f7', more: { nav: '#181825', secondary: '#bac2de', permission: '#f9e2af', reply: '#a6e3a1', working: '#89b4fa', error: '#f38ba8', idle: '#9399b2', peer: '#f5c2e7', compact: '#b4befe' } },
  dracula: { bg: '#191a21', surface: '#282a36', border: '#3c3f52', text: '#f8f8f2', muted: '#8f9bc8', accent: '#bd93f9', more: { nav: '#21222c', permission: '#f1fa8c', reply: '#50fa7b', working: '#8be9fd', error: '#ff6e6e', idle: '#a4acc4', peer: '#ff79c6', compact: '#bd93f9' } },
  tokyonight: { bg: '#101014', surface: '#1a1b26', border: '#292e42', text: '#c0caf5', muted: '#7f87b2', accent: '#7aa2f7', more: { nav: '#16161e', secondary: '#a9b1d6', permission: '#e0af68', reply: '#9ece6a', working: '#7dcfff', error: '#f7768e', idle: '#9aa5ce', peer: '#bb9af7', compact: '#7aa2f7' } },
  nord: { bg: '#20242c', surface: '#2e3440', border: '#3e4555', text: '#eceff4', muted: '#9aa5b8', accent: '#88c0d0', more: { nav: '#272c36', secondary: '#d8dee9', permission: '#ebcb8b', reply: '#a3be8c', working: '#81a1c1', error: '#d57780', idle: '#a2acbf', peer: '#b48ead', compact: '#8fbcbb' } },
  gruvbox: { bg: '#151718', surface: '#282828', border: '#3c3836', text: '#ebdbb2', muted: '#a89984', accent: '#fabd2f', more: { nav: '#1d2021', secondary: '#d5c4a1', permission: '#fe8019', reply: '#b8bb26', working: '#83a598', error: '#fb4934', idle: '#a89984', peer: '#d3869b', compact: '#8ec07c' } },
  rosepine: { bg: '#12101b', surface: '#1f1d2e', border: '#2f2b45', text: '#e0def4', muted: '#908caa', accent: '#c4a7e7', more: { nav: '#191724', secondary: '#c3c0da', permission: '#f6c177', reply: '#9ccfd8', working: '#7fb4ca', error: '#eb6f92', idle: '#908caa', peer: '#ebbcba', compact: '#c4a7e7' } },
  nightowl: { bg: '#010d18', surface: '#011627', border: '#1d3b53', text: '#d6deeb', muted: '#8aa2bb', accent: '#82aaff', more: { nav: '#01111f', permission: '#ecc48d', reply: '#addb67', working: '#7fdbca', error: '#ef5350', idle: '#a2b2c4', peer: '#c792ea', compact: '#82aaff' } },
  onedark: { bg: '#1b1d23', surface: '#282c34', border: '#3a3f4b', text: '#d7dae0', muted: '#8d93a0', accent: '#61afef', more: { nav: '#21252b', secondary: '#abb2bf', permission: '#e5c07b', reply: '#98c379', working: '#56b6c2', error: '#e06c75', idle: '#9aa1ad', peer: '#c678dd', compact: '#61afef' } },
  github: { bg: '#010409', surface: '#0d1117', border: '#2a313c', text: '#f0f6fc', muted: '#9198a1', accent: '#4493f8', more: { nav: '#060a10', node: '#151b23', field: '#151b23', permission: '#d29922', reply: '#3fb950', working: '#58a6ff', error: '#f85149', idle: '#9198a1', peer: '#db61a2', compact: '#ab7df8' } },
  monokai: { bg: '#1a1b17', surface: '#272822', border: '#3b3c33', text: '#f8f8f2', muted: '#a8a28a', accent: '#a6e22e', more: { nav: '#21221d', permission: '#e6db74', reply: '#a6e22e', working: '#66d9ef', error: '#f92672', idle: '#a8a28a', peer: '#ae81ff', compact: '#fd971f' } },
  hacker: { bg: '#030504', surface: '#0a110d', border: '#173022', text: '#d6f5df', muted: '#7aa88c', accent: '#5ff08f', more: { nav: '#060b08', permission: '#e8d26a', reply: '#5ff08f', working: '#6fd6e8', error: '#ff6b6b', idle: '#86a493', peer: '#e59ad6', compact: '#a6f0c0' } },
};

export const RATIOS = { text: 4.5, secondary: 5.5, muted: 4.5, faint: 4.5, tone: 4.5 };
const TINT = 0.11;
const BADGE = 0.16;

type ToneKey = 'permission' | 'reply' | 'working' | 'error' | 'idle' | 'peer' | 'compact';
const TONE_KEYS: ToneKey[] = ['permission', 'reply', 'working', 'error', 'idle', 'peer', 'compact'];
const DARK_TONES: Record<ToneKey, string> = { permission: '#ffb866', reply: '#6fdc9b', working: '#8cc2ff', error: '#ff8f8a', idle: '#a0a5b3', peer: '#f29bd2', compact: '#c9a6ff' };
const LIGHT_TONES: Record<ToneKey, string> = { permission: '#b45309', reply: '#15803d', working: '#2563eb', error: '#dc2626', idle: '#71717a', peer: '#be185d', compact: '#7c3aed' };
/**
 * The agents a session may run on instead of Claude (shared/providers.ts): one hue each, kept apart from the state tones
 * so that an agent never reads as a state, and made readable on every surface like them.
 */
export type ProviderHue = 'codex' | 'gemini' | 'kimi' | 'opencode' | 'custom';
export const PROVIDER_HUES: readonly ProviderHue[] = ['codex', 'gemini', 'kimi', 'opencode', 'custom'];
const DARK_PROVIDERS: Record<ProviderHue, string> = { codex: '#d6d9e0', gemini: '#8e9cff', kimi: '#5cc8e6', opencode: '#c4e06a', custom: '#c8b8a2' };
const LIGHT_PROVIDERS: Record<ProviderHue, string> = { codex: '#52525b', gemini: '#4f46e5', kimi: '#0e7490', opencode: '#4d7c0f', custom: '#78716c' };
const DARK_ACCOUNTS: Record<AccountColor, string> = { orange: '#d97757', green: '#6fdc9b', violet: '#c9a6ff', pink: '#f29bd2', teal: '#4fd1c5', sand: '#c8b8a2' };
const LIGHT_ACCOUNTS: Record<AccountColor, string> = { orange: '#b4532f', green: '#15803d', violet: '#7c3aed', pink: '#be185d', teal: '#0f766e', sand: '#78716c' };
const BLACK = '#000000';
const WHITE = '#ffffff';

type Rgb = [number, number, number];

const rgbOf = (hex: string): Rgb => [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16)) as Rgb;
export const hexOf = (rgb: Rgb) => `#${rgb.map((part) => Math.max(0, Math.min(255, Math.round(part))).toString(16).padStart(2, '0')).join('')}`;
export const mix = (from: string, to: string, share: number) => {
  const target = rgbOf(to);
  return hexOf(rgbOf(from).map((part, index) => part + (target[index] - part) * share) as Rgb);
};
const triplet = (hex: string) => rgbOf(hex).join(' ');
const alpha = (hex: string, opacity: number) => `rgb(${triplet(hex)} / ${opacity})`;

export const luminance = (hex: string) => {
  const [r, g, b] = rgbOf(hex).map((part) => {
    const channel = part / 255;
    return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};

export const contrast = (a: string, b: string) => {
  const [high, low] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (high + 0.05) / (low + 0.05);
};

const worst = (color: string, grounds: string[]) => Math.min(...grounds.map((ground) => contrast(color, ground)));

function readable(color: string, grounds: string[] | ((tried: string) => string[]), ratio: number, toward: string) {
  for (let step = 0; step <= 50; step += 1) {
    const tried = mix(color, toward, step / 50);
    if (worst(tried, typeof grounds === 'function' ? grounds(tried) : grounds) >= ratio) return tried;
  }
  return toward;
}

export const tintedOf = (surfaces: string[], text: string) => surfaces.map((surface) => mix(surface, text, TINT));
export const badgesOf = (surfaces: string[], color: string) => surfaces.map((surface) => mix(surface, color, BADGE));

export const isLight = (style: CustomStyle) => luminance(style.surface) > luminance(style.text);

export interface ThemeColors {
  light: boolean;
  floor: string;
  nav: string;
  work: string;
  head: string;
  field: string;
  canvas: string;
  node: string;
  border: string;
  line: string;
  text: string;
  secondary: string;
  muted: string;
  faint: string;
  accent: string;
  accentText: string;
  focus: string;
  tones: Record<ToneKey, { tone: string; soft: string }>;
  providers: Record<ProviderHue, string>; accounts: Record<AccountColor, string>;
}

export function themeColors(style: CustomStyle, behind: string[] = []): ThemeColors {
  const more = style.more ?? {};
  const light = isLight(style);
  const work = more.work ?? style.surface;
  const floor = more.floor ?? style.bg;
  const nav = more.nav ?? mix(floor, work, light ? 0.6 : 0.5);
  const head = more.head ?? mix(work, style.text, light ? 0.018 : 0.025);
  const field = more.field ?? (light ? work : mix(work, style.text, 0.065));
  const canvas = more.canvas ?? mix(work, floor, light ? 0.4 : 0.5);
  const node = more.node ?? (light ? mix(work, floor, 0.3) : mix(work, style.text, 0.045));
  const surfaces = [floor, nav, work, head, field, canvas, node, ...behind];
  const text = readable(style.text, (tried) => [...surfaces, ...tintedOf(surfaces, tried)], RATIOS.text, light ? BLACK : WHITE);
  const secondary = readable(more.secondary ?? mix(text, style.muted, 0.45), surfaces, RATIOS.secondary, text);
  const tinted = tintedOf(surfaces, text);
  const muted = readable(style.muted, [...surfaces, ...tinted], RATIOS.muted, text);
  const faint = readable(mix(muted, work, 0.35), surfaces, RATIOS.faint, text);
  const dark = mix(floor, BLACK, 0.5);
  const accentText = more.accentText ?? (contrast(style.accent, WHITE) >= contrast(style.accent, dark) ? WHITE : dark);
  const base = light ? LIGHT_TONES : DARK_TONES;
  const tones = Object.fromEntries(TONE_KEYS.map((key) => {
    const wanted = more[key] ?? base[key];
    const softOf = (tone: string) => mix(work, tone, light ? 0.1 : 0.16);
    const tone = readable(wanted, (tried) => [floor, work, nav, field, ...behind, softOf(tried), ...badgesOf([floor, work, nav, field, node, ...behind], tried)], RATIOS.tone, text);
    return [key, { tone, soft: softOf(tone) }];
  })) as ThemeColors['tones'];
  const hues = light ? LIGHT_PROVIDERS : DARK_PROVIDERS;
  const providers = Object.fromEntries(PROVIDER_HUES.map((cli) => [cli, readable(hues[cli], (tried) => [floor, work, nav, field, node, ...behind, ...badgesOf([floor, work, nav, node, ...behind], tried)], RATIOS.tone, text)])) as ThemeColors['providers'];
  const accountHues = light ? LIGHT_ACCOUNTS : DARK_ACCOUNTS;
  const accounts = Object.fromEntries(ACCOUNT_COLORS.map((color) => [color, readable(accountHues[color], [floor, work, nav, field, node, ...behind], RATIOS.tone, text)])) as ThemeColors['accounts'];
  return { accounts, light, floor, nav, work, head, field, canvas, node, border: style.border, line: mix(style.border, text, light ? 0.06 : 0.1), text, secondary, muted, faint, accent: style.accent, accentText, focus: more.focus ?? style.accent, tones, providers };
}

export const surfacesOf = (colors: ThemeColors) => [colors.floor, colors.nav, colors.work, colors.head, colors.field, colors.canvas, colors.node];

export function shownColors(style: CustomStyle): Record<MoreStyleKey, string> {
  const colors = themeColors(style);
  return {
    floor: colors.floor, nav: colors.nav, work: colors.work, head: colors.head, field: colors.field, canvas: colors.canvas, node: colors.node,
    secondary: colors.secondary, accentText: colors.accentText, focus: colors.focus,
    ...(Object.fromEntries(TONE_KEYS.map((key) => [key, colors.tones[key].tone])) as Record<ToneKey, string>),
  };
}

export function themeVariables(style: CustomStyle, behind: string[] = []): Record<string, string> {
  const c = themeColors(style, behind);
  const t = c.tones;
  const shade = c.light ? '24 24 27' : '0 0 0';
  return {
    'color-scheme': c.light ? 'light' : 'dark',
    '--ink': triplet(c.text),
    '--tint-1': alpha(c.text, c.light ? 0.035 : 0.04),
    '--tint-2': alpha(c.text, c.light ? 0.07 : 0.07),
    '--tint-3': alpha(c.text, c.light ? 0.11 : 0.11),
    '--tint-4': alpha(c.text, c.light ? 0.18 : 0.2),
    '--shade-1': `rgb(${shade} / ${c.light ? 0.05 : 0.18})`,
    '--shade-2': `rgb(${shade} / ${c.light ? 0.08 : 0.3})`,
    '--shade-3': `rgb(${shade} / ${c.light ? 0.12 : 0.5})`,
    '--shadow-raised': c.light ? '0 1px 2px rgb(24 24 27 / 0.06), 0 4px 12px rgb(24 24 27 / 0.06)' : '0 1px 2px rgb(0 0 0 / 0.5), 0 4px 16px rgb(0 0 0 / 0.35)',
    '--shadow-overlay': c.light ? '0 12px 40px rgb(24 24 27 / 0.14), 0 2px 6px rgb(24 24 27 / 0.06)' : '0 12px 48px rgb(0 0 0 / 0.65)',
    '--glass-shadow': c.light ? '0 12px 32px rgb(24 24 27 / 0.1)' : 'inset 0 1px 0 rgb(255 255 255 / 0.07), 0 18px 50px rgb(4 5 14 / 0.45)',
    '--tab-raised': c.light ? c.work : mix(c.work, c.text, 0.11),
    '--knob': c.light ? WHITE : '#ececee',
    '--knob-off': c.light ? WHITE : '#c9cace',
    '--theme-floor': c.floor,
    '--theme-nav': c.nav,
    '--theme-work': c.work,
    '--theme-head': c.head,
    '--theme-field': c.field,
    '--theme-canvas': c.canvas,
    '--theme-node': c.node,
    '--theme-edge': c.border,
    '--theme-work-low': c.light ? c.work : mix(c.work, c.floor, 0.3),
    '--theme-nav-low': c.light ? c.nav : mix(c.nav, c.floor, 0.3),
    '--theme-line': c.line,
    '--color-bg': c.floor,
    '--color-backdrop': c.floor,
    '--color-surface': c.work,
    '--color-surface-raised': c.field,
    '--color-surface-sunken': c.canvas,
    '--color-border': c.border,
    '--color-border-strong': c.line,
    '--glass-rgb': triplet(c.nav),
    '--glass-dense-rgb': triplet(c.field),
    '--menu-solid': c.field,
    '--glass-edge': c.border,
    '--color-text': c.text,
    '--color-text-secondary': c.secondary,
    '--color-text-muted': c.muted,
    '--color-text-faint': c.faint,
    '--color-accent': c.accent,
    '--color-accent-text': c.accentText,
    '--color-accent-soft': alpha(c.accent, c.light ? 0.1 : 0.16),
    '--color-focus': c.focus,
    '--color-overlay': c.light ? 'rgb(24 24 27 / 0.2)' : 'rgb(8 9 12 / 0.55)',
    '--selected': c.text,
    '--selected-text': c.work,
    '--bubble-mine': alpha(c.text, c.light ? 0.04 : 0.07),
    '--bubble-mine-edge': alpha(c.text, 0.06),
    '--tone-permission': t.permission.tone,
    '--tone-permission-soft': t.permission.soft,
    '--tone-reply': t.reply.tone,
    '--tone-reply-soft': t.reply.soft,
    '--tone-work': t.working.tone,
    '--tone-work-soft': t.working.soft,
    '--tone-error': t.error.tone,
    '--tone-error-soft': t.error.soft,
    '--tone-idle': t.idle.tone,
    '--tone-idle-soft': t.idle.soft,
    '--tone-peer': t.peer.tone,
    '--tone-peer-soft': t.peer.soft,
    '--tone-compact': t.compact.tone,
    '--tone-compact-soft': t.compact.soft,
    ...Object.fromEntries(PROVIDER_HUES.map((cli) => [`--provider-${cli}`, c.providers[cli]])),
    ...Object.fromEntries(ACCOUNT_COLORS.map((color) => [`--account-${color}`, c.accounts[color]])),
    '--diff-add': t.reply.tone,
    '--diff-add-soft': t.reply.soft,
    '--diff-remove': t.error.tone,
    '--diff-remove-soft': t.error.soft,
    '--diff-hunk-soft': t.working.soft,
    '--chart-1': t.idle.tone,
    '--chart-2': t.working.tone,
    '--chart-3': t.peer.tone,
    '--chart-4': t.permission.tone,
    '--chart-5': t.reply.tone,
    '--chart-6': mix(t.working.tone, t.compact.tone, 0.5),
    '--chart-7': t.error.tone,
    '--chart-8': t.compact.tone,
    '--mark': alpha(t.permission.tone, c.light ? 0.18 : 0.24),
    '--mark-text': t.permission.tone,
    '--flash': alpha(c.text, c.light ? 0.06 : 0.08),
    '--tag-depth': c.light ? '30%' : '0%',
    '--track': alpha(c.text, c.light ? 0.16 : 0.22),
  };
}

export const THEME_VARIABLES = Object.keys(themeVariables(THEMES.classic));

export function themeOf(style: WindowStyle, colors: CustomStyle | null): CustomStyle {
  if (style === 'custom') return colors ?? THEMES.classic;
  const theme = THEMES[style] ?? THEMES.classic;
  if (!colors) return theme;
  return { ...colors, more: { ...theme.more, ...colors.more } };
}
