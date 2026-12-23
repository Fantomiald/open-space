// Processor time and memory of a process, or of every process of its group, and how to stop one for good. macOS and Linux.
import { type ChildProcess, execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { readFileSync } from 'node:fs';
import { signalTree } from '../../../server/process-tree.ts';

export interface Process { pid: number; pgid: number; rssKB: number; cpuSeconds: number }

/** ps writes [[days-]hours:]minutes:seconds, with hundredths on macOS. */
function seconds(time: string) {
  const [clock, days = '0'] = time.split('-').reverse();
  const inDay = clock.split(':').reduce((sum, part) => sum * 60 + Number(part), 0);
  return Math.round((Number(days) * 86_400 + inDay) * 100) / 100;
}

/** The lines of `ps -axo pid=,ppid=,pgid=,rss=,time=`. */
export function parsePs(text: string): Process[] {
  return text.split('\n').filter((line) => line.trim()).map((line) => {
    const [pid, , pgid, rssKB, time] = line.trim().split(/\s+/);
    return { pid: Number(pid), pgid: Number(pgid), rssKB: Number(rssKB), cpuSeconds: seconds(time) };
  });
}

/** One /proc/<pid>/stat of Linux, in ticks of 10 ms. The name, in brackets, may hold spaces and brackets. */
export function parseStat(text: string) {
  const fields = text.slice(text.lastIndexOf(')') + 2).split(' ');
  return { pid: Number.parseInt(text, 10), pgid: Number(fields[2]), cpuSeconds: (Number(fields[11]) + Number(fields[12])) / 100 };
}

/** The process `pid`, or with `group` every process of the group it leads. */
export function readProcesses(pid: number, { group }: { group: boolean }): Process[] {
  const all = parsePs(execFileSync('/bin/ps', ['-axo', 'pid=,ppid=,pgid=,rss=,time='], { encoding: 'utf8', maxBuffer: 16_000_000 }));
  const wanted = all.filter((each) => (group ? each.pgid : each.pid) === pid);
  if (!wanted.length) throw new Error(`process ${pid} is gone`);
  if (process.platform !== 'linux') return wanted;
  // ps gives whole seconds there
  return wanted.flatMap((each) => {
    try {
      return [{ ...each, cpuSeconds: parseStat(readFileSync(`/proc/${each.pid}/stat`, 'utf8')).cpuSeconds }];
    } catch {
      return []; // left since ps listed it
    }
  });
}

export function cpuSecondsBetween(before: Process[], after: Process[]) {
  const had = new Map(before.map((each) => [each.pid, each.cpuSeconds]));
  return after.reduce((sum, each) => sum + each.cpuSeconds - (had.get(each.pid) ?? 0), 0);
}

export const megabytes = (list: Process[]) => Math.round(list.reduce((sum, each) => sum + each.rssKB, 0) / 1024);

/** Stops a program started in a group of its own, with what it started, and waits for it to be gone. */
export async function stopTree(child: ChildProcess) {
  if (child.exitCode !== null || child.signalCode !== null) return;
  const gone = once(child, 'exit');
  signalTree(child.pid, 'SIGTERM');
  // long enough for the server's own shutdown, which gives up after 10 s
  const insist = setTimeout(() => signalTree(child.pid, 'SIGKILL'), 12_000);
  await gone;
  clearTimeout(insist);
}
