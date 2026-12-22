// A native screen, GPUI or Rune: the prototype's release build, started with --bench, nothing on screen, and driven
// over its standard input (its src/bench.rs). One JSON per line each way.
import { once } from 'node:events';
import readline from 'node:readline';
import { sleep, until } from '../../../scripts/bench/chrome.ts';
import type { Throwaway } from '../../../scripts/bench/throwaway.ts';
import { type Pauses, type Screen, spread, stop } from './sample.ts';

/** From `ioreg -n Root -d1 -a`. */
export const screenLocked = (ioreg: string) => /CGSSessionScreenIsLocked<\/key>\s*<true\/>/.test(ioreg);

interface Said { error?: string; event?: string; drawnAt?: number; key?: number; queuedMs?: number; pauses?: Pauses; [more: string]: unknown }

/** `command` is the program and its arguments. */
export async function openNative(here: Throwaway, command: string[], env: NodeJS.ProcessEnv): Promise<Screen> {
  const [program, ...args] = command;
  const launched = Date.now();
  const app = here.run(program, args, { env, stdio: ['pipe', 'pipe', 'pipe'] });
  let logs = '';
  let failure: Error | undefined;
  let ready: Said | undefined;
  let pauses: Pauses | undefined;
  let sent = 0;
  const times: number[] = [], queued: number[] = [];
  app.stderr!.on('data', (chunk: Buffer) => { logs = `${logs}${chunk.toString()}`.slice(-5000); });
  app.stdin!.on('error', () => { /* writing to an app that is gone: its end says why */ });
  app.once('close', (code) => { failure ??= new Error(`the native window stopped (${code}):\n${logs}`); });

  function hear(said: Said) {
    if (said.error) failure ??= new Error(said.error);
    else if (said.event === 'ready') ready = said;
    else if (said.pauses) pauses = said.pauses;
    else if (said.key !== undefined) {
      times.push(said.key);
      queued.push(said.queuedMs!);
    }
  }
  readline.createInterface({ input: app.stdout! }).on('line', (line) => {
    if (line.startsWith('{')) hear(JSON.parse(line) as Said);
  });

  const send = (message: object) => app.stdin!.write(`${JSON.stringify(message)}\n`);
  const heard = <T>(what: string, read: () => T | undefined | false) => until(what, 60, () => {
    if (failure) throw failure;
    return read();
  });

  const about = { ...await heard('the conversation to be drawn', () => ready) };
  const startedMs = Math.round(about.drawnAt! - launched);
  delete about.event;
  delete about.drawnAt;
  return {
    pid: app.pid!,
    startedMs,
    about,
    press(key) {
      sent++;
      send({ cmd: 'key', key });
    },
    async keys() {
      await heard('every key to be drawn', () => times.length >= sent);
      sent = 0;
      return { ...spread(times.splice(0)), queuedP95: spread(queued.splice(0)).p95 };
    },
    async pauses() {
      pauses = undefined;
      send({ cmd: 'pauses' });
      return heard('the beats', () => pauses);
    },
    async close() {
      if (app.exitCode === null && app.signalCode === null) {
        const gone = once(app, 'exit');
        // it quits once nothing drives it
        app.stdin!.end();
        await Promise.race([gone, sleep(5000)]);
      }
      await stop(app);
    },
  };
}
