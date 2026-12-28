import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const SCRIPT = fileURLToPath(new URL('native.ts', import.meta.url));
// the stand-in cargo is a shell script
const unix = { skip: process.platform === 'win32' };

/** Runs one step with only `folder` to find programs in, and only the variables given. */
function run(step: string, folder: string, env: Record<string, string> = {}) {
  return spawnSync(process.execPath, [SCRIPT, step], { encoding: 'utf8', env: { PATH: folder, SystemRoot: process.env.SystemRoot ?? '', CARGO_TARGET_DIR: os.tmpdir(), ...env } });
}

function folderWith(t: import('node:test').TestContext, cargo?: string): string {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'native-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  if (cargo !== undefined) {
    const file = path.join(folder, 'cargo');
    writeFileSync(file, `#!/bin/sh\n${cargo}\n`);
    chmodSync(file, 0o755);
  }
  return folder;
}

test('without Rust, one line says so and the rest of the checks go on', (t) => {
  for (const step of ['check', 'lint', 'test']) {
    const result = run(step, folderWith(t));
    assert.equal(result.status, 0);
    assert.equal((result.stdout + result.stderr).trim().split('\n').length, 1);
    assert.match(result.stderr, /Rust is not installed/);
  }
});

test('without Rust, a continuous integration run fails instead of passing unchecked', (t) => {
  assert.equal(run('test', folderWith(t), { CI: 'true' }).status, 1);
});

test('SNOWKITE_NATIVE=skip runs nothing and says nothing', unix, (t) => {
  const folder = folderWith(t, 'echo ran >> "$SAID"; exit 1');
  const said = path.join(folder, 'said');
  for (const step of ['check', 'lint', 'test']) {
    const result = run(step, folder, { SNOWKITE_NATIVE: 'skip', SAID: said, CI: 'true' });
    assert.equal(result.status, 0);
    assert.equal(result.stdout + result.stderr, '');
  }
  assert.equal(existsSync(said), false);
});

test('each step runs cargo on native/, with warnings refused by clippy', unix, (t) => {
  const folder = folderWith(t, 'echo "$@" >> "$SAID"');
  const said = path.join(folder, 'said');
  for (const step of ['check', 'lint', 'test']) assert.equal(run(step, folder, { SAID: said }).status, 0);
  const lines = readFileSync(said, 'utf8').trim().split('\n');
  assert.equal(lines.length, 4);
  assert.match(lines[0], /^clippy .*--all-targets.* -- -D warnings$/);
  assert.match(lines[1], /^fmt .*--all --check$/);
  assert.match(lines[2], /^clippy .* -- -D warnings$/);
  assert.match(lines[3], /^test .*--workspace/);
  // cargo looks for its settings from the folder it is started in, not from the manifest
  const settings = /--config (\S*native[\\/]\.cargo[\\/]config\.toml)/.exec(lines[3])?.[1];
  assert.match(readFileSync(settings ?? '', 'utf8'), /^RUST_MIN_STACK = "8388608"$/m);
  for (const line of lines) assert.match(line, /--manifest-path \S*native[\\/]Cargo\.toml/);
});

test('a cargo that fails or is killed fails the step, clippy red too under lint', unix, (t) => {
  assert.equal(run('test', folderWith(t, 'exit 101')).status, 101);
  assert.equal(run('test', folderWith(t, 'kill -9 $$')).status, 1);
  assert.equal(run('lint', folderWith(t, 'if [ "$1" = clippy ]; then exit 101; fi')).status, 101);
});

test('a Rust too old for the window is said in words, where cargo only says it finds no `rune`', unix, (t) => {
  const cargo = (version: string) => folderWith(t, `[ "$1" = --version ] && { echo "cargo ${version} (abc 2026-09-01)"; exit 0; }; exit 101`);
  const old = run('test', cargo('1.98.1'));
  assert.equal(old.status, 101);
  assert.match(old.stderr, /needs Rust 1\.99 or newer, this one is 1\.98\.1/);
  for (const version of ['1.99.0', '1.100.1', '2.0.0']) assert.doesNotMatch(run('test', cargo(version)).stderr, /needs Rust/, version);
});

test('an unknown step is refused', (t) => {
  assert.equal(run('publish', folderWith(t)).status, 2);
});

// where macOS and Linux keep it: not whatever the PATH finds first
const GIT = '/usr/bin/git';

// what the build reads. Not everything ignored: the Finder's .DS_Store, an editor's swap file or a log is nobody's module
const SOURCES = ['rs', 'toml', 'ts', 'sh', 'svg', 'png', 'jpg', 'wgsl'].map((kind) => `*.${kind}`);

/** Runs git in `cwd`, whatever repository a hook that runs these tests points to. */
function git(cwd: string, ...args: string[]): string {
  const result = spawnSync(GIT, args, { cwd, encoding: 'utf8', env: { PATH: process.env.PATH, HOME: process.env.HOME } });
  assert.equal(result.status, 0, result.stderr);
  return result.stdout;
}

function ignoredSources(folder: string): string {
  return git(folder, 'ls-files', '--others', '--ignored', '--exclude-standard', '--', ...SOURCES, ':!target');
}

test('git leaves no source of native/ out: an ignored module builds here and nowhere else', unix, () => {
  assert.equal(ignoredSources(fileURLToPath(new URL('../native', import.meta.url))), '');
});

test('an ignored module is named, the files a system or an editor leaves are not', unix, (t) => {
  const folder = folderWith(t);
  git(folder, 'init', '--quiet');
  copyFileSync(new URL('../.gitignore', import.meta.url), path.join(folder, '.gitignore'));
  for (const inside of ['app/logs', 'target/debug']) mkdirSync(path.join(folder, inside), { recursive: true });
  for (const file of ['.DS_Store', 'app/.DS_Store', 'app/.lib.rs.swp', 'app/lib.rs~', 'run.log', 'target/debug/built.rs', 'app/logs/mod.rs']) {
    writeFileSync(path.join(folder, file), '');
  }
  assert.equal(ignoredSources(folder), 'app/logs/mod.rs\n');
});
