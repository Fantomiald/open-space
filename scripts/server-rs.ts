// The Rust server's part of `npm run check` (clippy), `lint` (fmt) and `test`, and its release builds.
//
//   node scripts/server-rs.ts clippy|fmt|test
//   node scripts/server-rs.ts app [<system>]       the program the app ships, in out/native/<system>/
//   node scripts/server-rs.ts archive [<system>]   the server alone, in release/ (after npm run build)
//
// <system> is darwin, win32 or linux, then -x64 or -arm64: this computer's when left out. electron-builder also loads
// this file (beforePack, electron-builder.yml), so that whatever it packages has its program built.
//
// Without Rust the checks say so in one line and let the other checks go on, but fail under CI, where nothing may pass
// unchecked. A build fails.
import { spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const MANIFEST = ['--manifest-path', fileURLToPath(new URL('../server-rs/Cargo.toml', import.meta.url))];
const STEPS: Record<string, string[]> = {
  clippy: ['clippy', ...MANIFEST, '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings'],
  fmt: ['fmt', ...MANIFEST, '--all', '--check'],
  test: ['test', ...MANIFEST, '--workspace', '--locked'],
};
/** cargo's name for each system, as Node and electron-builder name it */
const TARGETS: Record<string, string> = {
  'darwin-arm64': 'aarch64-apple-darwin',
  'darwin-x64': 'x86_64-apple-darwin',
  'win32-arm64': 'aarch64-pc-windows-msvc',
  'win32-x64': 'x86_64-pc-windows-msvc',
  'linux-arm64': 'aarch64-unknown-linux-gnu',
  'linux-x64': 'x86_64-unknown-linux-gnu',
};
/** electron-builder's Arch, by its number */
const ARCHS = ['ia32', 'x64', 'armv7l', 'arm64', 'universal'];
/** the oldest macOS the app runs on */
const MACOS_MIN = '12.0';
const NO_RUST = 'Rust is not installed (https://rustup.rs)';

// CARGO: the variable cargo itself sets, to name another one than the first of the PATH
const cargo = (args: string[], env = process.env) => spawnSync(process.env.CARGO || 'cargo', args, { stdio: 'inherit', env });
const isMissing = (result: ReturnType<typeof cargo>) => (result.error as NodeJS.ErrnoException | undefined)?.code === 'ENOENT';

/** Runs one check and gives the exit code of the command. */
function check(step: string): number {
  const result = cargo(STEPS[step]);
  if (isMissing(result)) {
    console.error(`${NO_RUST}: server-rs was not checked (cargo ${step}).`);
    return process.env.CI ? 1 : 0;
  }
  if (result.error) console.error(result.error.message);
  // no status: cargo did not start, or was killed
  return result.status ?? 1;
}

/** Builds the server of one system and lays it in out/native/<system>/; gives the program's path. */
export function buildProgram(system: string, root = ROOT): string {
  const target = TARGETS[system];
  if (!target) throw new Error(`no server is built for ${system}: ${Object.keys(TARGETS).join(', ')}`);
  const windows = system.startsWith('win32');
  // a CI's toolchain has this computer's target alone
  if (process.env.CI) spawnSync(process.env.RUSTUP || 'rustup', ['target', 'add', target], { stdio: 'inherit' });
  // away from Windows, its SDK comes through cargo-xwin (cargo install cargo-xwin)
  const through = windows && process.platform !== 'win32' ? ['xwin'] : [];
  const env = system.startsWith('darwin') ? { ...process.env, MACOSX_DEPLOYMENT_TARGET: MACOS_MIN } : process.env;
  const result = cargo([...through, 'build', '--release', '--locked', ...MANIFEST, '--target', target], env);
  if (isMissing(result)) throw new Error(`${NO_RUST}: the server cannot be built.`);
  if (result.status !== 0) throw new Error(`cargo could not build the server for ${system} (target ${target})`);
  const name = windows ? 'atrium-server.exe' : 'atrium-server';
  const folder = path.join(root, 'out', 'native', system);
  mkdirSync(folder, { recursive: true });
  // a new file: macOS keeps what it knew of a signed program written over
  rmSync(path.join(folder, name), { force: true });
  copyFileSync(path.join(process.env.CARGO_TARGET_DIR || path.join(ROOT, 'server-rs', 'target'), target, 'release', name), path.join(folder, name));
  return path.join(folder, name);
}

/** The server alone, for a computer without the app: the program, the pages, the adapter of Codex and the licences. */
export function archive(system: string, root = ROOT): string {
  const pages = path.join(root, 'dist');
  if (!existsSync(path.join(pages, 'index.html'))) throw new Error('no pages to put in the archive: npm run build first.');
  const { version } = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8')) as { version: string };
  const name = `atrium-server-${version}-${system.replace('darwin', 'macos')}`;
  const program = buildProgram(system, root);
  const staged = mkdtempSync(path.join(os.tmpdir(), 'atrium-server-'));
  try {
    const folder = path.join(staged, name);
    mkdirSync(folder);
    const adapter = path.join(root, 'node_modules', '@agentclientprotocol', 'codex-acp');
    copyFileSync(program, path.join(folder, path.basename(program)));
    chmodSync(path.join(folder, path.basename(program)), 0o755);
    cpSync(pages, path.join(folder, 'dist'), { recursive: true });
    copyFileSync(path.join(adapter, 'dist', 'index.js'), path.join(folder, 'codex-acp.mjs'));
    copyFileSync(path.join(adapter, 'LICENSE'), path.join(folder, 'codex-acp.LICENSE'));
    copyFileSync(path.join(root, 'LICENSE'), path.join(folder, 'LICENSE'));
    mkdirSync(path.join(root, 'release'), { recursive: true });
    const file = path.join(root, 'release', `${name}.tar.gz`);
    // COPYFILE_DISABLE: macOS's tar would add a ._ file beside each one that carries attributes
    const packed = spawnSync('/usr/bin/tar', ['-czf', file, '-C', staged, name], { stdio: 'inherit', env: { ...process.env, COPYFILE_DISABLE: '1' } });
    if (packed.status !== 0) throw new Error(`tar could not write ${file}`);
    return file;
  } finally {
    rmSync(staged, { recursive: true, force: true });
  }
}

/** electron-builder calls this before it packages each system. */
export default async function beforePack(context: { electronPlatformName: string; arch: number; packager: { projectDir: string } }): Promise<void> {
  buildProgram(`${context.electronPlatformName}-${ARCHS[context.arch]}`, context.packager.projectDir);
}

function run(step: string, system = `${process.platform}-${process.arch}`): number {
  if (Object.hasOwn(STEPS, step)) return check(step);
  if (step !== 'app' && step !== 'archive') {
    console.error(`node scripts/server-rs.ts ${[...Object.keys(STEPS), 'app', 'archive'].join('|')}`);
    return 2;
  }
  try {
    console.log(step === 'app' ? buildProgram(system) : archive(system));
    return 0;
  } catch (error) {
    console.error((error as Error).message);
    return 1;
  }
}

// run as a command, not loaded by electron-builder or a test
if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = run(process.argv[2] ?? '', process.argv[3]);
