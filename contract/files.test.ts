// The files a page works on: a session's explorer, the notes, and the branch of a session that has a worktree of its own.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import type { ClientMessage, SessionInfo } from '../shared/protocol.ts';
import { type Page, type Server, start } from './harness.ts';
import { WINDOWS } from './stand-in.ts';

const LIMIT = { timeout: 90_000 };

async function create(page: Page, cwd: string, options: object = {}) {
  const from = page.send({ t: 'create', options: { cwd, name: 'Alpha', ...options } });
  return (await page.wait('session', { session: { name: 'Alpha' } }, from)).session;
}

/** What was thrown away is in the Trash. Windows has its Recycle Bin, which a test does not read: gone is all it says. */
function inTrash(server: Server, name: string, content: string) {
  if (!WINDOWS) assert.equal(readFileSync(path.join(server.home, '.Trash', name), 'utf8'), content);
}

/** A server with a session on its folder, which holds `notes.txt`; its Trash is there to be moved to. */
async function opened(t: TestContext) {
  const server = await start(t, { prepare: ({ work, home }) => {
    mkdirSync(path.join(home, '.Trash'));
    mkdirSync(path.join(work, '.git'));
    mkdirSync(path.join(work, 'src'));
    writeFileSync(path.join(work, 'notes.txt'), 'one\n');
    writeFileSync(path.join(work, 'picture.bin'), Buffer.from([1, 0, 2]));
    writeFileSync(path.join(home, 'private.txt'), 'not for the session\n');
    symlinkSync(path.join(home, 'private.txt'), path.join(work, 'way-out.txt'));
  } });
  const page = await server.connect();
  const sessionId = (await create(page, server.work)).id;
  const on = (name: string) => path.join(server.work, name);
  const disk = (name: string) => readFileSync(on(name), 'utf8');
  async function read(at: string) {
    const from = page.send({ t: 'readFile', sessionId, path: at });
    return page.wait('file', { sessionId, file: { path: at } }, from);
  }
  async function list(folder = '') {
    const from = page.send({ t: 'listFolder', sessionId, folder });
    return (await page.wait('folder', { sessionId, folder }, from)).entries;
  }
  return { server, page, sessionId, on, disk, read, list };
}

/** The error a message is answered with. */
async function refused(page: Page, message: ClientMessage) {
  const from = page.send(message);
  return (await page.wait('toast', { kind: 'error' }, from)).text;
}

test('the explorer lists a folder and reads its files, nothing outside of it', LIMIT, async (t) => {
  const { read, list } = await opened(t);
  assert.deepEqual(await list(), [{ name: 'src', folder: true }, { name: 'notes.txt', folder: false }, { name: 'picture.bin', folder: false }]);
  const { file, outcome } = await read('notes.txt');
  assert.equal(outcome, 'read');
  assert.equal(file.text, 'one\n');
  assert.match(file.version, /^[0-9a-f]{16}$/);
  for (const [at, unreadable] of [['picture.bin', 'binary'], ['way-out.txt', 'missing'], ['gone.txt', 'missing']] as const) {
    const answer = (await read(at)).file;
    assert.deepEqual([answer.text, answer.unreadable], [null, unreadable], at);
  }
});

test('a save made from an older version is refused and the file keeps what was written meanwhile', LIMIT, async (t) => {
  const { page, sessionId, on, disk, read } = await opened(t);
  const { version } = (await read('notes.txt')).file;
  const save = async (text: string, from_: string) => {
    const from = page.send({ t: 'writeFile', sessionId, path: 'notes.txt', text, version: from_ });
    return page.wait('file', { sessionId }, from);
  };
  const saved = await save('two\n', version);
  assert.equal(saved.outcome, 'saved');
  assert.equal(disk('notes.txt'), 'two\n');

  writeFileSync(on('notes.txt'), 'written by someone else\n');
  const late = await save('three\n', saved.file.version);
  assert.equal(late.outcome, 'conflict');
  assert.equal(late.file.text, 'written by someone else\n');
  assert.equal(disk('notes.txt'), 'written by someone else\n');
  // from what the refusal gave, the save goes through
  assert.equal((await save('three\n', late.file.version)).outcome, 'saved');
  assert.equal(disk('notes.txt'), 'three\n');
});

