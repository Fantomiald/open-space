import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import type { SessionInfo } from '../shared/protocol.ts';
import { GitPanel } from './git-panel.ts';
import { type OpenRuns, readShellRuns, type ShellRun } from './shell-runs.ts';
import { shellWrites } from './shell-writes.ts';

const top = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'atrium-shell-')));
after(() => rmSync(top, { recursive: true, force: true, maxRetries: 10 }));

function repository(name: string) {
  const root = path.join(top, name);
  mkdirSync(root);
  const git = (...args: string[]) => execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@localhost', ...args], { cwd: root });
  git('init', '-q', '--initial-branch=main');
  for (const file of ['a.txt', 'b.txt', 'old.txt']) writeFileSync(path.join(root, file), 'one\n');
  git('add', '-A');
  git('commit', '-qm', 'first');
  return root;
}
const pause = (ms: number) => new Promise((resolve) => { setTimeout(resolve, ms); });
const run = (root: string, from: number, to: number): ShellRun => ({ folders: [root], from, to, commits: false });

test('a command is read from its call to its result, with the folders it works in', () => {
  const open: OpenRuns = new Map(), runs: ShellRun[] = [];
  const line = (type: string, timestamp: string, block: object) => JSON.stringify({ type, timestamp, cwd: '/home', message: { content: [block] } });
  readShellRuns(line('assistant', '2026-12-23T10:00:00.000Z', { type: 'tool_use', id: 'one', name: 'Bash', input: { command: 'cd /repo && git commit -m x' } }), open, runs);
  readShellRuns(line('assistant', '2026-12-23T10:00:00.000Z', { type: 'tool_use', id: 'two', name: 'Read', input: { file_path: '/repo/a' } }), open, runs);
  assert.equal(runs.length, 0);
  readShellRuns(line('user', '2026-12-23T10:00:02.000Z', { type: 'tool_result', tool_use_id: 'one', content: '' }), open, runs);
  assert.deepEqual(runs, [{ folders: ['/home', '/repo'], from: Date.parse('2026-12-23T10:00:00Z'), to: Date.parse('2026-12-23T10:00:02Z'), commits: true }]);
  assert.equal(open.size, 0);
});

test('a file changed, renamed or deleted while a command ran is its own; one from before, or from two at once, is not', async () => {
  const root = repository('windows');
  writeFileSync(path.join(root, 'a.txt'), 'by hand\n');
  await pause(700);
  const from = Date.now();
  writeFileSync(path.join(root, 'b.txt'), 'two\n');
  renameSync(path.join(root, 'old.txt'), path.join(root, 'new.txt'));
  const to = Date.now();
  const names = async (theirs: ShellRun[]) => (await shellWrites(root, [run(root, from, to)], theirs)).map((file) => path.basename(file)).sort();
  assert.deepEqual(await names([]), ['b.txt', 'new.txt', 'old.txt']);
  assert.deepEqual(await names([run(root, from, to)]), []);
});

test('the Git panel counts what a session changed from its shell, never what another one wrote itself', async () => {
  const root = repository('panel');
  const from = Date.now();
  for (const file of ['a.txt', 'b.txt']) { writeFileSync(path.join(root, file), 'two\n'); utimesSync(path.join(root, file), new Date(), new Date()); }
  const session = (id: string) => ({ id, name: id, cwd: top, state: 'done' }) as SessionInfo;
  const panel = new GitPanel({
    sessions: () => [session('mine'), session('theirs')], written: async (id) => (id === 'theirs' ? [path.join(root, 'b.txt')] : []),
    shellRuns: async (id) => (id === 'mine' ? [run(root, from, Date.now())] : []), writing: () => ({ style: 'repo', rule: '', pullRule: '' }), autopilot: { of: () => undefined, optionsOf: () => undefined, fly() {}, choose() {} }, allows: () => true, nameOf: (each) => each.id, reaches: () => false,
    instruct() {}, github: { open: async () => '', ofBranch: async () => null }, link: async () => { throw new Error('no'); }, write: async () => null, stale() {}, log() {},
  });
  const { repos } = await panel.state('mine');
  assert.deepEqual(repos.map((repo) => repo.files.map((file) => [file.path, file.mine, file.by])), [[['a.txt', true, undefined], ['b.txt', false, 'theirs']]]);
});
