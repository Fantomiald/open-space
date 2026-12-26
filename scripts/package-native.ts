// The packages of the app: the same zip, dmg, NSIS installer, block maps and latest*.yml as the Electron releases had,
// and an AppImage and a deb for Linux. This script lays the program out with what it starts (Node from its official
// build, port.mjs, the server's bundle, node-pty, the dictation's engine, the simulators' modules on macOS, codex-acp, the
// page for phones, the licences), signs it, and has
// `electron-builder --prepackaged` pack that folder. electron-builder signs and edits nothing in that mode, so the
// signature, the notarisation and the Windows icon are done here first.
//
//   node scripts/package-native.ts dev|app|release|publish [--mac|--win|--linux] [--x64|--arm64] [--headless-tools]
//
// dev: the app run from the sources, nothing packed. app: for this computer, signed ad hoc on macOS. release: signed and
// notarised, both chips on macOS. publish: release of macOS and Windows, uploaded to a draft of the GitHub release.
// --headless-tools (dev and app) keeps Rune's --shot and --tree in the program, to look at it without a window. What
// is packed comes out in release/native/.
//
// macOS is built on macOS, Linux on Linux (node-pty is compiled there). Windows is built on Windows, or elsewhere with
// cargo-xwin. The Rust target of each must be installed (rustup target add).
import { spawnSync, type SpawnSyncOptions } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

export type System = 'mac' | 'win' | 'linux';
export type Arch = 'x64' | 'arm64';
export type Mode = 'dev' | 'app' | 'release' | 'publish';
export interface Options { mode: Mode; builds: { system: System; arch: Arch }[]; headlessTools?: boolean }

const ROOT = path.join(import.meta.dirname, '..');
const OUT = path.join(ROOT, 'release', 'native');
/** the icons, the entitlements and what the Windows installer runs */
const PACKAGE = path.join(ROOT, 'native', 'package');
/** appId of electron-builder.yml: the update checks the signature against it, the system keeps what was allowed */
const APP_ID = 'io.github.fantomiald.open-space';
const REPOSITORY = 'Fantomiald/open-space';
/** Node 24 needs macOS 13.5 (Darwin 22.6): latest-mac.yml says so, and an older Mac keeps the app it has */
const MACOS = '13.5';
const DARWIN = '22.6.0';

export const NODE_VERSION = 'v24.24.0';
/** from https://nodejs.org/dist/<version>/SHASUMS256.txt: written here, so that a download is not checked against itself */
export const NODE_SUMS: Record<string, string> = {
  'darwin-arm64.tar.gz': 'a729e07b7a04780eaf657544ab0a6d6c25a64a06f835cbc4caf50d9fe4126e14',
  'darwin-x64.tar.gz': '584e8ea7a28ae61bd74d550c23883026b6febf7c0def35588a0ff62128875272',
  'linux-arm64.tar.gz': 'b6f6681e3560e4d61ffbcd6686e25640624276f4b6b28015647bbeee0fb9a5a8',
  'linux-x64.tar.gz': 'dde10a3a9dc4b3a942ecd0aef322dd9ed3ad869eebe7988cfba8101efd6ea937',
  'win-arm64.zip': 'e182bd1026a6811c5ef22d8380dcc0bbb78006f752ee911f830f9b418e0da22f',
  'win-x64.zip': '97cde0e6f2bfc44422cdb37ea507ca06f257b8bd70852ee532d44684e46561fc',
};

const SYSTEMS: Record<string, System> = { darwin: 'mac', win32: 'win', linux: 'linux' };
const PLATFORMS = { mac: 'darwin', win: 'win32', linux: 'linux' } as const;
const NAMES: Record<System, string> = { mac: 'macOS', win: 'Windows', linux: 'Linux' };
const TARGETS = { mac: ['dmg', 'zip'], win: ['nsis'], linux: ['AppImage', 'deb'] } as const;
const TRIPLES: Record<System, Record<Arch, string>> = {
  mac: { x64: 'x86_64-apple-darwin', arm64: 'aarch64-apple-darwin' },
  win: { x64: 'x86_64-pc-windows-msvc', arm64: 'aarch64-pc-windows-msvc' },
  linux: { x64: 'x86_64-unknown-linux-gnu', arm64: 'aarch64-unknown-linux-gnu' },
};

const USAGE = 'node scripts/package-native.ts dev|app|release|publish [--mac|--win|--linux] [--x64|--arm64] [--headless-tools]';

