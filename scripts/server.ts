// The server (server/, in Rust) for the npm commands: its checks and tests, its start, and its release builds.
//
//   node scripts/server.ts clippy|fmt|test
//   node scripts/server.ts test <filter>         only the Rust unit tests whose name holds <filter>
//   node scripts/server.ts contract              contract/ on the program built here (after npm run build)
//   node scripts/server.ts start [--open]        the server from the sources, built in preview (`npm start`)
//   node scripts/server.ts app [<system>]        the program the app ships, in out/native/<system>/
//   node scripts/server.ts archive [<system>]    the server alone, in release/ (after npm run build)
//
// The server's workspace holds snowkite-dictation too, linked with libraries scripts/speech-engines.mjs fetches.
//
// <system> is darwin, win32 or linux, then -x64 or -arm64: this computer's when left out. scripts/package-native.ts
// builds and lays the app's program with the functions of this file.
//
// `develop` is `npm run dev`'s: the server, built and started again when its sources change.
//
// Without Rust the checks say so in one line and let the other checks go on, but fail under CI, where nothing may pass
// unchecked. A build fails.
import { type ChildProcess, spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { chmodSync, copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, watch } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { prepareBuild, shareLibraries } from './build-cache.ts';
import './compiler-slots.ts';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const MANIFEST = ['--manifest-path', fileURLToPath(new URL('../server/Cargo.toml', import.meta.url))];
const STEPS: Record<string, string[]> = {
  clippy: ['clippy', ...MANIFEST, '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings'],
  fmt: ['fmt', ...MANIFEST, '--all', '--check'],
  test: ['test', ...MANIFEST, '--workspace', '--locked'],
};
/** the system this runs on, named as <system> above */
const HERE = `${process.platform}-${process.arch}`;
/** cargo's name for each system, as Node and electron-builder name it */
const TARGETS: Record<string, string> = {
  'darwin-arm64': 'aarch64-apple-darwin',
  'darwin-x64': 'x86_64-apple-darwin',
  'win32-arm64': 'aarch64-pc-windows-msvc',
  'win32-x64': 'x86_64-pc-windows-msvc',
  'linux-arm64': 'aarch64-unknown-linux-gnu',
  'linux-x64': 'x86_64-unknown-linux-gnu',
};
/** the oldest macOS the server alone runs on */
const MACOS_MIN = '12.0';
const NO_RUST = 'Rust is not installed (https://rustup.rs)';

// CARGO: the variable cargo itself sets, to name another one than the first of the PATH
const cargo = (args: string[], env = process.env, stdio: 'inherit' | 'ignore' = 'inherit') => spawnSync(process.env.CARGO || 'cargo', args, { stdio, env });
const isMissing = (result: ReturnType<typeof cargo>) => (result.error as NodeJS.ErrnoException | undefined)?.code === 'ENOENT';

/**
 * What scripts/speech-engines.mjs gives, fetched if it is not there yet: the folder of the speech libraries of a system,
 * or the file of the notices.
 */
function fetchSpeech(asked: string, what: string): string {
  const found = spawnSync(process.execPath, [path.join(ROOT, 'scripts', 'speech-engines.mjs'), asked], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] });
  if (found.status !== 0) throw new Error(`${what} could not be fetched`);
  return found.stdout.trim();
}

const speechLibraries = (system: string) => fetchSpeech(system, `the speech libraries of ${system}`);

/** cargo's environment to build for `system`. Without Rust nothing is fetched. */
function withSpeech(system: string, env = process.env): NodeJS.ProcessEnv {
  if (isMissing(cargo(['--version'], env, 'ignore'))) return env;
  return { ...env, SHERPA_ONNX_LIB_DIR: speechLibraries(system) };
}

