export const CUSTOM_STYLE_KEYS = ['bg', 'surface', 'border', 'text', 'muted', 'accent'] as const;
export type CustomStyleKey = (typeof CUSTOM_STYLE_KEYS)[number];
export const MORE_STYLE_KEYS = ['floor', 'nav', 'work', 'head', 'field', 'canvas', 'node', 'secondary', 'accentText', 'focus', 'permission', 'reply', 'working', 'error', 'idle', 'peer', 'compact'] as const;
export type MoreStyleKey = (typeof MORE_STYLE_KEYS)[number];
export type CustomStyle = Record<CustomStyleKey, string> & { more?: Partial<Record<MoreStyleKey, string>> };
export interface SavedStyle { id: string; name: string; colors: CustomStyle }

export const MAX_SAVED_STYLES = 24;
export const MAX_STYLE_NAME = 30;

const HEX = /^#[0-9a-f]{6}$/i;
const ID = /^[\w-]{1,40}$/;

export const styleName = (raw: string) => raw.replace(/\s+/g, ' ').trim().slice(0, MAX_STYLE_NAME);

function parseMore(raw: unknown): CustomStyle['more'] | undefined {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return undefined;
  const given = raw as Record<string, unknown>;
  const more: NonNullable<CustomStyle['more']> = {};
  for (const key of MORE_STYLE_KEYS) {
    const value = given[key];
    if (typeof value === 'string' && HEX.test(value)) more[key] = value.toLowerCase();
  }
  return Object.keys(more).length ? more : undefined;
}

export function parseCustomStyle(raw: unknown): CustomStyle | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const given = raw as Record<string, unknown>;
  const style: Partial<CustomStyle> = {};
  for (const key of CUSTOM_STYLE_KEYS) {
    const value = given[key];
    if (typeof value !== 'string' || !HEX.test(value)) return null;
    style[key] = value.toLowerCase();
  }
  const more = parseMore(given.more);
  return more ? { ...(style as CustomStyle), more } : (style as CustomStyle);
}

export function parseSavedStyles(raw: unknown): SavedStyle[] | null {
  if (!Array.isArray(raw)) return null;
  const seen = new Set<string>();
  return raw.slice(0, MAX_SAVED_STYLES).flatMap((each): SavedStyle[] => {
    if (!each || typeof each !== 'object') return [];
    const given = each as Record<string, unknown>;
    const colors = parseCustomStyle(given.colors);
    const name = typeof given.name === 'string' ? styleName(given.name) : '';
    if (typeof given.id !== 'string' || !ID.test(given.id) || seen.has(given.id) || !colors || !name) return [];
    seen.add(given.id);
    return [{ id: given.id, name, colors }];
  });
}

export const isStyleId = (value: unknown): value is string => typeof value === 'string' && ID.test(value);

export function parseStyleOverrides(raw: unknown, styles: readonly string[]): Record<string, CustomStyle> | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const found: Record<string, CustomStyle> = {};
  for (const [style, colors] of Object.entries(raw)) {
    const parsed = parseCustomStyle(colors);
    if (styles.includes(style) && parsed) found[style] = parsed;
  }
  return found;
}