/** What the command line asks for, on a computer of `platform` and `arch`. */
export function options(args: string[], platform: string, arch: string): Options {
  const [mode, ...flags] = args;
  if (mode !== 'dev' && mode !== 'app' && mode !== 'release' && mode !== 'publish') throw new Error(USAGE);
  const here = SYSTEMS[platform];
  if (!here) throw new Error(`No package is made on ${platform}.`);
  // what is run from the sources is run here: no system nor chip to choose
  const known = new Set([...(mode === 'dev' ? [] : ['--mac', '--win', '--linux', '--x64', '--arm64']), ...(mode === 'dev' || mode === 'app' ? ['--headless-tools'] : [])]);
  const unknown = flags.find((flag) => !known.has(flag));
  if (unknown) throw new Error(`${unknown} is not known here: ${USAGE}`);
  const system = flags.findLast((flag) => ['--mac', '--win', '--linux'].includes(flag))?.slice(2) as System | undefined;
  const chosen = flags.findLast((flag) => flag === '--x64' || flag === '--arm64')?.slice(2) as Arch | undefined;
  const headlessTools = flags.includes('--headless-tools');
  // today's app:publish: macOS and Windows
  const asked: System[] = mode === 'publish' ? ['mac', 'win'] : [here];
  // its latest*.yml would name one chip only, over the one of both: an ARM installer offered to every PC
  if (mode === 'publish' && chosen) throw new Error(`publish uploads both chips of macOS and the x64 installer: a release of one chip is not published (--${chosen}).`);
  const builds = (system ? [system] : asked).flatMap((each) => {
    if (each !== 'win' && each !== here) throw new Error(`The ${NAMES[each]} app is built on ${NAMES[each]}.`);
    return archsOf(each, mode, chosen, arch).map((one) => ({ system: each, arch: one }));
  });
  return headlessTools ? { mode, builds, headlessTools } : { mode, builds };
}

function archsOf(system: System, mode: Mode, chosen: Arch | undefined, host: string): Arch[] {
  if (chosen) {
    if (system === 'linux' && chosen !== host) throw new Error('The Linux app is built on the chip it is for: node-pty is compiled there.');
    return [chosen];
  }
  const released = mode === 'release' || mode === 'publish';
  if (released && system === 'mac') return ['x64', 'arm64'];
  // as today's installer: one for x64
  if (released && system === 'win') return ['x64'];
  return [host === 'arm64' ? 'arm64' : 'x64'];
}

/** The ways electron-builder knows to sign in to Apple's notary: the first of each group says which one is meant. */
const NOTARY = [
  { APPLE_API_KEY: '--key', APPLE_API_KEY_ID: '--key-id', APPLE_API_ISSUER: '--issuer' },
  { APPLE_ID: '--apple-id', APPLE_APP_SPECIFIC_PASSWORD: '--password', APPLE_TEAM_ID: '--team-id' },
  { APPLE_KEYCHAIN_PROFILE: '--keychain-profile' },
];

const notaryOf = (env: NodeJS.ProcessEnv) => NOTARY.find((group) => Object.keys(group).some((name) => env[name])) ?? NOTARY[0];

/** The variables `mode` needs and does not have. */
export function missingVariables(mode: Mode, systems: System | System[], env: NodeJS.ProcessEnv): string[] {
  const asked = [systems].flat();
  const needed: string[] = [];
  const released = mode === 'release' || mode === 'publish';
  if (released && asked.includes('mac')) needed.push(...Object.keys(notaryOf(env)));
  // Windows is not signed today: a certificate given is used, and needs its password
  if (released && asked.includes('win') && env.WIN_CSC_LINK) needed.push('WIN_CSC_KEY_PASSWORD');
  if (mode === 'publish') needed.push('GH_TOKEN');
  return needed.filter((name) => !env[name]);
}

/** One `latest-mac.yml` from the ones electron-builder wrote for each chip: the zips first, x64 before arm64, as today. */
export function mergeUpdates(ymls: string[]): string {
  const read = ymls.map((yml) => {
    const [, head, files, tail] = /^([\s\S]*?\nfiles:\n)((?: .*\n)+)([\s\S]*)$/.exec(yml) ?? [];
    if (!files) throw new Error(`Not an update file:\n${yml}`);
    return { head, files: files.split(/^(?= {2}- )/m), tail };
  });
  const [first] = read;
  for (const other of read) if (other.head !== first.head) throw new Error(`Two builds that are not of one version:\n${first.head}${other.head}`);
  const files = read.flatMap((each) => each.files);
  const zips = files.filter((file) => /url: .*\.zip\n/.test(file));
  return `${first.head}${[...zips, ...files.filter((file) => !zips.includes(file))].join('')}${first.tail}minimumSystemVersion: ${DARWIN}\n`;
}

