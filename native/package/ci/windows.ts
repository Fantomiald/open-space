// The Windows steps of CI, one command a step so that a red run names it: `picture` in .github/workflows/ci.yml, the
// others in package.yml. Logs, pictures and what was compared stay in release/native-ci/windows, kept by the run.
//
//   node native/package/ci/windows.ts picture   the window drawn without a screen, on a throwaway Snowkite
//   node native/package/ci/windows.ts old       the last published Snowkite installed, given made up data, run once
//   node native/package/ci/windows.ts over      the installer of this checkout run silently over it, restarting the app
//   node native/package/ci/windows.ts run       the new app started, its window and server seen, stopped
//   node native/package/ci/windows.ts compare   what the published app had is still there, and was carried over
//
// All but `picture` install Snowkite and write in %APPDATA%: they only run on a GitHub runner with no Snowkite there.
import { type ChildProcess, spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { closeSync, copyFileSync, existsSync, mkdirSync, openSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { seed } from '../../../scripts/bench/seed.ts';

const ROOT = path.join(import.meta.dirname, '..', '..', '..');
const RESULTS = path.join(ROOT, 'release', 'native-ci', 'windows');
/** the made up data, the same folder for every step */
const DATA = path.join(process.env.RUNNER_TEMP ?? os.tmpdir(), 'snowkite-ci-data');
const OFFICE = path.join(DATA, 'office');
/** the origin the Local Storage of the fixtures was written under (native/app/src/desktop/old_data/fixtures) */
const PORT = 4291;
const REPOSITORY = 'Fantomiald/snowkite';
/** what the published app may be called: Atrium up to 2.14 */
const APPS = ['Snowkite', 'Atrium'];
/** the one file of the installed app's folder the new one may write again: the keys, sealed by the server */
const MAY_CHANGE = new Set(['keys-vault.json']);

type Sums = Record<string, { size: number; sum: string }>;
export interface Kept { userData: Sums; logs: Sums; sessions: string[] }

const sum = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex');

function sums(folder: string): Sums {
  if (!existsSync(folder)) return {};
  const files = readdirSync(folder, { recursive: true, encoding: 'utf8' }).filter((file) => statSync(path.join(folder, file)).isFile());
  return Object.fromEntries(files.map((file) => {
    const bytes = readFileSync(path.join(folder, file));
    return [file.replaceAll('\\', '/'), { size: bytes.length, sum: sum(bytes) }];
  }));
}

function sessionIds(office: string): string[] {
  const file = path.join(office, 'sessions.json');
  if (!existsSync(file)) return [];
  return (JSON.parse(readFileSync(file, 'utf8')) as { sessions: { id: string }[] }).sessions.map((each) => each.id);
}

/** What the installed app has, to be found again. Throws when there is nothing: an empty comparison must not pass. */
export function keep(userData: string, office: string): Kept {
  const kept = { userData: sums(userData), logs: sums(path.join(office, 'logs')), sessions: sessionIds(office) };
  if (!Object.keys(kept.userData).length || !kept.sessions.length) throw new Error(`nothing to compare in ${userData} and ${office}`);
  return kept;
}

/** What of `kept` is no longer there, one line each: a file changed or gone, a session, a conversation rewritten. */
export function losses(kept: Kept, userData: string, office: string): string[] {
  const now = sums(userData);
  const files = Object.entries(kept.userData).flatMap(([file, before]) => {
    if (!now[file]) return [`the installed app's folder: ${file} is gone`];
    return now[file].sum === before.sum || MAY_CHANGE.has(file) ? [] : [`the installed app's folder: ${file} was changed`];
  });
  const ids = new Set(sessionIds(office));
  const sessions = kept.sessions.filter((id) => !ids.has(id)).map((id) => `the session ${id} is gone`);
  // a conversation only grows: what it had is still how it starts
  const logs = Object.entries(kept.logs).flatMap(([file, before]) => {
    const full = path.join(office, 'logs', file);
    const same = existsSync(full) && sum(readFileSync(full).subarray(0, before.size)) === before.sum;
    return same ? [] : [`the conversation logs/${file} no longer starts as it did`];
  });
  return [...files, ...sessions, ...logs];
}

const system32 = (program: string) => path.join(process.env.SystemRoot ?? String.raw`C:\Windows`, 'System32', program);
const variable = (name: string) => {
  const value = process.env[name];
  if (!value) throw new Error(`${name} is not set`);
  return value;
};
const userDataFolder = () => path.join(variable('APPDATA'), 'open-space');
const newFolder = () => path.join(variable('APPDATA'), 'Snowkite');
const appEnv = () => ({ ...process.env, PORT: String(PORT), OFFICE_DIR: OFFICE, OFFICE_ROOTS: path.join(DATA, 'work') });

function run(program: string, args: string[], minutes: number, env = process.env) {
  const done = spawnSync(program, args, { cwd: ROOT, stdio: 'inherit', env, timeout: minutes * 60_000 });
  if (done.error) throw new Error(`${path.basename(program)} could not run: ${done.error.message}`);
  if (done.status !== 0) throw new Error(`${path.basename(program)} failed (${done.status ?? done.signal})`);
}

/** A PowerShell script, `value` given in $env:SNOWKITE_VALUE so that nothing needs quoting. */
function powershell(script: string, value: string): string {
  const done = spawnSync(system32(String.raw`WindowsPowerShell\v1.0\powershell.exe`), ['-NoProfile', '-NonInteractive', '-Command', script], { encoding: 'utf8', env: { ...process.env, SNOWKITE_VALUE: value }, timeout: 60_000 });
  if (done.status !== 0) throw new Error(`PowerShell failed (${done.status ?? done.signal}): ${done.stderr}`);
  return done.stdout.trim();
}

/** The programs that run from `folder`, by name. */
const runningFrom = (folder: string) => powershell('Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($env:SNOWKITE_VALUE + "\\", "OrdinalIgnoreCase") } | ForEach-Object Name', folder).split(/\s+/).filter(Boolean);

const hasWindow = () => powershell('@(Get-Process -Name Snowkite,Atrium -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 }).Count', '') !== '0';

/** A picture of the runner's screen: kept to be looked at, no step fails for want of it. */
function screen(name: string) {
  try {
    powershell('Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $at = [System.Windows.Forms.SystemInformation]::VirtualScreen; $picture = New-Object System.Drawing.Bitmap $at.Width, $at.Height; [System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($at.Left, $at.Top, 0, 0, $picture.Size); $picture.Save($env:SNOWKITE_VALUE)', path.join(RESULTS, name));
  } catch (error) {
    console.log(`no picture of the screen: ${(error as Error).message}`);
  }
}

function listens(port: number): Promise<boolean> {
  return new Promise((resolve) => {
    const socket = net.connect(port, '127.0.0.1');
    socket.setTimeout(1000, () => { socket.destroy(); resolve(false); });
    socket.on('connect', () => { socket.destroy(); resolve(true); });
    socket.on('error', () => resolve(false));
  });
}

/** `probe` tried until it is true; after `seconds`, the step fails saying what did not come. */
async function until(what: string, seconds: number, probe: () => boolean | Promise<boolean>) {
  const end = Date.now() + seconds * 1000;
  while (!await probe()) {
    if (Date.now() > end) throw new Error(`not after ${seconds} s: ${what}`);
    await sleep(500);
  }
}

/** Where the installer put the app: the folder that holds its uninstaller. */
function installFolder(): string {
  const programs = path.join(variable('LOCALAPPDATA'), 'Programs');
  const found = readdirSync(programs).map((name) => path.join(programs, name)).filter((folder) => APPS.some((app) => existsSync(path.join(folder, `Uninstall ${app}.exe`))));
  if (found.length !== 1) throw new Error(`one installed Snowkite was expected under ${programs}, found ${found.length}`);
  return found[0];
}

/** The program of the app in `folder`, whichever name it has. */
function program(folder: string): string {
  const found = APPS.filter((app) => existsSync(path.join(folder, `${app}.exe`)));
  if (found.length !== 1) throw new Error(`one app was expected in ${folder}, found ${found.join(', ') || 'none'}`);
  return `${found[0]}.exe`;
}

function installer(folder: string): string {
  const found = readdirSync(folder).filter((name) => APPS.some((app) => name.startsWith(`${app}-Setup-`)) && name.endsWith('-x64.exe'));
  if (found.length !== 1) throw new Error(`one installer was expected in ${folder}, found ${found.join(', ') || 'none'}`);
  return path.join(folder, found[0]);
}

/** The installed app started as its shortcut does, its output in `name`.log, once its server listens. */
async function start(folder: string, name: string): Promise<ChildProcess> {
  const log = openSync(path.join(RESULTS, `${name}.log`), 'w');
  const app = spawn(path.join(folder, program(folder)), [], { detached: true, stdio: ['ignore', log, log], env: appEnv() });
  closeSync(log);
  app.unref();
  await until(`${name}: the app's server on port ${PORT}`, 90, () => {
    if (app.exitCode !== null) throw new Error(`${name}: the app stopped by itself (${app.exitCode})`);
    return listens(PORT);
  });
  await until(`${name}: a window of the app`, 60, hasWindow);
  return app;
}

/** `all`: with what it started. Without, the server has to leave by itself once its app is gone. */
async function stop(folder: string, all: boolean) {
  run(system32('taskkill.exe'), ['/F', ...(all ? ['/T'] : []), '/IM', program(folder)], 1);
  await until('the app and its server gone', 60, async () => runningFrom(folder).length === 0 && !await listens(PORT));
}

/** What the native app did not take over, in its folder, of the values the fixtures gave the published app. */
export function carried(folder: string): string[] {
  const file = path.join(folder, 'preferences.json');
  if (!existsSync(file)) return ['nothing was carried over: no preferences.json in %APPDATA%\\Snowkite'];
  const kept = JSON.parse(readFileSync(file, 'utf8')) as Record<string, unknown>;
  return Object.entries({ 'poste:listWidth': 320, 'poste:sound': false }).filter(([key, value]) => kept[key] !== value).map(([key, value]) => `${key} is ${JSON.stringify(kept[key])}, not ${JSON.stringify(value)}`);
}

/** Whether the published app works in the folder it was given: the Electron one writes there when it starts, a native
 *  one takes what it needs to its own folder. */
export function inUse(userData: string, native: string): boolean {
  return existsSync(path.join(userData, 'Local State')) || carried(native).length === 0;
}

async function picture() {
  const serve = spawn(process.execPath, [path.join(ROOT, 'native', 'tools', 'serve.ts'), '130'], { cwd: ROOT, stdio: ['ignore', 'pipe', 'inherit'] });
  try {
    let said = '';
    serve.stdout.on('data', (chunk: Buffer) => { said += chunk.toString(); });
    await until('the throwaway server', 180, () => {
      if (serve.exitCode !== null) throw new Error(`the throwaway server stopped (${serve.exitCode})`);
      return said.includes('SNOWKITE_PAIR=');
    });
    const pair = /SNOWKITE_PAIR='([^']+)'/.exec(said)![1];
    const tree = path.join(RESULTS, 'window-tree.json');
    run(process.env.CARGO || 'cargo', ['run', '--locked', '--manifest-path', path.join(ROOT, 'native', 'Cargo.toml'), '-p', 'snowkite-rune', '--features', 'tooling', '--', '--shot', path.join(RESULTS, 'window.png'), '--tree', tree, '--after', '8'], 30, { ...process.env, SNOWKITE_PAIR: pair });
    // a picture of an empty window is a picture too
    if (!readFileSync(tree, 'utf8').includes('work, part')) throw new Error(`no session of the server is in the window (${tree})`);
  } finally {
    if (process.platform === 'win32') spawnSync(system32('taskkill.exe'), ['/pid', String(serve.pid), '/T', '/F']);
    else serve.kill('SIGTERM');
  }
}

