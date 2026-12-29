/** The pages of the rail that can be hidden. Sessions, the search and the settings always stay. */
export const RAIL_PAGES = ['pipelines', 'automata', 'work', 'tools', 'mods', 'dashboards'] as const;
export type RailPage = (typeof RAIL_PAGES)[number];

export const parseRailHidden = (raw: unknown): RailPage[] | null => (Array.isArray(raw) ? RAIL_PAGES.filter((page) => raw.includes(page)) : null);

export const RAIL_SHORTCUT_KINDS = ['pipeline', 'trigger', 'command', 'snippet', 'session'] as const;
export type RailShortcutKind = (typeof RAIL_SHORTCUT_KINDS)[number];
export interface RailShortcut { kind: RailShortcutKind; id: string }

export const MAX_RAIL_SHORTCUTS = 6;

const ID = /^[\w.:-]{1,120}$/;

export const sameShortcut = (a: RailShortcut, b: RailShortcut) => a.kind === b.kind && a.id === b.id;

export function parseRailShortcuts(raw: unknown): RailShortcut[] | null {
  if (!Array.isArray(raw)) return null;
  return raw.reduce<RailShortcut[]>((kept, each: unknown) => {
    const { kind: asked, id } = (each && typeof each === 'object' ? each : {}) as Record<string, unknown>;
    const kind = RAIL_SHORTCUT_KINDS.find((known) => known === asked);
    if (!kind || typeof id !== 'string' || !ID.test(id) || kept.length >= MAX_RAIL_SHORTCUTS) return kept;
    const shortcut = { kind, id };
    return kept.some((other) => sameShortcut(other, shortcut)) ? kept : [...kept, shortcut];
  }, []);
}
