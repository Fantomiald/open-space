import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import { commitFiles, commitsSince, dropCommits, headOf, lastWords, parseStatus, pushBranch, rangeFiles, readRepo, rootOf, Undo, updateBranch } from './git.ts';
import { gitRoot } from './git-messages.ts';

Object.assign(process.env, { GIT_AUTHOR_NAME: 'T', GIT_AUTHOR_EMAIL: 't@localhost', GIT_COMMITTER_NAME: 'T', GIT_COMMITTER_EMAIL: 't@localhost' });
const top = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'atrium-git-')));
after(() => rmSync(top, { recursive: true, force: true }));
const git = (cwd: string, ...args: string[]) => execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });

/** A repository on `main` with a remote, and a second checkout of it. */
function setUp(name: string) {
  const [remote, work, other] = ['remote.git', 'work', 'other'].map((each) => path.join(top, name, each)) as [string, string, string];
  mkdirSync(remote, { recursive: true });
  mkdirSync(work);
  git(remote, 'init', '--quiet', '--bare', '--initial-branch=main');
  git(work, 'init', '--quiet', '--initial-branch=main');
  git(work, 'config', 'core.autocrlf', 'false');
  git(work, 'remote', 'add', 'origin', remote);
  writeFileSync(path.join(work, 'a.txt'), 'one\ntwo\nthree\n');
  git(work, 'add', '-A');
  git(work, 'commit', '-qm', 'first');
  git(work, 'push', '-q', '-u', 'origin', 'main');
  git(path.dirname(other), 'clone', '--quiet', '--config', 'core.autocrlf=false', remote, other);
  return { work, other, file: (each: string) => path.join(work, each) };
}

test('a status with a rename, a conflict and odd names', () => {
  assert.deepEqual(parseStatus('R  new name.txt\0old.txt\0UU both.txt\0?? é.txt\0'), [
    { code: 'R ', path: 'new name.txt' }, { code: 'D ', path: 'old.txt' }, { code: 'UU', path: 'both.txt' }, { code: '??', path: 'é.txt' },
  ]);
});

test('a repository’s root is written as the computer writes its paths, so that the page’s actions name it', async () => {
  const { work } = setUp('root');
  mkdirSync(path.join(work, 'src'));
  assert.equal(await rootOf(path.join(work, 'src')), work);
  assert.equal(gitRoot(await rootOf(work)), work);
});

test('a repository tells the session’s files from the others, then commits only the ones ticked', async () => {
  const { work, file } = setUp('commit');
  git(work, 'switch', '-qc', 'export');
  writeFileSync(file('a.txt'), 'one\n2\nthree\n');
  writeFileSync(file('new [x].txt'), 'hello\n');
  writeFileSync(file('theirs.txt'), 'not mine\n');
  git(work, 'add', 'theirs.txt');
  const mine = new Set([file('a.txt'), file('new [x].txt')]);
  const before = await readRepo(work, { mine, others: new Map([[file('theirs.txt'), 'Léa']]) });
  assert.deepEqual(before.files.map(({ path: name, status, added, removed, mine: own, by }) => ({ name, status, added, removed, own, by })), [
    { name: 'a.txt', status: 'modified', added: 1, removed: 1, own: true, by: undefined },
    { name: 'new [x].txt', status: 'added', added: 1, removed: 0, own: true, by: undefined },
    { name: 'theirs.txt', status: 'added', added: 1, removed: 0, own: false, by: 'Léa' },
  ]);
  assert.deepEqual([before.branch, before.base, before.onBase, before.published], ['export', 'main', false, false]);
  assert.deepEqual(await commitFiles(work, 'export', ['a.txt', 'new [x].txt']), { ok: true });
  const next = await readRepo(work, { mine });
  assert.deepEqual(next.files.map((each) => each.path), ['theirs.txt']);
  assert.deepEqual(next.commits.map(({ subject, pushed }) => ({ subject, pushed })), [{ subject: 'export', pushed: false }]);
  assert.deepEqual((await rangeFiles(work, { kind: 'commit', sha: next.commits[0]!.sha }, undefined)).map((each) => each.path), ['a.txt', 'new [x].txt']);
  assert.deepEqual((await rangeFiles(work, { kind: 'branch' }, undefined)).map((each) => each.path), ['a.txt', 'new [x].txt', 'theirs.txt']);
  assert.deepEqual(await pushBranch(work), { ok: true });
  assert.equal((await readRepo(work, { mine })).unpushed, 0);
});

