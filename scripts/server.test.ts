import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { archive, buildProgram, develop, runsContract } from './server.ts';

const SCRIPT = fileURLToPath(new URL('server.ts', import.meta.url));
// the stand-in cargo is a shell script
const unix = { skip: process.platform === 'win32' };

const LIBRARIES: Record<string, string> = {
  'darwin-arm64': 'osx-arm64-shared-lib', 'darwin-x64': 'osx-x64-shared-lib',
  'linux-arm64': 'linux-aarch64-shared-cpu-lib', 'linux-x64': 'linux-x64-shared-lib',
  'win32-arm64': 'win-arm64-shared-MT-Release-lib', 'win32-x64': 'win-x64-shared-MT-Release-lib',
};
/** Where the speech libraries of a system are kept under cargo's folder. */
const speech = (target: string, system: string) => path.join(target, 'speech', `sherpa-onnx-v2.0.4-${LIBRARIES[system]}`, 'lib');
/** A cargo folder where they all are, so that no test fetches anything. */
function fetched(target: string): string {
  for (const system of Object.keys(LIBRARIES)) mkdirSync(speech(target, system), { recursive: true });
  return target;
}
const HERE = `${process.platform}-${process.arch}`;
const TARGET = fetched(mkdtempSync(path.join(os.tmpdir(), 'atrium-server-test-target-')));
process.on('exit', () => rmSync(TARGET, { recursive: true, force: true }));
/** first in a stand-in cargo: asked only whether it is there */
const IS_THERE = '[ "$1" = --version ] && exit 0';

/** Runs one step with only `folder` to find programs in, and only the variables given. */
function run(step: string, folder: string, env: Record<string, string> = {}) {
  return spawnSync(process.execPath, [SCRIPT, step], { encoding: 'utf8', env: { PATH: folder, SystemRoot: process.env.SystemRoot ?? '', CARGO_TARGET_DIR: TARGET, ...env } });
}

function folderWith(t: import('node:test').TestContext, cargo?: string): string {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'atrium-server-test-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  if (cargo !== undefined) {
    const file = path.join(folder, 'cargo');
    writeFileSync(file, `#!/bin/sh\n${IS_THERE}\n${cargo}\n`);
    chmodSync(file, 0o755);
  }
  return folder;
}

test('without Rust, one line says so and the rest of the checks go on', (t) => {
  const empty = folderWith(t);
  const result = run('clippy', folderWith(t), { CARGO_TARGET_DIR: empty });
  assert.ok(!existsSync(path.join(empty, 'speech')), 'nothing is fetched for a cargo that is not there');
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
  for (const line of lines) assert.match(line, /--manifest-path \S*server[\\/]Cargo\.toml/);
});

test('clippy and the tests are given the speech libraries of this computer', unix, (t) => {
  const folder = folderWith(t, 'echo "$SHERPA_ONNX_LIB_DIR" >> "$SAID"');
  const said = path.join(folder, 'said');
  for (const step of ['clippy', 'test']) assert.equal(run(step, folder, { SAID: said }).status, 0);
  assert.deepEqual(readFileSync(said, 'utf8').trim().split('\n'), [speech(TARGET, HERE), speech(TARGET, HERE)]);
});

test('speech libraries that cannot be fetched fail the step before cargo builds anything', unix, (t) => {
  const folder = folderWith(t, 'echo ran >> "$SAID"');
  const said = path.join(folder, 'said');
  const offline = `--import data:text/javascript,${encodeURIComponent('globalThis.fetch=async()=>{throw new Error("offline")}')}`;
  const result = run('test', folder, { SAID: said, CARGO_TARGET_DIR: folderWith(t), NODE_OPTIONS: offline });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /offline[\s\S]*speech libraries of \S+ could not be fetched/);
  assert.ok(!existsSync(said));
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
    'echo "$SHERPA_ONNX_LIB_DIR" >> "$SAID.speech"',
    'while [ "$1" != "--target" ]; do shift; done',
    'mkdir -p "$CARGO_TARGET_DIR/$2/release"',
    'end=; case "$2" in *windows*) end=.exe;; esac',
    'for name in atrium-server atrium-dictation; do echo "built for $2" > "$CARGO_TARGET_DIR/$2/release/$name$end"; done',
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
  fetched(set.CARGO_TARGET_DIR);
  const lines = (file: string) => readFileSync(file, 'utf8').trim().split('\n');
  return { root, said: () => lines(set.SAID), libraries: () => lines(`${set.SAID}.speech`), target: set.CARGO_TARGET_DIR };
}

