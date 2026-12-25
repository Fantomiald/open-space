// Writes the tables of docs/server-measures.md from the result files in results/, and nothing else of the page.
//   node scripts/bench/server-page.ts
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import type { Measured, medians } from './server-measures.ts';
import { FIGURES } from './speed/figures.ts';

export const PAGE = path.join(import.meta.dirname, '..', '..', 'docs', 'server-measures.md');
const RESULTS = path.join(import.meta.dirname, 'results');

const SYSTEMS: Record<string, string> = {
  'macos-arm64': 'macOS, Apple silicon',
  'linux-arm64': 'Linux, arm64, in a container',
  'linux-x64': 'Linux, x64, in a container',
};

interface Machine { cpu?: string; cores: number; system: string; node?: string }
interface Side { commit: string; median: ReturnType<typeof medians>; rounds: (Measured & { load: number })[] }
interface Server { measured: string; machine: Machine; base: Side; branch: Side }
interface Size { base: Record<string, number>; branch: Record<string, number> }
interface Speed { base: string; rounds: unknown[]; machine: Machine; medians: Record<'base' | 'branch', Record<string, number>>; verdicts: { name: string; verdict: string }[] }

const ROWS: [keyof Measured, string, string][] = [
  ['startMs', 'start', ' ms'],
  ['idleMB', 'memory, idle', ' MB'],
  ['writingMB', 'memory, 8 sessions writing', ' MB'],
  ['peakMB', 'memory, highest while they write', ' MB'],
  ['processorPercent', 'processor while they write', ' %'],
  ['delayP50', 'delay p50', ' ms'],
  ['delayP95', 'delay p95', ' ms'],
  ['lines', 'lines received', ''],
];

const table = (head: string[], rows: string[][]) => [head, head.map(() => '---'), ...rows].map((cells) => `| ${cells.join(' | ')} |`.replaceAll('|  |', '| |')).join('\n');
const megabytes = (bytes: number) => `${(bytes / 1_048_576).toFixed(1)} MB`;

/** The figures of each run, in order, said once when they are the same. */
const each = (values: (number | string)[]) => new Set(values).size === 1 ? `${values[0]}` : values.join(' / ');

/** One figure of one side: its median in each run, and with two runs what all their rounds ranged over. */
function figure(sides: Side[], name: keyof Measured, unit: string) {
  if (name === 'lines' || sides.length === 1) return `${each(sides.map((side) => side.median[name]))}${unit}`;
  const all = sides.flatMap((side) => side.rounds.map((round) => round[name]));
  const lowest = Math.min(...all), highest = Math.max(...all);
  const range = lowest === highest ? `${lowest}` : `${lowest} to ${highest}`;
  return `${sides.map((side) => side.median[name]).join(' / ')}${unit} (${range})`;
}

/** What two runs are, said once above their table. */
function aboutRuns(servers: Server[]) {
  if (servers.length === 1) return '';
  const first = servers[0]!, last = servers.at(-1)!;
  const rounds = last.base.rounds.length;
  const plural = rounds > 1 ? 's' : '';
  const earlier = first.branch.commit === last.branch.commit ? '' : ` The first run was made at ${first.branch.commit}.`;
  return ` Two runs of ${rounds} round${plural} a side: each figure is the median of the first run, then of the second, with the lowest and highest round of both.${earlier}`;
}

function speedPart(runs: Speed[]) {
  const last = runs.at(-1)!;
  const twice = runs.length > 1 ? ', run twice: the first run, then the second' : '';
  return [
    `With the page in front of it (\`npm run speed\`, ${last.rounds.length} rounds a side, against ${last.base.slice(0, 8)}${twice}). The figures without "server" in their name are the page's, in Chrome:`,
    table(['', 'Before', 'After', 'Result'], FIGURES.map(({ name, label, unit }) => {
      const suffix = unit === 'count' ? '' : ' ' + unit;
      const amount = (side: 'base' | 'branch') => `${each(runs.map((speed) => speed.medians[side][name]!))}${suffix}`;
      const verdicts = runs.map((speed) => {
        const verdict = speed.verdicts.find((row) => row.name === name)?.verdict;
        return verdict === 'shown' ? 'shown only' : verdict ?? '';
      });
      return [label, amount('base'), amount('branch'), each(verdicts)];
    })),
  ];
}

function system(folder: string, key: string) {
  const read = <T>(name: string) => {
    const file = path.join(folder, `${name}-${key}.json`);
    return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) as T : undefined;
  };
  // `first-<name>`: an earlier whole run, kept to show that the two agree
  const runs = <T>(name: string) => [read<T>(`first-${name}`), read<T>(name)].filter((run) => run !== undefined);
  const server = read<Server>('server'), size = read<Size>('size');
  if (!server) throw new Error(`no server-${key}.json beside the other results of ${key}`);
  const servers = runs<Server>('server'), speeds = runs<Speed>('speed');
  const loads = servers.flatMap((run) => [...run.base.rounds, ...run.branch.rounds]).map((round) => round.load);
  const { cpu, cores, system: os, node } = server.machine;
  const before = server.base.commit ? server.base.commit + ', Node' : 'Node';
  const parts = [
    `### ${SYSTEMS[key] ?? key}`,
    `${cpu}, ${cores} cores, ${os}, Node ${node}, ${server.measured}, load of the computer ${Math.min(...loads)} to ${Math.max(...loads)}.${aboutRuns(servers)}`,
    table(['', `Before (${before})`, `After (${server.branch.commit}, Rust)`], [
      ...Object.keys(size?.base ?? {}).map((what) => [what, megabytes(size!.base[what]!), megabytes(size!.branch[what]!)]),
      ...ROWS.map(([name, label, unit]) => [label, figure(servers.map((run) => run.base), name, unit), figure(servers.map((run) => run.branch), name, unit)]),
    ]),
  ];
  if (speeds.length) parts.push(...speedPart(speeds));
  return parts.join('\n\n');
}

export function tables(folder = RESULTS) {
  const keys = readdirSync(folder).flatMap((name) => /^server-(.+)\.json$/.exec(name)?.[1] ?? []);
  return `${Object.keys(SYSTEMS).filter((key) => keys.includes(key)).map((key) => system(folder, key)).join('\n\n')}\n`;
}

export function withTables(page: string, written: string) {
  const marks = /(<!-- figures -->\n)[\s\S]*?(<!-- \/figures -->)/;
  if (!marks.test(page)) throw new Error('the page has no <!-- figures --> and <!-- /figures --> marks');
  return page.replace(marks, (_, open: string, close: string) => `${open}\n${written.trimEnd()}\n\n${close}`);
}

if (import.meta.main) writeFileSync(PAGE, withTables(readFileSync(PAGE, 'utf8'), tables()));
