// The sessions open as tabs (Preferences.sessionLayout): each window of the stack holds a group of them and shows one.
// Their order never changes by itself. Kept in this browser. Pure functions: the store (sessions.ts) moves the windows.
import { NO_SECTIONS, placementOf, type ListSections } from '../../shared/list-sections.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { Columns } from './stack.ts';

const MAX_CLOSED = 20;
const DAY_MS = 24 * 60 * 60 * 1000;

export interface TabsState {
  on: boolean;
  /** one group per window, in the order the tabs were opened; exactly one tab of each is shown */
  groups: string[][];
  /** the tabs opened by a click only, one per window at most: the next one opened takes its place */
  previews: string[];
  /** the last ones closed, the latest first */
  closed: string[];
  /** the sections folded in the bar */
  folded: string[];
  /** when each was last shown */
  visited: Record<string, number>;
}

export const NO_TABS: TabsState = { on: false, groups: [], previews: [], closed: [], folded: [], visited: {} };

const strings = (raw: unknown): string[] => (Array.isArray(raw) ? raw.filter((each): each is string => typeof each === 'string') : []);

/** What this browser kept, whatever it holds: a session is in one group only. */
export function parseTabs(raw: unknown): TabsState {
  if (!raw || typeof raw !== 'object') return NO_TABS;
  const given = raw as Record<string, unknown>;
  const known = new Set<string>();
  const groups = (Array.isArray(given.groups) ? given.groups : [])
    .map((group) => strings(group).filter((id) => !known.has(id) && known.add(id)))
    .filter((group) => group.length > 0);
  const visited = given.visited && typeof given.visited === 'object' ? Object.entries(given.visited).filter((entry): entry is [string, number] => typeof entry[1] === 'number') : [];
  return tidy({ on: given.on === true, groups, previews: strings(given.previews), closed: strings(given.closed), folded: strings(given.folded), visited: Object.fromEntries(visited) });
}

/** Drops the empty groups and what is remembered of the tabs gone; a window keeps one preview at most. */
function tidy(tabs: TabsState): TabsState {
  const groups = tabs.groups.filter((group) => group.length > 0);
  const here = new Set(groups.flat());
  const previews = groups.flatMap((group) => group.filter((id) => tabs.previews.includes(id)).slice(-1));
  return {
    ...tabs, groups, previews,
    closed: tabs.closed.filter((id) => !here.has(id)).slice(0, MAX_CLOSED),
    visited: Object.fromEntries(Object.entries(tabs.visited).filter(([id]) => here.has(id))),
  };
}

const remember = (closed: readonly string[], ids: readonly string[]) => [...ids, ...closed.filter((id) => !ids.includes(id))];

export const groupOf = (tabs: TabsState, id: string): string[] | undefined => tabs.groups.find((group) => group.includes(id));

/** The tab a window shows, among those open. */
export const shownIn = (group: readonly string[], openIds: readonly string[]): string | undefined => group.find((id) => openIds.includes(id));

/** The tab of a session, or of its pipeline run: a run has one tab, whichever of its agents is in it. */
export function tabFor(tabs: TabsState, sessions: Readonly<Record<string, SessionInfo>>, id: string): string {
  const all = tabs.groups.flat();
  if (all.includes(id)) return id;
  const runId = sessions[id]?.team?.runId;
  return (runId && all.find((other) => sessions[other]?.team?.runId === runId)) || id;
}

/** `id` opens in the window that shows `beside`, after it; it takes the place of the window's preview. */
export function withTab(tabs: TabsState, id: string, beside: string | null, preview: boolean): TabsState {
  if (groupOf(tabs, id)) return preview ? tabs : fixed(tabs, id);
  const previews = preview ? [...tabs.previews, id] : tabs.previews;
  const group = beside ? groupOf(tabs, beside) : undefined;
  if (!group) return tidy({ ...tabs, groups: [...tabs.groups, [id]], previews });
  const replaced = preview ? group.find((other) => tabs.previews.includes(other)) : undefined;
  const next = replaced
    ? group.map((other) => (other === replaced ? id : other))
    : group.toSpliced(group.indexOf(beside!) + 1, 0, id);
  return tidy({ ...tabs, groups: tabs.groups.map((other) => (other === group ? next : other)), previews });
}

