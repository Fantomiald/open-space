import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { interruptible, newestGlibc, newer, platforms } from './server-linux.ts';

const SCRIPT = fileURLToPath(new URL('server-linux.ts', import.meta.url));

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
  assert.match(run.stderr, /server-linux\.ts \[arm64\] \[x64\]/);
});

test('says in one line that Docker is missing', { skip: process.platform === 'win32' }, () => {
  const run = spawnSync(process.execPath, [SCRIPT, 'x64'], { encoding: 'utf8', env: { PATH: path.dirname(SCRIPT) } });
  assert.equal(run.status, 1);
  assert.equal(run.stderr, 'Docker is needed to try the server on Linux, and `docker` was not found.\n');
});

test('cargo is given the speech libraries, and both programs are read and started', { skip: process.platform === 'win32' }, (t) => {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'snowkite-server-linux-test-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const docker = path.join(folder, 'docker');
  writeFileSync(docker, '#!/bin/sh\ncat >/dev/null\necho "$*" >> "$SAID"\ncase "$*" in *objdump*) echo "(GLIBC_2.34)";; esac\n');
  chmodSync(docker, 0o755);
  const said = path.join(folder, 'said');
  const run = spawnSync(process.execPath, [SCRIPT, 'x64'], { encoding: 'utf8', env: { ...process.env, DOCKER: docker, SAID: said } });
  assert.equal(run.status, 0, run.stderr);
  const asked = readFileSync(said, 'utf8');
  // fetched before the first cargo command, and exported to them all
  assert.match(asked, /SHERPA_ONNX_LIB_DIR=\$\(node scripts\/speech-engines\.mjs [^\n]*\nexport SHERPA_ONNX_LIB_DIR\n[\s\S]*cargo clippy/);
  for (const program of ['snowkite-server', 'snowkite-dictation']) assert.match(asked, new RegExp(`objdump -T /target/release/${program}\\n`));
  for (const system of ['debian:12', 'ubuntu:22.04']) assert.match(asked, new RegExp(`${system} .*/target/release/snowkite-dictation`));
});

// Docker passes Ctrl+C on to the first process of the container alone: a shell that waits for a step would go on
test('a signal ends the run at once, whatever step it is in', { skip: process.platform === 'win32', timeout: 10_000 }, async () => {
  const [command, ...args] = interruptible('echo started; sleep 5; echo next');
  const run = spawn(command!, args, { stdio: ['ignore', 'pipe', 'inherit'] });
  let said = '';
  run.stdout.on('data', (chunk) => { said += String(chunk); });
  await once(run.stdout, 'data');
  const asked = Date.now();
  run.kill('SIGINT');
  const [code] = await once(run, 'exit');
  assert.equal(code, 130);
  assert.ok(Date.now() - asked < 3000);
  assert.equal(said, 'started\n');
});
