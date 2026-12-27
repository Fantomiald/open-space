// One round of the speed scenario on one checkout: eight sessions writing, one long conversation open, keys typed.
// It knows a screen and a server, not what draws them, so that another kind of screen is measured by the same round.
//   node scripts/bench/speed/scenario.ts [folder]    prints the figures of one round (the folder's page already built)
import type { ChildProcess } from 'node:child_process';
import { existsSync, mkdirSync, realpathSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { sleep, until } from '../chrome.ts';
import { seed } from '../seed.ts';
import { connectDesk, programOf, startServer } from '../server.ts';
import { assertUnderTemporary, type Throwaway, throwaway } from '../throwaway.ts';
import { footprintMB } from './native.ts';
import { openPage } from './page.ts';
import { cpuSecondsBetween, megabytes, readProcesses, stopTree } from './processes.ts';

const SESSIONS = 2300;
const KEYS = 120;

export interface Screen {
  /** its first process, which leads the group of the others */
  pid: number;
  /** from asking for the conversation to the last change of what is drawn of it */
  startedMs: number;
  /** from starting its program to the same, when `startedMs` counts from later */
  fromLaunchMs?: number;
  press(key: string): Promise<void>;
  /** for each key shown so far, the time it took */
  keys(): Promise<number[]>;
  /** the gaps between two beats of the screen since the last call */
  pauses(): Promise<number[]>;
  /** where a screen can say it: all the gaps given so far, without what it only waited for */
  unwaited?(): number[];
  close(): Promise<void>;
}

type OpenScreen = (here: Throwaway, pair: string, sessionId: string) => Promise<Screen>;

const quantile = (list: number[], at: number) => {
  const sorted = [...list].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * at))];
};
const tenth = (value: number) => Math.round(value * 10) / 10;

export interface Long {
  /** the sessions write at least this long before the memory is read, and the pauses are those of the whole time */
  minutes?: number;
  /** beside another kind of screen: memory by footprint, start from the launch of the screen's program */
  beside?: boolean;
}

export async function measureRound(here: Throwaway, project: string, openScreen: OpenScreen = openPage, { minutes = 0, beside = false }: Long = {}): Promise<Record<string, number>> {
  mkdirSync(here.root, { recursive: true });
  // the server's OFFICE_DIR is made there: never a real one
  assertUnderTemporary(path.join(realpathSync(here.root), 'office'), realpathSync(os.tmpdir()), realpathSync(os.homedir()));
  const data = seed(here.root, SESSIONS);
  const children: ChildProcess[] = [];
  const run: Throwaway['run'] = (...args) => {
    const child = here.run(...args);
    children.push(child);
    return child;
  };
  const round = { ...here, run };
  let screen: Screen | undefined;
  try {
    const server = await startServer(round, project, data);
    screen = await openScreen(round, server.pair, data.open[0]);
    const paired = await fetch(server.pair, { redirect: 'manual' });
    const desk = await connectDesk(server.port, paired.headers.getSetCookie().map((cookie) => cookie.split(';')[0]).join('; '));
    const writing = performance.now();
    const seconds = Math.max(900, Math.ceil(minutes * 60) + 300);
    for (const sessionId of data.writers) desk.send({ t: 'send', sessionId, text: `write for ${seconds}s` });
    await sleep(5000);

    const take = () => ({ at: performance.now(), screen: readProcesses(screen!.pid, { group: true }), server: readProcesses(server.pid, { group: false }) });
    await screen.pauses();
    desk.reset();
    const from = take();
    const pressed: Promise<void>[] = [];
    for (let i = 0; i < KEYS; i++) {
      // not waited for: a slow screen does not slow the typist down
      const press = screen.press('abcdefghij '[i % 11]);
      // a refusal is reported once all are sent
      press.catch(() => {});
      pressed.push(press);
      await sleep(90);
    }
    await Promise.all(pressed);
    // a key left out would flatter the figures
    await until(`the ${KEYS} keys to be shown`, 60, async () => (await screen!.keys()).length >= KEYS);
    const to = take();
    const keys = await screen.keys();
    const pauses = await screen.pauses();
    const rest = minutes * 60_000 - (performance.now() - writing);
    if (rest > 0) {
      await sleep(rest);
      for (const gap of await screen.pauses()) pauses.push(gap);
    }
    // read after the long wait, or with the figures of the typing
    const memory = beside ? footprintMB(readProcesses(screen.pid, { group: true })) : megabytes(to.screen);
    const unwaited = screen.unwaited?.() ?? [];
    const writers = data.writers.filter((id) => desk.heard.writers.has(id)).length;
    if (writers < data.writers.length) throw new Error(`only ${writers} of the ${data.writers.length} sessions wrote`);

    const percent = (side: 'screen' | 'server') => tenth((cpuSecondsBetween(from[side], to[side]) / ((to.at - from.at) / 1000)) * 100);
    return {
      'typing-p50': tenth(quantile(keys, 0.5)),
      'typing-p95': tenth(quantile(keys, 0.95)),
      'longest-pause': tenth(pauses.reduce((longest, gap) => Math.max(longest, gap), 0)),
      'pauses-over-50': pauses.filter((ms) => ms > 50).length,
      ...(unwaited.length > 0 && {
        'longest-pause-unwaited': tenth(unwaited.reduce((longest, gap) => Math.max(longest, gap), 0)),
        'pauses-over-50-unwaited': unwaited.filter((ms) => ms > 50).length,
      }),
      processor: percent('screen'),
      memory,
      start: Math.round((beside && screen.fromLaunchMs) || screen.startedMs),
      'server-start': Math.round(server.startedMs),
      'server-processor': percent('server'),
      'server-memory': megabytes(to.server),
      'delay-p50': quantile(desk.heard.delays, 0.5),
      'delay-p95': quantile(desk.heard.delays, 0.95),
    };
  } finally {
    await screen?.close();
    // the last started first: the screen before the server it shows
    for (const child of children.reverse()) await stopTree(child);
  }
}

if (import.meta.main) {
  const project = path.resolve(process.argv[2] ?? path.join(import.meta.dirname, '..', '..', '..'));
  const server = programOf(project);
  const missing = [server ? path.relative(project, server) : 'server/index.ts', 'node_modules', 'dist/index.html'].find((file) => !existsSync(path.join(project, file)));
  if (missing || process.platform === 'win32') {
    console.error(missing ? `${project} has no ${missing}: it takes a checkout after npm ci, npm run build and node scripts/server.ts app` : 'the bench runs on macOS and Linux');
    process.exit(1);
  }
  const here = throwaway();
  try {
    console.log(JSON.stringify(await measureRound({ ...here, root: path.join(here.root, 'round-1') }, project), null, 2));
  } catch (error) {
    // after Ctrl+C everything fails at once: that is no news
    if (!here.interrupted()) console.error(error);
    process.exitCode = 1;
  } finally {
    await here.remove();
  }
  // the sockets to what was stopped would hold the process open
  if (!here.interrupted()) process.exit();
}
