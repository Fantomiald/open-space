import { test, type TestContext } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { NODE_SUMS, NODE_VERSION, buildEnv, download, infoPlist, layOut, isCode, mergeUpdates, missingVariables, devLayout, identity, options, publish } from './package-native.ts';

const repository = path.join(import.meta.dirname, '..');

function folder(t: TestContext): string {
  const made = mkdtempSync(path.join(os.tmpdir(), 'package-native-'));
  t.after(() => rmSync(made, { recursive: true, force: true }));
  return made;
}

function write(root: string, file: string, content = file) {
  mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
  writeFileSync(path.join(root, file), content);
}

const tree = (root: string) => readdirSync(root, { recursive: true, encoding: 'utf8' })
  .filter((file) => statSync(path.join(root, file)).isFile())
  .map((file) => file.replaceAll('\\', '/')).sort();

const builds = (args: string[], platform = 'darwin', arch = 'arm64') => options(args, platform, arch).builds.map((each) => `${each.system}-${each.arch}`);

test('the command line says what to build, this computer by default', () => {
  assert.deepEqual(builds(['app']), ['mac-arm64']);
  assert.deepEqual(builds(['app', '--win', '--x64']), ['win-x64']);
  assert.deepEqual(builds(['app'], 'linux', 'x64'), ['linux-x64']);
  // a release for macOS is both chips, as today
  assert.deepEqual(builds(['release']), ['mac-x64', 'mac-arm64']);
  assert.deepEqual(builds(['release', '--win']), ['win-x64']);
  // today's app:publish: macOS and Windows
  assert.deepEqual(builds(['publish']), ['mac-x64', 'mac-arm64', 'win-x64']);
});

test('what cannot be built here is refused', () => {
  assert.throws(() => options([], 'darwin', 'arm64'), /app\|release\|publish/);
  assert.throws(() => options(['app', '--max'], 'darwin', 'arm64'), /--max/);
  // an update file of one chip would take the other's place: an ARM installer offered to every PC
  for (const chip of ['--arm64', '--x64']) assert.throws(() => options(['publish', chip], 'darwin', 'arm64'), /publish.*both chips|one chip/i);
  assert.throws(() => options(['publish', '--win', '--arm64'], 'darwin', 'arm64'), /one chip/);
  // never in a program that is given out
  assert.throws(() => options(['release', '--headless-tools'], 'darwin', 'arm64'), /--headless-tools/);
  assert.throws(() => options(['app', '--mac'], 'linux', 'x64'), /macOS app is built on macOS/);
  assert.throws(() => options(['app', '--linux'], 'darwin', 'arm64'), /Linux app is built on Linux/);
  assert.throws(() => options(['app', '--arm64'], 'linux', 'x64'), /chip it is for/);
  assert.throws(() => options(['app'], 'freebsd', 'x64'), /freebsd/);
});

test('a release without its variables says which are missing', () => {
  const missing = missingVariables('release', 'mac', { APPLE_API_KEY: '/key.p8' });
  assert.deepEqual(missing, ['APPLE_API_KEY_ID', 'APPLE_API_ISSUER']);
  assert.deepEqual(missingVariables('release', 'mac', {}), ['APPLE_API_KEY', 'APPLE_API_KEY_ID', 'APPLE_API_ISSUER']);
  // the other ways electron-builder knows
  assert.deepEqual(missingVariables('release', 'mac', { APPLE_ID: 'a@example.com' }), ['APPLE_APP_SPECIFIC_PASSWORD', 'APPLE_TEAM_ID']);
  assert.deepEqual(missingVariables('release', 'mac', { APPLE_KEYCHAIN_PROFILE: 'made-up' }), []);
});

