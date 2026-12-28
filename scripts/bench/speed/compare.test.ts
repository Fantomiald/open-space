import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, mock, test } from 'node:test';
import { setTimeout } from 'node:timers/promises';
import { throwaway } from '../throwaway.ts';
import { baseCommit, compare, parseOptions, type Tools } from './compare.ts';
import { FIGURES } from './figures.ts';

// what is said differs on a GitHub runner: the tests that want that set it themselves
delete process.env.GITHUB_ACTIONS;

const scratch = mkdtempSync(path.join(os.tmpdir(), 'compare-test-'));
after(() => rmSync(scratch, { recursive: true, force: true }));

const git = (cwd: string, ...args: string[]) => execFileSync('/usr/bin/git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'core.hooksPath=/dev/null', ...args], { cwd, encoding: 'utf8' }).trim();

/** A checkout with one commit on main: `speed` says how slow it is. */
function checkout() {
  const project = mkdtempSync(path.join(scratch, 'project-'));
  git(project, 'init', '-b', 'main');
  writeFileSync(path.join(project, '.gitignore'), 'node_modules/\nout/\n');
  writeFileSync(path.join(project, 'speed'), '10');
  git(project, 'add', '.');
  git(project, 'commit', '-m', 'base');
  mkdirSync(path.join(project, 'node_modules'));
  writeFileSync(path.join(project, 'node_modules', 'kept'), 'kept');
  return project;
}

const speedOf = (folder: string) => Number(readFileSync(path.join(folder, 'speed'), 'utf8'));

/** Stands for the builds and the scenario: every figure of a side is what its `speed` file says. */
function fake(project: string, fail: { build?: 'base' | 'branch'; measure?: (side: string, times: number) => boolean } = {}) {
  const calls: string[] = [];
  const installed: string[] = [];
  const times = { base: 0, branch: 0 };
  const sideOf = (folder: string) => (folder === project ? 'branch' : 'base');
  const tools: Tools = {
    async install(_, folder) {
      installed.push(sideOf(folder));
    },
    async build(_, folder) {
      if (fail.build === sideOf(folder)) throw new Error('the build\nbroke');
      mkdirSync(path.join(folder, 'out', 'deep'), { recursive: true });
      writeFileSync(path.join(folder, 'out', 'deep', 'app.js'), Buffer.alloc(1_048_576));
    },
    async measure(_, folder) {
      const side = sideOf(folder);
      calls.push(side);
      if (fail.measure?.(side, ++times[side])) throw new Error('the conversation was never drawn');
      return Object.fromEntries(FIGURES.filter(({ name }) => name !== 'size').map(({ name }) => [name, speedOf(folder)]));
    },
  };
  return { tools, calls, installed };
}

async function run(project: string, options: { description?: string; summary?: string; json?: string; rounds?: number }, fakes = fake(project)) {
  const said: string[] = [], progress: string[] = [];
  const log = mock.method(console, 'log', (line: string) => said.push(line));
  const error = mock.method(console, 'error', (line: string) => progress.push(line));
  const here = throwaway();
  try {
    const code = await compare(here, project, { rounds: 4, description: '', base: baseCommit(project), ...options }, fakes.tools);
    return { code, out: said.join('\n'), progress, ...fakes };
  } finally {
    await here.remove();
    log.mock.restore();
    error.mock.restore();
  }
}

describe('options', () => {
  test('three rounds and nothing else unless said', () => {
    assert.deepEqual(parseOptions([]), { rounds: 3 });
    assert.deepEqual(parseOptions(['--base', 'v1', '--rounds', '5', '--summary', 's', '--description', 'd', '--json', 'j']), { base: 'v1', rounds: 5, summary: 's', description: 'd', json: 'j' });
  });

  test('refuses what it does not know', () => {
    assert.throws(() => parseOptions(['--fast']), /--fast/);
    assert.throws(() => parseOptions(['extra']), /extra/);
    for (const rounds of ['0', '1.5', 'many']) assert.throws(() => parseOptions(['--rounds', rounds]), /--rounds/);
  });
});

// the command refuses Windows: what it does there is not tried
const unix = { skip: process.platform === 'win32' };

describe('the base', unix, () => {
  test('is the ref asked for, else where HEAD left origin/main, else main', () => {
    const project = checkout();
    const first = git(project, 'rev-parse', 'HEAD');
    git(project, 'switch', '-c', 'work');
    git(project, 'commit', '--allow-empty', '-m', 'second');
    const second = git(project, 'rev-parse', 'HEAD');
    assert.deepEqual(baseCommit(project), { sha: first, how: 'where HEAD left main' });
    assert.deepEqual(baseCommit(project, 'HEAD'), { sha: second, how: '--base HEAD' });
    git(project, 'update-ref', 'refs/remotes/origin/main', second);
    assert.deepEqual(baseCommit(project), { sha: second, how: 'where HEAD left origin/main' });
  });

  test('a ref that is no commit is refused', () => {
    const project = checkout();
    assert.throws(() => baseCommit(project, 'nothing-like-this'), /nothing-like-this/);
    assert.throws(() => baseCommit(project, '--output=x'), /--output=x/);
    git(project, 'branch', '-m', 'trunk');
    assert.throws(() => baseCommit(project), /--base/);
  });
});

describe('compare', unix, () => {
  test('the sides take turns, the branch with what is not committed', async () => {
    const project = checkout();
    const summary = path.join(scratch, 'summary.md'), json = path.join(scratch, 'result.json');
    writeFileSync(summary, 'before\n');
    writeFileSync(path.join(project, 'speed'), '11');
    const { code, out, calls, installed, progress } = await run(project, { summary, json });
    assert.equal(code, 0);
    assert.deepEqual(calls, ['base', 'branch', 'branch', 'base', 'base', 'branch', 'branch', 'base']);
    assert.match(out.split('\n')[0]!, new RegExp(`${git(project, 'rev-parse', '--short=8', 'HEAD')}.*where HEAD left main`));
    assert.match(out, /No clear slowdown/);
    assert.equal(progress.filter((line) => line.startsWith('round ')).length, 4);
    // linked to the checkout's, they would leave longer paths in the built code: two same sides, two sizes
    assert.deepEqual(installed, ['base']);
    assert.match(readFileSync(summary, 'utf8'), /^before\nNo clear slowdown[\s\S]*\| Figure \|/);
    const raw = JSON.parse(readFileSync(json, 'utf8'));
    assert.equal(raw.rounds.length, 4);
    assert.deepEqual([raw.medians.base['typing-p50'], raw.medians.branch['typing-p50']], [10, 11]);
    assert.deepEqual([raw.medians.base.size, raw.medians.branch.size], [1, 1]);
    assert.equal(raw.verdicts.length, FIGURES.length);
    assert.ok(raw.machine.cores > 0 && raw.machine.cpu && raw.machine.system);
    assert.ok(raw.seconds >= 0);
    assert.equal(readFileSync(path.join(project, 'node_modules', 'kept'), 'utf8'), 'kept');
  });

  test('a clear slowdown exits 1, unless every slower figure is accepted', async () => {
    const project = checkout();
    writeFileSync(path.join(project, 'speed'), '10000');
    const slower = await run(project, {});
    assert.equal(slower.code, 1);
    assert.match(slower.out, /Slower: typing p50/);
    const names = FIGURES.map(({ name }) => name).filter((name) => name !== 'size' && name !== 'longest-pause');
    const all = names.map((name) => `Slower on purpose: ${name}, wanted`).join('\n');
    assert.equal((await run(project, { description: all })).code, 0);
    assert.equal((await run(project, { description: 'Slower on purpose: typing-p50, wanted' })).code, 1);
  });

  test('both sides are being built at the same time', async () => {
    const project = checkout();
    const fakes = fake(project);
    const { build } = fakes.tools;
    let baseBegins = () => {};
    const base = new Promise<boolean>((resolve) => { baseBegins = () => resolve(true); });
    let together: boolean | undefined;
    fakes.tools.build = async (here, folder) => {
      // the branch's build does not end before the base's has begun, unless nothing begins it
      if (folder === project) together = await Promise.race([base, setTimeout(2000, false, { ref: false })]);
      else baseBegins();
      await build(here, folder);
    };
    await run(project, { rounds: 1 }, fakes);
    assert.equal(together, true);
  });

  test('a base that cannot be built: the branch alone, a warning, exit 0', async () => {
    const project = checkout();
    const summary = path.join(scratch, 'alone.md'), json = path.join(scratch, 'alone.json');
    const { code, out, calls } = await run(project, { summary, json }, fake(project, { build: 'base' }));
    assert.equal(code, 0);
    assert.deepEqual(calls, ['branch', 'branch', 'branch', 'branch']);
    assert.match(out, /Warning: The base could not be measured: the build broke/);
    assert.match(readFileSync(summary, 'utf8'), /The base could not be measured[\s\S]*\| Figure \| Branch \|/);
    assert.equal(JSON.parse(readFileSync(json, 'utf8')).baseError, 'the build broke');
  });

  test('the base failing in a later round leaves the branch alone too, with the warning GitHub reads', async () => {
    const project = checkout();
    process.env.GITHUB_ACTIONS = 'true';
    try {
      const { code, out, calls } = await run(project, {}, fake(project, { measure: (side, times) => side === 'base' && times === 2 }));
      assert.equal(code, 0);
      assert.equal(calls.filter((side) => side === 'branch').length, 4);
      assert.equal(calls.filter((side) => side === 'base').length, 2);
      assert.match(out, /^::warning::The base could not be measured: the conversation was never drawn$/m);
    } finally {
      delete process.env.GITHUB_ACTIONS;
    }
  });

  test('a branch that cannot be measured is no result', async () => {
    const project = checkout();
    await assert.rejects(run(project, {}, fake(project, { build: 'branch' })), /broke/);
    await assert.rejects(run(project, {}, fake(project, { build: 'base', measure: (side) => side === 'branch' })), /never drawn/);
  });
});

describe('the command', unix, () => {
  const root = path.join(import.meta.dirname, '..', '..', '..');
  const command = (args: string[], env: object = {}, from = root) => spawnSync(process.execPath, [path.join(from, 'scripts/bench/speed/compare.ts'), ...args], { encoding: 'utf8', env: { ...process.env, ...env } });
  const refused = ({ status, stderr, stdout }: ReturnType<typeof command>, why: RegExp) => {
    const lines = stderr.trimEnd().split('\n');
    assert.equal(status, 2);
    assert.equal(stdout, '');
    assert.equal(lines.length, 2, stderr);
    assert.match(lines[0]!, why);
    assert.match(lines[1]!, /^usage: npm run speed/);
  };

  test('says what is wrong in one line, with the usage, before building anything', () => {
    refused(command(['--fast']), /--fast/);
    refused(command(['--base', 'nothing-like-this'], { OFFICE_CHROME: process.execPath }), /nothing-like-this/);
    refused(command([], { OFFICE_CHROME: '/no/chrome' }), /Chrome/);
    refused(command(['--base', 'HEAD', '--description', '/no/file'], { OFFICE_CHROME: process.execPath }), /no\/file/);
    // a checkout that never had npm ci
    const bare = path.join(scratch, 'bare');
    for (const folder of ['scripts', 'shared']) cpSync(path.join(root, folder), path.join(bare, folder), { recursive: true });
    cpSync(path.join(root, 'package.json'), path.join(bare, 'package.json'));
    assert.ok(!existsSync(path.join(bare, 'node_modules')));
    refused(command([], {}, bare), /node_modules/);
  });
});
