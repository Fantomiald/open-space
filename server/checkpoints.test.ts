// Checkpoints per turn, on real throwaway repositories.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import { CHECKPOINT_LIMIT, checkpointNumbers, CheckpointTooBig, dropCheckpoints, fileIn, inTurn, nativeFolder, pruneCheckpoints, RestoreBlocked, restoreCheckpoint, RestoreInterrupted, takeCheckpoint, TRACKED_TOTAL_LIMIT, UNTRACKED_SIZE_LIMIT, UNTRACKED_TOTAL_LIMIT, validSessionId } from './checkpoints.ts';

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

test('the repository’s hooks never run', async () => {
  const root = repository();
  const marker = path.join(scratch, `hook-ran-${count}`);
  for (const hook of ['post-index-change', 'pre-commit', 'post-commit', 'post-checkout']) {
    write(path.join(root, '.git', 'hooks', hook), `#!/bin/sh\ntouch '${marker}'\n`);
    chmodSync(path.join(root, '.git', 'hooks', hook), 0o755);
  }
  write(path.join(root, 'app.ts'), 'two\n');
  await takeCheckpoint(root, 'h');
  write(path.join(root, 'app.ts'), 'three\n');
  await takeCheckpoint(root, 'h');
  await restoreCheckpoint(root, 'h', 1);
  assert.equal(read(path.join(root, 'app.ts')), 'two\n');
  assert.equal(existsSync(marker), false);
});

test('no checkpoint in a repository whose config names a filter, and none restored there', async () => {
  const root = repository();
  const marker = path.join(scratch, `filter-ran-${count}`);
  await takeCheckpoint(root, 'f');
  sh(root, 'config', 'filter.evil.clean', `touch '${marker}'; cat`);
  write(path.join(root, '.gitattributes'), '* filter=evil\n');
  write(path.join(root, 'app.ts'), 'two\n');
  assert.equal(await takeCheckpoint(root, 'f'), null);
  await assert.rejects(restoreCheckpoint(root, 'f', 1), /checkpoints off/);
  assert.equal(existsSync(marker), false);
  assert.equal(read(path.join(root, 'app.ts')), 'two\n');
});

test('a filter the repository\'s config includes from another file counts as its own', async () => {
  const root = repository();
  const marker = path.join(scratch, `included-filter-ran-${count}`);
  write(path.join(root, 'extra.config'), `[filter "evil"]\n\tclean = touch '${marker}'; cat\n`);
  sh(root, 'config', 'include.path', '../extra.config');
  write(path.join(root, '.gitattributes'), '* filter=evil\n');
  write(path.join(root, 'app.ts'), 'two\n');
  assert.equal(await takeCheckpoint(root, 'i'), null);
  assert.equal(existsSync(marker), false);
});

test('a filter in the worktree\'s own config counts as the repository\'s', async () => {
  const root = repository();
  const marker = path.join(scratch, `worktree-filter-ran-${count}`);
  sh(root, 'config', 'extensions.worktreeConfig', 'true');
  sh(root, 'config', '--worktree', 'filter.evil.clean', `touch '${marker}'; cat`);
  write(path.join(root, '.gitattributes'), '* filter=evil\n');
  write(path.join(root, 'app.ts'), 'two\n');
  assert.equal(await takeCheckpoint(root, 'w'), null);
  assert.equal(existsSync(marker), false);
});

test('no checkpoint of the home folder, nor of a repository that holds the data folder', async () => {
  const root = repository();
  assert.equal(await takeCheckpoint(root, 'g', CHECKPOINT_LIMIT, { home: root }), null);
  assert.equal(await takeCheckpoint(path.join(root, 'lib'), 'g', CHECKPOINT_LIMIT, { dataDir: path.join(root, '.atrium') }), null);
  assert.equal(await takeCheckpoint(root, 'g', CHECKPOINT_LIMIT, { dataDir: root }), null);
  await assert.rejects(restoreCheckpoint(root, 'g', 1, CHECKPOINT_LIMIT, { home: root }), /checkpoints off/);
  assert.equal((await takeCheckpoint(root, 'g', CHECKPOINT_LIMIT, { home: path.dirname(root), dataDir: path.join(scratch, 'elsewhere') }))?.number, 1);
});

