// What the bench reads from a screen, whichever it is, and from its processes (never the server's). macOS.
import { type ChildProcess, execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { signalTree } from '../../../server/process-tree.ts';

export interface Proc { pid: number; ppid: number; group: number; rssMB: number; cpuSeconds: number }
export interface Sample { at: number; processes: Pick<Proc, 'pid' | 'cpuSeconds'>[] }
export interface Memory { processes: number; rssMB: number; topMB: number }
export interface Spread { samples: number; p50: number | null; p95: number | null; max: number | null }

/** The main thread since the last call: how long it did not answer a 5 ms beat, and what else the screen counts. */
export interface Pauses { p50Ms: number | null; longestMs: number | null; over50: number; over200: number; [more: string]: unknown }

export interface Screen {
  /** the program its processes are those of */
  pid: number;
  /** from launching it to the conversation drawn */
  startedMs: number;
  about: Record<string, unknown>;
  /** one key into the message box */
  press(key: string): void | Promise<void>;
  /** the keys pressed since the last call, each timed to the frame that shows it */
  keys(): Promise<Spread & { [more: string]: unknown }>;
  pauses(): Promise<Pauses>;
  close(): Promise<void>;
}

const tenth = (value: number) => Math.round(value * 10) / 10;

/** The lines of `ps -o pid=,ppid=,pgid=,rss=,time=`; the time is [hours:]minutes:seconds. */
export function parsePs(text: string): Proc[] {
  return text.split('\n').map((line) => line.trim().split(/\s+/)).filter((cells) => cells.length === 5).map(([pid, ppid, group, rss, time]) => ({
    pid: Number(pid),
    ppid: Number(ppid),
    group: Number(group),
    rssMB: Number(rss) / 1024,
    cpuSeconds: time.split(':').reduce((total, part) => total * 60 + Number(part), 0),
  }));
}

/** A program, its descendants, and those of its process group that another process adopted. */
export function treeOf(rows: Proc[], root: number) {
  const mine = new Set(rows.filter((each) => each.pid === root || each.group === root).map((each) => each.pid));
  let size: number;
  do {
    // a child may be listed before its parent
    size = mine.size;
    for (const each of rows) if (mine.has(each.ppid)) mine.add(each.pid);
  } while (mine.size > size);
  return rows.filter((each) => mine.has(each.pid));
}

const UNITS: Record<string, number> = { B: 1 / 1_048_576, K: 1 / 1024, M: 1, G: 1024 };

/** The "PID MEM" lines of `top -stats pid,mem`, in MB. */
export function parseTopMemory(text: string) {
  const memory = new Map<number, number>();
  for (const line of text.split('\n')) {
    const [pid, size] = line.trim().split(/\s+/);
    const read = /^([\d.]+)([BKMG])[+-]?$/.exec(size ?? '');
    if (read && /^\d+$/.test(pid)) memory.set(Number(pid), Number(read[1]) * UNITS[read[2]]);
  }
  return memory;
}

export function memoryOf(rows: Proc[], top: Map<number, number>): Memory {
  const sum = (sizes: number[]) => Math.round(sizes.reduce((total, size) => total + size, 0));
  return { processes: rows.length, rssMB: sum(rows.map((each) => each.rssMB)), topMB: sum(rows.map((each) => top.get(each.pid) ?? 0)) };
}

/** In percent of one core. A process that ended between the two takes its time with it. */
export function cpuPercent(before: Sample, after: Sample) {
  const had = new Map(before.processes.map((each) => [each.pid, each.cpuSeconds]));
  const spent = after.processes.reduce((total, each) => total + each.cpuSeconds - (had.get(each.pid) ?? 0), 0);
  return tenth((spent * 1000 * 100) / (after.at - before.at));
}

const processes = (root: number) => treeOf(parsePs(execFileSync('/bin/ps', ['-axo', 'pid=,ppid=,pgid=,rss=,time='], { encoding: 'utf8' })), root);

export const sample = (root: number): Sample => ({ at: performance.now(), processes: processes(root) });

export function memory(root: number) {
  // top takes a second: not to be called while something is timed
  const top = execFileSync('/usr/bin/top', ['-l', '1', '-stats', 'pid,mem'], { encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 });
  return memoryOf(processes(root), parseTopMemory(top));
}

export function spread(list: number[]): Spread {
  const sorted = [...list].sort((a, b) => a - b);
  const at = (share: number) => (sorted.length ? tenth(sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))]) : null);
  return { samples: sorted.length, p50: at(0.5), p95: at(0.95), max: at(1) };
}

/** The gaps between the beats of a page, counted as src/bench.rs counts those of the native window. */
export function beatsOf(gaps: number[]): Pauses {
  const sorted = [...gaps].sort((a, b) => a - b);
  const over = (ms: number) => sorted.filter((gap) => gap > ms).length;
  const read = (gap: number | undefined) => (gap === undefined ? null : tenth(gap));
  return { beats: sorted.length, p50Ms: read(sorted[Math.floor(sorted.length / 2)]), longestMs: read(sorted.at(-1)), over50: over(50), over200: over(200) };
}

export function median(list: (number | null)[]) {
  const sorted = list.filter((each) => each !== null).sort((a, b) => a - b);
  if (!sorted.length) return null;
  const half = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[half] : tenth((sorted[half - 1] + sorted[half]) / 2);
}

/** Stops a program started in a group of its own, and what it started. */
export async function stop(child: ChildProcess) {
  if (child.exitCode !== null || child.signalCode !== null) return;
  const gone = once(child, 'exit');
  signalTree(child.pid, 'SIGTERM');
  const insist = setTimeout(() => signalTree(child.pid, 'SIGKILL'), 10_000);
  await gone;
  clearTimeout(insist);
}