test('publishing needs the token, and a Windows certificate its password', () => {
  const apple = { APPLE_API_KEY: '/key.p8', APPLE_API_KEY_ID: 'MADEUP', APPLE_API_ISSUER: 'made-up' };
  assert.deepEqual(missingVariables('publish', 'mac', apple), ['GH_TOKEN']);
  assert.deepEqual(missingVariables('publish', 'mac', { ...apple, GH_TOKEN: 'made-up' }), []);
  // Windows is not signed today: no certificate, nothing to ask
  assert.deepEqual(missingVariables('release', 'win', {}), []);
  assert.deepEqual(missingVariables('release', 'win', { WIN_CSC_LINK: '/cert.pfx' }), ['WIN_CSC_KEY_PASSWORD']);
  assert.deepEqual(missingVariables('app', 'mac', {}), []);
});

const yml = (arch: string) => `version: 9.0.0
files:
  - url: Atrium-9.0.0${arch}-mac.zip
    sha512: zip${arch}==
    size: 1
  - url: Atrium-9.0.0-${arch === '' ? 'x64' : 'arm64'}.dmg
    sha512: dmg${arch}==
    size: 2
path: Atrium-9.0.0${arch}-mac.zip
sha512: zip${arch}==
releaseDate: '2026-12-24T00:00:00.000Z'
`;

test('the two chips of macOS make one latest-mac.yml in the shape of today, zips first', () => {
  assert.equal(mergeUpdates([yml(''), yml('-arm64')]), `version: 9.0.0
files:
  - url: Atrium-9.0.0-mac.zip
    sha512: zip==
    size: 1
  - url: Atrium-9.0.0-arm64-mac.zip
    sha512: zip-arm64==
    size: 1
  - url: Atrium-9.0.0-x64.dmg
    sha512: dmg==
    size: 2
  - url: Atrium-9.0.0-arm64.dmg
    sha512: dmg-arm64==
    size: 2
path: Atrium-9.0.0-mac.zip
sha512: zip==
releaseDate: '2026-12-24T00:00:00.000Z'
minimumSystemVersion: 22.6.0
`);
});

test('two builds that are not of one version are not merged', () => {
  assert.throws(() => mergeUpdates([yml(''), yml('-arm64').replace('version: 9.0.0', 'version: 9.0.1')]), /9\.0\.1/);
});

test('the Info.plist keeps the names, the identity and the texts of the app of today', () => {
  const plist = infoPlist('9.0.0');
  const config = readFileSync(path.join(repository, 'electron-builder.yml'), 'utf8');
  // the same identifier: the update checks the signature against it, and the system keeps what was allowed
  const id = /^appId: (.+)$/m.exec(config)![1];
  assert.equal(id, 'io.github.fantomiald.open-space');
  assert.ok(plist.includes(`<key>CFBundleIdentifier</key>\n  <string>${id}</string>`));
  const texts = {
    NSAppleEventsUsageDescription: 'Atrium ouvre ton terminal.',
    NSMicrophoneUsageDescription: 'Atrium écoute ta voix quand tu dictes un message, et la transcrit sur ton Mac.',
  };
  for (const [key, words] of Object.entries(texts)) assert.ok(plist.includes(`<key>${key}</key>\n  <string>${words}</string>`), key);
  assert.match(plist, /<key>CFBundleShortVersionString<\/key>\s*<string>9\.0\.0<\/string>/);
  assert.match(plist, /<key>CFBundleExecutable<\/key>\s*<string>Atrium<\/string>/);
  assert.match(plist, /<key>LSMinimumSystemVersion<\/key>\s*<string>13\.5<\/string>/);
});

test('the program is built for the macOS the app asks for, and for a Windows with nothing to install first', () => {
  // with Rust's own minimum, 10.12, the Intel program looks for Swift libraries it cannot find and does not start
  assert.equal(buildEnv('mac', '9.0.0', {}).MACOSX_DEPLOYMENT_TARGET, '13.5');
  assert.match(infoPlist('9.0.0'), /<key>LSMinimumSystemVersion<\/key>\s*<string>13\.5<\/string>/);
  assert.equal(buildEnv('win', '9.0.0', { RUSTFLAGS: '-C debuginfo=0' }).RUSTFLAGS, '-C debuginfo=0 -C target-feature=+crt-static');
  // the Windows updater knows its version from the build
  assert.equal(buildEnv('win', '9.0.0', {}).ATRIUM_VERSION, '9.0.0');
  assert.equal(buildEnv('linux', '9.0.0', {}).RUSTFLAGS, undefined);
});

