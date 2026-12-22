// The React screen and the two native ones, in GPUI and in Rune, measured by the same script: one scenario on each, one
// after the other, on a throwaway Atrium with the made up data of scripts/bench. macOS.
//
//   node prototype/gpui/bench/compare.ts [--minutes 1] [--runs 3] [--only react|gpui|rune] [--json out.json] [--display]
//
// --minutes: how long the 8 sessions write in each run. --display: the GPUI window on screen, the Rune one left out (unlocked, in front of
// your work for the whole run), drawn and presented by GPUI itself: a key is then timed to the presentation of the frame
// that holds it, from GPUI's own record of its frames. Everything started is stopped and removed.
import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { closeSync, copyFileSync, existsSync, mkdirSync, openSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { sleep, until } from '../../../scripts/bench/chrome.ts';
import { seed, type Seeded } from '../../../scripts/bench/seed.ts';
import { connectDesk, startServer } from '../../../scripts/bench/server.ts';
import { type Throwaway, throwaway } from '../../../scripts/bench/throwaway.ts';
import { openNative, screenLocked } from './native.ts';
import { openReact, reactStarts } from './react.ts';
import { cpuPercent, median, memory, type Pauses, sample, type Screen } from './sample.ts';

const PROJECT = path.join(import.meta.dirname, '..', '..', '..');
const PROTOTYPE = path.join(PROJECT, 'prototype', 'gpui');
const BUILT = path.join(PROTOTYPE, 'target', 'release', 'atrium-gpui');
/** the builds measured: `picture` also renders each frame it draws, on the GPU, and reads it back */
const NATIVE = { bench: `${BUILT}-bench`, picture: `${BUILT}-picture` };
const RUNE = path.join(PROJECT, 'prototype', 'rune');
const RUNE_BUILT = path.join(RUNE, 'target', 'release', 'atrium-rune');
/** one build for both of its runs: the rendered one is asked for when it starts */
const RUNE_BENCH = `${RUNE_BUILT}-bench`;
const SESSIONS = 2300;
const IDLE_KEYS = 100, BUSY_KEYS = 150, EVERY_MS = 90, QUIET_MS = 5000, STARTS = 5;
/** how long the writers write before anything is measured */
const SETTLE_MS = 6000;
const USAGE = 'usage: node prototype/gpui/bench/compare.ts [--minutes 1] [--runs 3] [--only react|gpui|rune] [--json out.json] [--display]';

type Toolkit = 'react' | 'gpui' | 'rune';
type Side = Toolkit | 'gpui-picture' | 'rune-picture';
const TOOLKITS: readonly string[] = ['react', 'gpui', 'rune'] satisfies Toolkit[];

const isToolkit = (name: string): name is Toolkit => TOOLKITS.includes(name);

export function readOptions(argv: string[], platform: NodeJS.Platform, locked: () => boolean) {
  const { values } = parseArgs({ args: argv, options: { minutes: { type: 'string', default: '1' }, runs: { type: 'string', default: '3' }, only: { type: 'string' }, json: { type: 'string' }, display: { type: 'boolean', default: false } } });
  const minutes = Number(values.minutes), runs = Number(values.runs), only = values.only;
  if (Number.isNaN(minutes) || minutes <= 0) throw new Error('--minutes takes a number above 0');
  if (!Number.isInteger(runs) || runs < 1) throw new Error('--runs takes a whole number, 1 or more');
  if (only !== undefined && !isToolkit(only)) throw new Error('--only takes react, gpui or rune');
  if (values.json === '') throw new Error('--json takes a file');
  if (platform !== 'darwin') throw new Error('the comparison runs on macOS only');
  if (values.display && only === 'react') throw new Error('--display is about the native window, which --only react leaves out');
  if (values.display && only === 'rune') throw new Error('--display shows the GPUI window: the Rune window is never on screen');
  if (values.display && locked()) throw new Error('the screen is locked: --display shows the window and needs it unlocked');
  const every: Toolkit[] = values.display ? ['react', 'gpui'] : ['react', 'gpui', 'rune'];
  const sides: Toolkit[] = only ? [only] : every;
  return { minutes, runs, sides, display: values.display, json: values.json };
}

type Options = ReturnType<typeof readOptions>;

/** Makes the folder of the --json file and sees that it can be written, before the minutes it takes to fill it. */
export function readyToWrite(file: string) {
  const had = existsSync(file);
  try {
    mkdirSync(path.dirname(file), { recursive: true });
    // opened to append: what is there stays
    closeSync(openSync(file, 'a'));
  } catch (error) {
    throw new Error(`--json cannot be written: ${(error as Error).message}`);
  }
  if (!had) rmSync(file);
}

/** Ctrl+C was pressed: what fails from then on is no news, and the throwaway leaves once all is stopped and removed. */
let interrupted = false;

/**
 * Work in a throwaway folder of its own. Its signal handlers leave with it: a dozen of them would answer one Ctrl+C, the
 * finished ones first.
 */
async function inThrowaway<T>(work: (here: Throwaway) => Promise<T>) {
  const events = ['SIGINT', 'SIGTERM', 'SIGHUP', 'exit'];
  const had = events.map((event) => process.listeners(event));
  const here = throwaway();
  try {
    return await work(here);
  } finally {
    interrupted ||= here.interrupted();
    await here.remove();
    if (!here.interrupted()) {
      events.forEach((event, i) => {
        for (const added of process.listeners(event).filter((listener) => !had[i].includes(listener))) process.off(event, added);
      });
    }
  }
}

async function build(here: Throwaway, command: string, args: string[], cwd: string) {
  const child = here.run(command, args, { cwd, stdio: ['ignore', 'inherit', 'inherit'] });
  const [code] = await once(child, 'exit') as [number | null];
  if (code !== 0) throw new Error(`the build failed: ${path.basename(command)} ${args.join(' ')}`);
}

/** A release build, kept under a name of its own. */
async function buildAs(here: Throwaway, project: string, features: string, built: string, kept: string) {
  console.error(`building ${path.basename(kept)} (${features})`);
  await build(here, 'cargo', ['build', '--release', '--features', features], project);
  // a program written over one that ran is killed by macOS: a new file
  rmSync(kept, { force: true });
  copyFileSync(built, kept);
}

async function builds(here: Throwaway, sides: Toolkit[]) {
  if (sides.includes('react')) {
    console.error('building the page');
    await build(here, process.execPath, [path.join(PROJECT, 'node_modules/vite/bin/vite.js'), 'build', '--logLevel', 'error'], PROJECT);
  }
  if (sides.includes('gpui')) {
    await buildAs(here, PROTOTYPE, 'bench,shot', BUILT, NATIVE.picture);
    await buildAs(here, PROTOTYPE, 'bench', BUILT, NATIVE.bench);
  }
  // never a release of Rune without its tooling: it would open a real window when asked for a picture
  if (sides.includes('rune')) await buildAs(here, RUNE, 'bench,tooling', RUNE_BUILT, RUNE_BENCH);
}

type Server = Awaited<ReturnType<typeof startServer>>;

/** A throwaway Atrium with the made up data: every run has its own, so that all start from the same conversations. */
async function serve(here: Throwaway) {
  const data = seed(here.root, SESSIONS);
  return { data, server: await startServer(here, PROJECT, data) };
}

/** The window of the other screen's page, unless one screen is measured alone. */
const DEFAULT_SIZE = '1728x1030';

/** The program of a native side and its environment: its home and its temporary files are the throwaway's. */
export function nativeRun(side: Exclude<Side, 'react'>, root: string, pair: string, size: string, display: boolean) {
  const env: Record<string, string> = { PATH: '/usr/bin:/bin', HOME: path.join(root, 'home'), TMPDIR: path.join(root, 'tmp'), ATRIUM_PAIR: pair, ATRIUM_BENCH_SIZE: size };
  if (side === 'rune' || side === 'rune-picture') {
    if (side === 'rune-picture') env.ATRIUM_BENCH_PICTURE = '1';
    // it opens no window; the sandbox makes sure it cannot
    return { command: ['/usr/bin/sandbox-exec', '-f', path.join(RUNE, 'no-window.sb'), RUNE_BENCH, '--bench'], env };
  }
  if (display) env.ATRIUM_BENCH_DISPLAY = '1';
  return { command: [side === 'gpui' ? NATIVE.bench : NATIVE.picture, '--bench'], env };
}

function open(side: Side, here: Throwaway, server: Server, data: Seeded, display: boolean, size = DEFAULT_SIZE): Promise<Screen> {
  if (side === 'react') return openReact(here, server.pair, data);
  const { command, env } = nativeRun(side, here.root, server.pair, size, display);
  return openNative(here, command, env);
}

/** A second client, with the cookie the pair link gives. */
async function desk(server: Server) {
  const paired = await fetch(server.pair, { redirect: 'manual' });
  return connectDesk(server.port, paired.headers.getSetCookie()[0].split(';')[0]);
}

async function type(screen: Screen, keys: number) {
  for (let i = 0; i < keys; i++) {
    await screen.press('abcdefghij '[i % 11]);
    await sleep(EVERY_MS);
  }
  return screen.keys();
}

/** What the screen's processes took of the processor while `work` went on. */
async function used<T>(screen: Screen, work: () => Promise<T>) {
  const before = sample(screen.pid);
  const result = await work();
  return { result, cpuPercent: cpuPercent(before, sample(screen.pid)) };
}

/** The 8 sessions writing, while the user types. */
async function busy(screen: Screen, server: Server, data: Seeded, minutes: number) {
  const client = await desk(server);
  // they are stopped by hand at the end
  for (const sessionId of data.writers) {
    client.send({ t: 'send', sessionId, text: `write for ${Math.round(minutes * 60) + 600}s` });
    await sleep(100);
  }
  await sleep(SETTLE_MS);
  // nothing is typed yet: a screen that stayed still shows none of the writing (a blinking cursor draws twice a second),
  // and its figures would look fine
  const { draws: shown } = await screen.pauses();
  if (Number(shown) < 5 * SETTLE_MS / 1000) throw new Error(`the screen drew ${String(shown)} times in ${SETTLE_MS / 1000} s of writing: it does not show it`);
  client.reset();
  await server.start();
  const from = performance.now();
  const before = sample(screen.pid);
  const typing = await used(screen, () => type(screen, BUSY_KEYS));
  const typingPauses = await screen.pauses();
  await sleep(Math.max(0, minutes * 60_000 - (performance.now() - from)));
  const whole = cpuPercent(before, sample(screen.pid));
  const restPauses = await screen.pauses();
  const seconds = (performance.now() - from) / 1000;
  const messagesPerSecond = Math.round(client.heard.messages / seconds);
  const serverNumbers = await server.read();
  const writers = data.writers.filter((id) => client.heard.writers.has(id)).length;
  if (writers < data.writers.length) throw new Error(`only ${writers} of the ${data.writers.length} sessions wrote`);
  const heard = [...client.heard.delays].sort((a, b) => a - b);
  for (const sessionId of data.writers) client.send({ t: 'interrupt', sessionId });
  await until('the writing to stop', 60, () => Date.now() - client.heard.lastEventAt > 3000);
  return {
    client: { writers, messagesPerSecond, outputToClientP95Ms: heard[Math.floor(heard.length * 0.95)] ?? null },
    screen: { typingMs: typing.result, typingCpuPercent: typing.cpuPercent, cpuPercent: whole, typingPauses, restPauses, drawsPerSecond: Math.round((Number(typingPauses.draws) + Number(restPauses.draws)) / seconds) },
    server: serverNumbers,
  };
}

/** The same scenario whatever the screen. */
async function scenario(screen: Screen, server: Server, data: Seeded, minutes: number) {
  const start = memory(screen.pid);
  // nothing happens: what the screen and the beat cost by themselves, and a beat that is slowed shows (App Nap)
  await screen.pauses();
  const quiet = await used(screen, () => sleep(QUIET_MS));
  const quietPauses = await screen.pauses();
  if (quietPauses.p50Ms === null || quietPauses.p50Ms >= 20) throw new Error(`the 5 ms beat came every ${quietPauses.p50Ms} ms with nothing to do: the screen is slowed, its figures would be wrong`);
  const idle = await used(screen, () => type(screen, IDLE_KEYS));
  const idlePauses = await screen.pauses();
  const writing = await busy(screen, server, data, minutes);
  return {
    about: screen.about,
    quiet: { cpuPercent: quiet.cpuPercent, pauses: quietPauses },
    idle: { typingMs: idle.result, cpuPercent: idle.cpuPercent, pauses: idlePauses },
    busy: { ...writing.screen, ...writing.client },
    memory: { start, end: memory(screen.pid), ...('rendererMB' in screen ? { rendererAfterGcMB: await (screen.rendererMB as () => Promise<number>)() } : {}) },
    server: writing.server,
  };
}

/** `longTasks`: a page only. */
type SummedPauses = Pick<Pauses, 'longestMs' | 'over50' | 'over200'> & { longTasks?: unknown };

interface Summed {
  loadBefore: number;
  quiet: { cpuPercent: number };
  idle: { typingMs: { p50: number | null; p95: number | null }; cpuPercent: number };
  busy: { drawsPerSecond: number; typingMs: { p50: number | null; p95: number | null }; typingPauses: SummedPauses; restPauses: SummedPauses; cpuPercent: number };
  memory: { start: { topMB: number; rssMB: number }; end: { topMB: number; rssMB: number } };
}

const longTask = (pauses: SummedPauses) => (pauses.longTasks as { longestMs: number } | undefined)?.longestMs ?? null;

/** The median of the runs of one screen. Pauses: with the 8 sessions writing, typing or not. */
export function summary(runs: Summed[]) {
  const of = (read: (run: Summed) => number | null) => median(runs.map(read));
  return {
    idleTypingP50: of((run) => run.idle.typingMs.p50),
    idleTypingP95: of((run) => run.idle.typingMs.p95),
    busyTypingP50: of((run) => run.busy.typingMs.p50),
    busyTypingP95: of((run) => run.busy.typingMs.p95),
    longestPauseMs: of((run) => Math.max(run.busy.typingPauses.longestMs ?? 0, run.busy.restPauses.longestMs ?? 0)),
    pausesOver50: of((run) => run.busy.typingPauses.over50 + run.busy.restPauses.over50),
    pausesOver200: of((run) => run.busy.typingPauses.over200 + run.busy.restPauses.over200),
    // what scripts/bench/screen.ts reports: 0 when no task of the page reached 50 ms
    longestLongTaskMs: of((run) => {
      const tasks = [longTask(run.busy.typingPauses), longTask(run.busy.restPauses)].filter((ms) => ms !== null);
      return tasks.length ? Math.max(...tasks) : null;
    }),
    quietCpuPercent: of((run) => run.quiet.cpuPercent),
    idleCpuPercent: of((run) => run.idle.cpuPercent),
    busyCpuPercent: of((run) => run.busy.cpuPercent),
    // a page counts its layouts, a native window the frames it drew
    drawsPerSecond: of((run) => run.busy.drawsPerSecond),
    memoryStartMB: of((run) => run.memory.start.topMB),
    memoryEndMB: of((run) => run.memory.end.topMB),
    rssEndMB: of((run) => run.memory.end.rssMB),
    load: of((run) => run.loadBefore),
  };
}

/** From launching the screen to the conversation drawn, the server already up: a first launch not counted, then 5. */
async function starts(side: Side, display: boolean) {
  return inThrowaway(async (here) => {
    const { server, data } = await serve(here);
    let times: number[] = [];
    if (side === 'react') times = await reactStarts(here, server.pair, data, STARTS);
    else {
      for (let i = 0; i <= STARTS; i++) {
        const screen = await open(side, here, server, data, display);
        if (i) times.push(screen.startedMs);
        await screen.close();
      }
    }
    return { ms: times, medianMs: median(times) };
  });
}

/** One screen, one scenario, on a server of its own. */
async function measure(side: Side, { minutes, display }: Options, size: string | undefined) {
  return inThrowaway(async (here) => {
    const { server, data } = await serve(here);
    const loadBefore = Math.round(os.loadavg()[0] * 10) / 10;
    const screen = await open(side, here, server, data, display, size);
    return { side, loadBefore, ...await scenario(screen, server, data, minutes) };
  });
}

async function compare(options: Options) {
  const { sides, runs, minutes, display } = options;
  await inThrowaway((here) => builds(here, sides));
  // a window on screen is rendered anyway
  const pictures = display ? [] : sides.filter((side) => side !== 'react').map((side) => `${side}-picture` as const);
  const all: Side[] = [...sides, ...pictures];
  const started: Record<string, Awaited<ReturnType<typeof starts>>> = {};
  for (const side of sides) {
    console.error(`${side}: ${STARTS} starts`);
    started[side] = await starts(side, display);
  }
  const results: Awaited<ReturnType<typeof measure>>[] = [];
  /** the window of the native screen has the size of the page */
  let size: string | undefined;
  for (let run = 1; run <= runs; run++) {
    for (const side of sides) {
      console.error(`${side}: run ${run} of ${runs}, 8 sessions writing for ${minutes} min`);
      const result = await measure(side, options, size);
      if (side === 'react') size = `${result.about.width}x${result.about.height}`;
      results.push(result);
    }
  }
  for (const side of pictures) {
    console.error(`${side}: one run with every frame rendered and read back, the upper figure`);
    results.push(await measure(side, options, size));
  }
  return {
    machine: { cpu: os.cpus()[0].model, cores: os.cpus().length, system: `${os.platform()} ${os.release()}` },
    sessions: SESSIONS,
    minutes,
    runs,
    display,
    starts: started,
    summary: Object.fromEntries(all.map((side) => [side, { ...summary(results.filter((result) => result.side === side)), startMs: started[side]?.medianMs ?? null }])),
    results,
  };
}

/** One line per figure, the screens side by side. */
function print({ summary: sides }: Awaited<ReturnType<typeof compare>>) {
  const names = Object.keys(sides);
  const line = (label: string, cells: unknown[]) => console.log(label.padEnd(18), cells.map((cell) => String(cell ?? '-').padStart(13)).join(''));
  line('', names);
  for (const figure of Object.keys(sides[names[0]])) line(figure, names.map((name) => (sides[name] as Record<string, unknown>)[figure]));
}

function optionsOrLeave() {
  try {
    const locked = () => screenLocked(execFileSync('/usr/sbin/ioreg', ['-n', 'Root', '-d1', '-a'], { encoding: 'utf8' }));
    const options = readOptions(process.argv.slice(2), process.platform, locked);
    if (options.display && options.sides.includes('react')) console.error('--display: the Rune window is never on screen, it is left out');
    if (!existsSync(path.join(PROJECT, 'node_modules'))) throw new Error('the dependencies are not installed: npm ci');
    if (options.json) readyToWrite(options.json);
    return options;
  } catch (error) {
    console.error(`${(error as Error).message}\n${USAGE}`);
    process.exit(1);
  }
}

async function main() {
  const options = optionsOrLeave();
  try {
    const result = await compare(options);
    print(result);
    if (options.json) writeFileSync(options.json, `${JSON.stringify(result, null, 2)}\n`);
    process.exit();
  } catch (error) {
    if (!interrupted) {
      console.error(error);
      process.exit(1);
    }
  }
}

if (process.argv[1] === import.meta.filename) await main();
