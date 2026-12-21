// The user's own sections of the session list (src/state/list-groups.ts): named by them, in their order, each session
// placed in one by hand; the others come first, without a title. Kept in the settings
// (Preferences.listSections), so every browser and the phone see the same ones.

import { foldTag } from './tags.ts';

export interface ListSection { id: string; name: string }
export interface ListSections { sections: ListSection[]; placed: Record<string, string>; pinned?: string[] }

export const MAX_SECTIONS = 30;
export const MAX_SECTION_NAME = 40;
const MAX_PLACED = 2000;
const MAX_PINNED = 200;

export const NO_SECTIONS: ListSections = { sections: [], placed: {} };

const isSectionId = (value: unknown): value is string => typeof value === 'string' && /^[\w-]{1,40}$/.test(value);
const isPlacedKey = (value: string) => /^(run:)?[\w-]{1,80}$/.test(value);

export const runKey = (runId: string) => `run:${runId}`;

export const sectionName = (raw: string) => raw.replace(/\s+/g, ' ').trim().slice(0, MAX_SECTION_NAME);

export function parseListSections(raw: unknown): ListSections | null {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null;
  const given = raw as Record<string, unknown>;
  const seen = new Set<string>();
  const sections = (Array.isArray(given.sections) ? given.sections : []).flatMap((each): ListSection[] => {
    if (!each || typeof each !== 'object') return [];
    const section = each as Record<string, unknown>;
    if (!isSectionId(section.id) || seen.has(section.id)) return [];
    const name = typeof section.name === 'string' ? sectionName(section.name) : '';
    if (!name) return [];
    seen.add(section.id);
    return [{ id: section.id, name }];
  }).slice(0, MAX_SECTIONS);
  const ids = new Set(sections.map((section) => section.id));
  const placedRaw = given.placed && typeof given.placed === 'object' && !Array.isArray(given.placed) ? (given.placed as Record<string, unknown>) : {};
  const placed = Object.fromEntries(
    Object.entries(placedRaw).filter((entry): entry is [string, string] => isPlacedKey(entry[0]) && typeof entry[1] === 'string' && ids.has(entry[1])).slice(-MAX_PLACED),
  );
  const pinned = [...new Set((Array.isArray(given.pinned) ? given.pinned : []).filter((key): key is string => typeof key === 'string' && isPlacedKey(key)))].slice(-MAX_PINNED);
  return { sections, placed, ...(pinned.length ? { pinned } : {}) };
}

export function addSection(current: ListSections, id: string, name: string): ListSections {
  const clean = sectionName(name);
  if (!clean || current.sections.length >= MAX_SECTIONS) return current;
  return { ...current, sections: [...current.sections, { id, name: clean }] };
}

export function renameSection(current: ListSections, id: string, name: string): ListSections {
  const clean = sectionName(name);
  if (!clean) return current;
  return { ...current, sections: current.sections.map((section) => (section.id === id ? { ...section, name: clean } : section)) };
}

export function removeSection(current: ListSections, id: string): ListSections {
  return {
    ...current,
    sections: current.sections.filter((section) => section.id !== id),
    placed: Object.fromEntries(Object.entries(current.placed).filter(([, section]) => section !== id)),
  };
}

export function placeSession(current: ListSections, sessionId: string, section: string | null): ListSections {
  const { [sessionId]: _left, ...placed } = current.placed;
  return { ...current, placed: section ? { ...placed, [sessionId]: section } : placed };
}

export const listKey = (session: { id: string; team?: { runId: string } }) => (session.team ? runKey(session.team.runId) : session.id);

export const isPinned = (current: ListSections, session: { id: string; team?: { runId: string } }) => current.pinned?.includes(listKey(session)) ?? false;

export function pinSession(current: ListSections, session: { id: string; team?: { runId: string } }, pinned: boolean): ListSections {
  const { pinned: before = [], ...rest } = current;
  const key = listKey(session);
  const next = [...before.filter((each) => each !== key), ...(pinned ? [key] : [])];
  return next.length ? { ...rest, pinned: next } : rest;
}