/** The folder of the published app, made up: its files are in one JSON, each in base64 (old_data/fixtures/write.cjs). */
export function lay(userData: string) {
  const kept = path.join(ROOT, 'native', 'app', 'src', 'desktop', 'old_data', 'fixtures', 'electron-user-data.json');
  for (const [file, bytes] of Object.entries(JSON.parse(readFileSync(kept, 'utf8')) as Record<string, string>)) {
    const to = path.join(userData, file);
    mkdirSync(path.dirname(to), { recursive: true });
    writeFileSync(to, Buffer.from(bytes, 'base64'));
  }
}

async function old() {
  if (existsSync(userDataFolder())) throw new Error(`${userDataFolder()} is there already: this step never writes over a Snowkite in use`);
  const folder = path.join(DATA, 'published');
  rmSync(DATA, { recursive: true, force: true });
  seed(DATA, 130);
  // eslint-disable-next-line sonarjs/no-os-command-from-path -- the runner's own gh
  run('gh', ['release', 'download', '--repo', REPOSITORY, '--pattern', '*-Setup-*-x64.exe', '--dir', folder], 5);
  run(installer(folder), ['/S'], 5);
  const app = installFolder();
  lay(userDataFolder());
  await start(app, 'published');
  // the folder this step filled is the one the published app uses
  await until('the published app using its folder', 60, () => inUse(userDataFolder(), newFolder()));
  await sleep(5000);
  screen('published.png');
  await stop(app, true);
}

