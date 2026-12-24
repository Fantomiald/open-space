// What the speed test measures, in the order it is shown. For every figure, higher is worse.
export const FIGURES = [
  { name: 'typing-p50', label: 'typing p50', unit: 'ms' },
  { name: 'typing-p95', label: 'typing p95', unit: 'ms' },
  { name: 'longest-pause', label: 'longest pause', unit: 'ms' },
  { name: 'pauses-over-50', label: 'pauses over 50 ms', unit: 'count' },
  { name: 'processor', label: 'processor', unit: '%' },
  { name: 'memory', label: 'memory', unit: 'MB' },
  { name: 'start', label: 'start', unit: 'ms' },
  { name: 'server-start', label: 'server start', unit: 'ms' },
  { name: 'server-processor', label: 'server processor', unit: '%' },
  { name: 'server-memory', label: 'server memory', unit: 'MB' },
  // from a session's tool call to a second client of the server receiving it
  { name: 'delay-p50', label: 'delay p50', unit: 'ms' },
  { name: 'delay-p95', label: 'delay p95', unit: 'ms' },
  { name: 'size', label: 'size of what ships', unit: 'MB' },
] as const;

export type FigureName = (typeof FIGURES)[number]['name'];
export type Figures = Record<FigureName, number>;
/** A slowdown counts above the larger of `atLeast` and `share` of the base. null: shown, not judged. */
export type Limit = { atLeast: number; share: number } | null;
export type Limits = Record<FigureName, Limit>;
