// How much worse than its base a figure of a branch may be. First values, from a few runs on a Mac and in a container:
// to be replaced by limits measured on the runner that judges.
import type { Limits } from './figures.ts';

export const LIMITS: Limits = {
  'typing-p50': { atLeast: 5, share: 0.25 },
  'typing-p95': { atLeast: 30, share: 1 },
  'longest-pause': null,
  'pauses-over-50': { atLeast: 8, share: 1 },
  processor: { atLeast: 20, share: 0.25 },
  memory: { atLeast: 150, share: 0.1 },
  start: { atLeast: 500, share: 0.5 },
  'server-start': { atLeast: 1500, share: 0.5 },
  'server-processor': { atLeast: 5, share: 0.75 },
  // 230 to 350 MB over the rounds of two identical sides
  'server-memory': { atLeast: 150, share: 0.5 },
  size: { atLeast: 0.2, share: 0.05 },
};
