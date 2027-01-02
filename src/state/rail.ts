import type { RailPage } from '../../shared/rail.ts';

/** The pages this rail has: the Swarm is the native window's alone. */
export type PageHere = Exclude<RailPage, 'swarm'>;

/** `ids` with `id` moved to the place of `target`; unchanged when either is not in it. */
export function moveOnto(ids: readonly string[], id: string, target: string): string[] {
  const to = ids.indexOf(target);
  if (to < 0 || !ids.includes(id)) return [...ids];
  return ids.filter((each) => each !== id).toSpliced(to, 0, id);
}

/** How far under the last pinned mod a carried one is still taken: the natural gesture to put it last. */
const DROP_BELOW_PX = 16;

interface Span { top: number; bottom: number }

/** The pinned mod whose place a carried one takes at this point, or null outside the drop zone: the rail's width, from the top of the group to a little below it. */
export function pinAt(at: { x: number; y: number }, rail: { left: number; right: number }, group: Span, pins: readonly (Span & { id: string })[]): string | null {
  if (at.x < rail.left || at.x > rail.right || at.y < group.top || at.y > group.bottom + DROP_BELOW_PX) return null;
  const away = ({ top, bottom }: Span) => Math.abs((top + bottom) / 2 - at.y);
  return pins.reduce<(Span & { id: string }) | null>((near, pin) => (near && away(near) <= away(pin) ? near : pin), null)?.id ?? null;
}

interface RailState { hidden: readonly RailPage[]; isOpen: boolean; small: boolean; mayHide: boolean }

/**
 * A hidden page still shows while it is open, so that the rail always says where one is, and wherever it could not be
 * brought back: on a small screen, whose rail has no menu, and on a linked device that may not change the setting.
 */
export const isPageShown = (page: RailPage, { hidden, isOpen, small, mayHide }: RailState) => isOpen || small || !mayHide || !hidden.includes(page);

export const togglePage = (page: RailPage, hidden: readonly RailPage[]): RailPage[] => (hidden.includes(page) ? hidden.filter((each) => each !== page) : [...hidden, page]);
