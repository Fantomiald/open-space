// The tables of notes/measures.md, made from the JSON files of this folder so that no figure is copied by hand.
//
//   node prototype/docs/measures/table.ts
import { readFileSync } from 'node:fs';
import path from 'node:path';

type Figures = Record<string, number | null>;
interface Screens { summary: Record<string, Figures>; results?: { side: string; loadBefore: number; busy?: { typingMs: { p95: number | null } } }[] }
interface Server { medians: Record<string, Figures> }
interface Sizes { parts: Record<string, string>; bytes: Record<string, Record<string, number | null>> }

const SIDES: Record<string, string> = { react: 'React', gpui: 'GPUI', rune: 'Rune', 'gpui-picture': 'GPUI, rendered', 'rune-picture': 'Rune, rendered', node: 'Node', bun: 'Bun' };

const SCREEN_ROWS: Record<string, string> = {
  idleTypingP50: 'Typing p50, idle (ms)', idleTypingP95: 'Typing p95, idle (ms)', busyTypingP50: 'Typing p50, 8 writing (ms)', busyTypingP95: 'Typing p95, 8 writing (ms)',
  longestPauseMs: 'Longest pause, 8 writing (ms)', pausesOver50: 'Pauses over 50 ms, 8 writing', quietCpuPercent: 'Processor, nothing going on (% of a core)',
  idleCpuPercent: 'Processor, typing idle (%)', busyCpuPercent: 'Processor, 8 writing (%)', drawsPerSecond: 'Draws a second, 8 writing',
  memoryStartMB: 'Memory at start (MiB)', memoryEndMB: 'Memory at the end (MiB)', startMs: 'Start (ms)',
};

const SERVER_ROWS: Record<string, string> = {
  sizeMB: 'Size with what must ship (MiB)', gzipMB: 'The same, gzipped (MiB)', firstAnswerMs: 'Start to first answer (ms)', idleMB: 'Memory idle (MiB)',
  writingMB: 'Memory, 8 writing, peak (MiB)', delayP50Ms: 'Output to client p50 (ms)', delayP95Ms: 'Output to client p95 (ms)',
};

const shown = (value: number | null | undefined) => (value === null || value === undefined ? '-' : String(Math.round(value * 10) / 10));

function markdown(columns: string[], rows: [string, string[]][]) {
  return [`| | ${columns.join(' | ')} |`, `| --- |${' --- |'.repeat(columns.length)}`, ...rows.map(([label, cells]) => `| ${label} | ${cells.join(' | ')} |`)].join('\n');
}

const named = (keys: string[]) => keys.map((key) => SIDES[key] ?? key);

export function screens({ summary, results = [] }: Screens) {
  const sides = Object.keys(summary);
  const of = (side: string, read: (run: NonNullable<Screens['results']>[number]) => number | null | undefined) => results.filter((run) => run.side === side).map((run) => shown(read(run))).join(', ') || '-';
  return markdown(named(sides), [
    ...Object.entries(SCREEN_ROWS).map(([key, label]): [string, string[]] => [label, sides.map((side) => shown(summary[side][key]))]),
    ['Typing p95, 8 writing, each run (ms)', sides.map((side) => of(side, (run) => run.busy?.typingMs.p95))],
    ['Load at the start of each run', sides.map((side) => of(side, (run) => run.loadBefore))],
  ]);
}

export function server({ medians }: Server) {
  const names = Object.keys(medians);
  return markdown(named(names), Object.entries(SERVER_ROWS).map(([key, label]) => [label, names.map((name) => shown(medians[name][key]))]));
}

/** MB of 1,000,000 bytes, as in the report of the GPUI prototype. */
export function sizes({ parts, bytes }: Sizes) {
  const names = Object.keys(bytes);
  const mb = (value: number | null | undefined) => shown(value === null || value === undefined ? value : value / 1_000_000);
  const total = (name: string) => Object.values(bytes[name]).reduce<number>((sum, value) => sum + (value ?? 0), 0);
  return markdown(names, [
    ...Object.entries(parts).map(([key, label]): [string, string[]] => [label, names.map((name) => mb(bytes[name][key]))]),
    ['**Total**', names.map((name) => mb(total(name)))],
  ]);
}

/** The figures of `now` more than a quarter away from those of `before`. */
export function apart(now: Screens, before: Screens) {
  return Object.keys(before.summary).flatMap((side) => Object.entries(SCREEN_ROWS).flatMap(([key, label]) => {
    const is = now.summary[side]?.[key], was = before.summary[side]?.[key];
    if (typeof is !== 'number' || typeof was !== 'number' || Math.abs(is - was) <= was / 4) return [];
    return [`${SIDES[side]}, ${label}: ${shown(is)} now, ${shown(was)} before`];
  }));
}

export const read = <T>(file: string) => JSON.parse(readFileSync(path.join(import.meta.dirname, file), 'utf8')) as T;

export const tables = (from: typeof read) => [
  screens(from('runs-1min.json')), screens(from('run-10min.json')), screens(from('retake-gpui.json')), server(from('server.json')), sizes(from('size.json')),
];

if (process.argv[1] === import.meta.filename) {
  console.log(tables(read).join('\n\n'));
  const before = read<Screens>('../../gpui/docs/measures/runs-1min.json');
  console.log(`\nMore than a quarter away from the GPUI report:\n${apart(read('runs-1min.json'), before).join('\n') || 'none'}`);
}
