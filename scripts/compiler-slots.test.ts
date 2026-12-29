import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import { fileURLToPath } from 'node:url';

const WRAPPER = fileURLToPath(new URL('rustc-slot.sh', import.meta.url));
const onMac = { skip: process.platform !== 'darwin' };

function setup(t: TestContext, compilers: string) {
  const top = mkdtempSync(path.join(os.tmpdir(), 'compiler-slots-'));
  t.after(() => rmSync(top, { recursive: true, force: true }));
  const said = path.join(top, 'said');
  const compiler = path.join(top, 'rustc');
  writeFileSync(said, '');
  writeFileSync(compiler, `#!/bin/sh\necho start >> '${said}'\nsleep "\${LASTS:-0.4}"\necho end >> '${said}'\nexit "\${CODE:-0}"\n`, { mode: 0o755 });
  const env = { ...process.env, SNOWKITE_COMPILERS: compilers, SNOWKITE_COMPILER_SLOTS: path.join(top, 'slots') };
  return { compiler, env, lines: () => readFileSync(said, 'utf8').trim().split('\n') };
}

function mostAtOnce(lines: string[]) {
  let running = 0;
  return Math.max(...lines.map((line) => { running += line === 'start' ? 1 : -1; return running; }));
}

test('compilers started by several builds share the slots, and all of them end', onMac, async (t) => {
  const { compiler, env, lines } = setup(t, '2');
  const codes = await Promise.all(Array.from({ length: 6 }, async () => (await once(spawn(WRAPPER, [compiler, '--crate-name', 'x'], { env }), 'exit'))[0]));
  assert.deepEqual(codes, [0, 0, 0, 0, 0, 0]);
  assert.equal(lines().length, 12);
  assert.equal(mostAtOnce(lines()), 2);
});

test('a killed compiler gives its slot back', onMac, async (t) => {
  const { compiler, env, lines } = setup(t, '1');
  const killed = spawn(WRAPPER, [compiler, '--crate-name', 'x'], { env: { ...env, LASTS: '30' }, detached: true });
  while (lines()[0] !== 'start') await new Promise((resolve) => setTimeout(resolve, 20));
  process.kill(-killed.pid!, 'SIGKILL');
  await once(killed, 'exit');
  assert.equal(spawnSync(WRAPPER, [compiler, '--crate-name', 'y'], { env, timeout: 5000 }).status, 0);
});

test('the exit code is the compiler\'s, and a question to it waits for no slot', onMac, async (t) => {
  const { compiler, env, lines } = setup(t, '1');
  assert.equal(spawnSync(WRAPPER, [compiler, '--crate-name', 'x'], { env: { ...env, CODE: '101' } }).status, 101);
  const busy = spawn(WRAPPER, [compiler, '--crate-name', 'x'], { env: { ...env, LASTS: '2' } });
  while (lines().length < 3) await new Promise((resolve) => setTimeout(resolve, 20));
  assert.equal(spawnSync(WRAPPER, ['/bin/echo', '-vV'], { env, encoding: 'utf8', timeout: 1000 }).stdout, '-vV\n');
  assert.equal(busy.exitCode, null);
  await once(busy, 'exit');
});