test('each system has a pinned sum of the official Node', () => {
  assert.match(NODE_VERSION, /^v24\.\d+\.\d+$/);
  assert.deepEqual(Object.keys(NODE_SUMS).sort(), ['darwin-arm64.tar.gz', 'darwin-x64.tar.gz', 'linux-arm64.tar.gz', 'linux-x64.tar.gz', 'win-arm64.zip', 'win-x64.zip']);
  for (const sum of Object.values(NODE_SUMS)) assert.match(sum, /^[0-9a-f]{64}$/);
});

/** A server that gives `body`, cut in the middle when asked. */
async function serves(t: TestContext, body: string, cut = false): Promise<string> {
  const server = createServer((_, response) => {
    response.writeHead(200, { 'content-length': body.length });
    if (cut) response.write(body.slice(0, body.length / 2), () => response.destroy());
    else response.end(body);
  });
  await new Promise<void>((listening) => server.listen(0, '127.0.0.1', listening));
  t.after(() => server.close());
  return `http://127.0.0.1:${(server.address() as AddressInfo).port}/node.tar.gz`;
}

const sumOf = (text: string) => createHash('sha256').update(text).digest('hex');

test('a download is kept only with the sum it was expected to have', async (t) => {
  const file = path.join(folder(t), 'cache', 'node.tar.gz');
  const body = 'made up node';
  await assert.rejects(download(await serves(t, body), file, sumOf('something else')), /sum/);
  assert.equal(existsSync(file), false);
  await assert.rejects(download(await serves(t, body, true), file, sumOf(body)));
  assert.equal(existsSync(file), false);
  await download(await serves(t, body), file, sumOf(body));
  assert.equal(readFileSync(file, 'utf8'), body);
});

test('what is already there is used again, unless it changed', async (t) => {
  const file = path.join(folder(t), 'node.tar.gz');
  writeFileSync(file, 'made up node');
  // nothing listens there
  await download('http://127.0.0.1:1/node.tar.gz', file, sumOf('made up node'));
  await download(await serves(t, 'the right one'), file, sumOf('the right one'));
  assert.equal(readFileSync(file, 'utf8'), 'the right one');
});

/** A repository as `npm run server:build` and `npm ci` leave it, with made up files. */
function built(root: string) {
  for (const file of ['out/server/index.js', 'out/chunks/a.js', 'out/dist/index.html', 'out/codex-acp.mjs', 'out/codex-acp.LICENSE']) write(root, file);
  write(root, 'package.json', '{"version":"9.0.0","type":"module"}');
  write(root, 'native/package/port.mjs');
  for (const file of ['serve-sim.LICENSE', 'sherpa-onnx.LICENSE']) write(root, `native/package/licenses/${file}`);
  for (const file of ['out/server/simulator-host.js', 'out/server/dictation-host.js']) write(root, file);
  for (const file of ['package.json', 'README.md', 'dist/middleware.js', 'dist/serve-sim.js', 'dist/native/serve-sim-native.node', 'dist/simduo/serve-sim-duo-hid']) write(root, `node_modules/serve-sim/${file}`);
  for (const file of ['package.json', 'wrapper.mjs', 'index.js', 'browser.js', 'lib/websocket.js']) write(root, `node_modules/ws/${file}`);
  for (const file of ['package.json', 'sherpa-onnx.js']) write(root, `node_modules/sherpa-onnx-node/${file}`);
  for (const engine of ['darwin-arm64', 'darwin-x64', 'win-x64', 'linux-x64']) write(root, `node_modules/sherpa-onnx-${engine}/sherpa-onnx.node`);
  const pty = 'node_modules/node-pty';
  for (const file of ['package.json', 'LICENSE', 'lib/index.js', 'lib/index.js.map', 'lib/terminal.test.js', 'lib/worker/conoutSocketWorker.js']) write(root, `${pty}/${file}`);
  for (const file of ['darwin-arm64/pty.node', 'darwin-arm64/spawn-helper', 'darwin-x64/pty.node', 'win32-x64/pty.node', 'win32-x64/pty.pdb']) write(root, `${pty}/prebuilds/${file}`);
  write(root, `${pty}/build/Release/pty.node`);
}