/** A tab that stays: the next one opened no longer takes its place. */
export const fixed = (tabs: TabsState, id: string): TabsState =>
  (tabs.previews.includes(id) ? { ...tabs, previews: tabs.previews.filter((other) => other !== id) } : tabs);

export function withoutTabs(tabs: TabsState, ids: readonly string[]): TabsState {
  const gone = ids.filter((id) => groupOf(tabs, id));
  if (!gone.length) return tabs;
  return tidy({ ...tabs, groups: tabs.groups.map((group) => group.filter((id) => !gone.includes(id))), closed: remember(tabs.closed, gone) });
}

/** Forgets the sessions that no longer exist, among the closed ones too. */
export function keepTabs(tabs: TabsState, keeps: (id: string) => boolean): TabsState {
  if ([...tabs.groups.flat(), ...tabs.closed].every(keeps)) return tabs;
  return tidy({ ...tabs, groups: tabs.groups.map((group) => group.filter(keeps)), closed: tabs.closed.filter(keeps) });
}

/** Every tab in one window, `id` among them. */
export function gathered(tabs: TabsState, id: string, beside: string | null): TabsState {
  const all = withTab(tabs, id, beside, false);
  return tidy({ ...all, groups: [all.groups.flat()] });
}

/**
 * `id` carried by hand: in the window of `into`, before the tab `before` (null: last). It is a tab the user wants, so it stays.
 */
export function movedTab(tabs: TabsState, id: string, into: string, before: string | null): TabsState {
  if (id === before) return fixed(tabs, id);
  const target = groupOf(tabs, into);
  if (!target) return tabs;
  const groups = tabs.groups.map((group) => {
    const rest = group.filter((other) => other !== id);
    if (group !== target) return rest;
    const at = before === null ? -1 : rest.indexOf(before);
    return at === -1 ? [...rest, id] : rest.toSpliced(at, 0, id);
  });
  return tidy(fixed({ ...tabs, groups }, id));
}

/** `id` in a window of its own. */
export const apart = (tabs: TabsState, id: string): TabsState =>
  tidy({ ...fixed(tabs, id), groups: [...tabs.groups.map((group) => group.filter((other) => other !== id)), [id]] });

/**
 * The groups once the windows changed, `before` and `shown` being the sessions they showed and show. A session that
 * took the place of another in its window takes its tab; one shown in a window of its own leaves its group; the tabs
 * of a window that closed join the window before it. With no window left, every tab is closed.
 */
export function settled(tabs: TabsState, before: readonly string[], shown: readonly string[]): TabsState {
  if (!shown.length) return tabs.groups.length ? tidy({ ...tabs, groups: [], closed: remember(tabs.closed, tabs.groups.flat()) }) : tabs;
  const groups = tabs.groups.map((group) => [...group]);
  let { previews } = tabs;
  const shows = (group: readonly string[]) => group.some((id) => shown.includes(id));
  for (const id of shown) {
    if (groups.some((group) => group.includes(id))) continue;
    const orphan = groups.find((group) => !shows(group) && group.some((other) => before.includes(other)));
    const left = orphan?.find((other) => before.includes(other));
    if (!orphan || !left) { groups.push([id]); continue; }
    orphan.splice(orphan.indexOf(left), 1, id);
    previews = previews.map((other) => (other === left ? id : other));
  }
  for (const group of [...groups]) {
    const here = group.filter((id) => shown.includes(id));
    if (here.length < 2) continue;
    const keeper = here.find((id) => before.includes(id)) ?? here[0];
    for (const id of here) {
      if (id === keeper) continue;
      group.splice(group.indexOf(id), 1);
      groups.push([id]);
    }
  }
  const kept: string[][] = [];
  const early: string[] = [];
  for (const group of groups) {
    if (shows(group)) kept.push(group);
    else (kept.at(-1) ?? early).push(...group);
  }
  kept[0].push(...early);
  const next = tidy({ ...tabs, groups: kept, previews });
  return JSON.stringify(next) === JSON.stringify(tabs) ? tabs : next;
}