/** Runs one check and gives the exit code of the command. */
function check(step: string, filter: string[] = []): number {
  const compiles = step !== 'fmt';
  if (compiles) prepareBuild('server');
  const args = step === 'test' && filter.length ? ['test', ...MANIFEST, '--workspace', '--locked', '--lib', '--', ...filter] : STEPS[step];
  // the format of the sources needs no library
  const result = cargo(args, compiles ? withSpeech(HERE) : process.env);
  if (isMissing(result)) {
    console.error(`${NO_RUST}: server/ was not checked (cargo ${step}).`);
    return process.env.CI ? 1 : 0;
  }
  if (result.error) console.error(result.error.message);
  if (step === 'test' && result.status === 0) shareLibraries('server');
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
  const result = cargo([...through, 'build', '--release', '--locked', ...MANIFEST, '--workspace', '--target', target], withSpeech(system, env));
  if (isMissing(result)) throw new Error(`${NO_RUST}: the server cannot be built.`);
  if (result.status !== 0) throw new Error(`cargo could not build the server for ${system} (target ${target})`);
  const folder = path.join(root, 'out', 'native', system);
  mkdirSync(folder, { recursive: true });
  const laid = ['snowkite-server', 'snowkite-dictation'].map((each) => {
    const name = windows ? `${each}.exe` : each;
    // a new file: macOS keeps what it knew of a signed program written over
    rmSync(path.join(folder, name), { force: true });
    copyFileSync(path.join(process.env.CARGO_TARGET_DIR || path.join(ROOT, 'server', 'target'), target, 'release', name), path.join(folder, name));
    // the installer does not carry the Visual C++ runtime: .cargo/config.toml links it into the program
    if (windows && readFileSync(path.join(folder, name)).includes('VCRUNTIME140')) throw new Error(`${name} of ${system} asks for VCRUNTIME140.dll: build from the repository, whose .cargo/config.toml links it in.`);
    return path.join(folder, name);
  });
  return laid[0]!;
}

/**
 * What the server alone needs for the iOS simulators, which only a Mac with Apple Silicon runs: the script the computer's
 * own Node runs, serve-sim's middleware and native module, and the ws it asks for (as the app ships them, see
 * electron-builder.yml).
 */
function addSimulators(root: string, folder: string) {
  copyFileSync(path.join(root, 'native', 'package', 'simulator-host.mjs'), path.join(folder, 'simulator-host.mjs'));
  copyFileSync(path.join(root, 'native', 'package', 'licenses', 'serve-sim.LICENSE'), path.join(folder, 'serve-sim.LICENSE'));
  for (const file of ['serve-sim/package.json', 'serve-sim/dist/middleware.js', 'serve-sim/dist/native', 'serve-sim/dist/simduo', 'ws/package.json', 'ws/index.js', 'ws/wrapper.mjs', 'ws/lib']) {
    cpSync(path.join(root, 'node_modules', file), path.join(folder, 'node_modules', file), { recursive: true });
  }
}

/**
 * What hears what is dictated: snowkite-dictation as built beside `program`, the two libraries it is linked with and looks
 * for beside itself, and their licences.
 */
function addDictation(root: string, folder: string, system: string, program: string) {
  const windows = system.startsWith('win32');
  const name = windows ? 'snowkite-dictation.exe' : 'snowkite-dictation';
  copyFileSync(path.join(path.dirname(program), name), path.join(folder, name));
  chmodSync(path.join(folder, name), 0o755);
  const libraries = speechLibraries(system);
  const suffix = system.startsWith('darwin') ? 'dylib' : 'so';
  for (const each of ['onnxruntime', 'sherpa-onnx-c-api']) {
    const library = windows ? `${each}.dll` : `lib${each}.${suffix}`;
    copyFileSync(path.join(libraries, library), path.join(folder, library));
  }
  for (const licence of ['sherpa-onnx.LICENSE', 'onnxruntime.LICENSE']) {
    copyFileSync(path.join(root, 'native', 'package', 'licenses', licence), path.join(folder, licence));
  }
  copyFileSync(fetchSpeech('notices', 'the notices of ONNX Runtime'), path.join(folder, 'onnxruntime.ThirdPartyNotices.txt'));
}

/**
 * Lays the server in `folder` with everything it looks for beside itself: the built pages, the adapter of Codex, what
 * hears what is dictated, and the script the computer's own Node runs with its modules. The app and the server alone hold
 * the same.
 */