export function infoPlist(version: string): string {
  const strings = {
    CFBundleDevelopmentRegion: 'en',
    CFBundleExecutable: 'Atrium',
    CFBundleIconFile: 'icon',
    CFBundleIdentifier: APP_ID,
    CFBundleInfoDictionaryVersion: '6.0',
    CFBundleName: 'Atrium',
    CFBundleDisplayName: 'Atrium',
    CFBundlePackageType: 'APPL',
    CFBundleShortVersionString: version,
    CFBundleVersion: version,
    LSApplicationCategoryType: 'public.app-category.developer-tools',
    LSMinimumSystemVersion: MACOS,
    NSHumanReadableCopyright: 'Fantomiald',
    // asked once by the system, the first time Atrium opens a terminal or hears a message
    NSAppleEventsUsageDescription: 'Atrium ouvre ton terminal.',
    NSMicrophoneUsageDescription: 'Atrium écoute ta voix quand tu dictes un message, et la transcrit sur ton Mac.',
  };
  const entries = Object.entries(strings).map(([key, value]) => `  <key>${key}</key>\n  <string>${value}</string>`);
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
${entries.join('\n')}
  <key>NSHighResolutionCapable</key>
  <true/>
  <!-- the mods' pages, served by this computer over http -->
  <key>NSAppTransportSecurity</key>
  <dict>
    <key>NSAllowsLocalNetworking</key>
    <true/>
    <key>NSExceptionDomains</key>
    <dict>
      <key>localhost</key>
      <dict>
        <key>NSIncludesSubdomains</key>
        <true/>
        <key>NSExceptionAllowsInsecureHTTPLoads</key>
        <true/>
      </dict>
    </dict>
  </dict>
</dict>
</plist>
`;
}

const sumOf = (file: string) => createHash('sha256').update(readFileSync(file)).digest('hex');

/** `url` in `file`, kept only when it has the expected sum. What is there with that sum is not fetched again. */
export async function download(url: string, file: string, sha256: string): Promise<void> {
  if (existsSync(file) && sumOf(file) === sha256) return;
  rmSync(file, { force: true });
  // a server that stops answering does not hold the build for ever
  const answer = await fetch(url, { signal: AbortSignal.timeout(10 * 60_000) });
  if (!answer.ok) throw new Error(`${url} answered ${answer.status}`);
  const body = Buffer.from(await answer.arrayBuffer());
  const got = createHash('sha256').update(body).digest('hex');
  if (got !== sha256) throw new Error(`The sum of ${url} is ${got}, not ${sha256}: it is not used.`);
  mkdirSync(path.dirname(file), { recursive: true });
  writeFileSync(`${file}.part`, body);
  renameSync(`${file}.part`, file);
}

/** node-pty as the app ships it: its JavaScript, and the terminal of one system. */
function layTerminal(root: string, app: string, platform: string, arch: string) {
  const from = path.join(root, 'node_modules', 'node-pty');
  const to = path.join(app, 'node_modules', 'node-pty');
  // Linux has no prebuilt terminal: npm compiled it here
  const binaries = platform === 'linux' ? path.join('build', 'Release', 'pty.node') : path.join('prebuilds', `${platform}-${arch}`);
  if (!existsSync(path.join(from, binaries))) throw new Error(`node-pty has no terminal for ${platform}-${arch} (${path.join(from, binaries)}).`);
  cpSync(path.join(from, 'package.json'), path.join(to, 'package.json'));
  cpSync(path.join(from, 'lib'), path.join(to, 'lib'), { recursive: true, filter: (file) => !/\.(map|test\.js)$/.test(file) });
  cpSync(path.join(from, binaries), path.join(to, binaries), { recursive: true, filter: (file) => !file.endsWith('.pdb') });
  const helper = path.join(to, binaries, 'spawn-helper');
  if (existsSync(helper)) chmodSync(helper, 0o755);
}

/** serve-sim's middleware, its native module and the two programs of its foldable, and the ws it asks for: what
 *  server/simulator-host.js imports. The rest of serve-sim is its own page and command line. */
const SIMULATORS = {
  'serve-sim': ['package.json', 'dist/middleware.js', 'dist/native', 'dist/simduo'],
  ws: ['package.json', 'wrapper.mjs', 'index.js', 'lib'],
};

/** The simulators, which only a Mac has. */
function laySimulators(root: string, app: string) {
  for (const [name, files] of Object.entries(SIMULATORS)) {
    for (const file of files) cpSync(path.join(root, 'node_modules', name, file), path.join(app, 'node_modules', name, file), { recursive: true });
  }
}

/** What server/dictation-host.js imports, with the engine of one system and chip (scripts/speech-engines.mjs). */
function layDictation(root: string, app: string, platform: string, arch: string) {
  const engine = `sherpa-onnx-${platform === 'win32' ? 'win' : platform}-${arch}`;
  if (!existsSync(path.join(root, 'node_modules', engine))) throw new Error(`The dictation has no engine for ${platform}-${arch}: ${engine} is not installed (npm ci).`);
  for (const name of ['sherpa-onnx-node', engine]) cpSync(path.join(root, 'node_modules', name), path.join(app, 'node_modules', name), { recursive: true });
}

/** What the program looks for beside itself (native/app/src/desktop/server.rs), in `resources`. */
export function layOut(root: string, resources: string, node: string, platform: string, arch: string): void {
  rmSync(resources, { recursive: true, force: true });
  const app = path.join(resources, 'app');
  mkdirSync(app, { recursive: true });
  const program = path.join(resources, platform === 'win32' ? 'node.exe' : 'node');
  cpSync(node, program);
  chmodSync(program, 0o755);
  cpSync(path.join(root, 'native', 'package', 'port.mjs'), path.join(resources, 'port.mjs'));
  // the server's bundle, the page and codex-acp (npm run server:build)
  const mac = platform === 'darwin';
  cpSync(path.join(root, 'out'), app, { recursive: true, filter: (file) => mac || path.basename(file) !== 'simulator-host.js' });
  cpSync(path.join(root, 'package.json'), path.join(app, 'package.json'));
  layTerminal(root, app, platform, arch);
  layDictation(root, app, platform, arch);
  if (mac) laySimulators(root, app);
  for (const licence of ['sherpa-onnx.LICENSE', ...(mac ? ['serve-sim.LICENSE'] : [])]) {
    cpSync(path.join(root, 'native', 'package', 'licenses', licence), path.join(resources, 'licenses', licence));
  }
}

export type Gh = (args: string[]) => { status: number | null; stdout: string };

/** To a draft of the release of this version. The update files go last: they never name a file that is not there. */
export function publish(version: string, files: string[], gh: Gh): void {
  const tag = `v${version}`;
  const done = (args: string[]) => {
    if (gh(args).status !== 0) throw new Error(`gh ${args.slice(0, 3).join(' ')} failed: run the publication again, it completes the draft.`);
  };
  const found = gh(['release', 'view', tag, '--json', 'isDraft']);
  if (found.status !== 0) done(['release', 'create', tag, '--draft', '--title', version, '--notes', '']);
  else if (!(JSON.parse(found.stdout) as { isDraft: boolean }).isDraft) throw new Error(`${tag} is already published: its files are what installed apps trust, nothing is written over them.`);
  const updates = files.filter((file) => file.endsWith('.yml'));
  done(['release', 'upload', tag, ...files.filter((file) => !updates.includes(file)), '--clobber']);
  done(['release', 'upload', tag, ...updates, '--clobber']);
}

/** The app run from the sources, under `target`: the program and where it looks for what a package lays beside it
 *  (desktop/server.rs). A folder of its own, so that no other build of the window finds those files. */
export function devLayout(target: string, platform: string): { program: string; resources: string } {
  const app = path.join(target, 'dev-app');
  if (platform === 'darwin') return { program: path.join(app, 'MacOS', 'atrium-rune'), resources: path.join(app, 'Resources') };
  const program = platform === 'win32' ? 'atrium-rune.exe' : 'atrium-rune';
  return { program: path.join(app, program), resources: path.join(app, 'resources') };
}

// Everything below runs the tools: tried by `npm run app`.

function run(program: string, args: string[], extra: SpawnSyncOptions = {}): string {
  const done = spawnSync(program, args, { cwd: ROOT, stdio: 'inherit', maxBuffer: 128 * 1024 * 1024, ...extra });
  if (done.error) throw new Error(`${program} could not run: ${done.error.message}`);
  if (done.status !== 0) throw new Error(`${path.basename(program)} ${args.slice(0, 3).join(' ')} failed (${done.status ?? done.signal}).`);
  return String(done.stdout ?? '');
}

const said = (program: string, args: string[]) => run(program, args, { stdio: ['ignore', 'pipe', 'inherit'] });

/** npm by the path npm itself gives its scripts: `npm.cmd` needs a shell on Windows. */
function npm(args: string[]) {
  if (process.env.npm_execpath) run(process.execPath, [process.env.npm_execpath, ...args]);
  else run('npm', args, { shell: process.platform === 'win32' });
}

/** The official Node of one system, checked: its program and its licence, in `folder`. */
async function officialNode(system: System, arch: Arch, folder: string): Promise<{ program: string; licence: string }> {
  const key = `${system === 'mac' ? 'darwin' : system}-${arch}`;
  const kind = `${key}.${system === 'win' ? 'zip' : 'tar.gz'}`;
  const archive = path.join(ROOT, 'node_modules', '.cache', 'atrium-node', `node-${NODE_VERSION}-${kind}`);
  await download(`https://nodejs.org/dist/${NODE_VERSION}/${path.basename(archive)}`, archive, NODE_SUMS[kind]);
  const top = `node-${NODE_VERSION}-${key}`;
  const program = system === 'win' ? `${top}/node.exe` : `${top}/bin/node`;
  mkdirSync(folder, { recursive: true });
  // the tar of Windows itself reads a zip and a drive letter; the one of Git does neither
  const tar = process.platform === 'win32' ? path.join(process.env.SystemRoot ?? String.raw`C:\Windows`, 'System32', 'tar.exe') : 'tar';
  if (system === 'win' && process.platform === 'linux') run('/usr/bin/unzip', ['-oq', archive, program, `${top}/LICENSE`, '-d', folder]);
  else run(tar, ['-xf', archive, '-C', folder, program, `${top}/LICENSE`]);
  return { program: path.join(folder, program), licence: path.join(folder, top, 'LICENSE') };
}

