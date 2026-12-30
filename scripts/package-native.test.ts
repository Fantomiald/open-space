import { test, type TestContext } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, globSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { buildEnv, infoPlist, layOut, isCode, signing, mergeUpdates, missingVariables, devLayout, identity, options, publish, windowsSources } from './package-native.ts';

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
  - url: Snowkite-9.0.0${arch}-mac.zip
    sha512: zip${arch}==
    size: 1
  - url: Snowkite-9.0.0-${arch === '' ? 'x64' : 'arm64'}.dmg
    sha512: dmg${arch}==
    size: 2
path: Snowkite-9.0.0${arch}-mac.zip
sha512: zip${arch}==
releaseDate: '2026-12-24T00:00:00.000Z'
`;

test('the two chips of macOS make one latest-mac.yml in the shape of today, zips first', () => {
  assert.equal(mergeUpdates([yml(''), yml('-arm64')]), `version: 9.0.0
files:
  - url: Snowkite-9.0.0-mac.zip
    sha512: zip==
    size: 1
  - url: Snowkite-9.0.0-arm64-mac.zip
    sha512: zip-arm64==
    size: 1
  - url: Snowkite-9.0.0-x64.dmg
    sha512: dmg==
    size: 2
  - url: Snowkite-9.0.0-arm64.dmg
    sha512: dmg-arm64==
    size: 2
path: Snowkite-9.0.0-mac.zip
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
    NSAppleEventsUsageDescription: 'Snowkite ouvre ton terminal.',
    NSMicrophoneUsageDescription: 'Snowkite écoute ta voix quand tu dictes un message, et la transcrit sur ton Mac.',
  };
  for (const [key, words] of Object.entries(texts)) assert.ok(plist.includes(`<key>${key}</key>\n  <string>${words}</string>`), key);
  assert.match(plist, /<key>CFBundleShortVersionString<\/key>\s*<string>9\.0\.0<\/string>/);
  assert.match(plist, /<key>CFBundleExecutable<\/key>\s*<string>Snowkite<\/string>/);
  assert.match(plist, /<key>LSMinimumSystemVersion<\/key>\s*<string>13\.5<\/string>/);
});

test('the Mac is told the app speaks French, and lets it run on the small graphics card', () => {
  const plist = infoPlist('9.0.0');
  // without the list, the system's own panels (open, save, print) are in English for a French user
  assert.match(plist, /<key>CFBundleLocalizations<\/key>\s*<array>\s*<string>en<\/string>\s*<string>fr<\/string>\s*<\/array>/);
  // an Intel Mac with two graphics cards would otherwise wake the large one for as long as the app runs
  assert.match(plist, /<key>NSSupportsAutomaticGraphicsSwitching<\/key>\s*<true\/>/);
});

test('the program is built for the macOS the app asks for, and for a Windows with nothing to install first', () => {
  // with Rust's own minimum, 10.12, the Intel program looks for Swift libraries it cannot find and does not start
  assert.equal(buildEnv('mac', '9.0.0', {}).MACOSX_DEPLOYMENT_TARGET, '13.5');
  assert.match(infoPlist('9.0.0'), /<key>LSMinimumSystemVersion<\/key>\s*<string>13\.5<\/string>/);
  assert.equal(buildEnv('win', '9.0.0', { RUSTFLAGS: '-C debuginfo=0' }).RUSTFLAGS, '-C debuginfo=0 -C target-feature=+crt-static');
  // the Windows updater knows its version from the build
  assert.equal(buildEnv('win', '9.0.0', {}).SNOWKITE_VERSION, '9.0.0');
  assert.equal(buildEnv('linux', '9.0.0', {}).RUSTFLAGS, undefined);
});

const LICENCES = ['sherpa-onnx.LICENSE', 'onnxruntime.LICENSE'];

/** A cargo folder where the speech libraries of every system are, so that no test fetches anything. */
function fetched(t: TestContext) {
  const target = folder(t);
  for (const [system, named] of [['darwin-arm64', 'osx-arm64-shared-lib'], ['darwin-x64', 'osx-x64-shared-lib'], ['win32-x64', 'win-x64-shared-MT-Release-lib'], ['linux-x64', 'linux-x64-shared-lib']]) {
    const end = system.startsWith('darwin') ? 'dylib' : 'so';
    const names = system.startsWith('win32') ? ['onnxruntime.dll', 'sherpa-onnx-c-api.dll'] : [`libonnxruntime.${end}`, `libsherpa-onnx-c-api.${end}`];
    for (const name of names) write(target, `speech/sherpa-onnx-v2.0.4-${named}/lib/${name}`);
  }
  write(target, 'speech/onnxruntime-1.28.2.ThirdPartyNotices.txt');
  const before = process.env.CARGO_TARGET_DIR;
  process.env.CARGO_TARGET_DIR = target;
  t.after(() => {
    if (before === undefined) delete process.env.CARGO_TARGET_DIR;
    else process.env.CARGO_TARGET_DIR = before;
  });
}