test('files and folders are made, renamed and put in the Trash, never over another nor outside', LIMIT, async (t) => {
  const { server, page, sessionId, on, disk, list } = await opened(t);
  const act = async (action: Extract<ClientMessage, { t: 'fileAction' }>['action'], folder: string) => {
    const from = page.send({ t: 'fileAction', sessionId, action });
    return (await page.wait('folder', { sessionId, folder }, from)).entries!.map((entry) => entry.name);
  };
  assert.deepEqual(await act({ kind: 'newFolder', folder: '', name: 'docs' }, ''), ['docs', 'src', 'notes.txt', 'picture.bin']);
  const from = page.send({ t: 'fileAction', sessionId, action: { kind: 'newFile', folder: 'docs', name: 'a.md' } });
  const opening = await page.wait('file', { sessionId }, from);
  assert.deepEqual([opening.file.path, opening.file.text], ['docs/a.md', '']);
  assert.deepEqual(await act({ kind: 'rename', path: 'docs/a.md', name: 'b.md' }, 'docs'), ['b.md']);

  await refused(page, { t: 'fileAction', sessionId, action: { kind: 'newFile', folder: '', name: 'notes.txt' } });
  assert.equal(disk('notes.txt'), 'one\n');

  // a path or a name that leaves the folder is no message at all: nothing answers, nothing moves
  page.send({ t: 'fileAction', sessionId, action: { kind: 'rename', path: 'docs/b.md', name: '../escaped.md' } });
  page.send({ t: 'fileAction', sessionId, action: { kind: 'delete', path: '../../home/private.txt' } });
  page.send({ t: 'writeFile', sessionId, path: '../x', text: 'x', version: '0000000000000000' });
  assert.deepEqual(await act({ kind: 'delete', path: 'notes.txt' }, ''), ['docs', 'src', 'picture.bin']);
  assert.ok(!existsSync(on('notes.txt')));
  inTrash(server, 'notes.txt', 'one\n');
  assert.ok(existsSync(path.join(server.home, 'private.txt')));
  assert.ok(!existsSync(path.join(server.roots, 'x')) && !existsSync(on('escaped.md')));
  assert.deepEqual((await list('docs'))!.map((entry) => entry.name), ['b.md']);
});

test('a note is written, renamed, searched and thrown away, and a save from an older version is refused', LIMIT, async (t) => {
  const server = await start(t, { prepare: ({ home }) => mkdirSync(path.join(home, '.Trash')) });
  const page = await server.connect();
  const folder = path.join(server.home, 'Journal');
  const disk = (name: string) => readFileSync(path.join(folder, name), 'utf8');
  const write = async (name: string, text: string, version: string | null) => {
    const from = page.send({ t: 'writeNote', name, text, version });
    const answer = await page.wait('note', {}, from);
    await page.wait('notes', {}, from);
    return answer;
  };
  const names = async (message: ClientMessage) => (await page.wait('notes', {}, page.send(message))).files.map((file) => file.name).sort();

  assert.deepEqual(await names({ t: 'notes' }), []);
  const first = await write('meadow.md', 'Grass\n', null);
  assert.equal(first.outcome, 'saved');
  assert.equal(disk('meadow.md'), 'Grass\n');
  assert.equal((await write('meadow.md', 'Mine\n', null)).outcome, 'conflict', 'a new note never replaces one');

  writeFileSync(path.join(folder, 'meadow.md'), 'Grass and clover\n');
  const late = await write('meadow.md', 'Sand\n', first.note.version);
  assert.deepEqual([late.outcome, late.note.text], ['conflict', 'Grass and clover\n']);
  assert.equal(disk('meadow.md'), 'Grass and clover\n');
  assert.equal((await write('meadow.md', 'Sand\n', late.note.version)).outcome, 'saved');
  assert.equal(disk('meadow.md'), 'Sand\n');

  let from = page.send({ t: 'readNote', name: 'meadow.md' });
  const read = await page.wait('note', {}, from);
  assert.deepEqual([read.outcome, read.note.text], ['read', 'Sand\n']);
  from = page.send({ t: 'searchNotes', query: 'SAND' });
  assert.deepEqual((await page.wait('noteMatches', { query: 'SAND' }, from)).matches, [{ name: 'meadow.md', count: 1, excerpt: 'Sand' }]);

  await write('hill.md', 'Rock\n', null);
  await refused(page, { t: 'renameNote', name: 'meadow.md', newName: 'hill.md' });
  assert.equal(disk('hill.md'), 'Rock\n');
  // a starred note keeps its star under its new name
  from = page.send({ t: 'preferences', preferences: { favoriteNotes: ['meadow.md'] } });
  await page.wait('preferences', {}, from);
  from = page.send({ t: 'renameNote', name: 'meadow.md', newName: 'field.md' });
  await page.wait('preferences', { preferences: { favoriteNotes: { 0: 'field.md', length: 1 } } }, from);
  await page.wait('notes', {}, from);
  assert.equal(disk('field.md'), 'Sand\n');
  assert.deepEqual(await names({ t: 'deleteNote', name: 'field.md' }), ['hill.md']);
  assert.ok(!existsSync(path.join(folder, 'field.md')));
  inTrash(server, 'field.md', 'Sand\n');
});

/** Git as these tests run it: with nothing of the caller's configuration. */
function git(server: Server, cwd: string, ...args: string[]) {
  const env = { HOME: server.home, GIT_CONFIG_NOSYSTEM: '1' };
  return execFileSync(WINDOWS ? 'git' : '/usr/bin/git', ['-c', 'user.name=Dev', '-c', 'user.email=dev@example.com', ...args], { cwd, env, encoding: 'utf8' }).trim();
}