export function buildEnv(system: System, version: string, env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  const built: NodeJS.ProcessEnv = { ...env, ATRIUM_VERSION: version };
  // Rust's own minimum, 10.12, has the Intel program look for Swift libraries with no path to them: it does not start
  if (system === 'mac') built.MACOSX_DEPLOYMENT_TARGET = MACOS;
  // nothing to install first: the C runtime is inside the program
  if (system === 'win') built.RUSTFLAGS = `${env.RUSTFLAGS ?? ''} -C target-feature=+crt-static`.trim();
  return built;
}

/** Builds the program for one system and chip, and gives the folder it is in. */
function compile(system: System, arch: Arch, version: string, headlessTools: boolean): string {
  const triple = TRIPLES[system][arch];
  const cross = system === 'win' && process.platform !== 'win32';
  const env = buildEnv(system, version, process.env);
  const features = headlessTools ? ['--features', 'tooling'] : [];
  const what = ['--release', '--locked', '--manifest-path', path.join(ROOT, 'native', 'Cargo.toml'), '-p', 'atrium-rune', '--target', triple, ...features];
  // no console behind the window. `rustc`, so that only the program is linked so: one of the libraries also links a DLL
  const windows = ['rustc', ...what, '--bin', 'atrium-rune', '--', '-C', 'link-arg=/SUBSYSTEM:WINDOWS', '-C', 'link-arg=/ENTRY:mainCRTStartup'];
  run(process.env.CARGO || 'cargo', [...(cross ? ['xwin'] : []), ...(system === 'win' ? windows : ['build', ...what])], { env });
  return path.join(process.env.CARGO_TARGET_DIR || path.join(ROOT, 'native', 'target'), triple, 'release');
}

