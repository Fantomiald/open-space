import type { RailPage } from '../../shared/rail.ts';

/** `ids` with `id` moved to the place of `target`; unchanged when either is not in it. */
export function moveOnto(ids: readonly string[], id: string, target: string): string[] {
  const to = ids.indexOf(target);
  if (to < 0 || !ids.includes(id)) return [...ids];
  return ids.filter((each) => each !== id).toSpliced(to, 0, id);
}

/** A hidden page still shows while it is open, so that the rail always says where one is. */
export const isPageShown = (page: RailPage, hidden: readonly RailPage[], isOpen: boolean) => isOpen || !hidden.includes(page);

export const togglePage = (page: RailPage, hidden: readonly RailPage[]): RailPage[] => (hidden.includes(page) ? hidden.filter((each) => each !== page) : [...hidden, page]);