/** A server whose folder is a repository with one commit, and a session on a branch of its own with a file of work. */
async function isolated(t: TestContext) {
  const server = await start(t);
  git(server, server.work, 'init', '-q', '-b', 'main');
  // Git for Windows would check the worktree out with its own line ends
  git(server, server.work, 'config', 'core.autocrlf', 'false');
  writeFileSync(path.join(server.work, 'app.txt'), 'app\n');
  git(server, server.work, 'add', '-A');
  git(server, server.work, 'commit', '-qm', 'first');
  const page = await server.connect();
  const { id } = await create(page, server.work, { isolate: {} });
  // made while the session starts: its folder is the worktree once it is there
  const ready = await page.wait('session', { session: { id, state: 'wait', worktree: { base: 'main' } } });
  const worktree = ready.session.worktree!;
  writeFileSync(path.join(worktree.root, 'work.txt'), 'done\n');
  const branches = () => git(server, server.work, 'branch', '--format=%(refname:short)').split('\n').sort();
  return { server, page, id, session: ready.session, worktree, branches };
}

/** Waits for the session to be back in the main folder, its worktree behind it. */
async function back(page: Page, id: string, from: number, what: string) {
  await page.wait('ev', { sessionId: id, ev: { k: 'branch', what } }, from);
  const { session } = await page.wait('session', { session: { id, worktree: undefined } }, from);
  return session as SessionInfo;
}

test('a session on a branch of its own works in a worktree, and its branch is merged into its base', LIMIT, async (t) => {
  const { server, page, id, session, worktree, branches } = await isolated(t);
  assert.ok(worktree.branch.startsWith('os/'), worktree.branch);
  assert.equal(session.cwd, worktree.root);
  assert.equal(path.dirname(worktree.root), path.join(worktree.mainRoot, '.claude', 'worktrees'));
  assert.equal(existsSync(path.join(server.work, 'work.txt')), false);
  git(server, worktree.root, 'add', '-A');
  git(server, worktree.root, 'commit', '-qm', 'the work');
  const head = git(server, worktree.root, 'rev-parse', 'HEAD');

  const from = page.send({ t: 'branch', sessionId: id, action: 'merge' });
  const after = await back(page, id, from, 'merged');
  assert.equal(after.cwd, worktree.mainRoot);
  assert.equal(git(server, server.work, 'rev-parse', 'main'), head);
  assert.equal(readFileSync(path.join(server.work, 'work.txt'), 'utf8'), 'done\n');
  assert.ok(!existsSync(worktree.root));
  assert.deepEqual(branches(), ['main']);
});

test('a merge with work not committed moves nothing and keeps the work', LIMIT, async (t) => {
  const { server, page, id, worktree } = await isolated(t);
  const main = git(server, server.work, 'rev-parse', 'main');
  page.send({ t: 'branch', sessionId: id, action: 'merge' });
  await page.wait('session', { session: { id, worktree: { merge: { step: 'failed', problem: { kind: 'dirty' } } } } });
  assert.equal(git(server, server.work, 'rev-parse', 'main'), main);
  assert.equal(readFileSync(path.join(worktree.root, 'work.txt'), 'utf8'), 'done\n');
});

test('a branch thrown away goes with its worktree, the base untouched', LIMIT, async (t) => {
  const { server, page, id, worktree, branches } = await isolated(t);
  const main = git(server, server.work, 'rev-parse', 'main');
  const from = page.send({ t: 'branch', sessionId: id, action: 'discard' });
  await back(page, id, from, 'discarded');
  assert.ok(!existsSync(worktree.root));
  assert.deepEqual(branches(), ['main']);
  assert.equal(git(server, server.work, 'rev-parse', 'main'), main);
  assert.ok(!existsSync(path.join(server.work, 'work.txt')));
});

test('a session switched off throwing its branch away takes it with it', LIMIT, async (t) => {
  const { server, page, id, worktree, branches } = await isolated(t);
  const main = git(server, server.work, 'rev-parse', 'main');
  const from = page.send({ t: 'forget', sessionId: id, branch: 'discard' });
  await page.wait('forgotten', { sessionId: id }, from);
  assert.ok(!existsSync(worktree.root));
  assert.deepEqual(branches(), ['main']);
  assert.equal(git(server, server.work, 'rev-parse', 'main'), main);
});

test('a session switched off keeping its branch leaves the work committed on it', LIMIT, async (t) => {
  const { server, page, id, worktree, branches } = await isolated(t);
  const from = page.send({ t: 'forget', sessionId: id, branch: 'keep' });
  await page.wait('forgotten', { sessionId: id }, from);
  assert.ok(!existsSync(worktree.root));
  assert.deepEqual(branches(), ['main', worktree.branch]);
  assert.equal(git(server, server.work, 'show', `${worktree.branch}:work.txt`), 'done');
});