/** A repository as the page's build and `npm ci` leave it, with made up files, and a server already built. */
function built(t: TestContext) {
  const root = folder(t);
  fetched(t);
  for (const file of ['out/dist/index.html', 'snowkite-server', 'snowkite-dictation', 'snowkite-server.exe', 'snowkite-dictation.exe']) write(root, file);
  for (const file of ['dist/index.js', 'LICENSE']) write(root, `node_modules/@agentclientprotocol/codex-acp/${file}`);
  for (const file of ['simulator-host.mjs', 'licenses/serve-sim.LICENSE', ...LICENCES.map((name) => `licenses/${name}`)]) write(root, `native/package/${file}`);
  for (const file of ['package.json', 'README.md', 'dist/middleware.js', 'dist/serve-sim.js', 'dist/native/serve-sim-native.node', 'dist/simduo/serve-sim-duo-hid']) write(root, `node_modules/serve-sim/${file}`);
  for (const file of ['package.json', 'wrapper.mjs', 'index.js', 'browser.js', 'lib/websocket.js']) write(root, `node_modules/ws/${file}`);
  return root;
}

test('the server and what it looks for are laid beside the program, and neither Node nor Electron', (t) => {
  const root = built(t);
  const resources = path.join(root, 'stage', 'Resources');
  layOut(root, resources, path.join(root, 'snowkite-server'), 'darwin', 'arm64');
  assert.deepEqual(tree(resources), [
    'snowkite-dictation', 'snowkite-server', 'codex-acp.LICENSE', 'codex-acp.mjs', 'dist/index.html',
    'libonnxruntime.dylib', 'libsherpa-onnx-c-api.dylib',
    'node_modules/serve-sim/dist/middleware.js', 'node_modules/serve-sim/dist/native/serve-sim-native.node',
    'node_modules/serve-sim/dist/simduo/serve-sim-duo-hid', 'node_modules/serve-sim/package.json',
    'node_modules/ws/index.js', 'node_modules/ws/lib/websocket.js', 'node_modules/ws/package.json', 'node_modules/ws/wrapper.mjs',
    'serve-sim.LICENSE', 'simulator-host.mjs', 'onnxruntime.ThirdPartyNotices.txt', ...LICENCES,
  ].sort());
  // what was built may come from a file system that lost it
  if (process.platform !== 'win32') for (const program of ['snowkite-server', 'snowkite-dictation']) assert.equal(statSync(path.join(resources, program)).mode & 0o111, 0o111, program);
});

test('only a Mac with Apple Silicon has the simulators, and each package hears with the libraries of its own system', (t) => {
  const root = built(t);
  for (const [platform, suffix, libraries] of [
    ['win32', '.exe', ['onnxruntime.dll', 'sherpa-onnx-c-api.dll']],
    ['linux', '', ['libonnxruntime.so', 'libsherpa-onnx-c-api.so']],
    ['darwin', '', ['libonnxruntime.dylib', 'libsherpa-onnx-c-api.dylib']],
  ] as const) {
    const resources = path.join(root, platform);
    layOut(root, resources, path.join(root, `snowkite-server${suffix}`), platform, 'x64');
    const laid = tree(resources);
    for (const name of [`snowkite-server${suffix}`, `snowkite-dictation${suffix}`, ...libraries]) assert.ok(laid.includes(name), `${platform} ${name}`);
    assert.deepEqual(laid.filter((file) => /serve-sim|node_modules|simulator-host/.test(file)), [], platform);
  }
});

test('a build whose program that hears was not built, or has no libraries, is refused', (t) => {
  const root = built(t);
  rmSync(path.join(root, 'snowkite-dictation'));
  assert.throws(() => layOut(root, path.join(root, 'stage'), path.join(root, 'snowkite-server'), 'linux', 'x64'), /snowkite-dictation/);
  write(root, 'snowkite-dictation');
  assert.throws(() => layOut(root, path.join(root, 'stage'), path.join(root, 'snowkite-server'), 'linux', 'riscv64'), /speech libraries of linux-riscv64/);
});

test('a build without the built page is refused', (t) => {
  const root = built(t);
  rmSync(path.join(root, 'out/dist'), { recursive: true });
  assert.throws(() => layOut(root, path.join(root, 'stage'), path.join(root, 'snowkite-server'), 'linux', 'x64'), /dist/);
});