export function moveSection(current: ListSections, id: string, before: string | null): ListSections {
  const moving = current.sections.find((section) => section.id === id);
  if (!moving || id === before) return current;
  const rest = current.sections.filter((section) => section.id !== id);
  const at = before === null ? rest.length : rest.findIndex((section) => section.id === before);
  return { ...current, sections: [...rest.slice(0, at < 0 ? rest.length : at), moving, ...rest.slice(at < 0 ? rest.length : at)] };
}

export function shiftSection(current: ListSections, id: string, by: 1 | -1): ListSections {
  const at = current.sections.findIndex((section) => section.id === id);
  const to = at + by;
  if (at < 0 || to < 0 || to >= current.sections.length) return current;
  return moveSection(current, id, current.sections[by < 0 ? to : to + 1]?.id ?? null);
}

/** The sections' names, one per spelling: the tags the automatic tag picks from when sessions are filed by tag. */
export function sectionTags(current: ListSections): string[] {
  const seen = new Set<string>();
  return current.sections.map((section) => section.name).filter((name) => !seen.has(foldTag(name)) && seen.add(foldTag(name)));
}

/**
 * Where a session is shown. `byTag` (Preferences.sectionsByTag): the section named like one of its tags, case and
 * accents aside, wins over where it was put by hand.
 */
export function placementOf(current: ListSections, session: { id: string; team?: { runId: string }; tags?: readonly string[] }, byTag = false): string | undefined {
  const own = new Set(byTag ? (session.tags ?? []).map(foldTag) : []);
  const tagged = own.size ? current.sections.find((section) => own.has(foldTag(section.name))) : undefined;
  return tagged?.id ?? ((session.team && current.placed[runKey(session.team.runId)]) || current.placed[session.id]);
}

export function filedRuns(current: ListSections): Set<string> {
  const known = new Set(current.sections.map((section) => section.id));
  return new Set(Object.entries(current.placed).filter(([key, section]) => key.startsWith('run:') && known.has(section)).map(([key]) => key.slice(4)));
}

export function placeRun(current: ListSections, runId: string, memberIds: readonly string[], section: string | null): ListSections {
  const members = new Set(memberIds);
  const placed = Object.fromEntries(Object.entries(current.placed).filter(([key]) => !members.has(key) && key !== runKey(runId)));
  return { ...current, placed: section ? { ...placed, [runKey(runId)]: section } : placed };
}

export function keepOpenSessions(current: ListSections, open: ReadonlySet<string>, runs: ReadonlyMap<string, readonly string[]> = new Map()): ListSections {
  const runOf = new Map([...runs].flatMap(([runId, members]) => members.map((member) => [member, runId] as const)));
  const known = (key: string) => (key.startsWith('run:') ? runs.has(key.slice(4)) : open.has(key));
  const placed: Record<string, string> = {};
  for (const [key, section] of Object.entries(current.placed)) {
    const runId = runOf.get(key);
    if (runId) placed[runKey(runId)] ??= current.placed[runKey(runId)] ?? section;
    else if (known(key)) placed[key] = section;
  }
  const pinned = current.pinned?.filter(known);
  const same = pinned?.length === current.pinned?.length && Object.keys(placed).length === Object.keys(current.placed).length && Object.entries(placed).every(([key, section]) => current.placed[key] === section);
  if (same) return current;
  return { sections: current.sections, placed, ...(pinned?.length ? { pinned } : {}) };
}

export function renameTagSections(current: ListSections, from: string, to: string): ListSections {
  if (current.sections.some((section) => foldTag(section.name) === foldTag(to))) return current;
  const named = current.sections.find((section) => foldTag(section.name) === foldTag(from));
  return named ? renameSection(current, named.id, to) : current;
}
