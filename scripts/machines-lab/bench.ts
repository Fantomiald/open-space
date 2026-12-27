// The lab itself: two Linux containers on a network of their own, the machine and a throwaway laptop, both from this
// checkout, linked. What this computer keeps of it is in one folder under the temporary one.
import { execFile, spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { once } from 'node:events';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { setTimeout as sleep } from 'node:timers/promises';
import { promisify } from 'node:util';
import { openPage } from './page.ts';

const CHECKOUT = path.join(import.meta.dirname, '..', '..');
const NAME = 'box.example.ts.net';
/** what a data folder says once past the welcome (the server's `ONBOARDING`) */
const ONBOARDING = 2;
/** the machine's container, the image and the network, one per checkout: two copies of the code do not share a lab */
export const BOX = `snowkite-lab-${createHash('sha256').update(CHECKOUT).digest('hex').slice(0, 8)}`;
export const FOLDER = path.join(os.tmpdir(), BOX);
const LAPTOP = `${BOX}-laptop`;
const STATE = path.join(FOLDER, 'state.json');

interface State { port: number }

const exec = promisify(execFile);
/** the docker of the caller's PATH, as a full path */
const DOCKER = (process.env.PATH ?? '').split(path.delimiter).map((folder) => path.resolve(folder, 'docker')).find(existsSync) ?? path.join(os.devNull, 'docker');
export const reason = (error: unknown) => (error instanceof Error ? error.message : String(error));

export async function docker(...args: string[]) {
  const { stdout } = await exec(DOCKER, args, { timeout: 60_000, maxBuffer: 256_000_000 });
  return stdout;
}
export const inBox = (...args: string[]) => docker('exec', BOX, ...args);

export const hasDocker = () => docker('version').then(() => true, () => false);

function state(): State {
  try {
    return JSON.parse(readFileSync(STATE, 'utf8')) as State;
  } catch {
    throw new Error('the lab is not up: node scripts/machines-lab/run.ts up');
  }
}
const keep = (value: State) => writeFileSync(STATE, JSON.stringify(value), { mode: 0o600 });
const secret = async () => (await docker('exec', LAPTOP, 'cat', '/data/secret')).trim();
export const link = async () => `http://127.0.0.1:${state().port}/pair?secret=${await secret()}`;
/** A page of the laptop. */
export const page = async (thread?: Parameters<typeof openPage>[2]) => openPage(state().port, await secret(), thread);

async function freePort() {
  const probe = net.createServer().listen(0, '127.0.0.1');
  await once(probe, 'listening');
  const { port } = probe.address() as net.AddressInfo;
  probe.close();
  return port;
}

/** Tries until it works, for at most `seconds`. */
async function retry<T>(what: string, seconds: number, attempt: () => Promise<T>): Promise<T> {
  const end = Date.now() + seconds * 1000;
  for (;;) {
    try {
      return await attempt();
    } catch (error) {
      if (Date.now() > end) throw new Error(`${what} did not come up in ${seconds} s: ${reason(error)}`);
      await sleep(300);
    }
  }
}

export async function startLaptop() {
  const { port } = state();
  await docker('start', LAPTOP);
  await retry('the laptop', 30, async () => {
    if ((await docker('inspect', '-f', '{{.State.Running}}', LAPTOP)).trim() !== 'true') throw new Error(await docker('logs', '--tail', '30', LAPTOP));
    await fetch(`http://127.0.0.1:${port}/`, { signal: AbortSignal.timeout(1000) });
    await secret();
  });
}

/** Asked to end, as `tailscale` and the rest of a computer would: the server's own shutdown gives up after 10 s. */
export async function stopLaptop() {
  await docker('stop', '-t', '12', LAPTOP);
}

/** The network between the two, each way on its own: `out` is what the machine sends. */
export async function cut(...ways: ('out' | 'in')[]) {
  state();
  const rules = { out: ['OUTPUT', '--sport'], in: ['INPUT', '--dport'] } as const;
  for (const way of ways.length ? ways : ['out', 'in'] as const) {
    const [chain, side] = rules[way];
    await docker('exec', '--privileged', BOX, 'iptables', '-A', chain, '-p', 'tcp', side, '443', '-j', 'DROP');
  }
}

export async function back() {
  state();
  await docker('exec', '--privileged', BOX, 'iptables', '-F');
}

/** The laptop's server stopped and started, on the same ports with the same data. */
export async function restart() {
  await stopLaptop();
  await startLaptop();
}

/** `npm run machine -- link` on the machine, its address pasted in the laptop, the digits compared, then yes. */
async function pair() {
  await inBox('snowkite-server', 'machine', 'on');
  const command = spawn(DOCKER, ['exec', '-i', BOX, 'snowkite-server', 'machine', 'link'], { stdio: ['pipe', 'pipe', 'inherit'] });
  const desk = await page();
  try {
    let said = '';
    readline.createInterface({ input: command.stdout }).on('line', (line) => { said += `${line}\n`; });
    // the question has no end of line
    let asked = false;
    command.stdout.on('data', (chunk: Buffer) => { asked ||= chunk.toString().includes('Link it?'); });
    const address = await desk.until('the machine to print its address', 30, () => /https:\S+\/computer#\S+/.exec(said)?.[0]);
    desk.send({ t: 'machineLink', address });
    const code = await desk.until('the 6 digits on the laptop', 30, () => {
      if (desk.state.linking?.error) throw new Error(`the laptop could not link: ${desk.state.linking.error}`);
      return desk.state.linking?.code;
    });
    const shown = await desk.until('the question on the machine', 30, () => asked && /same code: ([\d ]+)/.exec(said)?.[1]);
    if (shown.replaceAll(/\D/g, '') !== code.replaceAll(/\D/g, '')) throw new Error(`the two sides show other digits: ${shown} and ${code}`);
    command.stdin.end('y\n');
    await desk.until('the machine to be online', 30, () => desk.state.machines[0]?.state === 'online');
  } finally {
    desk.close();
    command.kill();
  }
}

const OWNER = path.join(FOLDER, 'owner');
/** drawn by the run that brought the lab up: two runs share its names, and one must not undo the other's */
const owner = randomBytes(8).toString('hex');
const ownerNow = () => { try { return readFileSync(OWNER, 'utf8').trim(); } catch { return null; } };

/** Stops a run whose lab was taken down meanwhile, before it makes anything more. */
function stillMine() {
  if (ownerNow() !== owner) throw new Error('the lab was taken down while it came up: this run stops');
}

/** down, for a run that ends on its own: false, and nothing removed, when the lab is another run's by now. */
export async function downMine() {
  if (existsSync(FOLDER) && ownerNow() !== owner) return false;
  await down();
  return true;
}

/** aborted by the first signal: what only builds stops there */
const stopping = new AbortController();
/** the `docker run` under way: its container can be removed only once it is over */
let starting: Promise<unknown> = Promise.resolve();

/**
 * A lab interrupted is taken down before the process ends; call what it returns once that is no longer wanted. A signal
 * sent again does not cut the cleaning short.
 */
export function downOnSignal() {
  const signals = ['SIGINT', 'SIGTERM', 'SIGHUP'] as const;
  const interrupt = () => {
    if (stopping.signal.aborted) return;
    stopping.abort();
    console.log('Interrupted: taking the lab down.');
    void downMine().catch((left: unknown) => console.error(reason(left))).finally(() => process.exit(130));
  };
  for (const signal of signals) process.on(signal, interrupt);
  return () => { for (const signal of signals) process.off(signal, interrupt); };
}

/** In a process group of its own: a Ctrl+C that cut it short could still leave the container it was making. */
async function runBox() {
  const command = spawn(DOCKER, ['run', '-d', '--init', '--name', BOX, '--network', BOX, '--network-alias', NAME, BOX], { detached: true, stdio: ['ignore', 'ignore', 'inherit'], timeout: 60_000 });
  const [code] = await once(command, 'exit') as [number | null];
  if (code !== 0) throw new Error('the container of the machine did not start');
}

/** The laptop's container, with its data folder and the certificate it trusts, not started yet. */
async function makeLaptop() {
  const port = await freePort();
  // the Tailscale of the image is the machine's: the laptop has none
  await docker('create', '--init', '--name', LAPTOP, '--network', BOX, '-p', `127.0.0.1:${port}:${port}`,
    '-e', `PORT=${port}`, '-e', 'NODE_EXTRA_CA_CERTS=/lab/cert.pem', '-e', 'OFFICE_TAILSCALE=/nowhere',
    BOX, 'node', 'scripts/machines-lab/laptop.ts');
  await docker('cp', `${BOX}:/lab/cert.pem`, path.join(FOLDER, 'cert.pem'));
  await docker('cp', path.join(FOLDER, 'cert.pem'), `${LAPTOP}:/lab/cert.pem`);
  await docker('cp', path.join(FOLDER, 'settings.json'), `${LAPTOP}:/data/settings.json`);
  keep({ port });
}

/** The page a computer serves is the built one: built again, so that it is this checkout's. */
async function buildPage() {
  await exec(process.execPath, [path.join(CHECKOUT, 'node_modules', 'vite', 'bin', 'vite.js'), 'build', '--logLevel', 'warn'], { cwd: CHECKOUT, timeout: 180_000, signal: stopping.signal });
}

/**
 * Builds and starts both, and links them; `withPage` for a browser to open the laptop. Undone when it fails or is
 * interrupted.
 */
export async function up({ withPage = false } = {}) {
  try {
    mkdirSync(FOLDER, { mode: 0o700 });
  } catch {
    throw new Error(`the lab is up already (${FOLDER}): node scripts/machines-lab/run.ts down`);
  }
  const done = downOnSignal();
  try {
    writeFileSync(OWNER, owner);
    writeFileSync(path.join(FOLDER, 'settings.json'), JSON.stringify({ onboarded: true, onboarding: ONBOARDING, language: 'en' }));
    // once the folder is there, so that a `down` during this long step stops the run
    if (withPage) await buildPage();
    const build = spawn(DOCKER, ['build', '-q', '-t', BOX, '-f', 'scripts/machines-lab/Dockerfile', '.'], { cwd: CHECKOUT, stdio: ['ignore', 'ignore', 'inherit'], signal: stopping.signal });
    const [code] = await once(build, 'exit') as [number];
    if (code !== 0) throw new Error('the image of the machine did not build');
    stillMine();
    // those left by a lab whose folder is gone (a restart of this computer)
    await docker('rm', '-f', LAPTOP, BOX).catch(() => {});
    await docker('network', 'inspect', BOX).catch(() => docker('network', 'create', BOX));
    // again, with nothing awaited before the start: a lab taken down meanwhile gets no container
    stillMine();
    starting = runBox();
    await starting;
    await retry('the machine', 30, async () => {
      if ((await docker('inspect', '-f', '{{.State.Running}}', BOX)).trim() !== 'true') throw new Error(await docker('logs', '--tail', '30', BOX));
      await inBox('snowkite-server', 'machine', 'status');
    });
    if (withPage) await docker('cp', path.join(CHECKOUT, 'dist'), `${BOX}:/app/dist`);
    stillMine();
    await makeLaptop();
    if (withPage) await docker('cp', path.join(CHECKOUT, 'dist'), `${LAPTOP}:/app/dist`);
    stillMine();
    await startLaptop();
    await pair();
  } catch (error) {
    // said, not thrown: why it did not come up is what the caller needs
    await downMine().catch((left: unknown) => console.error(reason(left)));
    throw error;
  } finally {
    done();
  }
}

let takingDown: Promise<void> | undefined;

async function takeDown() {
  rmSync(FOLDER, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  // its failure is said by the run that asked for it
  await starting.catch(() => {});
  // `rm -f` of a container that is not there succeeds
  await docker('rm', '-f', LAPTOP, BOX).catch((error: unknown) => {
    throw new Error(`the containers ${BOX} could not be removed, run down again once Docker answers: ${reason(error)}`);
  });
  await docker('network', 'rm', BOX).catch(() => {});
}

/** Leaves no container, process or folder (the image stays, for the next time). Asked twice at once, done once. */
export function down() {
  takingDown ??= takeDown().finally(() => { takingDown = undefined; });
  return takingDown;
}
