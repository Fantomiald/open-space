// Checkpoints per turn, on real throwaway repositories.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import { checkpointNumbers, dropCheckpoints, inTurn, pruneCheckpoints, restoreCheckpoint, takeCheckpoint, validSessionId } from './checkpoints.ts';

const scratch = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'os-checkpoints-')));
after(() => rmSync(scratch, { recursive: true, force: true, maxRetries: 10 }));

const IDENTITY = ['-c', 'user.name=Test', '-c', 'user.email=test@example.com'];
const sh = (cwd: string, ...args: string[]) => execFileSync('git', [...IDENTITY, ...args], { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
const write = (file: string, text: string) => { mkdirSync(path.dirname(file), { recursive: true }); writeFileSync(file, text); };
const read = (file: string) => readFileSync(file, 'utf8');

let count = 0;
function repository(): string {
  const root = path.join(scratch, `repo-${++count}`);
  mkdirSync(root);
  sh(root, 'init', '-q', '-b', 'main');
  sh(root, 'config', 'core.autocrlf', 'false');
  write(path.join(root, '.gitignore'), 'node_modules/\n.env\n');
  write(path.join(root, 'app.ts'), 'one\n');
  write(path.join(root, 'lib', 'util.ts'), 'util\n');
  sh(root, 'add', '.');
  sh(root, 'commit', '-q', '-m', 'init');
  return root;
}

const gitState = (root: string) => ({ head: sh(root, 'rev-parse', 'HEAD').trim(), staged: sh(root, 'diff', '--cached', '--name-status'), stashes: sh(root, 'stash', 'list'), branch: sh(root, 'branch', '--show-current').trim() });

test('a checkpoint keeps the working tree, untracked files included, without touching HEAD, the index, the branch or the stashes', async () => {
  const root = repository();
  write(path.join(root, 'staged.ts'), 'staged\n');
  sh(root, 'add', 'staged.ts');
  const before = gitState(root);
  write(path.join(root, 'app.ts'), 'two\n');
  write(path.join(root, 'new', 'fresh.ts'), 'fresh\n');
  write(path.join(root, '.env'), 'SECRET=1\n');
  const checkpoint = await takeCheckpoint(path.join(root, 'lib'), 'session-a');
  assert.deepEqual(checkpoint, { number: 1, files: 3, oldest: 1 });
  assert.deepEqual(gitState(root), before);
  const files = sh(root, 'ls-tree', '-r', '--name-only', 'refs/atrium/session-a/1').split('\n').filter(Boolean).sort();
  assert.deepEqual(files, ['.gitignore', 'app.ts', 'lib/util.ts', 'new/fresh.ts', 'staged.ts']);
  assert.equal(sh(root, 'show', 'refs/atrium/session-a/1:app.ts'), 'two\n');
  const second = await takeCheckpoint(root, 'session-a');
  assert.deepEqual(second, { number: 2, files: 0, oldest: 1 });
});

test('a folder outside git has no checkpoint', async () => {
  const plain = path.join(scratch, `plain-${++count}`);
  mkdirSync(plain);
  assert.equal(await takeCheckpoint(plain, 'session-b'), null);
  await assert.rejects(restoreCheckpoint(plain, 'session-b', 1));
});

test('restoring brings the files back to a turn, removes what came after, keeps the state before as a checkpoint, and never moves HEAD', async () => {
  const root = repository();
  write(path.join(root, 'app.ts'), 'turn one\n');
  await takeCheckpoint(root, 's');
  write(path.join(root, 'app.ts'), 'turn two\n');
  write(path.join(root, 'later', 'deep', 'added.ts'), 'added\n');
  rmSync(path.join(root, 'lib', 'util.ts'));
  write(path.join(root, 'node_modules', 'kept.js'), 'ignored\n');
  sh(root, 'add', 'app.ts');
  sh(root, 'commit', '-q', '-m', 'turn two');
  const second = await takeCheckpoint(root, 's');
  assert.equal(second?.files, 3);
  const before = gitState(root);
  const restored = await restoreCheckpoint(root, 's', 1);
  assert.equal(restored.files, 3);
  assert.equal(restored.before.number, 3);
  assert.equal(read(path.join(root, 'app.ts')), 'turn one\n');
  assert.equal(read(path.join(root, 'lib', 'util.ts')), 'util\n');
  assert.equal(existsSync(path.join(root, 'later')), false);
  assert.equal(read(path.join(root, 'node_modules', 'kept.js')), 'ignored\n');
  assert.deepEqual(gitState(root), before);
  const back = await restoreCheckpoint(root, 's', restored.before.number);
  assert.equal(back.files, 3);
  assert.equal(read(path.join(root, 'app.ts')), 'turn two\n');
  assert.equal(read(path.join(root, 'later', 'deep', 'added.ts')), 'added\n');
  assert.equal(existsSync(path.join(root, 'lib', 'util.ts')), false);
  write(path.join(root, 'app.ts'), 'turn five\n');
  assert.equal((await takeCheckpoint(root, 's'))?.files, 1);
});

test('a checkpoint that is gone cannot be restored, and nothing changes', async () => {
  const root = repository();
  write(path.join(root, 'app.ts'), 'mine\n');
  await assert.rejects(restoreCheckpoint(root, 'gone', 4), /checkpoint gone/);
  assert.equal(read(path.join(root, 'app.ts')), 'mine\n');
  assert.deepEqual(await checkpointNumbers(root, 'gone'), []);
});

test('old checkpoints are pruned past the limit, and all of a session go when it is dropped', async () => {
  const root = repository();
  for (let turn = 1; turn <= 5; turn++) {
    write(path.join(root, 'app.ts'), `turn ${turn}\n`);
    const checkpoint = await takeCheckpoint(root, 'p', 3);
    assert.equal(checkpoint?.oldest, Math.max(1, turn - 2));
  }
  assert.deepEqual(await checkpointNumbers(root, 'p'), [3, 4, 5]);
  await takeCheckpoint(root, 'other');
  assert.equal(await pruneCheckpoints(root, 'p', 1), 5);
  assert.deepEqual(await checkpointNumbers(root, 'p'), [5]);
  await dropCheckpoints(root, 'p');
  assert.equal(sh(root, 'for-each-ref', 'refs/atrium/p/'), '');
  assert.deepEqual(await checkpointNumbers(root, 'other'), [1]);
});

test('a session id that cannot name a ref is refused', async () => {
  assert.equal(validSessionId('a1b2-c3'), true);
  assert.equal(validSessionId('../x'), false);
  assert.equal(validSessionId('a b'), false);
  const root = repository();
  assert.equal(await takeCheckpoint(root, '../x'), null);
});

test('the work of one session runs one after the other', async () => {
  const order: string[] = [];
  const slow = inTurn('q', async () => { await new Promise((resolve) => setTimeout(resolve, 20)); order.push('first'); });
  const failing = inTurn('q', async () => { order.push('second'); throw new Error('no'); });
  const fast = inTurn('q', async () => { order.push('third'); });
  await Promise.allSettled([slow, failing, fast]);
  assert.deepEqual(order, ['first', 'second', 'third']);
});