test('a refused commit says so and keeps everything; a new branch is made first when asked', async () => {
  const { work, file } = setUp('refused');
  const nothing = await commitFiles(work, 'nothing changed', ['a.txt']);
  assert.ok(!nothing.ok && nothing.refused === 'commit');
  assert.equal(readFileSync(file('a.txt'), 'utf8'), 'one\ntwo\nthree\n');
  assert.equal((await commitFiles(work, 'x', ['a.txt'], 'bad..name')).ok, false);
  assert.equal((await commitFiles(work, ' ', ['a.txt'])).ok, false);
  writeFileSync(file('a.txt'), 'x\n');
  assert.deepEqual(await commitFiles(work, 'try', ['a.txt'], 'try'), { ok: true });
  assert.equal((await readRepo(work, { mine: null })).branch, 'try');
  assert.equal(lastWords({ code: 1, stdout: '\u001b[31mlint\u001b[0m\n\n', stderr: 'a.txt line 2\n' }), 'lint\na.txt line 2');
});

test('the base is taken in, a conflict is called off and named, a branch that moved is never overwritten', async () => {
  const { work, other, file } = setUp('update');
  git(work, 'switch', '-qc', 'mine');
  writeFileSync(file('b.txt'), 'b\n');
  await commitFiles(work, 'b', ['b.txt']);
  writeFileSync(path.join(other, 'c.txt'), 'c\n');
  git(other, 'add', '-A');
  git(other, 'commit', '-qm', 'c');
  git(other, 'push', '-q');
  assert.deepEqual(await updateBranch(work, 'main'), { ok: true });
  assert.ok(existsSync(file('c.txt')));
  writeFileSync(file('a.txt'), 'mine\n');
  await commitFiles(work, 'a', ['a.txt']);
  writeFileSync(path.join(other, 'a.txt'), 'theirs\n');
  git(other, 'commit', '-qam', 'a');
  git(other, 'push', '-q');
  const clash = await updateBranch(work, 'main');
  assert.ok(!clash.ok);
  assert.deepEqual(clash.conflict, ['a.txt']);
  assert.equal(readFileSync(file('a.txt'), 'utf8'), 'mine\n');
  const after = await readRepo(work, { mine: null });
  assert.deepEqual([after.behind, after.operation], [1, undefined]);
  await pushBranch(work);
  git(other, 'fetch', '-q');
  git(other, 'switch', '-q', 'mine');
  writeFileSync(path.join(other, 'd.txt'), 'd\n');
  git(other, 'add', '-A');
  git(other, 'commit', '-qm', 'd');
  git(other, 'push', '-q');
  writeFileSync(file('e.txt'), 'e\n');
  await commitFiles(work, 'e', ['e.txt']);
  const moved = await pushBranch(work);
  assert.ok(!moved.ok && moved.refused === 'push' && moved.why.includes('mine'));
});

test('a file is put back and given back, never one outside the repository', async () => {
  const { work, file } = setUp('undo');
  const undo = new Undo();
  writeFileSync(file('a.txt'), 'changed\n');
  writeFileSync(file('new.txt'), 'new\n');
  const back = await undo.discard(work, 'a.txt'), gone = await undo.discard(work, 'new.txt');
  assert.equal(readFileSync(file('a.txt'), 'utf8'), 'one\ntwo\nthree\n');
  assert.ok(!existsSync(file('new.txt')));
  assert.ok(back.ok && gone.ok);
  await undo.restore(work, back.undo!);
  await undo.restore(work, gone.undo!);
  assert.equal(readFileSync(file('a.txt'), 'utf8'), 'changed\n');
  assert.equal(readFileSync(file('new.txt'), 'utf8'), 'new\n');
  for (const name of ['../other/a.txt', file('a.txt')]) assert.equal((await undo.discard(work, name)).ok, false, name);
});

test('a fix is taken off the branch without losing what is not committed', async () => {
  const { work, file } = setUp('drop');
  const from = await headOf(work);
  writeFileSync(file('fix.txt'), 'fix\n');
  await commitFiles(work, 'fix it', ['fix.txt']);
  writeFileSync(file('a.txt'), 'still here\n');
  assert.deepEqual(await commitsSince(work, from), ['fix it']);
  assert.deepEqual(await dropCommits(work, from), { ok: true });
  assert.equal(await headOf(work), from);
  assert.ok(!existsSync(file('fix.txt')));
  assert.equal(readFileSync(file('a.txt'), 'utf8'), 'still here\n');
  assert.match(git(work, 'for-each-ref', 'refs/atrium/undone'), /commit/);
});