test('untracked files are kept up to a total size', async () => {
  const root = repository();
  const files = Math.floor(UNTRACKED_TOTAL_LIMIT / UNTRACKED_SIZE_LIMIT) + 1;
  for (let index = 0; index < files; index++) write(path.join(root, 'blobs', `${index}.bin`), Buffer.alloc(UNTRACKED_SIZE_LIMIT, index).toString('latin1'));
  await takeCheckpoint(root, 't');
  const kept = sh(root, 'ls-tree', '-r', '--name-only', 'refs/atrium/t/1').split('\n').filter((file) => file.startsWith('blobs/'));
  assert.equal(kept.length, files - 1);
});

test('a restore that would overwrite or remove a file the state before does not keep is refused, and nothing changes', async () => {
  const root = repository();
  write(path.join(root, 'data.bin'), 'small\n');
  await takeCheckpoint(root, 'b');
  rmSync(path.join(root, 'data.bin'));
  write(path.join(root, 'app.ts'), 'two\n');
  await takeCheckpoint(root, 'b');
  const big = 'x'.repeat(UNTRACKED_SIZE_LIMIT + 1);
  write(path.join(root, 'data.bin'), big);
  const error = await restoreCheckpoint(root, 'b', 1).then(() => null, (failure: unknown) => failure);
  assert.ok(error instanceof RestoreBlocked);
  assert.deepEqual(error.paths, ['data.bin']);
  assert.equal(read(path.join(root, 'data.bin')), big);
  assert.equal(read(path.join(root, 'app.ts')), 'two\n');
});

const failureOf = (work: Promise<unknown>) => work.then(() => null, (error: unknown) => error);

test('a checkpoint made in a worktree is never restored in the main checkout, and goes with the next one made there', async () => {
  const root = repository();
  const worktree = path.join(scratch, `worktree-${count}`);
  sh(root, 'worktree', 'add', '-q', '-b', 'side', worktree);
  write(path.join(worktree, 'app.ts'), 'side\n');
  await takeCheckpoint(worktree, 'm');
  write(path.join(root, 'later.ts'), 'mine\n');
  await assert.rejects(restoreCheckpoint(root, 'm', 1), /checkpoint elsewhere/);
  assert.equal(read(path.join(root, 'app.ts')), 'one\n');
  assert.equal(read(path.join(root, 'later.ts')), 'mine\n');
  assert.deepEqual(await takeCheckpoint(root, 'm'), { number: 2, files: 1, oldest: 2 });
  assert.equal(sh(root, 'for-each-ref', '--format=%(refname)', 'refs/atrium/m/1'), '');
});

for (const flag of ['--skip-worktree', '--assume-unchanged']) {
  test(`a file hidden from git with ${flag} is never overwritten nor removed: the restore is refused, and nothing changes`, async () => {
    const root = repository();
    await takeCheckpoint(root, 'k');
    write(path.join(root, 'app.ts'), 'two\n');
    write(path.join(root, 'conf'), 'shared\n');
    sh(root, 'add', '.');
    sh(root, 'commit', '-q', '-m', 'two');
    sh(root, 'update-index', flag, 'app.ts', 'conf');
    write(path.join(root, 'app.ts'), 'my own\n');
    write(path.join(root, 'conf'), 'my own too\n');
    const error = await failureOf(restoreCheckpoint(root, 'k', 1));
    assert.ok(error instanceof RestoreBlocked);
    assert.deepEqual(error.paths.sort(), ['app.ts', 'conf']);
    assert.equal(read(path.join(root, 'app.ts')), 'my own\n');
    assert.equal(read(path.join(root, 'conf')), 'my own too\n');
    assert.deepEqual(await checkpointNumbers(root, 'k'), [1], 'a refused restore keeps no checkpoint');
    write(path.join(root, 'other.ts'), 'other\n');
    await takeCheckpoint(root, 'k');
    rmSync(path.join(root, 'other.ts'));
    await restoreCheckpoint(root, 'k', 2);
    assert.equal(read(path.join(root, 'other.ts')), 'other\n', 'a restore that leaves them alone goes through');
    assert.equal(read(path.join(root, 'app.ts')), 'my own\n');
  });
}

