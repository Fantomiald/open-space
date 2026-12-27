import { test, type TestContext } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fetchPrograms, pushedCommit, runOf, type Run, type Tool } from './release-programs.ts';

const run = (changes: Partial<Run>): Run => ({ databaseId: 1, status: 'completed', conclusion: 'success', event: 'push', headSha: 'abc', ...changes });

test('only a build of this commit, started by the repository itself, is used', () => {
  assert.equal(runOf([run({ headSha: 'other' })], 'abc'), undefined);
  assert.equal(runOf([run({ event: 'pull_request' })], 'abc'), undefined);
  assert.equal(runOf([run({ conclusion: 'failure' }), run({ databaseId: 4 })], 'abc')?.databaseId, 4);
  assert.equal(runOf([run({ databaseId: 2, status: 'in_progress', conclusion: '' }), run({ databaseId: 3 })], 'abc')?.databaseId, 3);
  assert.equal(runOf([run({ databaseId: 2, status: 'queued', conclusion: '' })], 'abc')?.databaseId, 2);
});

const git = (changed: string, branches: string): Tool => (_, args) => {
  if (args[0] === 'status') return changed;
  if (args[0] === 'rev-parse') return 'abc\n';
  return args[0] === 'for-each-ref' ? branches : '';
};

test('what is not committed and pushed is refused', () => {
  assert.throws(() => pushedCommit(git(' M package.json\n', 'main\n')), /commit or remove/);
  assert.throws(() => pushedCommit(git('', 'HEAD\n')), /push it first/);
  assert.deepEqual(pushedCommit(git('', 'HEAD\nfix\nmain\n')), { commit: 'abc', branch: 'main' });
});

function fetching(t: TestContext, parts: string[]) {
  const root = mkdtempSync(path.join(os.tmpdir(), 'release-programs-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const tool: Tool = (program, args) => {
    if (program === 'git') return git('', 'main\n')(program, args);
    if (args[1] === 'list') return JSON.stringify([run({ databaseId: 7 })]);
    if (args[1] === 'download') {
      const folder = args[args.indexOf('--dir') + 1];
      const part = parts.find((each) => args.includes(`program-${each}-darwin-x64`));
      if (!part) throw new Error('no artifact of that name');
      mkdirSync(folder, { recursive: true });
      // the server's build holds the program that hears what is dictated too
      for (const name of part === 'server' ? ['snowkite-server', 'snowkite-dictation'] : ['snowkite-rune']) writeFileSync(path.join(folder, name), part);
    }
    return '';
  };
  return { root, tool };
}

test('the programs fetched can be run, and take the place of older ones', async (t) => {
  const { root, tool } = fetching(t, ['server', 'window']);
  const folder = path.join(root, 'out', 'native', 'darwin-x64');
  mkdirSync(folder, { recursive: true });
  writeFileSync(path.join(folder, 'snowkite-server'), 'old');
  await fetchPrograms(tool, 'some/repository', ['darwin-x64'], root);
  assert.equal(readFileSync(path.join(folder, 'snowkite-server'), 'utf8'), 'server');
  assert.equal(readFileSync(path.join(folder, 'snowkite-dictation'), 'utf8'), 'server');
  if (process.platform !== 'win32') for (const name of ['snowkite-rune', 'snowkite-dictation']) assert.equal(statSync(path.join(folder, name)).mode & 0o111, 0o111, name);
});

test('a build that lacks a program is refused', async (t) => {
  const { root, tool } = fetching(t, ['server']);
  await assert.rejects(fetchPrograms(tool, 'some/repository', ['darwin-x64'], root, 0), /no artifact of that name/);
  assert.equal(existsSync(path.join(root, 'out', 'native', 'darwin-x64', 'snowkite-rune')), false);
});

test('a build that failed is started again for what failed alone, and waited for', async (t) => {
  const { root, tool } = fetching(t, ['server', 'window']);
  const said: string[] = [];
  const failing: Tool = (program, args) => {
    if (program === 'gh') said.push(args.join(' '));
    return args[1] === 'list' ? JSON.stringify([run({ databaseId: 7, conclusion: 'failure' })]) : tool(program, args);
  };
  await fetchPrograms(failing, 'some/repository', ['darwin-x64'], root, 0);
  assert.match(said[1], /^run rerun 7 .*--failed$/);
  assert.match(said[2], /^run watch 7 .*--exit-status/);
  assert.match(said[3], /^run download 7 /);
});

test('a download cut half way is asked again', async (t) => {
  const { root, tool } = fetching(t, ['server', 'window']);
  let cuts = 2;
  const cutting: Tool = (program, args) => {
    if (args[1] === 'download' && cuts-- > 0) throw new Error('operation timed out');
    return tool(program, args);
  };
  await fetchPrograms(cutting, 'some/repository', ['darwin-x64'], root, 0);
  assert.equal(readFileSync(path.join(root, 'out', 'native', 'darwin-x64', 'snowkite-server'), 'utf8'), 'server');
});