async function over() {
  const app = installFolder();
  const kept = keep(userDataFolder(), OFFICE);
  writeFileSync(path.join(RESULTS, 'kept.json'), JSON.stringify(kept, null, 1));
  // as an update asked with a restart runs it: the installer then starts the app itself, with --updated
  run(installer(path.join(ROOT, 'release', 'native', 'win')), ['--updated', '/S', '--force-run'], 5, appEnv());
  await until('the server of the app the installer started', 90, () => listens(PORT));
  await until('a window of the app the installer started', 60, hasWindow);
  screen('restarted.png');
  await stop(app, true);
  const resources = path.join(app, 'resources');
  const wrong = ['snowkite-server.exe', 'snowkite-dictation.exe', 'onnxruntime.dll', 'sherpa-onnx-c-api.dll', path.join('dist', 'index.html')].filter((file) => !existsSync(path.join(resources, file))).map((file) => `resources/${file} is not there`);
  if (existsSync(path.join(resources, 'app.asar'))) wrong.push('resources/app.asar of the published app is still there');
  if (installFolder() !== app) wrong.push('the new app was installed elsewhere');
  fail([...wrong, ...losses(kept, userDataFolder(), OFFICE)]);
}

async function startAndStop() {
  const app = installFolder();
  await start(app, 'new');
  await until('what the published app kept, carried over', 60, () => carried(newFolder()).length === 0);
  await sleep(5000);
  screen('new.png');
  if (!runningFrom(app).includes('snowkite-server.exe')) throw new Error('the server is not the one the app ships');
  await stop(app, false);
}

