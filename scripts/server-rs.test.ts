import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import beforePack, { archive, buildProgram } from './server-rs.ts';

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

/** A stand-in cargo that leaves the program it was asked for where cargo would, and says what it was asked. */
function building(t: import('node:test').TestContext) {
  const root = folderWith(t, [
    'echo "$MACOSX_DEPLOYMENT_TARGET $@" >> "$SAID"',
    'while [ "$1" != "--target" ]; do shift; done',
    'mkdir -p "$CARGO_TARGET_DIR/$2/release"',
    'name=atrium-server; case "$2" in *windows*) name=atrium-server.exe;; esac',
    'echo "built for $2" > "$CARGO_TARGET_DIR/$2/release/$name"',
  ].join('\n'));
  const set = { CARGO: path.join(root, 'cargo'), CARGO_TARGET_DIR: path.join(root, 'target'), SAID: path.join(root, 'said'), CI: '' };
  const before = Object.fromEntries(Object.keys(set).map((name) => [name, process.env[name]]));
  Object.assign(process.env, set);
  t.after(() => {
    for (const [name, value] of Object.entries(before)) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
  });
  return { root, said: () => readFileSync(set.SAID, 'utf8').trim().split('\n') };
}

test('the program of a system is built in release and laid where the app is packaged from', unix, (t) => {
  const { root, said } = building(t);
  const built = buildProgram('darwin-x64', root);
  assert.equal(built, path.join(root, 'out', 'native', 'darwin-x64', 'atrium-server'));
  assert.equal(readFileSync(built, 'utf8'), 'built for x86_64-apple-darwin\n');
  // Rust's own default is older than any Mac the app runs on
  assert.match(said()[0], /^12\.0 build --release --locked --manifest-path \S+Cargo\.toml --target x86_64-apple-darwin$/);
});

test('the Windows program is built through cargo-xwin away from Windows', unix, (t) => {
  const { root, said } = building(t);
  assert.equal(path.basename(buildProgram('win32-x64', root)), 'atrium-server.exe');
  assert.match(said()[0], /^ ?xwin build .*--target x86_64-pc-windows-msvc$/);
});

test('a system nothing is built for is refused, and so is a cargo that fails', unix, (t) => {
  const { root } = building(t);
  assert.throws(() => buildProgram('sunos-x64', root), /sunos-x64/);
  process.env.CARGO = path.join(folderWith(t), 'cargo');
  assert.throws(() => buildProgram('linux-x64', root), /Rust is not installed/);
  process.env.CARGO = path.join(folderWith(t, 'exit 101'), 'cargo');
  assert.throws(() => buildProgram('linux-x64', root), /cargo/);
});

test('packaging builds the program of each system it packages', unix, async (t) => {
  const { root, said } = building(t);
  // 1 and 3 are x64 and arm64 to electron-builder
  await beforePack({ electronPlatformName: 'darwin', arch: 3, packager: { projectDir: root } });
  await beforePack({ electronPlatformName: 'win32', arch: 1, packager: { projectDir: root } });
  assert.deepEqual(said().map((line) => line.split(' ').at(-1)), ['aarch64-apple-darwin', 'x86_64-pc-windows-msvc']);
});

test('the archive of the server alone holds the program, the pages, the adapter and the licences', unix, (t) => {
  const { root } = building(t);
  const put = (file: string, text: string) => { mkdirSync(path.dirname(path.join(root, file)), { recursive: true }); writeFileSync(path.join(root, file), text); };
  put('package.json', '{"version":"9.8.7"}');
  put('LICENSE', 'the licence');
  put('dist/index.html', '<p>page</p>');
  put('dist/mod-kit/GUIDE.md', 'kit');
  put('node_modules/@agentclientprotocol/codex-acp/dist/index.js', 'adapter');
  put('node_modules/@agentclientprotocol/codex-acp/LICENSE', 'the adapter licence');
  const file = archive('linux-arm64', root);
  assert.equal(file, path.join(root, 'release', 'atrium-server-9.8.7-linux-arm64.tar.gz'));
  const listed = spawnSync('/usr/bin/tar', ['-tzf', file], { encoding: 'utf8' }).stdout.split('\n').map((name) => name.replace(/\/$/, '')).filter(Boolean).sort();
  const top = 'atrium-server-9.8.7-linux-arm64';
  assert.deepEqual(listed, ['', 'LICENSE', 'atrium-server', 'codex-acp.LICENSE', 'codex-acp.mjs', 'dist', 'dist/index.html', 'dist/mod-kit', 'dist/mod-kit/GUIDE.md']
    .map((name) => (name ? `${top}/${name}` : top)));
});

test('an archive without the built pages is refused', unix, (t) => {
  const { root } = building(t);
  writeFileSync(path.join(root, 'package.json'), '{"version":"9.8.7"}');
  assert.throws(() => archive('linux-x64', root), /npm run build/);
});