/** The licences of what the package carries beside what `app/` holds. */
function notices(resources: string, nodeLicence: string) {
  const folder = path.join(resources, 'licenses');
  const metadata = said(process.env.CARGO || 'cargo', ['metadata', '--format-version', '1', '--locked', '--manifest-path', path.join(ROOT, 'native', 'Cargo.toml')]);
  const rune = (JSON.parse(metadata) as { packages: { name: string; manifest_path: string }[] }).packages.find((each) => each.name === 'rune');
  let runeRoot = path.dirname(rune?.manifest_path ?? ROOT);
  while (!existsSync(path.join(runeRoot, 'THIRD_PARTY_NOTICES.md'))) {
    if (path.dirname(runeRoot) === runeRoot) throw new Error("Rune's notices were not found beside its sources.");
    runeRoot = path.dirname(runeRoot);
  }
  const files: Record<string, string> = {
    'Atrium.txt': path.join(ROOT, 'LICENSE'),
    'native-libraries.md': path.join(ROOT, 'native', 'NOTICES.md'),
    'fonts-OFL.txt': path.join(ROOT, 'native', 'app', 'assets', 'fonts', 'OFL.txt'),
    'icons-Lucide.txt': path.join(ROOT, 'native', 'app', 'assets', 'icons', 'LICENSE'),
    'Rune-THIRD_PARTY_NOTICES.md': path.join(runeRoot, 'THIRD_PARTY_NOTICES.md'),
    'Node.txt': nodeLicence,
    'node-pty.txt': path.join(ROOT, 'node_modules', 'node-pty', 'LICENSE'),
  };
  for (const name of readdirSync(runeRoot)) if (/^LICEN[CS]E/.test(name)) files[`Rune-${name}`] = path.join(runeRoot, name);
  for (const [name, file] of Object.entries(files)) cpSync(file, path.join(folder, name));
}

/** macOS: the icon, in the form the system wants. */
function icns(file: string) {
  const temporary = mkdtempSync(path.join(os.tmpdir(), 'atrium-icon-'));
  const set = path.join(temporary, 'icon.iconset');
  mkdirSync(set);
  for (const size of [16, 32, 128, 256, 512]) {
    for (const [scale, suffix] of [[1, ''], [2, '@2x']] as const) {
      const pixels = String(size * scale);
      said('/usr/bin/sips', ['-z', pixels, pixels, path.join(PACKAGE, 'icon.png'), '--out', path.join(set, `icon_${size}x${size}${suffix}.png`)]);
    }
  }
  run('/usr/bin/iconutil', ['-c', 'icns', set, '-o', file]);
  rmSync(temporary, { recursive: true, force: true });
}

