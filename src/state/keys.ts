// What Settings > Keys shows of the vault (shared/secrets.ts StoredKey): who each one is for and who used it, and whether it has not been used for long. Pure, tested without the page.
import type { KeyLink, StoredKey } from '../../shared/secrets.ts';

/** A key not used for longer than this is shown in amber: maybe a key nobody needs any more. */
export const STALE_AFTER_MS = 30 * 24 * 60 * 60 * 1000;

/** The keys in the order of the list: by name, then by scope (every session first). */
export function sortKeys(keys: readonly StoredKey[]): StoredKey[] {
  const rank = { all: 0, project: 1, trigger: 2, mod: 3, account: 4, tool: 5 } as const;
  return [...keys].sort((a, b) => a.name.localeCompare(b.name) || rank[a.scope] - rank[b.scope] || (a.owner ?? '').localeCompare(b.owner ?? ''));
}

export const isStale = (key: StoredKey, now: number) => !!key.lastUsed && now - key.lastUsed.at > STALE_AFTER_MS;

/** The projects a key can be kept for from the settings: those of the sessions, and those already holding a key, once each. */
export function projectChoices(sessionProjects: readonly (string | undefined)[], keys: readonly StoredKey[]): string[] {
  const found = [...sessionProjects, ...keys.filter((key) => key.scope === 'project').map((key) => key.owner)].filter((each): each is string => !!each);
  return [...new Set(found)].sort((a, b) => a.localeCompare(b));
}

/** The saved keys a trigger of `project` can be linked to: those for every session and its project's, that can still be read. */
export function linkableKeys(keys: readonly StoredKey[], project: string | undefined): StoredKey[] {
  return sortKeys(keys.filter((key) => !key.unreadable && (key.scope === 'all' || (key.scope === 'project' && !!project && key.owner === project))));
}

export const isLinked = (key: StoredKey, links: readonly KeyLink[]) => links.some((link) => link.name === key.name && link.scope === key.scope && link.project === key.owner);