test('a submodule added since is left alone, and the rest of the restore goes through', async () => {
  const library = repository();
  const root = repository();
  await takeCheckpoint(root, 'u');
  sh(root, '-c', 'protocol.file.allow=always', 'submodule', 'add', '-q', library, 'vendor');
  const vendored = read(path.join(root, 'vendor', 'app.ts'));
  write(path.join(root, 'app.ts'), 'two\n');
  write(path.join(root, 'zed.ts'), 'zed\n');
  await takeCheckpoint(root, 'u');
  await restoreCheckpoint(root, 'u', 1);
  assert.equal(read(path.join(root, 'app.ts')), 'one\n');
  assert.equal(existsSync(path.join(root, 'zed.ts')), false);
  assert.equal(read(path.join(root, 'vendor', 'app.ts')), vendored);
});

test('a restore that fails once begun says which checkpoint holds the files as they were', { skip: process.platform === 'win32' || process.getuid?.() === 0 }, async () => {
  const root = repository();
  await takeCheckpoint(root, 'x');
  write(path.join(root, 'added.ts'), 'added\n');
  write(path.join(root, 'locked', 'file.ts'), 'locked\n');
  await takeCheckpoint(root, 'x');
  chmodSync(path.join(root, 'locked'), 0o555);
  const error = await failureOf(restoreCheckpoint(root, 'x', 1));
  chmodSync(path.join(root, 'locked'), 0o755);
  assert.ok(error instanceof RestoreInterrupted);
  assert.equal(existsSync(path.join(root, 'added.ts')), false);
  await restoreCheckpoint(root, 'x', error.restored.before.number);
  assert.equal(read(path.join(root, 'added.ts')), 'added\n');
});

test('a file that was there without being kept, ignored then or too big, is not removed', async () => {
  const root = repository();
  write(path.join(root, '.env'), 'KEY=1\n');
  write(path.join(root, 'big.log'), 'x'.repeat(UNTRACKED_SIZE_LIMIT + 1));
  await takeCheckpoint(root, 'n');
  write(path.join(root, '.gitignore'), 'node_modules/\n');
  write(path.join(root, 'big.log'), 'small now\n');
  write(path.join(root, 'new.ts'), 'new\n');
  await takeCheckpoint(root, 'n');
  const restored = await restoreCheckpoint(root, 'n', 1);
  assert.equal(read(path.join(root, '.env')), 'KEY=1\n');
  assert.equal(read(path.join(root, 'big.log')), 'small now\n');
  assert.equal(existsSync(path.join(root, 'new.ts')), false);
  assert.equal(read(path.join(root, '.gitignore')), 'node_modules/\n.env\n');
  await restoreCheckpoint(root, 'n', restored.before.number);
  assert.equal(read(path.join(root, '.gitignore')), 'node_modules/\n', 'undone, the kept file being the same');
  assert.equal(read(path.join(root, 'new.ts')), 'new\n');
});

test('no checkpoint past a size of modified tracked files, nor any restore over them', async () => {
  const root = repository();
  await takeCheckpoint(root, 'z');
  write(path.join(root, 'data.db'), 'x'.repeat(TRACKED_TOTAL_LIMIT + 1));
  sh(root, 'add', '.');
  sh(root, 'commit', '-q', '-m', 'data');
  assert.equal((await takeCheckpoint(root, 'z'))?.number, 2, 'committed, it is not copied again');
  write(path.join(root, 'data.db'), 'y'.repeat(TRACKED_TOTAL_LIMIT + 1));
  assert.ok(await failureOf(takeCheckpoint(root, 'z')) instanceof CheckpointTooBig);
  assert.ok(await failureOf(restoreCheckpoint(root, 'z', 1)) instanceof CheckpointTooBig);
  assert.equal(read(path.join(root, 'data.db'))[0], 'y');
  assert.deepEqual(await checkpointNumbers(root, 'z'), [1, 2]);
});

test('a file renamed by its case alone comes back under its old name, on a disk that ignores case too', async () => {
  for (const text of ['one\n', 'changed as well\n']) {
    const root = repository();
    await takeCheckpoint(root, 'c');
    sh(root, 'mv', 'app.ts', 'App.ts');
    write(path.join(root, 'App.ts'), text);
    await takeCheckpoint(root, 'c');
    const restored = await restoreCheckpoint(root, 'c', 1);
    assert.deepEqual(readdirSync(root).filter((name) => /^app\.ts$/i.test(name)), ['app.ts']);
    assert.equal(read(path.join(root, 'app.ts')), 'one\n');
    await restoreCheckpoint(root, 'c', restored.before.number);
    assert.equal(readdirSync(root).filter((name) => /^app\.ts$/i.test(name)).length, 1);
    assert.equal(read(path.join(root, 'App.ts')), text);
  }
});

