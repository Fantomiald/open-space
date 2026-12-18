import { CUSTOM_STYLE_KEYS, MORE_STYLE_KEYS, type CustomStyle, type CustomStyleKey, type MoreStyleKey } from '../../shared/custom-style.ts';

export const MORE_VARIABLES: Record<MoreStyleKey, string> = {
  floor: '--theme-floor',
  nav: '--theme-nav',
  work: '--theme-work',
  head: '--theme-head',
  field: '--theme-field',
  canvas: '--theme-canvas',
  node: '--theme-node',
  secondary: '--color-text-secondary',
  accentText: '--color-accent-text',
  focus: '--color-focus',
  permission: '--tone-permission',
  reply: '--tone-reply',
  working: '--tone-work',
  error: '--tone-error',
  idle: '--tone-idle',
  peer: '--tone-peer',
};

const SHOWN_ON: Partial<Record<MoreStyleKey, string>> = { floor: '--float-floor', nav: '--float-nav', work: '--float-work', head: '--float-head', field: '--float-field', canvas: '--float-canvas', node: '--float-node' };

export const DEFAULT_CUSTOM_STYLE: CustomStyle = {
  bg: '#0d0f13',
  surface: '#14171d',
  border: '#252a33',
  text: '#e7e9ec',
  muted: '#8a9099',
  accent: '#9aa8ff',
};

const BLACK = '#000000';
const WHITE = '#ffffff';

type Rgb = [number, number, number];

const rgbOf = (hex: string): Rgb => [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16)) as Rgb;
const hexOf = (rgb: Rgb) => `#${rgb.map((part) => Math.round(part).toString(16).padStart(2, '0')).join('')}`;
const mix = (from: string, to: string, share: number) => {
  const target = rgbOf(to);
  return hexOf(rgbOf(from).map((part, index) => part + (target[index] - part) * share) as Rgb);
};
const triplet = (hex: string) => rgbOf(hex).join(' ');
const alpha = (hex: string, opacity: number) => `rgb(${triplet(hex)} / ${opacity})`;
const luminance = (hex: string) => {
  const [r, g, b] = rgbOf(hex).map((part) => {
    const channel = part / 255;
    return channel <= 0.03928 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};

export function customStyleVariables(style: CustomStyle): Record<string, string> {
  const raised = mix(style.surface, style.text, 0.05);
  const sunken = mix(style.bg, BLACK, 0.25);
  return {
    '--color-bg': style.bg,
    '--color-surface': style.surface,
    '--color-surface-raised': raised,
    '--color-surface-sunken': sunken,
    '--color-backdrop': sunken,
    '--color-border': style.border,
    '--color-border-strong': mix(style.border, style.text, 0.12),
    '--color-text': style.text,
    '--color-text-muted': style.muted,
    '--color-accent': style.accent,
    '--color-accent-text': luminance(style.accent) > 0.35 ? mix(style.bg, BLACK, 0.4) : WHITE,
    '--color-accent-soft': alpha(style.accent, 0.24),
    '--color-focus': mix(style.accent, WHITE, 0.25),
    '--glass-rgb': triplet(style.bg),
    '--glass-dense-rgb': triplet(raised),
    '--menu-solid': raised,
    '--selected': style.text,
    '--selected-text': style.bg,
    '--bubble-mine': alpha(style.accent, 0.16),
    '--bubble-mine-edge': alpha(style.accent, 0.32),
    '--mark': alpha(style.accent, 0.26),
    '--mark-text': style.accent,
    ...Object.fromEntries(MORE_STYLE_KEYS.flatMap((key) => (style.more?.[key] ? [[MORE_VARIABLES[key], style.more[key]]] : []))),
  };
}

const NAMES = [...Object.keys(customStyleVariables(DEFAULT_CUSTOM_STYLE)), ...Object.values(MORE_VARIABLES)];

export function applyCustomStyle(style: CustomStyle | null, target: HTMLElement = document.documentElement) {
  if (!style) {
    for (const name of NAMES) target.style.removeProperty(name);
    return;
  }
  for (const name of Object.values(MORE_VARIABLES)) target.style.removeProperty(name);
  for (const [name, value] of Object.entries(customStyleVariables(style))) target.style.setProperty(name, value);
}

const SOURCES: Record<CustomStyleKey, string> = {
  bg: '--color-bg',
  surface: '--color-surface',
  border: '--color-border',
  text: '--color-text',
  muted: '--color-text-muted',
  accent: '--color-accent',
};

const normalize = (value: string, fallback: string) => {
  const context = document.createElement('canvas').getContext('2d');
  if (!context) return fallback;
  context.fillStyle = fallback;
  context.fillStyle = value;
  return /^#[0-9a-f]{6}$/i.test(context.fillStyle) ? context.fillStyle : fallback;
};

export function readCustomStyle(element: Element): CustomStyle {
  const computed = getComputedStyle(element);
  const style = { ...DEFAULT_CUSTOM_STYLE };
  for (const key of CUSTOM_STYLE_KEYS) style[key] = normalize(computed.getPropertyValue(SOURCES[key]).trim(), DEFAULT_CUSTOM_STYLE[key]);
  return style;
}

export function showStyle(style: string, colors: CustomStyle | null) {
  document.documentElement.dataset.windowStyle = style;
  applyCustomStyle(colors);
}

const baseColors = new Map<string, CustomStyle>();

export function builtInColors(style: string): CustomStyle {
  const known = baseColors.get(style);
  if (known) return known;
  const probe = document.createElement('span');
  probe.className = 'cp-style-preview';
  probe.dataset.windowStyle = style;
  probe.hidden = true;
  document.body.append(probe);
  const colors = readCustomStyle(probe);
  probe.remove();
  baseColors.set(style, colors);
  return colors;
}

const hexOfComputed = (color: string) => {
  const srgb = /color\(srgb ([\d.]+) ([\d.]+) ([\d.]+)/.exec(color);
  if (srgb) return hexOf([srgb[1], srgb[2], srgb[3]].map((part) => Number(part) * 255) as Rgb);
  const rgb = /rgba?\((\d+),? (\d+),? (\d+)/.exec(color);
  return rgb ? hexOf([rgb[1], rgb[2], rgb[3]].map(Number) as Rgb) : '#000000';
};

export function readMoreColors(): Record<MoreStyleKey, string> {
  const app = document.querySelector('.cp-app') ?? document.body;
  const probe = document.createElement('span');
  probe.hidden = true;
  app.append(probe);
  const colors = Object.fromEntries(MORE_STYLE_KEYS.map((key) => {
    probe.style.color = `var(${SHOWN_ON[key] ?? MORE_VARIABLES[key]})`;
    return [key, hexOfComputed(getComputedStyle(probe).color)];
  })) as Record<MoreStyleKey, string>;
  probe.remove();
  return colors;
}
