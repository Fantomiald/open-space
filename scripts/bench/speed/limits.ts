// How much worse than its base a figure of a branch may be: the larger of `atLeast` and `share` of the base.
// Measured on 22 Dec 2026 on GitHub's ubuntu-latest runner (4 cores): 20 runs comparing one commit with itself, three
// rounds a side. Beside each figure, the range of the base's medians and the widest gap seen between the two medians.
// Each limit is at least 1.5 times that gap; a figure that would need more than +100% of its base is not judged.
import type { Limits } from './figures.ts';

export const LIMITS: Limits = {
  // 22 to 31 ms, 2 ms apart at most
  'typing-p50': { atLeast: 5, share: 0.25 },
  // 66 to 176 ms, 38 ms apart
  'typing-p95': { atLeast: 60, share: 0.5 },
  // 164 to 372 ms, 119 ms apart: would need +109%
  'longest-pause': null,
  // 9 to 23, 4 apart
  'pauses-over-50': { atLeast: 8, share: 0.5 },
  // 141 to 168%, 6 points apart
  processor: { atLeast: 15, share: 0.1 },
  // 2000 to 2057 MB, 38 MB apart
  memory: { atLeast: 100, share: 0.05 },
  // 840 to 1383 ms, 227 ms apart
  start: { atLeast: 400, share: 0.3 },
  // 2597 to 5199 ms, 102 ms apart
  'server-start': { atLeast: 250, share: 0.1 },
  // 6 to 9%, under 1 point apart
  'server-processor': { atLeast: 3, share: 0.25 },
  // 239 to 353 MB, 100 MB apart
  'server-memory': { atLeast: 150, share: 0.5 },
  // the same 13 MB on every run
  size: { atLeast: 0.2, share: 0.05 },
};
