import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { newestGlibc, newer, platforms } from './server-rs-linux.ts';

const SCRIPT = fileURLToPath(new URL('server-rs-linux.ts', import.meta.url));

test('finds the newest glibc a program asks for, by number and not by letter', () => {
  const symbols = [
    '0000000000000000      DF *UND*  0000000000000000 (GLIBC_2.2.5) free',
    '0000000000000000      DF *UND*  0000000000000000 (GLIBC_2.34)  pthread_create',
    '0000000000000000      DF *UND*  0000000000000000 (GLIBC_2.9)   epoll_create1',
  ].join('\n');
  assert.equal(newestGlibc(symbols), '2.34');
  assert.equal(newestGlibc('no symbol of glibc here'), null);
});

test('says which glibc is newer', () => {
  assert.equal(newer('2.36', '2.35'), true);
  assert.equal(newer('2.9', '2.35'), false);
  assert.equal(newer('2.35', '2.35'), false);
});

test('tries both processors unless one is named', () => {
  assert.deepEqual(platforms([]), [['arm64', 'linux/arm64'], ['x64', 'linux/amd64']]);
  assert.deepEqual(platforms(['x64']), [['x64', 'linux/amd64']]);
  assert.equal(platforms(['mips']), null);
  assert.equal(platforms(['toString']), null);
});

test('says how it is used for a processor it does not know', () => {
  const run = spawnSync(process.execPath, [SCRIPT, 'mips'], { encoding: 'utf8' });
  assert.equal(run.status, 2);
  assert.match(run.stderr, /server-rs-linux\.ts \[arm64\] \[x64\]/);
});

test('says in one line that Docker is missing', { skip: process.platform === 'win32' }, () => {
  const run = spawnSync(process.execPath, [SCRIPT, 'x64'], { encoding: 'utf8', env: { PATH: path.dirname(SCRIPT) } });
  assert.equal(run.status, 1);
  assert.equal(run.stderr, 'Docker is needed to try the server on Linux, and `docker` was not found.\n');
});