test('what the system runs inside the app is signed, the programs, the libraries and the helpers of the foldable included', () => {
  const resources = ['snowkite-server', 'snowkite-dictation', 'node_modules/serve-sim/dist/native/serve-sim-native.node',
    'node_modules/serve-sim/dist/simduo/serve-sim-duo-hid', 'node_modules/serve-sim/dist/simduo/serve-sim-duo-render',
    'libonnxruntime.dylib', 'libsherpa-onnx-c-api.dylib'];
  assert.deepEqual(resources.filter(isCode), resources);
  assert.deepEqual(['node_modules/serve-sim/dist/middleware.js', 'codex-acp.mjs', 'onnxruntime.LICENSE', 'dist/index.html'].filter(isCode), []);
});

test('the program that hears goes without the hardened runtime when signed ad hoc, else it refuses its libraries', () => {
  assert.ok(!signing('snowkite-dictation', '-').includes('runtime'));
  // a certificate gives the program and its libraries one team: the hardened runtime, as notarisation asks
  assert.ok(signing('snowkite-dictation', 'Developer ID Application: Acme').includes('runtime'));
  for (const file of ['snowkite-server', 'libonnxruntime.dylib', 'Snowkite.app']) assert.ok(signing(file, '-').includes('runtime'), file);
});

/** A workflow of .github/workflows, with the line ends of a Windows checkout made plain. */
const workflow = (name: string) => readFileSync(path.join(repository, '.github', 'workflows', name), 'utf8').replaceAll('\r\n', '\n');
/** The lines of one job: from its name to the next one. */
const job = (text: string, name: string) => new RegExp(`\\n  ${name}:\\n((?:(?: {3}.*)?\\n)*)`).exec(text)?.[1] ?? '';

test('the Rust steps of the Mac are in its own workflows, the others keep Linux and Windows', () => {
  const [mac, others] = [workflow('mac.yml') + workflow('package-mac.yml'), workflow('ci.yml') + workflow('package.yml')];
  for (const step of ['node scripts/native.ts lint', 'node scripts/native.ts test', 'npm run app', 'SNOWKITE_NATIVE: skip', 'rustup toolchain install']) {
    assert.ok(mac.includes(step), step);
    assert.ok(others.includes(step), step);
  }
  assert.doesNotMatch(others, /macos/);
});