test('the program of a system is built in release and laid where the app is packaged from', unix, (t) => {
  const { root, said } = building(t);
  const built = buildProgram('darwin-x64', root);
  assert.equal(built, path.join(root, 'out', 'native', 'darwin-x64', 'atrium-server'));
  assert.equal(readFileSync(built, 'utf8'), 'built for x86_64-apple-darwin\n');
  // Rust's own default is older than any Mac the app runs on
  assert.match(said()[0], /^12\.0 build --release --locked --manifest-path \S+Cargo\.toml --workspace --target x86_64-apple-darwin$/);
});

test('the program that hears is built with it, with the libraries of that system, and laid beside it', unix, (t) => {
  const { root, libraries, target } = building(t);
  buildProgram('linux-arm64', root);
  assert.equal(readFileSync(path.join(root, 'out', 'native', 'linux-arm64', 'atrium-dictation'), 'utf8'), 'built for aarch64-unknown-linux-gnu\n');
  buildProgram('win32-x64', root);
  assert.ok(existsSync(path.join(root, 'out', 'native', 'win32-x64', 'atrium-dictation.exe')));
  assert.deepEqual(libraries(), [speech(target, 'linux-arm64'), speech(target, 'win32-x64')]);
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

// a PC without the Visual C++ runtime would not start it, and the installer does not carry that runtime
test('a Windows program that asks for the Visual C++ runtime is refused', unix, (t) => {
  const { root } = building(t);
  const cargo = process.env.CARGO!;
  writeFileSync(cargo, readFileSync(cargo, 'utf8').replace('built for $2', 'imports VCRUNTIME140.dll'));
  assert.throws(() => buildProgram('win32-arm64', root), /atrium-server\.exe.*VCRUNTIME140/);
  writeFileSync(cargo, readFileSync(cargo, 'utf8').replace('echo "imports VCRUNTIME140.dll"', 'case $name in *dictation) echo VCRUNTIME140.dll;; *) echo ok;; esac'));
  assert.throws(() => buildProgram('win32-arm64', root), /atrium-dictation\.exe.*VCRUNTIME140/);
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
  for (const file of ['native/package/dictation-host.mjs', 'native/package/licenses/sherpa-onnx.LICENSE', 'node_modules/sherpa-onnx-node/package.json', 'node_modules/sherpa-onnx-linux-arm64/package.json']) put(file, 'x');
  const file = archive('linux-arm64', root);
  assert.equal(file, path.join(root, 'release', 'atrium-server-9.8.7-linux-arm64.tar.gz'));
  const listed = spawnSync('/usr/bin/tar', ['-tzf', file], { encoding: 'utf8' }).stdout.split('\n').map((name) => name.replace(/\/$/, '')).filter(Boolean).sort();
  const top = 'atrium-server-9.8.7-linux-arm64';
  assert.deepEqual(listed, ['', 'LICENSE', 'atrium-server', 'codex-acp.LICENSE', 'codex-acp.mjs', 'dictation-host.mjs', 'dist', 'dist/index.html', 'dist/mod-kit', 'dist/mod-kit/GUIDE.md',
    'node_modules', 'node_modules/sherpa-onnx-linux-arm64', 'node_modules/sherpa-onnx-linux-arm64/package.json', 'node_modules/sherpa-onnx-node', 'node_modules/sherpa-onnx-node/package.json', 'sherpa-onnx.LICENSE']
    .map((name) => (name ? `${top}/${name}` : top)));
});

test('the archive for Windows takes the speech engine under the name of its package', unix, (t) => {
  const { root } = building(t);
  const put = (file: string, text: string) => { mkdirSync(path.dirname(path.join(root, file)), { recursive: true }); writeFileSync(path.join(root, file), text); };
  put('package.json', '{"version":"9.8.7"}');
  for (const file of ['LICENSE', 'dist/index.html', 'node_modules/@agentclientprotocol/codex-acp/dist/index.js', 'node_modules/@agentclientprotocol/codex-acp/LICENSE',
    'native/package/dictation-host.mjs', 'native/package/licenses/sherpa-onnx.LICENSE', 'node_modules/sherpa-onnx-node/package.json', 'node_modules/sherpa-onnx-win-x64/package.json']) put(file, 'x');
  const listed = spawnSync('/usr/bin/tar', ['-tzf', archive('win32-x64', root)], { encoding: 'utf8' }).stdout;
  assert.match(listed, /node_modules\/sherpa-onnx-win-x64\/package\.json/);
});

test('the archive for a Mac with Apple Silicon also holds the simulators’ process and what it needs', unix, (t) => {
  const { root } = building(t);
  const put = (file: string, text: string) => { mkdirSync(path.dirname(path.join(root, file)), { recursive: true }); writeFileSync(path.join(root, file), text); };
  put('package.json', '{"version":"9.8.7"}');
  for (const file of ['LICENSE', 'dist/index.html', 'node_modules/@agentclientprotocol/codex-acp/dist/index.js', 'node_modules/@agentclientprotocol/codex-acp/LICENSE',
    'native/package/simulator-host.mjs', 'native/package/licenses/serve-sim.LICENSE', 'node_modules/serve-sim/package.json', 'node_modules/serve-sim/dist/middleware.js', 'node_modules/serve-sim/dist/serve-sim.js',
    'node_modules/serve-sim/dist/native/serve-sim-native.node', 'node_modules/serve-sim/dist/simduo/serve-sim-duo-hid', 'node_modules/ws/package.json', 'node_modules/ws/index.js', 'node_modules/ws/wrapper.mjs', 'node_modules/ws/lib/websocket.js',
    'native/package/dictation-host.mjs', 'native/package/licenses/sherpa-onnx.LICENSE', 'node_modules/sherpa-onnx-node/package.json', 'node_modules/sherpa-onnx-darwin-arm64/package.json']) put(file, 'x');
  const listed = spawnSync('/usr/bin/tar', ['-tzf', archive('darwin-arm64', root)], { encoding: 'utf8' }).stdout.split('\n').map((name) => name.replace(/^[^/]+\//, '').replace(/\/$/, ''));
  for (const file of ['simulator-host.mjs', 'serve-sim.LICENSE', 'node_modules/serve-sim/package.json', 'node_modules/serve-sim/dist/middleware.js', 'node_modules/serve-sim/dist/native/serve-sim-native.node',
    'node_modules/serve-sim/dist/simduo/serve-sim-duo-hid', 'node_modules/ws/package.json', 'node_modules/ws/index.js', 'node_modules/ws/wrapper.mjs', 'node_modules/ws/lib/websocket.js']) assert.ok(listed.includes(file), file);
  assert.ok(!listed.includes('node_modules/serve-sim/dist/serve-sim.js'), 'its command line is not shipped');
});

test('an archive without the built pages is refused', unix, (t) => {
  const { root } = building(t);
  writeFileSync(path.join(root, 'package.json'), '{"version":"9.8.7"}');
  assert.throws(() => archive('linux-x64', root), /npm run build/);
});

/**
 * A stand-in cargo whose build leaves a stand-in server where cargo would: a script that says it started, then runs
 * `then`. `FAIL` naming a file that exists makes the build fail.
 */
function serving(t: import('node:test').TestContext, then: string) {
  const { root, said } = building(t);
  writeFileSync(path.join(root, 'cargo'), [
    '#!/bin/sh',
    IS_THERE,
    'PATH=/usr/bin:/bin',
    'echo "cargo $@" >> "$SAID"',
    '[ -e "$FAIL" ] && exit 101',
    'profile=debug; case "$*" in *--release*) profile=release;; esac',
    'mkdir -p "$CARGO_TARGET_DIR/$profile"',
    `cp '${path.join(root, 'server.sh')}' "$CARGO_TARGET_DIR/$profile/atrium-server"`,
  ].join('\n'));
  writeFileSync(path.join(root, 'server.sh'), `#!/bin/sh\nPATH=/usr/bin:/bin\necho "started $$ $*" >> "$SAID"\n${then}\n`);
  chmodSync(path.join(root, 'server.sh'), 0o755);
  return { root, said: () => { try { return said(); } catch { return []; } }, fail: path.join(root, 'fail') };
}

/** Waits until the stand-ins have said a line like `wanted` `times` times. */
async function heard(said: () => string[], wanted: RegExp, times = 1) {
  const end = Date.now() + 10_000;
  while (said().filter((line) => wanted.test(line)).length < times) {
    assert.ok(Date.now() < end, `waited for ${wanted} (${times}), heard:\n${said().join('\n')}`);
    await sleep(20);
  }
}

/** Serves until it is asked to stop, then takes a moment to save. */
const UNTIL_ASKED = `trap 'sleep 0.3; echo saved >> "$SAID"; exit 0' INT TERM HUP
while :; do sleep 0.05; done`;

test('start builds the server in release, runs it with its arguments and ends with its code', unix, (t) => {
  const { said } = serving(t, 'exit 3');
  const result = spawnSync(process.execPath, [SCRIPT, 'start', '--open'], { encoding: 'utf8' });
  assert.equal(result.status, 3, result.stderr);
  assert.match(said()[0]!, /^cargo build .*--release/);
  assert.match(said()[1]!, /^started \d+ --open$/);
});

test('start runs no server when it cannot be built, and says why without Rust', unix, (t) => {
  const { said, fail } = serving(t, 'exit 0');
  writeFileSync(fail, '');
  const failed = spawnSync(process.execPath, [SCRIPT, 'start'], { encoding: 'utf8', env: { ...process.env, FAIL: fail } });
  assert.equal(failed.status, 101);
  assert.equal(said().length, 1, 'the build alone');
  const without = run('start', folderWith(t));
  assert.equal(without.status, 1);
  assert.match(without.stderr, /Rust is not installed/);
});

test('a signal to start reaches the server, which is waited for while it saves', unix, async (t) => {
  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP'] as const) {
    const { said } = serving(t, UNTIL_ASKED);
    const started = spawn(process.execPath, [SCRIPT, 'start'], { stdio: 'ignore' });
    t.after(() => started.kill('SIGKILL'));
    await heard(said, /^started/);
    const gone = once(started, 'exit');
    started.kill(signal);
    const [code] = await gone;
    assert.equal(code, 0, signal);
    assert.equal(said().at(-1), 'saved', signal);
  }
});

test('contract/ is run on the Node its MCP tests need, 22.21 or later', () => {
  assert.deepEqual(['22.18.0', '22.20.9', '22.21.0', '24.0.0', '25.1.0'].map(runsContract), [false, false, true, true, true]);
});

// a Node too old for contract/ leaves it out before it looks for cargo
const contractRuns = { skip: unix.skip || !runsContract(process.versions.node) };

test('contract says so without Rust, fails in CI, and runs nothing on a build that failed', contractRuns, (t) => {
  assert.equal(run('contract', folderWith(t)).status, 0);
  assert.equal(run('contract', folderWith(t), { CI: 'true' }).status, 1);
  assert.equal(run('contract', folderWith(t, 'exit 101')).status, 101);
});

test('dev starts the server again when its sources change, and keeps it while they do not compile', unix, async (t) => {
  const { said, fail } = serving(t, UNTIL_ASKED);
  const sources = folderWith(t);
  process.env.FAIL = fail;
  t.after(() => { delete process.env.FAIL; });
  const server = develop([sources]);
  t.after(() => server.stop());
  await heard(said, /^started \d+ --dev$/);

  writeFileSync(path.join(sources, 'page-only.ts'), '1');
  writeFileSync(fail, '');
  writeFileSync(path.join(sources, 'main.rs'), '1');
  await heard(said, /^cargo build/, 2);
  await sleep(300);
  assert.equal(said().filter((line) => line.startsWith('started')).length, 1, 'the one that worked goes on');
  assert.ok(!said().includes('saved'));

  rmSync(fail);
  writeFileSync(path.join(sources, 'main.rs'), '2');
  await heard(said, /^started/, 2);
  assert.ok(said().indexOf('saved') < said().findLastIndex((line) => line.startsWith('started')), 'the old one ends first');

  await server.stop();
  assert.equal(said().filter((line) => line === 'saved').length, 2);
});
