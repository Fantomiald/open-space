import { MAX_STYLE_NAME, styleName, type CustomStyle } from '../../shared/custom-style.ts';
import { contrast, luminance, mix } from '../design/themes.ts';

export const MAX_THEME_BYTES = 1_000_000;

const TOKENS = /"(?:\\.|[^"\\])*"|\/\/[^\n]*|\/\*[\s\S]*?\*\/|,(?=(?:\s|\/\/[^\n]*|\/\*[\s\S]*?\*\/)*[}\]])/g;
const HEX = /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const LIGHT_FROM = 0.4;
const READABLE_MUTED = 3;
const VISIBLE_ACCENT = 1.6;

const plainJson = (text: string) => text.replace(/^\uFEFF/, '').replace(TOKENS, (token) => (token[0] === '"' ? token : ''));

function colorOf(raw: unknown, ground: string): string | null {
  if (typeof raw !== 'string' || !HEX.test(raw)) return null;
  const digits = raw.slice(1).toLowerCase();
  const long = digits.length < 6 ? [...digits].map((digit) => digit + digit).join('') : digits;
  const opacity = long.length === 8 ? Number.parseInt(long.slice(6), 16) / 255 : 1;
  return opacity === 0 ? null : mix(ground, `#${long.slice(0, 6)}`, opacity);
}

export function readTheme(text: string, file: string): { name: string; colors: CustomStyle } | null {
  let raw: { name?: unknown; colors?: unknown } | null;
  try { raw = JSON.parse(plainJson(text)); } catch { return null; }
  const given = raw?.colors;
  if (!given || typeof given !== 'object') return null;
  const colors = given as Record<string, unknown>;
  const surface = colorOf(colors['editor.background'], '#000000');
  if (!surface) return null;
  const light = luminance(surface) > LIGHT_FROM;
  const first = (keys: string[], fits: (color: string) => boolean = () => true) => {
    for (const key of keys) {
      const color = colorOf(colors[key], surface);
      if (color && fits(color)) return color;
    }
    return null;
  };
  const ink = first(['editor.foreground', 'foreground'], (color) => contrast(color, surface) >= READABLE_MUTED) ?? (light ? '#18181b' : '#eceef2');
  return {
    name: styleName((typeof raw?.name === 'string' ? raw.name : '') || file.replace(/(-color-theme)?\.jsonc?$/i, '')) || file.slice(0, MAX_STYLE_NAME),
    colors: {
      bg: first(['activityBar.background', 'sideBar.background', 'titleBar.activeBackground'], (color) => color !== surface) ?? mix(surface, '#000000', light ? 0.05 : 0.35),
      surface,
      border: mix(surface, ink, 0.12),
      text: ink,
      muted: first(['descriptionForeground', 'tab.inactiveForeground'], (color) => contrast(color, surface) >= READABLE_MUTED) ?? mix(ink, surface, 0.4),
      accent: first(['button.background', 'activityBarBadge.background', 'focusBorder', 'textLink.foreground'], (color) => contrast(color, surface) >= VISIBLE_ACCENT) ?? ink,
    },
  };
}
