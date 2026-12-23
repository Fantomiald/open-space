import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const SCRIPT = fileURLToPath(new URL('server-rs.ts', import.meta.url));
// the stand-in cargo is a shell script
const unix = { skip: process.platform === 'win32' };

/** Runs one step with only `folder` to find programs in, and only the variables given. */
function run(step: string, folder: string, env: Record<string, string> = {}) {
  return spawnSync(process.execPath, [SCRIPT, step], { encoding: 'utf8', env: { PATH: folder, SystemRoot: process.env.SystemRoot ?? '', ...env } });
}

function folderWith(t: import('node:test').TestContext, cargo?: string): string {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'server-rs-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  if (cargo !== undefined) {
    const file = path.join(folder, 'cargo');
    writeFileSync(file, `#!/bin/sh\n${cargo}\n`);
    chmodSync(file, 0o755);
  }
  return folder;
}

test('without Rust, one line says so and the rest of the checks go on', (t) => {
  const result = run('clippy', folderWith(t));
  assert.equal(result.status, 0);
  assert.equal((result.stdout + result.stderr).trim().split('\n').length, 1);
  assert.match(result.stderr, /Rust is not installed/);
});

test('without Rust, a continuous integration run fails instead of passing unchecked', (t) => {
  assert.equal(run('test', folderWith(t), { CI: 'true' }).status, 1);
});

test('each step runs cargo on the server, with warnings refused by clippy', unix, (t) => {
  const folder = folderWith(t, 'echo "$@" >> "$SAID"');
  const said = path.join(folder, 'said');
  for (const step of ['clippy', 'fmt', 'test']) assert.equal(run(step, folder, { SAID: said }).status, 0);
  const lines = readFileSync(said, 'utf8').trim().split('\n');
  assert.equal(lines.length, 3);
  assert.match(lines[0], /^clippy .*--all-targets.* -- -D warnings$/);
  assert.match(lines[1], /^fmt .*--all --check$/);
  assert.match(lines[2], /^test .*--workspace/);
  for (const line of lines) assert.match(line, /--manifest-path \S*server-rs[\\/]Cargo\.toml/);
});

test('a cargo that fails or is killed fails the step', unix, (t) => {
  assert.equal(run('test', folderWith(t, 'exit 101')).status, 101);
  assert.equal(run('test', folderWith(t, 'kill -9 $$')).status, 1);
});

test('an unknown step is refused', (t) => {
  assert.equal(run('publish', folderWith(t)).status, 2);
});