/** The certificate of the keychain that signs a release; `-` signs ad hoc. */
export function identity(mode: Mode): string {
  if (mode === 'app' || mode === 'dev') return '-';
  if (process.env.CSC_NAME) return process.env.CSC_NAME;
  const found = [...said('/usr/bin/security', ['find-identity', '-v', '-p', 'codesigning']).matchAll(/"(Developer ID Application: [^"]+)"/g)].map((match) => match[1]);
  if (found.length === 1) return found[0];
  throw new Error(found.length ? `Several Developer ID certificates: name one in CSC_NAME (${found.join(', ')}).` : 'No "Developer ID Application" certificate in the keychain (CSC_LINK is not read here: import it, or name one in CSC_NAME).');
}

/** What macOS wants signed among the files laid in the app: the programs and the libraries. */
export const isCode = (file: string) => /(^node|\.node|\.dylib|spawn-helper|serve-sim-duo-(hid|render))$/.test(file);

/** Signs what runs inside the app, then the app: macOS wants them from the inside out. */
function sign(bundle: string, by: string) {
  const resources = path.join(bundle, 'Contents', 'Resources');
  const common = ['--force', '--sign', by, '--options', 'runtime', by === '-' ? '--timestamp=none' : '--timestamp'];
  const inside = readdirSync(resources, { recursive: true, encoding: 'utf8' }).filter(isCode);
  for (const file of inside) {
    // an ad hoc signature has no team to check a library against
    const entitlements = file === 'node' ? ['--identifier', `${APP_ID}.node`, '--entitlements', path.join(PACKAGE, by === '-' ? 'node.entitlements.adhoc.plist' : 'node.entitlements.plist')] : [];
    run('/usr/bin/codesign', [...common, ...entitlements, path.join(resources, file)]);
  }
  run('/usr/bin/codesign', [...common, '--entitlements', path.join(PACKAGE, 'entitlements.mac.plist'), bundle]);
  run('/usr/bin/codesign', ['--verify', '--deep', '--strict', bundle]);
  // a release builds a chip that is not tried here: a library with no path to it would stop the app at its launch
  const lost = said('/usr/bin/otool', ['-L', path.join(bundle, 'Contents', 'MacOS', 'Atrium')]).split('\n').filter((line) => line.includes('@rpath'));
  if (lost.length) throw new Error(`The program would not start, these libraries are not found:\n${lost.join('\n')}`);
}

