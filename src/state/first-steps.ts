export const FIRST_STEPS = ['agent', 'folder', 'tool', 'pipeline', 'automation', 'phone'] as const;
export type FirstStep = (typeof FIRST_STEPS)[number];

/** What this browser keeps of the first steps: those seen done once, and whether the card was closed. */
export interface FirstStepsKept { done: FirstStep[]; closed: boolean }

const isStep = (value: unknown): value is FirstStep => FIRST_STEPS.includes(value as FirstStep);

export function readFirstSteps(value: unknown): FirstStepsKept | null {
  if (typeof value !== 'object' || value === null) return null;
  const { done, closed } = value as { done?: unknown; closed?: unknown };
  return { done: Array.isArray(done) ? done.filter(isStep) : [], closed: closed === true };
}

const allDone = (done: readonly FirstStep[], offered: readonly FirstStep[]) => offered.every((step) => done.includes(step));

/** With what is done now: a step stays done once it was, and who has nothing left at the first look never sees the card. */
export function followFirstSteps(kept: FirstStepsKept | null, offered: readonly FirstStep[], now: readonly FirstStep[]): FirstStepsKept {
  const done = FIRST_STEPS.filter((step) => kept?.done.includes(step) || now.includes(step));
  return { done, closed: kept ? kept.closed : allDone(done, offered) };
}

/** The steps of the card, none when it does not show. `over`: nothing is left, it says so and goes. */
export function firstStepsShown(kept: FirstStepsKept | null, offered: readonly FirstStep[]): { steps: { step: FirstStep; done: boolean }[]; over: boolean } | null {
  if (!kept || kept.closed || !offered.length) return null;
  return { steps: offered.map((step) => ({ step, done: kept.done.includes(step) })), over: allDone(kept.done, offered) };
}

export const sameFirstSteps = (one: FirstStepsKept | null, two: FirstStepsKept | null) => JSON.stringify(one) === JSON.stringify(two);