test('the files the app looks for are laid beside the program, and nothing of Electron', (t) => {
  const root = folder(t);
  built(root);
  write(root, 'node-bin/node');
  const resources = path.join(root, 'stage', 'Resources');
  layOut(root, resources, path.join(root, 'node-bin/node'), 'darwin', 'arm64');
  assert.deepEqual(tree(resources), [
    'app/chunks/a.js', 'app/codex-acp.LICENSE', 'app/codex-acp.mjs', 'app/dist/index.html',
    'app/node_modules/node-pty/lib/index.js', 'app/node_modules/node-pty/lib/worker/conoutSocketWorker.js', 'app/node_modules/node-pty/package.json',
    'app/node_modules/node-pty/prebuilds/darwin-arm64/pty.node', 'app/node_modules/node-pty/prebuilds/darwin-arm64/spawn-helper',
    'app/node_modules/serve-sim/dist/middleware.js', 'app/node_modules/serve-sim/dist/native/serve-sim-native.node',
    'app/node_modules/serve-sim/dist/simduo/serve-sim-duo-hid', 'app/node_modules/serve-sim/package.json',
    'app/node_modules/sherpa-onnx-darwin-arm64/sherpa-onnx.node',
    'app/node_modules/sherpa-onnx-node/package.json', 'app/node_modules/sherpa-onnx-node/sherpa-onnx.js',
    'app/node_modules/ws/index.js', 'app/node_modules/ws/lib/websocket.js', 'app/node_modules/ws/package.json', 'app/node_modules/ws/wrapper.mjs',
    'app/package.json', 'app/server/dictation-host.js', 'app/server/index.js', 'app/server/simulator-host.js',
    'licenses/serve-sim.LICENSE', 'licenses/sherpa-onnx.LICENSE', 'node', 'port.mjs',
  ].sort());
  // a tarball may lose it, and nothing may be written in the app once it is signed
  if (process.platform !== 'win32') assert.equal(statSync(path.join(resources, 'app/node_modules/node-pty/prebuilds/darwin-arm64/spawn-helper')).mode & 0o111, 0o111);
});

test('on Windows the program is node.exe, and Linux ships the terminal it compiled', (t) => {
  const root = folder(t);
  built(root);
  write(root, 'node.exe');
  layOut(root, path.join(root, 'win'), path.join(root, 'node.exe'), 'win32', 'x64');
  assert.ok(existsSync(path.join(root, 'win/node.exe')));
  assert.deepEqual(tree(path.join(root, 'win/app/node_modules/node-pty/prebuilds')), ['win32-x64/pty.node']);
  layOut(root, path.join(root, 'linux'), path.join(root, 'node.exe'), 'linux', 'x64');
  assert.ok(existsSync(path.join(root, 'linux/app/node_modules/node-pty/build/Release/pty.node')));
  assert.equal(existsSync(path.join(root, 'linux/app/node_modules/node-pty/prebuilds')), false);
});