/** The windows a reload brings back: a session that is gone gives its place to another tab of its window. */
export function withStandIns(columns: Columns, tabs: TabsState, known: (id: string) => boolean): string[][] {
  const taken = new Set(columns.flat());
  return columns.map((column) => column.map((id) => {
    if (known(id)) return id;
    const other = groupOf(tabs, id)?.find((each) => known(each) && !taken.has(each));
    if (!other) return id;
    taken.add(other);
    return other;
  }));
}

/** The tab shown once `id` closes: the one after it as they are laid out in the bar, else the one before. */
export function neighbour(order: readonly string[], id: string): string | null {
  const at = order.indexOf(id);
  return order[at + 1] ?? order[at - 1] ?? null;
}

/** The tabs not shown that were shown last: their conversations stay in memory. */
export const recentTabs = (tabs: TabsState, shown: readonly string[], count: number): string[] =>
  tabs.groups.flat().filter((id) => !shown.includes(id)).sort((a, b) => (tabs.visited[b] ?? 0) - (tabs.visited[a] ?? 0)).slice(0, count);

/** The tabs nobody opened for `days` days, among those `calm` says have nothing to say. One never dated is left alone. */
export function quietTabs(tabs: TabsState, shown: readonly string[], days: number, now: number, calm: (id: string) => boolean): string[] {
  if (days <= 0) return [];
  return tabs.groups.flat().filter((id) => !shown.includes(id) && tabs.visited[id] !== undefined && now - tabs.visited[id] > days * DAY_MS && calm(id));
}

export interface TabSection { key: string; name: string | null; ids: string[] }
export interface TabGrouping { sections?: ListSections; byTag: boolean; grouped: boolean; tagsOfRun: (runId: string) => readonly string[] | undefined }

/** A window's tabs by section of the session list, in the list's order: those in no section first, without a name. */
export function tabSections(ids: readonly string[], sessions: Readonly<Record<string, SessionInfo>>, { sections = NO_SECTIONS, byTag, grouped, tagsOfRun }: TabGrouping): TabSection[] {
  const known = ids.filter((id) => sessions[id]);
  if (!grouped) return known.length ? [{ key: '', name: null, ids: known }] : [];
  const sectionOf = (id: string) => {
    const session = sessions[id];
    const placed = placementOf(sections, session.team ? { ...session, tags: tagsOfRun(session.team.runId) ?? session.tags } : session, byTag);
    return sections.sections.some((section) => section.id === placed) ? placed! : '';
  };
  const placed = known.map((id) => ({ id, section: sectionOf(id) }));
  return [{ id: '', name: null }, ...sections.sections].flatMap(({ id, name }) => {
    const own = placed.filter(({ section }) => section === id).map((each) => each.id);
    return own.length ? [{ key: id, name, ids: own }] : [];
  });
}

/**
 * The tabs that fit in `room` pixels, in their order, each needing `need` at least: the one shown always does, then
 * the first ones; `more` is what the button that lists the others takes.
 */
export function fittingTabs(tabs: readonly { id: string; need: number }[], shown: string | undefined, room: number, more: number): Set<string> {
  const total = tabs.reduce((sum, tab) => sum + tab.need, 0);
  if (total <= room) return new Set(tabs.map((tab) => tab.id));
  const own = tabs.find((tab) => tab.id === shown);
  let left = room - more - (own?.need ?? 0);
  const fit = new Set(own ? [own.id] : []);
  for (const tab of tabs) {
    if (tab === own) continue;
    if (tab.need > left) break;
    left -= tab.need;
    fit.add(tab.id);
  }
  return fit;
}
