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

/** One figure of one side: its median, then what its rounds ranged over when they differ. */
function figure(side: Side, name: keyof Measured, unit: string) {
  const median = side.median[name];
  const all = side.rounds.map((round) => round[name]);
  const lowest = Math.min(...all), highest = Math.max(...all);
  if (name === 'lines' || (lowest === median && highest === median)) return `${median}${unit}`;
  const range = lowest === highest ? `${lowest}` : `${lowest} to ${highest}`;
  return `${median}${unit} (${range})`;
}

/** What the figures of a table are, said once above it when there is more than one round. */
function aboutRounds({ base }: Server) {
  return base.rounds.length > 1 ? ` ${base.rounds.length} rounds a side: each figure is the median, with the lowest and highest round.` : '';
}

function speedPart(speed: Speed) {
  return [
    `With the page in front of it (\`npm run speed\`, ${speed.rounds.length} rounds a side, against ${speed.base.slice(0, 8)}). The figures without "server" in their name are the page's, in Chrome:`,
    table(['', 'Before', 'After', 'Result'], FIGURES.map(({ name, label, unit }) => {
      const suffix = unit === 'count' ? '' : ' ' + unit;
      const amount = (side: 'base' | 'branch') => `${speed.medians[side][name]!}${suffix}`;
      const verdict = speed.verdicts.find((row) => row.name === name)?.verdict;
      return [label, amount('base'), amount('branch'), verdict === 'shown' ? 'shown only' : verdict ?? ''];
    })),
  ];
}

function system(folder: string, key: string) {
  const read = <T>(name: string) => {
    const file = path.join(folder, `${name}-${key}.json`);
    return existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) as T : undefined;
  };
  const server = read<Server>('server'), size = read<Size>('size'), speed = read<Speed>('speed');
  if (!server) throw new Error(`no server-${key}.json beside the other results of ${key}`);
  const loads = [...server.base.rounds, ...server.branch.rounds].map((round) => round.load);
  const { cpu, cores, system: os, node } = server.machine;
  const before = server.base.commit ? server.base.commit + ', Node' : 'Node';
  const parts = [
    `### ${SYSTEMS[key] ?? key}`,
    `${cpu}, ${cores} cores, ${os}, Node ${node}, ${server.measured}, load of the computer ${Math.min(...loads)} to ${Math.max(...loads)}.${aboutRounds(server)}`,
    table(['', `Before (${before})`, `After (${server.branch.commit}, Rust)`], [
      ...Object.keys(size?.base ?? {}).map((what) => [what, megabytes(size!.base[what]!), megabytes(size!.branch[what]!)]),
      ...ROWS.map(([name, label, unit]) => [label, figure(server.base, name, unit), figure(server.branch, name, unit)]),
    ]),
  ];
  if (speed) parts.push(...speedPart(speed));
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
