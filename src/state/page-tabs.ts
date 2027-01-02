import { RAIL_PAGES } from '../../shared/rail.ts';
import type { AddonsPage } from './sessions.ts';

/** What tells the page over the sessions. */
export interface PageShown { view: string; modPage: string | null; addons: AddonsPage | null; teamsOpen: boolean; automataOpen: boolean; recapOpen: boolean }

const MOD = 'mod:';

/** The pages open as tabs beside those of the sessions: each by its name in the rail, a mod on the whole page by `mod:<id>`. */
export const modOfTab = (tab: string): string | null => (tab.startsWith(MOD) ? tab.slice(MOD.length) : null);

/** The tab of the page over the sessions; none for the recap, which has none. */
export function pageTabOf({ view, modPage, addons, teamsOpen, automataOpen, recapOpen }: PageShown): string | null {
  if (modPage) return `${MOD}${modPage}`;
  if (recapOpen) return null;
  return addons ?? (view === 'dashboards' ? 'dashboards' : teamsOpen ? 'pipelines' : automataOpen ? 'automata' : null);
}

export const withPageTab = (tabs: readonly string[], tab: string | null): readonly string[] => (!tab || tabs.includes(tab) ? tabs : [...tabs, tab]);

/** Where closing `tab` goes: the one after it, else the one before. */
export function pageTabAfter(tabs: readonly string[], tab: string): string | null {
  const at = tabs.indexOf(tab);
  return at < 0 ? null : tabs[at + 1] ?? tabs[at - 1] ?? null;
}

export const parsePageTabs = (kept: unknown): string[] =>
  Array.isArray(kept) ? kept.filter((tab): tab is string => typeof tab === 'string' && (modOfTab(tab) !== null || tab !== 'swarm' && (RAIL_PAGES as readonly string[]).includes(tab))) : [];
