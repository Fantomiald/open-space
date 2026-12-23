// Says which figures of a branch are clearly slower than its base: by more than the limit, round after round.
import { FIGURES, type FigureName, type Figures, type Limits } from './figures.ts';

export type Row = {
  name: FigureName;
  before: number;
  after: number;
  difference: number;
  limit: number | null;
  /** rounds where the branch is worse than the base by more than half the limit */
  slowerRounds: number;
  verdict: 'ok' | 'slower' | 'shown';
};

export function median(values: number[]) {
  const sorted = values.toSorted((a, b) => a - b);
  const middle = sorted.length >> 1;
  return sorted.length % 2 ? sorted[middle]! : (sorted[middle - 1]! + sorted[middle]!) / 2;
}

/** `base[i]` and `branch[i]` are the two sides of round i. */
export function judge(base: Figures[], branch: Figures[], limits: Limits): Row[] {
  const rounds = base.length;
  if (rounds === 0 || branch.length !== rounds) throw new Error(`cannot compare ${rounds} rounds of the base with ${branch.length} of the branch`);
  // one noisy round in four is forgiven, none when there are three or fewer
  const needed = rounds <= 3 ? rounds : rounds - 1;
  return FIGURES.map(({ name }) => {
    const measured = (side: Figures[]) => side.map((figures) => {
      // a comparison with NaN is false: a figure left out would pass
      if (!Number.isFinite(figures[name])) throw new Error(`${name} was not measured`);
      return figures[name];
    });
    const old = measured(base);
    const now = measured(branch);
    const before = median(old);
    const after = median(now);
    const difference = after - before;
    const allowed = limits[name];
    const limit = allowed && Math.max(allowed.atLeast, allowed.share * before);
    const slowerRounds = now.filter((value, i) => value - old[i]! > (limit ?? 0) / 2).length;
    const judged = difference > (limit ?? Number.POSITIVE_INFINITY) && slowerRounds >= needed ? 'slower' : 'ok';
    return { name, before, after, difference, limit, slowerRounds, verdict: limit === null ? 'shown' : judged };
  });
}
