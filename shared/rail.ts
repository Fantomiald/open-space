export const RAIL_SHORTCUT_KINDS = ['pipeline', 'trigger', 'command', 'session'] as const;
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
