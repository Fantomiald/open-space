// Compares the speed of this checkout, as it is, with its base: both built here, measured in turns, then judged.
//   npm run speed -- --native [--base <ref>] [--minutes 10]    the native window beside the page (beside.ts)
//   npm run speed -- [--base <ref>] [--rounds 3] [--summary <file>] [--description <file>] [--json <file>]
// Exits 0 when nothing is clearly slower (or every slowdown is accepted), 1 when something is, 2 when it could not measure.
import { type ChildProcess, execFileSync, type SpawnOptions } from 'node:child_process';
import { once } from 'node:events';
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { type Throwaway, throwaway } from '../throwaway.ts';
import { accepted } from './accept.ts';
import { FIGURES, type Figures } from './figures.ts';
import { judge, median } from './judge.ts';
import { LIMITS } from './limits.ts';
import { markdown, type Report, text } from './report.ts';

const USAGE = 'usage: npm run speed -- [--base <ref>] [--rounds 3] [--summary <file>] [--description <file>] [--json <file>]';

export interface Options { base?: string; rounds: number; summary?: string; description?: string; json?: string }

export function parseOptions(args: string[]): Options {
  const string = { type: 'string' } as const;
  const { values } = parseArgs({ args, options: { base: string, rounds: string, summary: string, description: string, json: string } });
  const rounds = Number(values.rounds ?? 3);
  if (!Number.isInteger(rounds) || rounds < 1) throw new Error('--rounds takes a whole number above 0');
  return { ...values, rounds };
}

// where macOS and Linux keep it: not whatever the PATH finds first
const GIT = '/usr/bin/git';

export interface Base { sha: string; how: string }