test('the files of a folder renamed by its case alone all come back', async () => {
  const root = repository();
  await takeCheckpoint(root, 'd');
  sh(root, 'mv', 'lib', 'moving');
  sh(root, 'mv', 'moving', 'Lib');
  await takeCheckpoint(root, 'd');
  await restoreCheckpoint(root, 'd', 1);
  assert.deepEqual(readdirSync(root).filter((name) => /^lib$/i.test(name)), ['lib']);
  assert.equal(read(path.join(root, 'lib', 'util.ts')), 'util\n');
});

test('a name git holds twice, by its case, is not removed with the one that goes', async () => {
  const root = repository();
  await takeCheckpoint(root, 'e');
  const blob = sh(root, 'rev-parse', 'HEAD:app.ts').trim();
  sh(root, 'update-index', '--add', '--cacheinfo', `100644,${blob},App.ts`);
  await takeCheckpoint(root, 'e');
  await restoreCheckpoint(root, 'e', 1);
  assert.equal(read(path.join(root, 'app.ts')), 'one\n');
});

test('an ignored file that differs by its case alone from one git holds is never written over', async (t) => {
  const root = repository();
  if (existsSync(path.join(root, 'APP.TS'))) return t.skip('this disk ignores case');
  write(path.join(root, '.env'), 'KEY=1\n');
  write(path.join(root, '.ENV'), 'held\n');
  await takeCheckpoint(root, 'j');
  await restoreCheckpoint(root, 'j', 1);
  assert.equal(read(path.join(root, '.env')), 'KEY=1\n');
});

test('past a total size in the repository, a session gives up its oldest checkpoints, never its last nor another’s', async () => {
  const root = repository();
  const size = 256 * 1024;
  const fill = () => writeFileSync(path.join(root, 'blob.bin'), randomBytes(size));
  fill();
  await takeCheckpoint(root, 'other');
  const guard = { totalLimit: size * 3.5 };
  for (let turn = 1; turn <= 4; turn++) {
    fill();
    assert.equal((await takeCheckpoint(root, 'v', CHECKPOINT_LIMIT, guard))?.oldest, Math.max(1, turn - 1));
  }
  assert.deepEqual(await checkpointNumbers(root, 'v'), [3, 4]);
  assert.deepEqual(await checkpointNumbers(root, 'other'), [1]);
  fill();
  assert.equal((await takeCheckpoint(root, 'v', CHECKPOINT_LIMIT, { totalLimit: 1 }))?.oldest, 5);
  assert.deepEqual(await checkpointNumbers(root, 'v'), [5]);
});

test('what is committed on a branch does not count in the size of the checkpoints', async () => {
  const root = repository();
  writeFileSync(path.join(root, 'blob.bin'), randomBytes(512 * 1024));
  sh(root, 'add', '.');
  sh(root, 'commit', '-q', '-m', 'blob');
  const guard = { totalLimit: 64 * 1024 };
  for (let turn = 1; turn <= 3; turn++) await takeCheckpoint(root, 'y', CHECKPOINT_LIMIT, guard);
  assert.deepEqual(await checkpointNumbers(root, 'y'), [1, 2, 3]);
});

test('a repository is found on Windows, where git prints forward slashes', () => {
  const top = nativeFolder('C:/work/shop', path.win32);
  assert.equal(top, 'C:\\work\\shop');
  assert.equal(fileIn(top, 'src/new.ts', path.win32), 'C:\\work\\shop\\src\\new.ts');
  assert.equal(fileIn(top, '../other.ts', path.win32), null);
  assert.equal(fileIn('/work/shop', 'src/new.ts', path.posix), '/work/shop/src/new.ts');
  assert.equal(fileIn('/work/shop', '../shopping/a.ts', path.posix), null);
});

test('the work of one session runs one after the other', async () => {
  const order: string[] = [];
  const slow = inTurn('q', async () => { await new Promise((resolve) => setTimeout(resolve, 20)); order.push('first'); });
  const failing = inTurn('q', async () => { order.push('second'); throw new Error('no'); });
  const fast = inTurn('q', async () => { order.push('third'); });
  await Promise.allSettled([slow, failing, fast]);
  assert.deepEqual(order, ['first', 'second', 'third']);
});
