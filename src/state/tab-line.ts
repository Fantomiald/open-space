// The tabs of the sessions and those of the pages on one line: a page stands where it was carried, before a session, or
// after them all.
import { groupOf, type TabsState } from './tabs.ts';

/** The sessions, in the order of their bar, with the pages among them. */
export function tabLine(sessions: readonly string[], pages: readonly string[], before: Readonly<Record<string, string>>): string[] {
  const stands = (page: string) => (sessions.includes(before[page]) ? before[page] : null);
  return [...sessions.flatMap((session) => [...pages.filter((page) => stands(page) === session), session]), ...pages.filter((page) => stands(page) === null)];
}

/** The line once `id` is before the tab `before` (null: last). */
export function carried(line: readonly string[], id: string, before: string | null): string[] {
  if (before === id) return [...line];
  const rest = line.filter((tab) => tab !== id);
  const at = before === null ? -1 : rest.indexOf(before);
  return rest.toSpliced(at < 0 ? rest.length : at, 0, id);
}

/** The session each page of a line is before; nothing for those after them all. */
export function pagesBefore(line: readonly string[], pages: readonly string[]): Record<string, string> {
  return Object.fromEntries(line.flatMap((tab, at) => {
    const next = pages.includes(tab) ? line.slice(at).find((other) => !pages.includes(other)) : undefined;
    return next ? [[tab, next]] : [];
  }));
}

/**
 * Where the session `id` lands when carried before `before`: it keeps to its section, whose end is where a drop past
 * every tab takes it. Undefined: it cannot go there. `section`: that of a session, null for a page.
 */
export function landing(line: readonly string[], id: string, before: string | null, section: (tab: string) => string | null): string | null | undefined {
  const own = section(id), next = carried(line, id, before), at = next.indexOf(id);
  if (at < 0) return undefined;
  const isSession = (tab: string) => section(tab) !== null;
  const beside = (tab: string | undefined) => tab !== undefined && section(tab) === own;
  if (beside(next.slice(0, at).findLast(isSession)) || beside(next.slice(at + 1).find(isSession))) return before;
  if (before !== null) return undefined;
  const last = next.findLastIndex((tab) => tab !== id && section(tab) === own);
  if (last < 0) return undefined;
  const after = next[last + 1];
  return after === undefined || after === id ? null : after;
}

/** The session that took the tab of `gone`, in its `group`. */
function heirOf(tabs: TabsState, was: TabsState, group: readonly string[], gone: string): string | undefined {
  const at = group.indexOf(gone);
  const heir = tabs.groups.find((next) => next.length === group.length && next.every((id, index) => index === at || id === group[index]))?.[at];
  return heir !== undefined && !groupOf(was, heir) ? heir : undefined;
}

/**
 * The pages stay where they are once the sessions they were before are gone: before what took their tab, else before the
 * next one that is left, in the `order` of the bar.
 */
export function pagesKept(tabs: TabsState, was: TabsState, order: (group: readonly string[]) => readonly string[]): TabsState {
  const entries = Object.entries(tabs.pages);
  if (entries.every(([, session]) => groupOf(tabs, session))) return tabs;
  const pages = entries.flatMap(([page, session]) => {
    if (groupOf(tabs, session)) return [[page, session]];
    const group = groupOf(was, session);
    if (!group) return [];
    const shown = order(group), line = shown.includes(session) ? shown : group;
    const heir = heirOf(tabs, was, group, session) ?? line.slice(line.indexOf(session)).find((id) => groupOf(tabs, id));
    return heir ? [[page, heir]] : [];
  });
  return { ...tabs, pages: Object.fromEntries(pages) };
}