/** Apple checks the app and its ticket is stapled to it, so that it opens with no network. */
function notarise(bundle: string) {
  const temporary = mkdtempSync(path.join(os.tmpdir(), 'atrium-notary-'));
  const zip = path.join(temporary, 'Atrium.zip');
  run('/usr/bin/ditto', ['-c', '-k', '--keepParent', bundle, zip]);
  const credentials = Object.entries(notaryOf(process.env)).flatMap(([name, flag]) => [flag, process.env[name] ?? '']);
  console.log('Waiting for Apple to notarise the app (some minutes)…');
  // not `run`: its message would hold the credentials
  const done = spawnSync('/usr/bin/xcrun', ['notarytool', 'submit', zip, ...credentials, '--wait', '--timeout', '1h', '--output-format', 'json'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
  rmSync(temporary, { recursive: true, force: true });
  let answer: { status?: string; id?: string } = {};
  try { answer = JSON.parse(done.stdout) as typeof answer; } catch { /* no answer: said below */ }
  if (answer.status !== 'Accepted') {
    const why = answer.status ?? `notarytool ended with ${done.status ?? done.signal}`;
    const more = answer.id ? `; see xcrun notarytool log ${answer.id}` : '';
    throw new Error(`Apple did not notarise the app (${why}${more}).`);
  }
  run('/usr/bin/xcrun', ['stapler', 'staple', bundle]);
  run('/usr/sbin/spctl', ['--assess', '--type', 'execute', '--verbose', bundle]);
}

/** The Windows program gets the icon and the name the Electron app has, and a signature when a certificate is given. */
async function dress(exe: string, version: string, release: boolean) {
  // by a name TypeScript does not follow: its types bring the browser's into the server's type check, which then fails
  const library = 'resedit';
  const ResEdit = await import(library);
  const file = ResEdit.NtExecutable.from(readFileSync(exe), { ignoreCert: true });
  const resources = ResEdit.NtExecutableResource.from(file);
  const icon = ResEdit.Data.IconFile.from(readFileSync(path.join(PACKAGE, 'icon.ico')));
  ResEdit.Resource.IconGroupEntry.replaceIconsForResource(resources.entries, 1, 1033, icon.icons.map((each: { data: unknown }) => each.data));
  const info = ResEdit.Resource.VersionInfo.createEmpty();
  const [major, minor, patch] = version.split(/[.-]/).map(Number);
  info.setFileVersion(major, minor, patch, 0, 1033);
  info.setProductVersion(major, minor, patch, 0, 1033);
  info.setStringValues({ lang: 1033, codepage: 1200 }, {
    ProductName: 'Atrium', FileDescription: 'Atrium', CompanyName: 'Fantomiald', LegalCopyright: 'Fantomiald', OriginalFilename: 'Atrium.exe', ProductVersion: version,
  });
  info.outputToResourceEntries(resources.entries);
  resources.outputResource(file);
  writeFileSync(exe, Buffer.from(file.generate()));
  if (release && process.env.WIN_CSC_LINK) signWindows(exe);
}

/** With the certificate of WIN_CSC_LINK (a file, or its content in base64): the installer is signed by electron-builder. */
function signWindows(exe: string) {
  const temporary = mkdtempSync(path.join(os.tmpdir(), 'atrium-sign-'));
  try {
    const link = process.env.WIN_CSC_LINK ?? '';
    let certificate = link;
    if (!existsSync(link)) {
      certificate = path.join(temporary, 'certificate.pfx');
      writeFileSync(certificate, Buffer.from(link, 'base64'), { mode: 0o600 });
    }
    const password = process.env.WIN_CSC_KEY_PASSWORD ?? '';
    // eslint-disable-next-line sonarjs/no-clear-text-protocols -- a time stamp is signed by itself, and served over http
    const stamp = 'http://timestamp.digicert.com';
    // not `run`: its message would hold the password
    const done = process.platform === 'win32'
      // eslint-disable-next-line sonarjs/no-os-command-from-path -- installed where its user chose
      ? spawnSync('signtool', ['sign', '/f', certificate, '/p', password, '/fd', 'sha256', '/tr', stamp, '/td', 'sha256', exe], { stdio: 'inherit' })
      : osslsigncode(temporary, certificate, password, stamp, exe);
    if (done.status !== 0) throw new Error(`${exe} could not be signed (${done.error?.message ?? done.status}).`);
  } finally {
    rmSync(temporary, { recursive: true, force: true });
  }
}

function osslsigncode(temporary: string, certificate: string, password: string, stamp: string, exe: string) {
  // the password in a file, not among the arguments every program of the computer can read
  const pass = path.join(temporary, 'password');
  writeFileSync(pass, password, { mode: 0o600 });
  const signed = path.join(temporary, 'signed.exe');
  // eslint-disable-next-line sonarjs/no-os-command-from-path -- installed where its user chose
  const done = spawnSync('osslsigncode', ['sign', '-pkcs12', certificate, '-readpass', pass, '-h', 'sha256', '-ts', stamp, '-in', exe, '-out', signed], { stdio: 'inherit' });
  if (done.status === 0) cpSync(signed, exe);
  return done;
}

/** The app run from the sources, until it is quit: a debug build, the server and the page as packed, nothing signed. It
 *  joins the Atrium already on the port, else starts its own, as the installed app does. */
async function dev({ system, arch }: { system: System; arch: Arch }, headlessTools: boolean) {
  const node = await officialNode(system, arch, path.join(OUT, 'dev-node'));
  const target = path.resolve(process.env.CARGO_TARGET_DIR || path.join(ROOT, 'native', 'target'));
  const env = system === 'mac' ? { ...process.env, MACOSX_DEPLOYMENT_TARGET: MACOS } : process.env;
  const features = headlessTools ? ['--features', 'tooling'] : [];
  // `build`, not `run`: on Linux it also makes the program that draws the mods' pages
  run(process.env.CARGO || 'cargo', ['build', '--locked', '--manifest-path', path.join(ROOT, 'native', 'Cargo.toml'), '-p', 'atrium-rune', ...features], { env: { ...env, CARGO_TARGET_DIR: target } });
  const { program, resources } = devLayout(target, PLATFORMS[system]);
  // removed, not written over: macOS kills a program whose file changed under its signature
  rmSync(path.join(target, 'dev-app'), { recursive: true, force: true });
  layOut(ROOT, resources, node.program, PLATFORMS[system], arch);
  mkdirSync(path.dirname(program), { recursive: true });
  cpSync(path.join(target, 'debug', path.basename(program)), program);
  if (system === 'linux') cpSync(path.join(target, 'debug', 'atrium-webview'), path.join(path.dirname(program), 'atrium-webview'));
  run(program, []);
}

/** The folder electron-builder packs, ready and signed. */
async function assemble(system: System, arch: Arch, options: Options, version: string, work: string): Promise<string> {
  const node = await officialNode(system, arch, path.join(work, 'node'));
  const built = compile(system, arch, version, options.headlessTools ?? false);
  const folder = path.join(work, system === 'mac' ? 'Atrium.app' : `${system}-unpacked`);
  const resources = system === 'mac' ? path.join(folder, 'Contents', 'Resources') : path.join(folder, 'resources');
  layOut(ROOT, resources, node.program, PLATFORMS[system], arch);
  notices(resources, node.licence);
  if (system === 'mac') {
    const contents = path.join(folder, 'Contents');
    cpSync(path.join(built, 'atrium-rune'), path.join(contents, 'MacOS', 'Atrium'));
    writeFileSync(path.join(contents, 'Info.plist'), infoPlist(version));
    writeFileSync(path.join(contents, 'PkgInfo'), 'APPL????');
    icns(path.join(resources, 'icon.icns'));
    sign(folder, identity(options.mode));
    if (options.mode !== 'app') notarise(folder);
  } else if (system === 'win') {
    const exe = path.join(folder, 'Atrium.exe');
    cpSync(path.join(built, 'atrium-rune.exe'), exe);
    await dress(exe, version, options.mode !== 'app');
  } else {
    cpSync(path.join(built, 'atrium-rune'), path.join(folder, 'atrium'));
    // the mods' pages are drawn by a program of its own, looked for beside the first
    cpSync(path.join(built, 'atrium-webview'), path.join(folder, 'atrium-webview'));
  }
  return folder;
}

const ARTIFACT = /\.(zip|dmg|exe|AppImage|deb|blockmap)$/;

/** The packages of one system, in release/native/<system>. */
async function packages(system: System, archs: Arch[], options: Options, version: string): Promise<string[]> {
  const output = path.join(OUT, system);
  // nothing of an earlier run may pass for this one's
  rmSync(output, { recursive: true, force: true });
  const updates: Record<string, string[]> = {};
  for (const arch of archs) {
    const work = path.join(output, arch);
    const folder = await assemble(system, arch, options, version, work);
    const packed = path.join(work, 'packed');
    run(process.execPath, [path.join(ROOT, 'node_modules', 'electron-builder', 'cli.js'), `--${system}`, ...TARGETS[system], `--${arch}`, '--prepackaged', folder, `-c.directories.output=${packed}`, '--publish', 'never']);
    for (const name of readdirSync(packed)) {
      if (ARTIFACT.test(name)) renameSync(path.join(packed, name), path.join(output, name));
      else if (/^latest.*\.yml$/.test(name)) updates[name] = [...(updates[name] ?? []), readFileSync(path.join(packed, name), 'utf8')];
    }
  }
  for (const [name, ymls] of Object.entries(updates)) writeFileSync(path.join(output, name), system === 'mac' ? mergeUpdates(ymls) : ymls[0]);
  return readdirSync(output).filter((name) => statSync(path.join(output, name)).isFile()).map((name) => path.join(output, name));
}

async function main(args: string[]) {
  const asked = options(args, process.platform, process.arch);
  const systems = [...new Set(asked.builds.map((build) => build.system))];
  const missing = missingVariables(asked.mode, systems, process.env);
  if (missing.length) throw new Error(`Missing: ${missing.join(', ')}.`);
  // found before the long build, not after
  if (systems.includes('mac')) identity(asked.mode);
  if (asked.mode === 'publish') said('gh', ['--version']);
  const { version } = JSON.parse(readFileSync(path.join(ROOT, 'package.json'), 'utf8')) as { version: string };
  if (process.platform === 'linux' && !existsSync(path.join(ROOT, 'node_modules', 'node-pty', 'build', 'Release', 'pty.node'))) npm(['rebuild', 'node-pty']);
  npm(['run', 'server:build']);
  if (asked.mode === 'dev') return dev(asked.builds[0], asked.headlessTools ?? false);
  const files: string[] = [];
  for (const system of systems) {
    files.push(...await packages(system, asked.builds.filter((build) => build.system === system).map((build) => build.arch), asked, version));
  }
  console.log(files.map((file) => `${(statSync(file).size / 1e6).toFixed(1).padStart(8)} MB  ${path.relative(ROOT, file)}`).join('\n'));
  if (asked.mode === 'app' && systems.includes('mac')) console.log('Signed ad hoc: Gatekeeper refuses it on another Mac (right click, Open), and it does not update itself.');
  if (asked.mode === 'publish') {
    // eslint-disable-next-line sonarjs/no-os-command-from-path -- installed where its user chose
    publish(version, files, (words) => spawnSync('gh', words, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'], env: { ...process.env, GH_REPO: REPOSITORY } }));
    console.log(`Draft v${version} is complete: gh release edit v${version} --draft=false --latest publishes it.`);
  }
}

if (import.meta.main) {
  main(process.argv.slice(2)).catch((error: unknown) => {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  });
}
