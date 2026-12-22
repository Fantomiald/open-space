// Preloaded in the server (node --import): measures it from inside and answers the bench over the IPC channel.
import { createRequire, syncBuiltinESMExports } from 'node:module';
import { monitorEventLoopDelay, performance } from 'node:perf_hooks';
import path from 'node:path';

export interface SyncCall { call: string; count: number; totalMs: number; maxMs: number }
export interface ServerNumbers { loopDelayP95Ms: number; loopDelayMaxMs: number; cpuPercent: number; rssMB: number; syncCalls: SyncCall[] }

const RESOLUTION_MS = 10;
const calls = new Map<string, SyncCall>();
let nested = false;

/** The line of the code that made the call: the first one that is neither Node's nor this file's. */
function caller() {
  const line = new Error('at').stack?.split('\n').slice(1).find((each) => !each.includes('node:') && !each.includes(import.meta.filename) && !each.includes(import.meta.url));
  if (!line) return 'elsewhere';
  // "at name (file:12:3)" or "at async file:12:3": the file and its line, without the column
  const named = line.indexOf(' (');
  const place = named < 0 ? line.trim().split(' ').at(-1)! : line.slice(named + 2, line.lastIndexOf(')'));
  return path.relative(process.cwd(), place.slice(0, place.lastIndexOf(':')).replace('file://', ''));
}

function note(name: string, ms: number) {
  const call = `${name} ${caller()}`;
  const seen = calls.get(call) ?? { call, count: 0, totalMs: 0, maxMs: 0 };
  seen.count++;
  seen.totalMs += ms;
  seen.maxMs = Math.max(seen.maxMs, ms);
  calls.set(call, seen);
}

type Call = (...args: unknown[]) => unknown;
const timed = (name: string, original: Call) => Object.assign(function (this: unknown, ...args: unknown[]) {
  // what one of them calls by itself is part of it
  if (nested) return original.apply(this, args);
  nested = true;
  const from = performance.now();
  try {
    return original.apply(this, args);
  } finally {
    nested = false;
    note(name, performance.now() - from);
  }
}, original);

const load = createRequire(import.meta.url);
for (const module of [load('node:fs'), load('node:child_process')] as Record<string, unknown>[]) {
  for (const [name, original] of Object.entries(module)) {
    if (name.endsWith('Sync') && typeof original === 'function') module[name] = timed(name, original as Call);
  }
}
syncBuiltinESMExports();

const delay = monitorEventLoopDelay({ resolution: RESOLUTION_MS });
delay.enable();
let cpu = process.cpuUsage(), since = performance.now();

const round = (value: number) => Math.round(value * 10) / 10;
const lag = (nanoseconds: number) => round(Math.max(0, nanoseconds / 1e6 - RESOLUTION_MS));

function numbers(): ServerNumbers {
  const used = process.cpuUsage(cpu);
  return {
    loopDelayP95Ms: lag(delay.percentile(95)),
    loopDelayMaxMs: lag(delay.max),
    cpuPercent: round((used.user + used.system) / 10 / (performance.now() - since)),
    rssMB: Math.round(process.memoryUsage.rss() / 1_048_576),
    syncCalls: [...calls.values()].sort((a, b) => b.totalMs - a.totalMs).slice(0, 10).map((each) => ({ ...each, totalMs: round(each.totalMs), maxMs: round(each.maxMs) })),
  };
}

process.on('message', (message) => {
  if (message === 'bench:start') {
    delay.reset();
    calls.clear();
    cpu = process.cpuUsage();
    since = performance.now();
    // the histogram needs a first tick after its reset before it sees a pause
    setTimeout(() => process.send?.('bench:started'), RESOLUTION_MS * 3);
  } else if (message === 'bench:read') {
    process.send?.(numbers());
  }
});
