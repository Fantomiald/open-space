import { mostUrgent, type Need } from './list-groups.ts';

export interface HiddenRow { need: Need | null; count: number; row: boolean }

/** What the end of the list hides: how many wait for the user and the most urgent of them, else how many sessions. */
export function belowOf(hidden: readonly HiddenRow[]): { need: Need | null; count: number } | null {
  const need = mostUrgent(hidden.map((each) => each.need));
  const count = hidden.filter((each) => (need ? each.need : each.row)).reduce((sum, each) => sum + each.count, 0);
  return count ? { need, count } : null;
}
