// The native window beside today's app, both built here: `npm run speed -- --native [--base <ref>]`. macOS.
// The screen of today's app is its page in a headless Chrome, the engine of its Electron window; the native window runs
// off screen. Each side has the server of its own checkout, on the same made up data, and they are measured in turns.
// Then both apps are packaged as `npm run app` does, and weighed. With --alone, the native window only, not weighed.
// With --no-gpu-wait the native window never waits for the GPU, as on screen (native/app/src/bench.rs).
import type { SpawnOptions } from 'node:child_process';
import { copyFileSync, lstatSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { type Throwaway, throwaway } from '../throwaway.ts';
import { type Base, baseCommit, finished, oneLine, sizeMB, TOOLS, unpack } from './compare.ts';
import { FIGURES } from './figures.ts';
import { median } from './judge.ts';
import { openNative } from './native.ts';

const USAGE = 'usage: npm run speed -- --native [--base <ref>] [--rounds 3] [--minutes 10] [--alone] [--no-gpu-wait] [--json <file>]';

export function parseBeside(args: string[]) {
  const string = { type: 'string' } as const;
  const { values } = parseArgs({ args, options: { native: { type: 'boolean' }, alone: { type: 'boolean' }, 'no-gpu-wait': { type: 'boolean' }, base: string, rounds: string, minutes: string, json: string } });
  const rounds = Number(values.rounds ?? 3), minutes = Number(values.minutes ?? 10);
  if (!Number.isInteger(rounds) || rounds < 1) throw new Error('--rounds takes a whole number above 0');
  if (Number.isNaN(minutes) || minutes <= 0) throw new Error('--minutes takes a number above 0');
  return { rounds, minutes, alone: values.alone ?? false, gpuWait: !values['no-gpu-wait'], base: values.base, json: values.json };
}

/** What `npm run app` leaves in `release`, in MB: the two downloads and the app once installed. */
export function packageSizes(release: string) {
  const files = readdirSync(release, { recursive: true, encoding: 'utf8' });
  const found = (what: string, matches: (file: string) => boolean) => {
    const file = files.find(matches);
    if (!file) throw new Error(`no ${what} under ${release}`);
    return path.join(release, file);
  };
  const megabytes = (file: string) => Math.round((lstatSync(file).size / 1_048_576) * 100) / 100;
  return {
    dmg: megabytes(found('.dmg', (file) => file.endsWith('.dmg'))),
    zip: megabytes(found('.zip', (file) => file.endsWith('.zip'))),
    installed: sizeMB(found('.app', (file) => file.endsWith('.app'))),
  };
}

/** `beside` names the page's figure, where the native window has one the page does not. */
const SHOWN: { name: string; label: string; unit: string; beside?: string }[] = [
  ...FIGURES.filter(({ name }) => !name.startsWith('server-') && name !== 'size'),
  { name: 'longest-pause-unwaited', label: 'longest pause, without the wait for the GPU', unit: 'ms', beside: 'longest-pause' },
  { name: 'pauses-over-50-unwaited', label: 'pauses over 50 ms, without the wait for the GPU', unit: 'count', beside: 'pauses-over-50' },
  { name: 'dmg', label: 'download, dmg', unit: 'MB' },
  { name: 'zip', label: 'download, zip (updates)', unit: 'MB' },
  { name: 'installed', label: 'installed', unit: 'MB' },
];
const VERDICTS = ['worse', 'no clear difference', 'better'];

const tenth = (value: number) => Math.round(value * 10) / 10;

/** The median of the rounds, with the range seen. */
function amount(values: number[], unit: string) {
  const middle = unit === 'count' ? `${tenth(median(values))}` : `${tenth(median(values))} ${unit}`;
  return values.length > 1 ? `${middle} (${tenth(Math.min(...values))} to ${tenth(Math.max(...values))})` : middle;
}

/** One row per figure both sides have, what is worse in the native window first. For every figure, higher is worse. Without a page, the native window's figures alone. */
export function table(page: Record<string, number>[] | undefined, native: Record<string, number>[]) {
  const known = SHOWN.filter(({ name, beside = name }) => native.every((each) => name in each) && (page ?? []).every((each) => beside in each));
  const rows = known.map(({ name, label, unit, beside = name }) => {
    const after = native.map((each) => each[name]);
    if (!page) return { verdict: '', line: `| ${label} | ${amount(after, unit)} |` };
    const before = page.map((each) => each[beside]);
    let verdict = 'no clear difference';
    if (Math.min(...after) > Math.max(...before)) verdict = 'worse';
    else if (Math.max(...after) < Math.min(...before)) verdict = 'better';
    return { verdict, line: `| ${label} | ${amount(before, unit)} | ${amount(after, unit)} | ${verdict} |` };
  });
  rows.sort((a, b) => VERDICTS.indexOf(a.verdict) - VERDICTS.indexOf(b.verdict));
  const head = page ? ['| Figure | Page (today\'s app) | Native window | |', '|---|---|---|---|'] : ['| Figure | Native window |', '|---|---|'];
  return [...head, ...rows.map((row) => row.line)].join('\n');
}

/** What --json writes. */
export function figuresFile(base: Base, options: ReturnType<typeof parseBeside>, measured: object, sizes: object) {
  const machine = { cpu: os.cpus()[0]?.model, cores: os.cpus().length, memoryGB: Math.round(os.totalmem() / 1_073_741_824), system: `${os.platform()} ${os.release()}` };
  return `${JSON.stringify({ ...options, base: base.sha, machine, measured, sizes }, null, 2)}\n`;
}

const loud = (folder: string): SpawnOptions => ({ cwd: folder, stdio: ['ignore', 'ignore', 'pipe'] });

/** The release build of the native window that can be driven, under a name of its own: never one that opens a window. */
async function buildNative(here: Throwaway, project: string) {
  const native = path.join(project, 'native');
  await finished(here.run('cargo', ['build', '--release', '-p', 'snowkite-rune', '--features', 'tooling', '--locked'], loud(native)), 'cargo build');
  const built = path.join(here.root, 'snowkite-rune-bench');
  const target = process.env.CARGO_TARGET_DIR ?? path.join(native, 'target');
  copyFileSync(path.join(path.resolve(native, target), 'release', 'snowkite-rune'), built);
  return built;
}

/** It opens no window; the sandbox makes sure it cannot, nor make a sound. */
const UNREACHED = ['com.apple.windowserver.active', 'com.apple.windowserver', 'com.apple.windowserver.session', 'com.apple.audio.audiohald', 'com.apple.audio.AudioComponentRegistrar'];
const denied = UNREACHED.map((name) => `(global-name "${name}")`).join(' ');
const SANDBOX = `(version 1)(allow default)(deny mach-lookup ${denied})`;

async function measureBoth(here: Throwaway, project: string, base: Base, { rounds, minutes, alone, gpuWait }: ReturnType<typeof parseBeside>) {
  const before = path.join(here.root, 'base');
  console.error('building the page of today and the native window');
  await TOOLS.build(here, project);
  const program = await buildNative(here, project);
  if (!alone) {
    await unpack(here, project, base.sha, before);
    await TOOLS.install(here, before);
    await TOOLS.build(here, before);
  }

  // loaded here: they need the dependencies, which are checked first
  const { measureRound } = await import('./scenario.ts');
  const { openPage } = await import('./page.ts');
  const sides = {
    page: { folder: before, open: openPage },
    native: {
      folder: project,
      open: (round: Throwaway, pair: string, sessionId: string) => openNative(round, ['/usr/bin/sandbox-exec', '-p', SANDBOX, program, '--bench'], {
        PATH: '/usr/bin:/bin', HOME: path.join(round.root, 'home'), TMPDIR: path.join(round.root, 'tmp'), SNOWKITE_PAIR: pair, SNOWKITE_BENCH_OPEN: sessionId, ...(!gpuWait && { SNOWKITE_BENCH_GPU_WAIT: 'no' }),
      }),
    },
  };
  const measured = { page: [] as Record<string, number>[], native: [] as Record<string, number>[] };
  for (let number = 1; number <= rounds; number++) {
    const both = number % 2 ? ['page', 'native'] as const : ['native', 'page'] as const;
    const order = alone ? ['native'] as const : both;
    for (const side of order) {
      console.error(`round ${number}/${rounds}: ${side}, ${minutes} min of writing`);
      const round = { ...here, root: path.join(here.root, `round-${number}-${side}`) };
      measured[side].push(await measureRound(round, sides[side].folder, sides[side].open, { beside: true, minutes }));
      console.error(JSON.stringify(measured[side].at(-1)));
    }
  }

  const sizes = { page: {}, native: {} };
  const weighed = [['page', before, 'release'], ['native', project, 'release/native']] as const;
  for (const [side, folder, release] of alone ? [] : weighed) {
    console.error(`packaging the app of the ${side}`);
    // only this run's packages are weighed
    rmSync(path.join(folder, release), { recursive: true, force: true });
    await finished(here.run('npm', ['run', 'app', '--', `--${process.arch}`], loud(folder)), 'npm run app');
    sizes[side] = packageSizes(path.join(folder, release));
  }
  return { measured, sizes };
}

export async function beside(args: string[], project: string) {
  let options: ReturnType<typeof parseBeside>;
  let base: Base;
  try {
    options = parseBeside(args);
    if (process.platform !== 'darwin') throw new Error('the native window is measured on macOS');
    base = baseCommit(project, options.base);
    if (options.json) mkdirSync(path.dirname(path.resolve(options.json)), { recursive: true });
  } catch (error) {
    console.error(`${oneLine(error)}\n${USAGE}`);
    return { code: 2, interrupted: false };
  }
  const here = throwaway();
  let code = 0;
  try {
    const { measured, sizes } = await measureBoth(here, project, base, options);
    const weighed = (side: keyof typeof measured) => measured[side].map((figures) => ({ ...figures, ...sizes[side] }));
    const beside = options.alone ? 'The native window alone' : `Today's app is ${base.sha.slice(0, 8)} (${base.how})`;
    console.log(`${beside}. Rounds: ${options.rounds}, each with ${options.minutes} min of writing each.\n`);
    console.log(table(options.alone ? undefined : weighed('page'), weighed('native')));
    if (options.json) writeFileSync(options.json, figuresFile(base, options, measured, sizes));
  } catch (error) {
    if (!here.interrupted()) console.error(`Could not measure: ${oneLine(error)}`);
    code = 2;
  } finally {
    await here.remove();
  }
  return { code, interrupted: here.interrupted() };
}
