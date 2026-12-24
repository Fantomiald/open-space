// The server measured from outside, with no screen in front of it: how soon it answers, the memory and processor of its
// process, and the delay to a second client, while eight sessions write the same number of steps. Two checkouts are
// measured in turns on the same made up data. macOS and Linux.
//   node scripts/bench/server-measures.ts --base <folder> [--branch <folder>] [--rounds 3] [--steps 10] [--json out.json]
// Each folder is a checkout after npm ci and npm run build, and `node scripts/server.ts app` when its server is in Rust.
import { execFile, execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, realpathSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs, promisify } from 'node:util';
import { sleep, until } from './chrome.ts';
import { seed } from './seed.ts';
import { connectDesk, programOf, startServer } from './server.ts';
import { median } from './speed/judge.ts';
import { assertUnderTemporary, type Throwaway, throwaway } from './throwaway.ts';

const SESSIONS = 2300;
const SAMPLE_MS = 500;
const STALL_MS = 10_000;
const ps = promisify(execFile);

/** The resident memory of one process. Not waited for on the spot: this process times what arrives meanwhile. */
async function residentMB(pid: number) {
  try {
    const { stdout } = await ps('/bin/ps', ['-o', 'rss=', '-p', String(pid)]);
    return Math.round(Number(stdout) / 1024);
  } catch {
    throw new Error(`process ${pid} is gone`);
  }
}

export interface Settings {
  steps: number;
  /** how long the server is left alone before its memory is read */
  idleMs: number;
  /** nothing heard for this long after the last session ended: all has arrived */
  quietMs: number;
  limitSeconds: number;
}

const SETTINGS: Settings = { steps: 10, idleMs: 15_000, quietMs: 5000, limitSeconds: 300 };

export interface Measured {
  startMs: number;
  idleMB: number;
  writingMB: number;
  peakMB: number;
  processorPercent: number;
  delayP50: number;
  delayP95: number;
  delays: number;
  lines: number;
}

/** A gap far longer than the time between two readings: the figures around it say nothing of the server. */
export function assertAwake(before: number, now: number) {
  if (now - before > STALL_MS) throw new Error(`the computer slept or stalled for ${Math.round((now - before) / 1000)} s: measure again`);
}

const quantile = (list: number[], at: number) => {
  const sorted = list.toSorted((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * at))]!;
};

/** One start of the server of one checkout, measured idle then while the sessions write. */
export async function measureServer(here: Throwaway, project: string, settings = SETTINGS): Promise<Measured> {
  mkdirSync(here.root, { recursive: true });
  // the server's OFFICE_DIR is made there: never a real one
  assertUnderTemporary(path.join(realpathSync(here.root), 'office'), realpathSync(os.tmpdir()), realpathSync(os.homedir()));
  const data = seed(here.root, SESSIONS);
  const server = await startServer(here, project, data);
  const paired = await fetch(server.pair, { redirect: 'manual' });
  const desk = await connectDesk(server.port, paired.headers.getSetCookie().map((cookie) => cookie.split(';')[0]).join('; '));
  await sleep(settings.idleMs);
  const idleMB = await residentMB(server.pid);

  desk.reset();
  server.start();
  for (const sessionId of data.writers) desk.send({ t: 'send', sessionId, text: `write ${settings.steps} steps` });
  const writing: number[] = [];
  let processorPercent: number | undefined;
  let read = Date.now();
  await until(`the ${data.writers.length} sessions to finish writing`, settings.limitSeconds, async () => {
    const now = Date.now();
    assertAwake(read, now);
    // also fails at once when the server is gone
    const held = await residentMB(server.pid);
    read = now;
    const ended = data.writers.every((id) => desk.heard.ended.has(id));
    if (!ended) {
      writing.push(held);
      await sleep(SAMPLE_MS);
      return false;
    }
    processorPercent ??= server.read().cpuPercent;
    return now - desk.heard.lastEventAt > settings.quietMs;
  });

  const { delays, lines } = desk.heard;
  return {
    startMs: Math.round(server.startedMs),
    idleMB,
    writingMB: median(writing),
    peakMB: Math.max(...writing),
    processorPercent: processorPercent!,
    delayP50: quantile(delays, 0.5),
    delayP95: quantile(delays, 0.95),
    delays: delays.length,
    lines,
  };
}