export function layBeside(folder: string, program: string, pages: string, system: string, root = ROOT) {
  if (!existsSync(path.join(pages, 'index.html'))) throw new Error(`no built pages in ${pages}: npm run build first.`);
  mkdirSync(folder, { recursive: true });
  const adapter = path.join(root, 'node_modules', '@agentclientprotocol', 'codex-acp');
  const laid = path.join(folder, path.basename(program));
  copyFileSync(program, laid);
  chmodSync(laid, 0o755);
  cpSync(pages, path.join(folder, 'dist'), { recursive: true });
  copyFileSync(path.join(adapter, 'dist', 'index.js'), path.join(folder, 'codex-acp.mjs'));
  copyFileSync(path.join(adapter, 'LICENSE'), path.join(folder, 'codex-acp.LICENSE'));
  if (system === 'darwin-arm64') addSimulators(root, folder);
  addDictation(root, folder, system, program);
}

/** The server alone, for a computer without the app: the program, what it looks for beside itself and the licences. */
export function archive(system: string, root = ROOT): string {
  const pages = path.join(root, 'dist');
  // said before the long build
  if (!existsSync(path.join(pages, 'index.html'))) throw new Error('no pages to put in the archive: npm run build first.');
  const { version } = JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8')) as { version: string };
  const name = `snowkite-server-${version}-${system.replace('darwin', 'macos')}`;
  const program = buildProgram(system, root);
  const staged = mkdtempSync(path.join(os.tmpdir(), 'snowkite-server-'));
  try {
    const folder = path.join(staged, name);
    layBeside(folder, program, pages, system, root);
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

const PROGRAM = process.platform === 'win32' ? 'snowkite-server.exe' : 'snowkite-server';

/** Where `cargo build` leaves the program of this computer. */
const builtHere = (profile: 'debug' | 'preview', name = PROGRAM) => path.join(process.env.CARGO_TARGET_DIR || path.join(ROOT, 'server', 'target'), profile, name);

const SIGNALS = ['SIGINT', 'SIGTERM', 'SIGHUP'] as const;

/**
 * Builds the server for this computer: the program's path, else the exit code of a cargo that could not (null: Rust is
 * not installed).
 */
export function buildHere(profile: 'debug' | 'preview' = 'debug'): string | number | null {
  let env: NodeJS.ProcessEnv;
  try {
    env = withSpeech(HERE);
  } catch (error) {
    console.error((error as Error).message);
    return 1;
  }
  if (profile === 'debug') prepareBuild('server');
  const result = cargo(['build', ...(profile === 'preview' ? ['--profile', 'preview'] : []), '--locked', ...MANIFEST, '--workspace'], env);
  if (isMissing(result)) return null;
  if (result.error) console.error(result.error.message);
  return result.status === 0 ? builtHere(profile) : (result.status ?? 1);
}

/** `npm start`: builds the server and runs it, ending as it ends. */
async function start(args: string[]): Promise<number> {
  const program = buildHere('preview');
  if (program === null) console.error(`${NO_RUST}: the server cannot be built.`);
  if (typeof program !== 'string') return program ?? 1;
  // set before the server says anything: a signal that comes as it starts must not end this process alone
  for (const signal of SIGNALS) process.on(signal, () => { if (process.platform !== 'win32') server.kill(signal); });
  const server = spawn(program, args, { stdio: 'inherit' });
  // asked to end, the server is asked too, and waited for while it saves its sessions. Windows has no such signal to
  // pass on: Ctrl+C reaches both
  const [code] = await once(server, 'exit') as [number | null];
  return code ?? 1;
}

/** contract/mcp.test.ts gives the server a proxy through its environment: Node reads that from 22.21 on. */
export function runsContract(node: string): boolean {
  return node.localeCompare('22.21.0', 'en', { numeric: true }) >= 0;
}

/** contract/ on the program built here, or on the one SNOWKITE_SERVER_CMD names. */
function contract(): number {
  // the stand-ins are scripts Windows does not run as they are, and the tests expect the paths and file modes of Unix
  if (process.platform === 'win32') {
    console.error('contract/ is not run on Windows yet.');
    return 0;
  }
  if (!runsContract(process.versions.node)) {
    console.error(`contract/ needs Node 22.21 or later (this is ${process.versions.node}): it was not run.`);
    return 0;
  }
  const command = process.env.SNOWKITE_SERVER_CMD || buildHere();
  if (command === null) {
    console.error(`${NO_RUST}: contract/ was not run.`);
    return process.env.CI ? 1 : 0;
  }
  if (typeof command !== 'string') return command;
  const tests = spawnSync(process.execPath, ['--test', 'contract/**/*.test.ts'], { cwd: ROOT, stdio: 'inherit', env: { ...process.env, SNOWKITE_SERVER_CMD: command } });
  return tests.status ?? 1;
}

const SOURCES = ['server/src', 'server/common/src', 'server/coding/src', 'server/drivers/src', 'server/flows/src', 'server/shared/src', 'shared'].map((folder) => path.join(ROOT, folder));
/** what the program is made of; shared/ holds the page's TypeScript too */
const COMPILED = /\.(rs|json|toml|applescript)$/;

/**
 * `npm run dev`: the server, started again each time its sources change. While they do not compile, the last one that
 * did goes on.
 */
export function develop(folders = SOURCES) {
  let server: ChildProcess | undefined;
  let building: ChildProcess | undefined;
  let stopped = false;
  let queued = false;
  let work = Promise.resolve();
  let timer: NodeJS.Timeout | undefined;

  const end = async () => {
    if (!server || server.exitCode !== null || server.signalCode !== null) return;
    const gone = once(server, 'exit');
    server.kill('SIGTERM');
    await gone;
  };
  const compile = () => new Promise<boolean>((resolve) => {
    // a fetch that fails rejects: restart says why, and the next change tries again
    building = spawn(process.env.CARGO || 'cargo', ['build', '--locked', ...MANIFEST, '--workspace'], { stdio: 'inherit', env: withSpeech(HERE) });
    building.on('error', (error) => {
      console.error((error as NodeJS.ErrnoException).code === 'ENOENT' ? `${NO_RUST}: the server cannot be built.` : error.message);
      resolve(false);
    });
    building.on('exit', (code) => resolve(code === 0));
  });
  const restart = async () => {
    queued = false;
    if (stopped || !await compile() || stopped) return;
    await end();
    let program = builtHere('debug');
    // Windows keeps a running program from being written over: a copy runs
    if (process.platform === 'win32') {
      program = builtHere('debug', `dev-${PROGRAM}`);
      copyFileSync(builtHere('debug'), program);
    }
    if (stopped) return;
    server = spawn(program, ['--dev'], { stdio: 'inherit' });
    server.on('error', (error) => console.error(error.message));
  };
  const rebuild = () => {
    if (queued) return;
    queued = true;
    work = work.then(restart).catch((error: unknown) => console.error((error as Error).message));
  };
  const watchers = folders.map((folder) => watch(folder, { recursive: true }, (_, file) => {
    if (file && !COMPILED.test(file)) return;
    clearTimeout(timer);
    timer = setTimeout(rebuild, 100);
  }));
  rebuild();

  return {
    async stop() {
      stopped = true;
      for (const watcher of watchers) watcher.close();
      clearTimeout(timer);
      building?.kill();
      await work;
      await end();
    },
  };
}

async function run(step: string, rest: string[]): Promise<number> {
  if (Object.hasOwn(STEPS, step)) {
    try {
      return check(step, rest);
    } catch (error) {
      console.error((error as Error).message);
      return 1;
    }
  }
  if (step === 'start') return start(rest);
  if (step === 'contract') return contract();
  if (step !== 'app' && step !== 'archive') {
    console.error(`node scripts/server.ts ${[...Object.keys(STEPS), 'contract', 'start', 'app', 'archive'].join('|')}`);
    return 2;
  }
  const system = rest[0] ?? HERE;
  try {
    console.log(step === 'app' ? buildProgram(system) : archive(system));
    return 0;
  } catch (error) {
    console.error((error as Error).message);
    return 1;
  }
}

// run as a command, not loaded by the packaging script or a test
if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = await run(process.argv[2] ?? '', process.argv.slice(3));
