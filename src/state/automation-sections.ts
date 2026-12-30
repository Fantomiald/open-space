// The user's own sections of the Pipelines and Automations pages (Preferences.automationSections): one set for both,
// each page showing those that hold something on it. Pure functions, tested without a DOM.
import { moveSection, type ListSection, type ListSections } from '../../shared/list-sections.ts';

/** `section` null: those in no section, first and without a title. */
export interface FiledGroup<T> { section: ListSection | null; items: T[] }

/**
 * The groups of a page, in order. `known`: the ids of every pipeline and automation. A section with nothing here shows
 * when it holds nothing anywhere, so that it can be filled or deleted; `apart` has the others, and the one of no
 * section when it is empty: places to drop on while something is carried.
 */
export function filedGroups<T extends { id: string }>(items: readonly T[], sections: ListSections, known: ReadonlySet<string>): { groups: FiledGroup<T>[]; apart: FiledGroup<T>[] } {
  const ids = new Set(sections.sections.map((section) => section.id));
  const placeOf = (id: string) => (ids.has(sections.placed[id]) ? sections.placed[id] : null);
  const used = new Set(Object.keys(sections.placed).filter((id) => known.has(id)).map(placeOf));
  const all = [null, ...sections.sections].map((section) => ({ section, items: items.filter((item) => placeOf(item.id) === (section?.id ?? null)) }));
  const shows = ({ section, items: held }: FiledGroup<T>) => held.length > 0 || (section !== null && !used.has(section.id));
  return { groups: all.filter(shows), apart: sections.sections.length ? all.filter((group) => !shows(group)).reverse() : [] };
}

/** What a page shows first. */
export const firstFiled = <T extends { id: string }>(items: readonly T[], sections: ListSections): T | undefined => filedGroups(items, sections, new Set()).groups.flatMap((group) => group.items)[0];

/** Moves a section past the next one shown, whatever is hidden between the two. */
export function stepSection(sections: ListSections, shown: readonly string[], id: string, by: 1 | -1): ListSections {
  const beside = shown[shown.indexOf(id) + by];
  if (!shown.includes(id) || beside === undefined) return sections;
  if (by < 0) return moveSection(sections, id, beside);
  const after = sections.sections.findIndex((section) => section.id === beside) + 1;
  return moveSection(sections, id, sections.sections[after]?.id ?? null);
}