test('only the Mac has the simulators, and each package has the dictation engine of its own system and chip', (t) => {
  const root = folder(t);
  built(root);
  write(root, 'node.exe');
  for (const [platform, engine] of [['win32', 'win-x64'], ['linux', 'linux-x64']]) {
    const resources = path.join(root, platform);
    layOut(root, resources, path.join(root, 'node.exe'), platform, 'x64');
    const laid = tree(resources);
    assert.deepEqual(laid.filter((file) => /serve-sim|node_modules\/ws\/|simulator-host/.test(file)), [], platform);
    assert.deepEqual(laid.filter((file) => /sherpa-onnx-(darwin|win|linux)/.test(file)), [`app/node_modules/sherpa-onnx-${engine}/sherpa-onnx.node`]);
    assert.ok(laid.includes('app/server/dictation-host.js'));
    assert.ok(laid.includes('licenses/sherpa-onnx.LICENSE'));
  }
});

test('a build with no dictation engine for its system and chip is refused', (t) => {
  const root = folder(t);
  built(root);
  assert.throws(() => layOut(root, path.join(root, 'stage'), path.join(root, 'package.json'), 'linux', 'arm64'), /node-pty|sherpa-onnx-linux-arm64/);
  write(root, 'node_modules/node-pty/prebuilds/win32-arm64/pty.node');
  assert.throws(() => layOut(root, path.join(root, 'stage'), path.join(root, 'package.json'), 'win32', 'arm64'), /sherpa-onnx-win-arm64/);
});

test('the server is built with the processes of the simulators and the dictation, their modules left outside', async () => {
  const { default: config } = await import('../vite.server.config.ts');
  const { rollupOptions } = config.build!;
  assert.deepEqual(Object.keys(rollupOptions!.input as object).sort(), ['server/dictation-host', 'server/index', 'server/simulator-host']);
  assert.deepEqual(config.ssr!.external, ['node-pty', 'serve-sim/middleware', 'sherpa-onnx-node']);
});

test('what the system runs inside the app is signed, the helpers of the foldable included', () => {
  const resources = ['node', 'app/node_modules/node-pty/prebuilds/darwin-arm64/spawn-helper', 'app/node_modules/serve-sim/dist/native/serve-sim-native.node',
    'app/node_modules/serve-sim/dist/simduo/serve-sim-duo-hid', 'app/node_modules/serve-sim/dist/simduo/serve-sim-duo-render',
    'app/node_modules/sherpa-onnx-darwin-x64/libonnxruntime.dylib'];
  assert.deepEqual(resources.filter(isCode), resources);
  assert.deepEqual(['app/node_modules/serve-sim/dist/middleware.js', 'port.mjs', 'app/server/dictation-host.js'].filter(isCode), []);
});

test('the Rust steps of the Mac are in its own workflow, the others keep Linux and Windows', () => {
  const read = (name: string) => readFileSync(path.join(repository, '.github', 'workflows', name), 'utf8');
  const [mac, others] = [read('mac.yml'), read('ci.yml')];
  for (const step of ['node scripts/native.ts lint', 'node scripts/native.ts test', 'npm run app', 'ATRIUM_NATIVE: skip', 'rustup toolchain install']) {
    assert.ok(mac.includes(step), step);
    assert.ok(others.includes(step), step);
  }
  assert.doesNotMatch(others, /macos/);
});

test('a build with no terminal for its system is refused', (t) => {
  const root = folder(t);
  built(root);
  assert.throws(() => layOut(root, path.join(root, 'stage'), path.join(root, 'package.json'), 'win32', 'arm64'), /node-pty.*win32-arm64/);
});

/** Runs `publish` with a stand-in `gh` that records what it is asked. */
function published(release: { isDraft: boolean } | null) {
  const asked: string[][] = [];
  const gh = (args: string[]) => {
    asked.push(args);
    if (args[1] === 'view') return release ? { status: 0, stdout: JSON.stringify(release) } : { status: 1, stdout: '' };
    return { status: 0, stdout: '' };
  };
  publish('9.0.0', ['Atrium-9.0.0-mac.zip', 'latest-mac.yml', 'latest.yml', 'Atrium-Setup-9.0.0-x64.exe'], gh);
  return asked;
}

