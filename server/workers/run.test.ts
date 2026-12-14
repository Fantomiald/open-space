import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import { join } from 'node:path';
import { describe, it } from 'node:test';
import { scopeDiff, startWorkerProcess } from './run.ts';
import type { WorkerEvent, WorkerRun } from './types.ts';

const tmp = mkdtempSync(join(os.tmpdir(), 'open-space-workers-'));

const collect = async (events: WorkerRun['events']) => {
  const seen: WorkerEvent[] = [];
  for await (const event of events) seen.push(event);
  return seen;
};

const node = (script: string, parse: (line: string) => WorkerEvent[] = () => [], timeoutMs?: number) =>
  startWorkerProcess({ file: process.execPath, args: ['-e', script], cwd: tmp, env: process.env, parse, ...(timeoutMs ? { timeoutMs } : {}) });

const lastEnd = (events: WorkerEvent[]) => {
  const end = events.at(-1);
  assert.equal(end?.t, 'end');
  assert.equal(events.filter((event) => event.t === 'end').length, 1);
  return end as Extract<WorkerEvent, { t: 'end' }>;
};

const git = (cwd: string, ...args: string[]) => execFileSync('git', args, { cwd, encoding: 'utf8' });

const gitRepoWith = (files: Record<string, string>) => {
  const repo = mkdtempSync(join(tmp, 'repo-'));
  git(repo, 'init', '-q');
  git(repo, 'config', 'user.email', 'test@example.com');
  git(repo, 'config', 'user.name', 'Test');
  for (const [name, content] of Object.entries(files)) writeFileSync(join(repo, name), content);
  git(repo, 'add', '.');
  git(repo, 'commit', '-qm', 'first');
  return repo;
};

describe('startWorkerProcess', () => {
  it('streams events from stdout lines and ends once', async () => {
    const seen = await collect(node('console.log("a");console.log("b")', (line) => [{ t: 'say', text: line }]).events);
    assert.deepEqual(seen.flatMap((event) => (event.t === 'say' ? [event.text] : [])), ['a', 'b']);
    assert.equal(lastEnd(seen).ok, false);
  });
  it('keeps the end the parser gave', async () => {
    const parse = (line: string): WorkerEvent[] => (line === 'done' ? [{ t: 'end', ok: true, text: 'report', tokens: 3 }] : []);
    const end = lastEnd(await collect(node('console.log("done");process.exit(2)', parse).events));
    assert.deepEqual(end, { t: 'end', ok: true, text: 'report', tokens: 3 });
  });
  it('gives a failed end with the stderr tail when it exits without one', async () => {
    const end = lastEnd(await collect(node('process.stderr.write("not logged in");process.exit(3)').events));
    assert.equal(end.ok, false);
    assert.match(end.error ?? '', /not logged in/);
  });
  it('says the exit code when stderr is empty', async () => {
    const end = lastEnd(await collect(node('process.exit(4)').events));
    assert.match(end.error ?? '', /4/);
  });
  it('fails cleanly when the executable does not exist', async () => {
    const run = startWorkerProcess({ file: join(tmp, 'missing-cli'), args: [], cwd: tmp, env: process.env, parse: () => [] });
    assert.equal(lastEnd(await collect(run.events)).ok, false);
  });
  it('stop() kills the whole process group and ends in failure', async () => {
    const script = 'require("child_process").spawn(process.execPath,["-e","setInterval(()=>{},1000)"],{stdio:"inherit"});setInterval(()=>{},1000)';
    const run = node(script);
    setTimeout(() => run.stop(), 200);
    assert.equal(lastEnd(await collect(run.events)).ok, false);
  });
  it('kills a CLI still alive after its end once the grace is over, and on stop()', async () => {
    const parse = (line: string): WorkerEvent[] => (line === 'done' ? [{ t: 'end', ok: true, text: '', tokens: 0 }] : [{ t: 'say', text: line }]);
    const lingering = 'console.log(process.pid);console.log("done");setInterval(()=>{},1000)';
    const pidOf = (events: WorkerEvent[]) => Number(events.flatMap((event) => (event.t === 'say' ? [event.text] : []))[0]);
    const signal = (pid: number, name: NodeJS.Signals | 0) => {
      try {
        process.kill(pid, name);
        return true;
      } catch {
        return false;
      }
    };
    const pids: number[] = [];
    try {
      const graced = startWorkerProcess({ file: process.execPath, args: ['-e', lingering], cwd: tmp, env: process.env, parse, graceMs: 200 });
      pids.push(pidOf(await collect(graced.events)));
      const stopped = startWorkerProcess({ file: process.execPath, args: ['-e', lingering], cwd: tmp, env: process.env, parse, graceMs: 60_000 });
      pids.push(pidOf(await collect(stopped.events)));
      stopped.stop();
      await new Promise((resolve) => setTimeout(resolve, 600));
      assert.deepEqual(pids.map((pid) => signal(pid, 0)), [false, false]);
    } finally {
      for (const pid of pids) signal(pid, 'SIGKILL');
    }
  });
  it('stops a worker that never ends once its time is up', async () => {
    const end = lastEnd(await collect(node('setInterval(()=>{},1000)', () => [], 300).events));
    assert.equal(end.ok, false);
    assert.match(end.error ?? '', /timeout|délai/i);
  });
});

describe('scopeDiff', () => {
  it('includes untracked files for uncommitted work', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    writeFileSync(join(repo, 'a.txt'), 'two\n');
    writeFileSync(join(repo, 'new.txt'), 'fresh\n');
    const diff = await scopeDiff(repo, { uncommitted: true });
    assert.match(diff, /-one/);
    assert.match(diff, /\+two/);
    assert.match(diff, /new\.txt/);
    assert.match(diff, /\+fresh/);
  });
  it('leaves out what an untracked link points to', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    const outside = mkdtempSync(join(tmp, 'outside-'));
    mkdirSync(join(outside, 'deep'));
    writeFileSync(join(outside, 'deep', 'secret.txt'), 'do not send\n');
    symlinkSync(join(outside, 'deep', 'secret.txt'), join(repo, 'link.txt'));
    assert.doesNotMatch(await scopeDiff(repo, { uncommitted: true }), /do not send/);
  });
  it('shows one commit, and a branch against its base', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    git(repo, 'branch', '-M', 'main');
    git(repo, 'checkout', '-qb', 'feature');
    writeFileSync(join(repo, 'a.txt'), 'three\n');
    git(repo, 'commit', '-qam', 'second');
    const commit = git(repo, 'rev-parse', 'HEAD').trim();
    assert.match(await scopeDiff(repo, { commit }), /\+three/);
    assert.match(await scopeDiff(repo, { base: 'main' }), /\+three/);
  });
  it('reads untracked files in a repository without a commit yet', async () => {
    const repo = mkdtempSync(join(tmp, 'empty-'));
    git(repo, 'init', '-q');
    writeFileSync(join(repo, 'first.txt'), 'hello\n');
    assert.match(await scopeDiff(repo, { uncommitted: true }), /\+hello/);
  });
  it('fails rather than sending an empty diff when git cannot give it', async () => {
    const repo = gitRepoWith({ 'big.txt': 'small\n' });
    writeFileSync(join(repo, 'big.txt'), 'x'.repeat(100).concat('\n').repeat(110_000));
    await assert.rejects(scopeDiff(repo, { uncommitted: true }));
  });
  it('refuses a ref that could be an option', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    await assert.rejects(scopeDiff(repo, { base: '--output=/tmp/x' }));
  });
});