function compare() {
  const kept = JSON.parse(readFileSync(path.join(RESULTS, 'kept.json'), 'utf8')) as Kept;
  const missing = ['window.json', 'out-windows.json'].filter((file) => !existsSync(path.join(newFolder(), file))).map((file) => `${file} was not carried over`);
  const preferences = path.join(newFolder(), 'preferences.json');
  if (existsSync(preferences)) copyFileSync(preferences, path.join(RESULTS, 'preferences.json'));
  fail([...losses(kept, userDataFolder(), OFFICE), ...missing, ...carried(newFolder())]);
  console.log(`still there: ${Object.keys(kept.userData).length} files of the published app, ${kept.sessions.length} sessions, ${Object.keys(kept.logs).length} conversations`);
}

function fail(told: string[]) {
  if (told.length) throw new Error(told.join('\n'));
}

async function main(step: string) {
  const steps: Record<string, () => unknown> = { picture, old, over, run: startAndStop, compare };
  if (!Object.hasOwn(steps, step)) throw new Error(`node native/package/ci/windows.ts ${Object.keys(steps).join('|')}`);
  if (step !== 'picture' && (process.platform !== 'win32' || process.env.GITHUB_ACTIONS !== 'true')) throw new Error(`${step} installs Snowkite and writes in %APPDATA%: it only runs on a GitHub runner`);
  mkdirSync(RESULTS, { recursive: true });
  try {
    await steps[step]();
  } catch (error) {
    // what was on the screen when it failed: the app is still there, nothing was stopped yet
    if (step !== 'picture') screen(`failed-${step}.png`);
    throw error;
  } finally {
    // whatever happened, the server's own words are kept
    const log = path.join(OFFICE, 'server.log');
    if (step !== 'picture' && existsSync(log)) copyFileSync(log, path.join(RESULTS, `server-after-${step}.log`));
  }
}

if (import.meta.main) {
  main(process.argv[2] ?? '').catch((error: unknown) => {
    console.error(`FAILED at the step '${process.argv[2]}': ${error instanceof Error ? error.message : error}`);
    process.exit(1);
  });
}