const NAMES = ['startMs', 'idleMB', 'writingMB', 'peakMB', 'processorPercent', 'delayP50', 'delayP95', 'delays', 'lines'] as const;
export const medians = (rounds: Measured[]) => Object.fromEntries(NAMES.map((name) => [name, median(rounds.map((round) => round[name]))])) as unknown as Measured;

function commitOf(folder: string) {
  try {
    return execFileSync('/usr/bin/git', ['rev-parse', '--short=8', 'HEAD'], { cwd: folder, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  } catch {
    return undefined; // a folder that git archive made
  }
}

function options() {
  const string = { type: 'string' } as const;
  const { values } = parseArgs({ options: { base: string, branch: string, rounds: string, steps: string, json: string } });
  if (process.platform === 'win32') throw new Error('the server is measured on macOS and Linux');
  if (!values.base) throw new Error('--base takes the folder of the checkout compared with');
  const rounds = Number(values.rounds ?? 3), steps = Number(values.steps ?? SETTINGS.steps);
  if (![rounds, steps].every((n) => Number.isInteger(n) && n > 0)) throw new Error('--rounds and --steps take a whole number above 0');
  const sides = { base: path.resolve(values.base), branch: path.resolve(values.branch ?? path.join(import.meta.dirname, '..', '..')) };
  for (const folder of Object.values(sides)) {
    const needed = [programOf(folder) ?? path.join(folder, 'server', 'index.ts'), path.join(folder, 'node_modules')];
    const missing = needed.find((file) => !existsSync(file));
    if (missing) throw new Error(`no ${missing}: it takes a checkout after npm ci, npm run build and, with a server in Rust, node scripts/server.ts app`);
  }
  return { sides, rounds, steps, json: values.json };
}

function optionsOrLeave() {
  try {
    return options();
  } catch (error) {
    console.error(`${(error as Error).message}\nusage: node scripts/bench/server-measures.ts --base <folder> [--branch <folder>] [--rounds 3] [--steps 10] [--json out.json]`);
    process.exit(2);
  }
}

if (import.meta.main) {
  const { sides, rounds, steps, json } = optionsOrLeave();
  const here = throwaway();
  try {
    const measured: Record<keyof typeof sides, (Measured & { load: number })[]> = { base: [], branch: [] };
    for (let number = 1; number <= rounds; number++) {
      for (const side of number % 2 ? ['base', 'branch'] as const : ['branch', 'base'] as const) {
        const root = path.join(here.root, `round-${number}-${side}`);
        const children: ReturnType<Throwaway['run']>[] = [];
        const run: Throwaway['run'] = (...args) => {
          const child = here.run(...args);
          children.push(child);
          return child;
        };
        // how busy the computer was: figures of a loaded one are read as such
        const load = Math.round(os.loadavg()[0]! * 10) / 10;
        const figures = { ...await measureServer({ ...here, root, run }, sides[side], { ...SETTINGS, steps }), load };
        for (const child of children) await here.stop(child);
        measured[side].push(figures);
        console.error(`round ${number}/${rounds}, ${side}: ${JSON.stringify(figures)}`);
      }
    }
    const side = (name: keyof typeof sides) => ({ commit: commitOf(sides[name]), median: medians(measured[name]), rounds: measured[name] });
    const result = {
      measured: new Date().toISOString().slice(0, 10),
      machine: { cpu: os.cpus()[0]?.model, cores: os.cpus().length, system: `${os.platform()} ${os.release()}`, node: process.versions.node },
      sessions: SESSIONS, steps,
      base: side('base'),
      branch: side('branch'),
    };
    console.log(JSON.stringify({ base: result.base.median, branch: result.branch.median }, null, 2));
    // two servers that did not carry the same lines are not compared: nothing is written
    const lines = new Set([...measured.base, ...measured.branch].map((figures) => figures.lines));
    if (lines.size !== 1) throw new Error(`the rounds did not receive the same number of lines: ${[...lines].join(', ')}`);
    if (json) writeFileSync(json, `${JSON.stringify(result, null, 2)}\n`);
  } catch (error) {
    // after Ctrl+C everything fails at once: that is no news
    if (!here.interrupted()) console.error((error as Error).message);
    process.exitCode = 2;
  } finally {
    await here.remove();
  }
  // the sockets to what was stopped would hold the process open
  if (!here.interrupted()) process.exit();
}
