// The screen of the native window: a release build with --features tooling, started with --bench (native/app/src/bench.rs),
// nothing on screen, driven over its standard input. One JSON per line each way. macOS.
import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import readline from 'node:readline';
import { sleep, until } from '../chrome.ts';
import type { Throwaway } from '../throwaway.ts';
import { stopTree } from './processes.ts';
import type { Screen } from './scenario.ts';

interface Said { error?: string; event?: string; drawnAt?: number; key?: number; pauses?: number[]; draws?: number; long?: object[]; unwaited?: number[] }

/** `command` is the program and its arguments; `env` is all the environment it has. */
export async function openNative(here: Throwaway, command: string[], env: NodeJS.ProcessEnv): Promise<Screen> {
  const [program, ...args] = command;
  const launched = Date.now();
  const app = here.run(program, args, { env, stdio: ['pipe', 'pipe', 'pipe'] });
  let logs = '';
  let failure: Error | undefined;
  let drawnAt: number | undefined;
  let beats: Said | undefined;
  let asked = 0;
  const times: number[] = [];
  const unwaited: number[] = [];
  app.stderr!.on('data', (chunk: Buffer) => { logs = `${logs}${chunk.toString()}`.slice(-5000); });
  // writing to an app that is gone: its end says why
  app.stdin!.on('error', () => {});
  app.once('close', (code, signal) => { failure ??= new Error(`the native window stopped (${signal ?? code}):\n${logs}`); });
  readline.createInterface({ input: app.stdout! }).on('line', (line) => {
    if (!line.startsWith('{')) return;
    const said = JSON.parse(line) as Said;
    if (said.error) failure ??= new Error(said.error);
    else if (said.event === 'ready') drawnAt = said.drawnAt;
    else if (said.pauses) beats = said;
    else if (said.key !== undefined) times.push(said.key);
  });

  const send = (message: object) => app.stdin!.write(`${JSON.stringify(message)}\n`);
  const heard = <T>(what: string, read: () => T | undefined) => until(what, 60, () => {
    if (failure) throw failure;
    return read();
  });
  const startedMs = await heard('the conversation to be drawn', () => drawnAt) - launched;

  return {
    pid: app.pid!,
    startedMs,
    async press(key) {
      send({ cmd: 'key', key });
    },
    async keys() {
      if (failure) throw failure;
      return [...times];
    },
    async pauses() {
      beats = undefined;
      send({ cmd: 'pauses' });
      const said = await heard('the beats', () => beats);
      // the first answer only starts the count; after it a window that stayed still shows none of the writing
      if (asked++) {
        if (!said.draws) throw new Error('the window drew nothing while the sessions wrote');
        for (const gap of said.long ?? []) console.error(`long pause ${JSON.stringify(gap)}`);
        for (const gap of said.unwaited ?? []) unwaited.push(gap);
      }
      return said.pauses!;
    },
    unwaited: () => [...unwaited],
    async close() {
      if (app.exitCode === null && app.signalCode === null) {
        const gone = once(app, 'exit');
        // it quits once nothing drives it
        app.stdin!.end();
        await Promise.race([gone, sleep(5000)]);
      }
      await stopTree(app);
    },
  };
}

const MEGABYTES: Record<string, number> = { B: 1 / 1_048_576, K: 1 / 1024, M: 1, G: 1024 };

/** The memory of these processes, from the "PID MEM" lines of `top -stats pid,mem`: their physical footprint. */
export function footprintMB(processes: { pid: number }[], top = execFileSync('/usr/bin/top', ['-l', '1', '-stats', 'pid,mem'], { encoding: 'utf8', maxBuffer: 16_000_000 })) {
  const sizes = new Map<number, number>();
  for (const line of top.split('\n')) {
    const [pid, size] = line.trim().split(/\s+/);
    const read = /^([\d.]+)([BKMG])[+-]?$/.exec(size ?? '');
    if (read && /^\d+$/.test(pid)) sizes.set(Number(pid), Number(read[1]) * MEGABYTES[read[2]]);
  }
  return Math.round(processes.reduce((sum, { pid }) => {
    const size = sizes.get(pid);
    if (size === undefined) throw new Error(`top gave no memory for process ${pid}`);
    return sum + size;
  }, 0));
}