test('check and native jobs keep only the outside libraries, saved by main alone, with the speech libraries built again', () => {
  for (const file of ['ci.yml', 'mac.yml']) {
    for (const [name, workspaces] of [['check', 'workspaces: server\n'], ['native', 'workspaces: |\n            server\n            native\n']]) {
      const steps = job(workflow(file), name);
      const at = `${file} ${name}`;
      assert.ok(steps.includes('uses: Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0 # v2.9.3\n'), at);
      assert.ok(steps.includes(workspaces), at);
      assert.ok(steps.includes("save-if: ${{ github.ref == 'refs/heads/main' }}\n"), at);
      assert.ok(steps.includes('cache-bin: false\n'), at);
      // the restore leaves empty lib/ folders, which scripts/speech-engines.mjs would take as fetched
      assert.match(steps, /cache-bin: false\n(?:\s*#.*\n)*\s*- run: rm -rf server\/target\/speech server\/target\/sherpa-onnx-prebuilt\n\s*shell: bash\n/, at);
      // the save drops the libraries its build script copied beside the programs, and keeps the note that it has run
      assert.match(steps, /shell: bash\n(?:\s*#.*\n)*\s*- run: cargo clean --manifest-path server\/Cargo\.toml -p sherpa-onnx-sys\n/, at);
    }
    assert.doesNotMatch(workflow(file), /actions\/cache|npm run app/, file);
  }
});

const PACKAGING = ['package.yml', 'package-mac.yml'];

test('installers are made on main, on release tags, by hand and for pull requests that touch packaging', () => {
  const lists = PACKAGING.map((file) => {
    const text = workflow(file);
    assert.match(text, /\n {2}push:\n {4}branches: \[main\]\n {4}tags: \['v\*'\]\n {2}pull_request:\n {4}paths:\n/, file);
    assert.match(text, /\n {2}workflow_dispatch:\n/, file);
    assert.doesNotMatch(text, /actions\/cache|rust-cache/, file);
    const listed = [...(/\n {4}paths:\n((?: {6}.*\n)+)/.exec(text)?.[1] ?? '').matchAll(/- '(.+)'/g)].map((found) => found[1]);
    for (const pattern of listed) {
      const found = globSync(pattern, { cwd: repository, exclude: ['**/target', '**/node_modules'] });
      assert.notEqual(found.length, 0, `${file}: ${pattern} names no file`);
    }
    assert.ok(listed.includes(`.github/workflows/${file}`), `${file} does not list itself`);
    return listed.filter((each) => !each.startsWith('.github/'));
  });
  assert.ok(lists[0].length > 0);
  assert.deepEqual(lists[0], lists[1]);
});

test('the Mac makes no installer for a release commit, but does for its tag', () => {
  assert.ok(job(workflow('package-mac.yml'), 'package').includes(
    "if: ${{ startsWith(github.ref, 'refs/tags/') || !startsWith(github.event.head_commit.message, 'Snowkite ') }}\n"));
});

test('only the installers of a pull request are built with the faster release setting', () => {
  for (const file of PACKAGING) {
    assert.match(workflow(file), new RegExp([
      "if: github\\.event_name == 'pull_request'",
      'shell: bash',
      'run: \\|',
      'echo CARGO_PROFILE_RELEASE_LTO=off >> "\\$GITHUB_ENV"',
      'echo CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 >> "\\$GITHUB_ENV"',
      '- run: npm run app',
    ].join('\\n\\s*')), file);
    assert.equal(workflow(file).match(/CARGO_PROFILE/g)?.length, 2, file);
  }
  for (const file of ['release-programs.yml', 'server-release.yml']) assert.doesNotMatch(workflow(file), /CARGO_PROFILE/, file);
  const shipped = readFileSync(path.join(repository, 'server', 'Cargo.toml'), 'utf8');
  assert.match(shipped, /^lto = "thin"\r?\ncodegen-units = 16$/m);
});

/** Runs `publish` with a stand-in `gh` that records what it is asked. */
function published(release: { isDraft: boolean } | null) {
  const asked: string[][] = [];
  const gh = (args: string[]) => {
    asked.push(args);
    if (args[1] === 'view') return release ? { status: 0, stdout: JSON.stringify(release) } : { status: 1, stdout: '' };
    return { status: 0, stdout: '' };
  };
  publish('9.0.0', ['Snowkite-9.0.0-mac.zip', 'latest-mac.yml', 'latest.yml', 'Snowkite-Setup-9.0.0-x64.exe'], gh);
  return asked;
}

test('a release is made as a draft, and its update files go up last', () => {
  const asked = published(null);
  assert.deepEqual(asked[1], ['release', 'create', 'v9.0.0', '--draft', '--title', '9.0.0', '--notes', '']);
  assert.deepEqual(asked.slice(2), [
    ['release', 'upload', 'v9.0.0', 'Snowkite-9.0.0-mac.zip', 'Snowkite-Setup-9.0.0-x64.exe', '--clobber'],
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

test('Electron is neither asked for nor installed, nor is a Node downloaded', () => {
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
  for (const file of ['icon.png', 'icon.ico', 'installer.nsh', 'entitlements.mac.plist']) {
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
  assert.deepEqual(devLayout('target', 'darwin'), { program: path.join(app, 'MacOS', 'snowkite-rune'), resources: path.join(app, 'Resources') });
  assert.deepEqual(devLayout('target', 'linux'), { program: path.join(app, 'snowkite-rune'), resources: path.join(app, 'resources') });
  assert.deepEqual(devLayout('target', 'win32'), { program: path.join(app, 'snowkite-rune.exe'), resources: path.join(app, 'resources') });
});

test('nothing run from the sources or packed for this computer asks the keychain for a certificate', () => {
  for (const mode of ['app', 'dev', 'window'] as const) assert.equal(identity(mode), '-', mode);
});

test('GitHub builds Windows alone, or every program, as asked', () => {
  const from = (...args: string[]) => options(args, 'darwin', 'arm64').fromGithub;
  assert.equal(from('publish'), undefined);
  assert.equal(from('publish', '--windows-from-github'), 'windows');
  assert.equal(from('publish', '--from-github'), 'all');
  assert.equal(from('release', '--win', '--from-github'), 'windows');
  assert.throws(() => from('publish', '--from-github', '--windows-from-github'), /choose one/);
  assert.throws(() => from('publish', '--mac', '--windows-from-github'), /needs Windows/);
  assert.throws(() => from('app', '--windows-from-github'), /not known here/);
});

test('Windows is built here when GitHub gives nothing', async () => {
  const asked = options(['publish', '--windows-from-github'], 'darwin', 'arm64');
  assert.equal((await windowsSources(asked, async () => {})).fromGithub, 'windows');
  const without = await windowsSources(asked, async () => { throw new Error('no free machine'); });
  assert.equal(without.fromGithub, undefined);
  assert.deepEqual(without.builds, asked.builds);
});