test('a release is made as a draft, and its update files go up last', () => {
  const asked = published(null);
  assert.deepEqual(asked[1], ['release', 'create', 'v9.0.0', '--draft', '--title', '9.0.0', '--notes', '']);
  assert.deepEqual(asked.slice(2), [
    ['release', 'upload', 'v9.0.0', 'Atrium-9.0.0-mac.zip', 'Atrium-Setup-9.0.0-x64.exe', '--clobber'],
    ['release', 'upload', 'v9.0.0', 'latest-mac.yml', 'latest.yml', '--clobber'],
  ]);
});

test('a draft of this version is completed, a published one is never written over', () => {
  assert.equal(published({ isDraft: true }).filter((args) => args[1] === 'create').length, 0);
  assert.throws(() => published({ isDraft: false }), /already published/);
});

const manifest = (file: string) => JSON.parse(readFileSync(path.join(repository, file), 'utf8'));

test('the app commands make the native app, under the names they had', () => {
  const { scripts } = manifest('package.json') as { scripts: Record<string, string> };
  const asked = {
    'app:dev': 'dev', app: 'app', 'app:release': 'release', 'app:publish': 'publish',
    'app:win': 'app --win --x64', 'app:win:arm64': 'app --win --arm64',
  };
  for (const [name, words] of Object.entries(asked)) assert.equal(scripts[name], `node scripts/package-native.ts ${words}`, name);
  assert.deepEqual(Object.keys(scripts).filter((name) => name.startsWith('native:')), []);
});

test('Electron is neither asked for nor installed', () => {
  const { main, dependencies, devDependencies } = manifest('package.json');
  assert.equal(main, undefined);
  const installed = Object.keys(manifest('package-lock.json').packages);
  for (const name of ['electron', 'electron-updater']) {
    assert.equal({ ...dependencies, ...devDependencies }[name], undefined, name);
    assert.deepEqual(installed.filter((folder) => folder.endsWith(`node_modules/${name}`)), [], name);
  }
});

test('the packager is told the version it can no longer read from an installed Electron', () => {
  const config = readFileSync(path.join(repository, 'electron-builder.yml'), 'utf8');
  assert.match(config, /^electronVersion: \d+\.\d+\.\d+$/m);
  assert.match(config, /^ {2}buildResources: native\/package$/m);
});

test('what the packages are made with is in native/package', () => {
  // electron-builder picks installer.nsh there by its name: missing, the installer is made without it and says nothing
  for (const file of ['icon.png', 'icon.ico', 'installer.nsh', 'entitlements.mac.plist', 'node.entitlements.plist', 'node.entitlements.adhoc.plist']) {
    assert.ok(existsSync(path.join(repository, 'native', 'package', file)), file);
  }
});

test('the app run from the sources is for this computer', () => {
  assert.deepEqual(builds(['dev']), ['mac-arm64']);
  assert.deepEqual(builds(['dev'], 'linux', 'x64'), ['linux-x64']);
  assert.equal(options(['dev', '--headless-tools'], 'darwin', 'arm64').headlessTools, true);
  for (const flag of ['--win', '--mac', '--x64']) assert.throws(() => options(['dev', flag], 'darwin', 'arm64'), new RegExp(flag));
});

test('the program run from the sources is laid out in a folder of its own, as desktop/server.rs looks for it', () => {
  // in debug/ or release/, the server's files would make every later build of the window act as the installed app
  const app = path.join('target', 'dev-app');
  assert.deepEqual(devLayout('target', 'darwin'), { program: path.join(app, 'MacOS', 'atrium-rune'), resources: path.join(app, 'Resources') });
  assert.deepEqual(devLayout('target', 'linux'), { program: path.join(app, 'atrium-rune'), resources: path.join(app, 'resources') });
  assert.deepEqual(devLayout('target', 'win32'), { program: path.join(app, 'atrium-rune.exe'), resources: path.join(app, 'resources') });
});

test('nothing run from the sources or packed for this computer asks the keychain for a certificate', () => {
  for (const mode of ['dev', 'app'] as const) assert.equal(identity(mode), '-', mode);
});