function gitSays(project: string, ...args: string[]) {
  try {
    return execFileSync(GIT, args, { cwd: project, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  } catch {
    return undefined;
  }
}

/** The commit compared with: the one asked for, else where HEAD left the main branch. */
export function baseCommit(project: string, ref?: string): Base {
  if (ref !== undefined) {
    const sha = gitSays(project, 'rev-parse', '--verify', '--quiet', '--end-of-options', `${ref}^{commit}`);
    if (!sha) throw new Error(`--base ${ref} is no commit of this repository`);
    return { sha, how: `--base ${ref}` };
  }
  for (const main of ['origin/main', 'main']) {
    const sha = gitSays(project, 'merge-base', 'HEAD', main);
    if (sha) return { sha, how: `where HEAD left ${main}` };
  }
  throw new Error('no origin/main nor main to compare with: say which commit with --base');
}

/** Waits for a program to end; one that fails says why in the line of what it wrote that looks like the reason. */
export async function finished(child: ChildProcess, what: string) {
  let said = '';
  const hear = (chunk: Buffer) => { said = `${said}${chunk.toString()}`.slice(-4000); };
  child.stderr?.on('data', hear);
  const [code, signal] = await once(child, 'close') as [number | null, string | null];
  if (code === 0) return;
  const lines = said.split('\n').filter((line) => line.trim());
  throw new Error(`${what} failed (${signal ?? code}): ${lines.find((line) => /error/i.test(line)) ?? lines.at(-1) ?? 'it said nothing'}`);
}

export interface Tools {
  install(here: Throwaway, folder: string): Promise<void>;
  build(here: Throwaway, folder: string): Promise<void>;
  /** one round of the scenario on a built checkout */
  measure(here: Throwaway, folder: string): Promise<Record<string, number>>;
}

const quiet = (folder: string): SpawnOptions => ({ cwd: folder, stdio: ['ignore', 'ignore', 'pipe'] });

export const TOOLS: Tools = {
  async install(here, folder) {
    // of its own, not a link to the checkout's: the built code would name their longer paths, and weigh more
    await finished(here.run('npm', ['ci', '--ignore-scripts', '--prefer-offline', '--no-audit', '--no-fund'], quiet(folder)), 'npm ci');
  },
  async build(here, folder) {
    // dist/ is what the server serves, out/ what the app ships
    await finished(here.run(process.execPath, [path.join(folder, 'node_modules/vite/bin/vite.js'), 'build', '--logLevel', 'warn'], quiet(folder)), 'vite build');
    await finished(here.run('npm', ['run', 'app:build'], quiet(folder)), 'npm run app:build');
    // a server in Rust is a program the app ships: built, so that it is measured and weighed. An older base has none
    if (existsSync(path.join(folder, 'server/Cargo.toml'))) await finished(here.run(process.execPath, ['scripts/server.ts', 'app'], quiet(folder)), 'the build of the server');
  },
  async measure(here, folder) {
    // loaded here: it needs the dependencies, which are checked first
    const { measureRound } = await import('./scenario.ts');
    return measureRound(here, folder);
  },
};

export async function unpack(here: Throwaway, project: string, sha: string, into: string) {
  mkdirSync(into);
  const archive = here.run(GIT, ['archive', sha], { cwd: project, stdio: ['ignore', 'pipe', 'pipe'] });
  const tar = here.run('tar', ['-x', '-C', into], { stdio: ['pipe', 'ignore', 'pipe'] });
  // tar gone early: its own exit says why
  tar.stdin!.on('error', () => {});
  archive.stdout!.pipe(tar.stdin!);
  await Promise.all([finished(archive, 'git archive'), finished(tar, 'tar')]);
}

/** The bytes under a folder. A link is not followed: what it names is counted where it is, once. */
function bytesUnder(folder: string): number {
  return readdirSync(folder, { withFileTypes: true }).reduce((sum, entry) => {
    const file = path.join(folder, entry.name);
    if (entry.isDirectory()) return sum + bytesUnder(file);
    return entry.isFile() ? sum + statSync(file).size : sum;
  }, 0);
}

/** What ships: the bytes of the app's code, in MB. */
export function sizeMB(folder: string) {
  return Math.round((bytesUnder(folder) / 1_048_576) * 100) / 100;
}

export const oneLine = (error: unknown) => (error instanceof Error ? error.message : String(error)).replace(/[\s\p{Cc}]+/gu, ' ').trim().slice(0, 300);

type Side = 'base' | 'branch';

/** Builds both sides and measures them in turns. A base that cannot be measured is told, the branch is measured alone. */
async function measureSides(here: Throwaway, project: string, sha: string, rounds: number, tools: Tools) {
  const folders: Record<Side, string> = { base: path.join(here.root, 'base'), branch: project };
  const sizes: Record<Side, number> = { base: 0, branch: 0 };
  const measured: Record<Side, Figures[]> = { base: [], branch: [] };
  let baseError: string | undefined;

  async function onSide(side: Side, work: () => Promise<void>) {
    if (side === 'base' && baseError !== undefined) return;
    try {
      await work();
    } catch (error) {
      if (side === 'branch' || here.interrupted()) throw error;
      baseError = oneLine(error);
    }
  }
  async function build(side: Side) {
    console.error(`building the ${side}`);
    await onSide(side, async () => {
      if (side === 'base') {
        await unpack(here, project, sha, folders.base);
        await tools.install(here, folders.base);
      }
      await tools.build(here, folders[side]);
      sizes[side] = sizeMB(path.join(folders[side], 'out'));
    });
  }
  const round = (side: Side, number: number) => onSide(side, async () => {
    const figures = await tools.measure({ ...here, root: path.join(here.root, `round-${number}-${side}`) }, folders[side]);
    measured[side].push({ ...figures, size: sizes[side] } as Figures);
  });

  // both at once: one after the other, the two release builds of the server take most of the time a job is given.
  // A branch that cannot be built still ends the run: there is nothing to say without it
  await Promise.all([build('branch'), build('base')]);
  for (let number = 1; number <= rounds; number++) {
    const order: Side[] = number % 2 ? ['base', 'branch'] : ['branch', 'base'];
    for (const side of order) await round(side, number);
    const said = order.flatMap((side) => {
      const figures = side === 'base' && baseError !== undefined ? undefined : measured[side].at(-1);
      return figures ? [`${side} typing p50 ${figures['typing-p50']} ms`] : [];
    });
    console.error(`round ${number}/${rounds}: ${said.join(', ')}`);
  }
  return { ...measured, baseError };
}

const medians = (side: Figures[]) => Object.fromEntries(FIGURES.map(({ name }) => [name, median(side.map((figures) => figures[name]))]));

export async function compare(here: Throwaway, project: string, options: Omit<Options, 'base' | 'description'> & { base: Base; description: string }, tools = TOOLS) {
  const from = performance.now();
  const { sha, how } = options.base;
  console.log(`Comparing the checkout as it is with ${sha.slice(0, 8)} (${how})`);
  const { base, branch, baseError } = await measureSides(here, project, sha, options.rounds, tools);

  const report: Report = baseError === undefined
    ? { rows: judge(base, branch, LIMITS), rounds: options.rounds, ...accepted(options.description) }
    : { branch, baseError };
  console.log(`\n${text(report)}`);
  if (options.summary) appendFileSync(options.summary, markdown(report));
  if (options.json) {
    const result = {
      base: sha,
      baseError,
      rounds: branch.map((figures, i) => ({ base: baseError === undefined ? base[i] : undefined, branch: figures })),
      medians: { base: baseError === undefined ? medians(base) : undefined, branch: medians(branch) },
      verdicts: 'rows' in report ? report.rows : undefined,
      machine: { cpu: os.cpus()[0]?.model, cores: os.cpus().length, system: `${os.platform()} ${os.release()}` },
      seconds: Math.round((performance.now() - from) / 1000),
    };
    writeFileSync(options.json, `${JSON.stringify(result, null, 2)}\n`);
  }

  if ('baseError' in report) {
    const warning = `The base could not be measured: ${report.baseError}`;
    console.log(process.env.GITHUB_ACTIONS ? `::warning::${warning.replaceAll('%', '%25')}` : `Warning: ${warning}`);
    return 0;
  }
  return report.rows.some((row) => row.verdict === 'slower' && !report.accepted.has(row.name)) ? 1 : 0;
}

/** Everything that can be refused before anything is built. */
async function prepare(args: string[], project: string) {
  const options = parseOptions(args);
  if (process.platform === 'win32') throw new Error('the speed test runs on macOS and Linux');
  if (!existsSync(path.join(project, 'node_modules'))) throw new Error(`no node_modules in ${project}: run npm ci first`);
  const { findChrome } = await import('../find-chrome.ts');
  if (!findChrome(process.env)) throw new Error('no Chrome found: set OFFICE_CHROME to its path');
  return { ...options, base: baseCommit(project, options.base), description: options.description === undefined ? '' : readFileSync(options.description, 'utf8') };
}

async function main(args: string[]) {
  const project = path.join(import.meta.dirname, '..', '..', '..');
  // another comparison, with nothing judged: loaded only when asked for
  if (args.includes('--native')) return (await import('./beside.ts')).beside(args, project);
  let options: Awaited<ReturnType<typeof prepare>>;
  try {
    options = await prepare(args, project);
  } catch (error) {
    console.error(`${oneLine(error)}\n${USAGE}`);
    return { code: 2, interrupted: false };
  }
  const here = throwaway();
  let code: number;
  try {
    code = await compare(here, project, options);
  } catch (error) {
    // after Ctrl+C everything fails at once: that is no news
    if (!here.interrupted()) console.error(`Could not measure: ${oneLine(error)}`);
    code = 2;
  } finally {
    await here.remove();
  }
  return { code, interrupted: here.interrupted() };
}

if (import.meta.main) {
  // not awaited here: beside.ts imports this module, which would still be loading
  void main(process.argv.slice(2)).then(({ code, interrupted }) => {
    process.exitCode = code;
    // the sockets to what was stopped would hold the process open; after Ctrl+C the throwaway folder's own handler leaves
    if (!interrupted) process.exit();
  });
}
