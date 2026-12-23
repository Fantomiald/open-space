// The driver of computer use, and the only file that knows it: Peekaboo (MIT, https://github.com/openclaw/Peekaboo),
// installed with npm on the user's Mac, its program checked against the expected one, then run as an MCP server over its
// stdio. Each call here is written from its docs/MCP.md and its tools' source at tag v4.11.0. Whether an action may be
// done is not decided here: server/computer-gate.ts.
// Peekaboo keeps a copy of each capture and of what it read in it, under .peekaboo/snapshots of its home, and never removes
// them: it is given a home of its own in the driver's folder, the picture is removed as soon as it is taken, the rest once
// its click is done, at the next look, when it stops and at the next start. One driver per folder.
// OFFICE_COMPUTER_DRIVER names another program to run in its place, as CLAUDE_BIN does: nothing is installed or checked,
// and what would go to /usr/bin/open goes to that program too, so that a try never touches the Mac.
import { type ChildProcess, execFile, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { createReadStream, rmSync } from 'node:fs';
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { userInfo } from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import type { Bounds, ScreenElement } from './computer-gate.ts';
import { buildClaudeEnvironment, withoutClaudeOnly } from './environment.ts';
import { asArray, asString, isJson, type Json } from './json.ts';
import { signalTree } from './process-tree.ts';

const PACKAGE = '@steipete/peekaboo';
const VERSION = '4.11.0';
/** of the `peekaboo` program in the package of this version: change both together */
const SHA256 = '20c551b8bb5c7a0d09643143ef94f8a627c0b927646413c07ec236de3f6800e8';
const CALL_TIMEOUT_MS = 20_000;
/** the longest side of a picture: a larger one may be shrunk on its way to the model, whose clicks would then fall beside */
const MAX_SIDE = 2000;
const INSTALL_TIMEOUT_MS = 10 * 60_000;
const PANES = {
  screen: 'x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture',
  accessibility: 'x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility',
};
/** what `peekaboo permissions request` calls them; the second one is listed with Accessibility by macOS */
const REQUESTS = { screen: 'screen-recording', accessibility: 'event-synthesizing' };

export type Permission = keyof typeof PANES;

/**
 * Why the driver failed: npm is missing, npm could not reach the network, npm failed or nothing is installed, the program
 * is not the expected one, the driver refused the call, did not answer it in time, or is not running.
 */
export type DriverReason = 'npm' | 'network' | 'install' | 'checksum' | 'refused' | 'timeout' | 'stopped';

export class DriverError extends Error {
  readonly reason: DriverReason;

  constructor(reason: DriverReason, message: string) {
    super(message);
    this.name = 'DriverError';
    this.reason = reason;
  }
}

export interface DriverOptions {
  env?: NodeJS.ProcessEnv;
  /** the tests': what their stand-in for the program hashes to */
  sha256?: string;
  timeoutMs?: number;
  /** the account's home, where the program would keep its captures if it did not heed its own */
  home?: string;
}

export interface DriverElement extends ScreenElement {
  id: string;
  role: string;
  label: string | null;
  title: string | null;
  value: string | null;
  /** in the screen's points */
  bounds: Bounds | null;
}

export interface Look {
  picture: Buffer;
  type: string;
  /** of the picture, in pixels */
  size: { width: number; height: number };
  /** what the picture shows, in the screen's points */
  bounds: Bounds;
  /** what a click on this picture names, until the next look */
  snapshot: string;
  /** null when the driver gave no list, or not all of it: hasSecureField then withholds the picture */
  elements: DriverElement[] | null;
}

/** `confirmed` false: the input was sent, and only a new picture tells what it did. */
export interface Done { confirmed: boolean }

export interface Driver {
  /** false once it stopped: start another one */
  readonly alive: boolean;
  permissions(): Promise<Record<Permission, boolean>>;
  look(windowId: number): Promise<Look>;
  /** `x` and `y` in the pixels of the picture of `snapshot`, which the click uses up: look again before the next one */
  click(click: { snapshot: string; x: number; y: number; button: 'left' | 'right' | 'middle'; double: boolean }): Promise<Done>;
  type(typing: { windowId: number; text: string }): Promise<Done>;
  press(press: { windowId: number; keys: readonly string[] }): Promise<Done>;
  /** `x` and `y` in the screen's points */
  scroll(scroll: { x: number; y: number; direction: 'up' | 'down' | 'left' | 'right'; amount: number }): Promise<Done>;
  open(bundleId: string): Promise<void>;
  /** ends it and all it started at once, and fails every call under way */
  kill(): void;
}

const run = promisify(execFile);

const programIn = (folder: string) => path.join(folder, 'node_modules', PACKAGE, 'peekaboo');
const homeIn = (folder: string) => path.join(folder, 'home');
const picturesIn = (folder: string) => path.join(folder, 'pictures');
const capturesIn = (home: string) => path.join(home, '.peekaboo', 'snapshots');

/** The command of the program that stands in for Peekaboo, or null. */
function replacement(env: NodeJS.ProcessEnv, args: string[]): [string, string[]] | null {
  const other = env.OFFICE_COMPUTER_DRIVER;
  if (!other) return null;
  return /\.[cm]?js$/.test(other) ? [process.execPath, [other, ...args]] : [other, args];
}

export function openCommand(env: NodeJS.ProcessEnv, args: string[]): [string, string[]] {
  return replacement(env, ['open', ...args]) ?? ['/usr/bin/open', args];
}

async function isExpected(file: string, sha256: string): Promise<boolean> {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest('hex') === sha256;
}

/** Why the installed program may not be run, or null. */
async function unfit(folder: string, sha256: string): Promise<DriverError | null> {
  try {
    if (await isExpected(programIn(folder), sha256)) return null;
  } catch {
    return new DriverError('install', 'Peekaboo is not installed.');
  }
  return new DriverError('checksum', `The installed program is not the expected one of Peekaboo ${VERSION}: it was not started.`);
}

export async function driverInstalled(folder: string, { env = process.env, sha256 = SHA256 }: DriverOptions = {}): Promise<boolean> {
  return !!env.OFFICE_COMPUTER_DRIVER || !(await unfit(folder, sha256));
}

function npmFailure(error: NodeJS.ErrnoException & { stderr?: string }): DriverError {
  if (error.syscall === 'spawn npm' && error.code === 'ENOENT') return new DriverError('npm', 'npm was not found: install Node.js, then try again.');
  const said = error.stderr ?? '';
  if (/ENOTFOUND|EAI_AGAIN|ECONNREFUSED|ECONNRESET|ETIMEDOUT|ENETUNREACH/.test(said)) {
    return new DriverError('network', 'Peekaboo could not be downloaded: check the network, then try again.');
  }
  return new DriverError('install', `Peekaboo could not be installed. ${said.trim().slice(-500) || error.message}`);
}

/** Downloads the pinned version into `folder`, with no script of it run, and checks the program. */
export async function installDriver(folder: string, { env = process.env, sha256 = SHA256 }: DriverOptions = {}): Promise<void> {
  if (env.OFFICE_COMPUTER_DRIVER) return;
  const args = ['install', '--ignore-scripts', '--no-audit', '--no-fund', '--prefix', folder, `${PACKAGE}@${VERSION}`];
  try {
    // npm would leave a changed program as it is
    await rm(path.join(folder, 'node_modules'), { recursive: true, force: true });
    await mkdir(folder, { recursive: true, mode: 0o700 });
    await run('npm', args, { cwd: folder, env: withoutClaudeOnly(buildClaudeEnvironment(env)), timeout: INSTALL_TIMEOUT_MS });
  } catch (error) {
    throw npmFailure(error as NodeJS.ErrnoException);
  }
  const wrong = await unfit(folder, sha256);
  if (wrong) throw wrong;
}

/** Built from nothing: no variable of the user's, no key. macOS's `open` hands its own to the app it starts, too. */
function bareEnvironment(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  return {
    HOME: env.HOME,
    TMPDIR: env.TMPDIR,
    PATH: '/usr/bin:/bin:/usr/sbin:/sbin',
    // the stand-in's own folder
    ...(env.OFFICE_COMPUTER_DRIVER ? { FAKE_COMPUTER: env.FAKE_COMPUTER } : {}),
  };
}

/** None of the user's Peekaboo settings either. */
function driverEnvironment(folder: string, env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  return {
    ...bareEnvironment(env),
    // where Foundation puts the home folder, and so the captures
    HOME: homeIn(folder),
    CFFIXED_USER_HOME: homeIn(folder),
    PEEKABOO_ALLOW_TOOLS: 'see,click,type,press,scroll,move,permissions',
    PEEKABOO_NO_REMOTE: '1',
    PEEKABOO_AI_PROVIDERS: '',
    PEEKABOO_CONFIG_DIR: path.join(folder, 'config'),
    PEEKABOO_CONFIG_DISABLE_MIGRATION: '1',
  };
}

/** The command that runs the program with `args`, once it was checked. */
async function programCommand(folder: string, args: string[], { env = process.env, sha256 = SHA256 }: DriverOptions): Promise<[string, string[]]> {
  const other = replacement(env, args);
  if (other) return other;
  const wrong = await unfit(folder, sha256);
  if (wrong) throw wrong;
  return [programIn(folder), args];
}

/** Runs a command to its end; `failure` says what did not happen. */
/** The picture within MAX_SIDE, and how many of its first pixels one of its own stands for. macOS's own sips shrinks it. */
async function fitted(picture: Buffer, type: string, size: Look['size'], file: string): Promise<Pick<Look, 'picture' | 'type' | 'size'> & { ratio: number }> {
  if (Math.max(size.width, size.height) <= MAX_SIDE) return { picture, type, size, ratio: 1 };
  try {
    await writeFile(file, picture, { mode: 0o600 });
    await promisify(execFile)('/usr/bin/sips', ['-s', 'format', 'png', '-Z', String(MAX_SIDE), file, '--out', file], { timeout: CALL_TIMEOUT_MS });
    const small = await readFile(file);
    // a PNG says its size at the head of its first chunk
    const width = small.readUInt32BE(16), height = small.readUInt32BE(20);
    return { picture: small, type: 'image/png', size: { width, height }, ratio: size.width / width };
  } catch (error) {
    throw new DriverError('refused', `The picture is too large and could not be shrunk. ${(error as Error).message}`);
  } finally {
    await rm(file, { force: true });
  }
}

async function perform([file, args]: [string, string[]], env: NodeJS.ProcessEnv, failure: string): Promise<void> {
  try {
    await run(file, args, { env, timeout: CALL_TIMEOUT_MS });
  } catch (error) {
    throw new DriverError('refused', `${failure} ${(error as Error).message.trim()}`);
  }
}

/** Makes macOS ask for a permission. Only from a click of the user. */
export async function askPermission(folder: string, permission: Permission, options: DriverOptions = {}): Promise<void> {
  const [file, args] = await programCommand(folder, ['permissions', 'request', REQUESTS[permission]], options);
  await perform([file, args], driverEnvironment(folder, options.env ?? process.env), 'The permission could not be asked.');
}

/** Opens macOS's settings at a permission. Only from a click of the user. */
export async function openPane(permission: Permission, { env = process.env }: DriverOptions = {}): Promise<void> {
  await perform(openCommand(env, [PANES[permission]]), bareEnvironment(env), 'The settings could not be opened.');
}

/** `cut`: the element list stopped short, which only the text says */
interface Answer { text: string; meta: Json; image: { data: string; mimeType: string } | null; isError: boolean; cut: boolean }

function answerOf(result: unknown): Answer {
  const { content, _meta, isError } = isJson(result) ? result : {};
  const blocks = asArray(content).filter(isJson);
  const image = blocks.find((block) => block.type === 'image');
  const said = blocks.map((block) => asString(block.text)).join(' ').trim();
  return {
    text: said.slice(0, 500) || 'The driver said no more.',
    cut: /^Warning: AX tree (truncated|incomplete)/m.test(said),
    meta: isJson(_meta) ? _meta : {},
    image: image ? { data: asString(image.data), mimeType: asString(image.mimeType) } : null,
    isError: isError === true,
  };
}

const textOrNull = (value: unknown) => (typeof value === 'string' ? value : null);

function boundsOf(value: unknown): Bounds | null {
  if (!isJson(value)) return null;
  const { x, y, width, height } = value;
  return [x, y, width, height].every(Number.isFinite) ? { x, y, width, height } as Bounds : null;
}

const elementOf = (row: Json): DriverElement => ({
  id: asString(row.id),
  role: asString(row.role),
  axRole: textOrNull(row.ax_role),
  roleDescription: textOrNull(row.role_description),
  label: textOrNull(row.label),
  title: textOrNull(row.title),
  value: textOrNull(row.value),
  bounds: boundsOf(row.bounds),
});

interface Pending { resolve: (result: unknown) => void; reject: (error: DriverError) => void; timer: NodeJS.Timeout }

class Peekaboo implements Driver {
  alive = true;
  private readonly child: ChildProcess;
  private readonly pictures: string;
  private readonly ownHome: string;
  private readonly accountHome: string;
  /** of the last look */
  private snapshot = '';
  /** how many pixels of its capture one pixel of the picture given stands for */
  private ratio = 1;
  private readonly env: NodeJS.ProcessEnv;
  private readonly timeoutMs: number;
  private readonly pending = new Map<number, Pending>();
  private lastId = 0;
  /** the end of what it wrote on its standard error, to say why it stopped */
  private said = '';

  constructor(folder: string, [file, args]: [string, string[]], { env = process.env, timeoutMs = CALL_TIMEOUT_MS, home = userInfo().homedir }: DriverOptions) {
    this.env = env;
    this.timeoutMs = timeoutMs;
    this.pictures = picturesIn(folder);
    this.ownHome = homeIn(folder);
    this.accountHome = home;
    // in a group of its own: one signal ends it and all it started
    this.child = spawn(file, args, { env: driverEnvironment(folder, env), stdio: ['pipe', 'pipe', 'pipe'], detached: true });
    this.read();
    this.child.stderr!.on('data', (chunk) => { this.said = `${this.said}${chunk}`.slice(-500); });
    // a write to a program that just ended: the close below says it
    this.child.stdin!.on('error', () => {});
    this.child.on('error', (error) => { this.stop('stopped', `The driver could not start. ${error.message}`); });
    this.child.on('exit', () => signalTree(this.child.pid, 'SIGKILL'));
    this.child.on('close', () => this.stop('stopped', `The driver stopped. ${this.said.trim()}`.trim()));
  }

  /** One message a line. Not node:readline, which also cuts at U+2028, and a window's text may hold one. */
  private read(): void {
    let parts: string[] = [];
    this.child.stdout!.setEncoding('utf8').on('data', (chunk: string) => {
      const lines = chunk.split('\n');
      const rest = lines.pop()!;
      if (lines.length) {
        lines[0] = parts.join('') + lines[0];
        parts = [];
        for (const line of lines) this.receive(line);
      }
      parts.push(rest);
    });
  }

  private receive(line: string): void {
    let message: unknown;
    try { message = JSON.parse(line); } catch { return; }
    // a request of its own may bear the number of one of ours
    if (!isJson(message) || message.method) return;
    const waiting = this.pending.get(message.id as number);
    if (!waiting) return;
    this.pending.delete(message.id as number);
    clearTimeout(waiting.timer);
    if (isJson(message.error)) waiting.reject(new DriverError('refused', asString(message.error.message)));
    else waiting.resolve(message.result);
  }

  private send(message: Json): void {
    this.child.stdin!.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
  }

  private request(method: string, params: Json): Promise<unknown> {
    if (!this.alive) return Promise.reject(new DriverError('stopped', 'The driver is not running.'));
    this.lastId += 1;
    const id = this.lastId;
    return new Promise((resolve, reject) => {
      // one that does not answer is ended: what it was asked must not happen later
      const timer = setTimeout(() => this.stop('timeout', `The driver did not answer in ${this.timeoutMs / 1000} s.`), this.timeoutMs);
      this.pending.set(id, { resolve, reject, timer });
      this.send({ id, method, params });
    });
  }

  async initialize(): Promise<void> {
    await this.request('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'atrium', version: '1' } });
    this.send({ method: 'notifications/initialized' });
  }

  /** Removes a capture, or only `files` of it, by its name: the account's home may hold the user's own. */
  private forget(snapshot: string, files = ['']): void {
    // a name, never a path
    if (!/^\w+$/.test(snapshot)) return;
    for (const home of [this.ownHome, this.accountHome]) {
      for (const file of files) rmSync(path.join(capturesIn(home), snapshot, file), { recursive: true, force: true });
    }
  }

  private stop(reason: DriverReason, message: string): void {
    if (!this.alive) return;
    this.alive = false;
    signalTree(this.child.pid, 'SIGKILL');
    for (const { reject, timer } of this.pending.values()) {
      clearTimeout(timer);
      reject(new DriverError(reason, message));
    }
    this.pending.clear();
    // captures that cannot be removed now are at the next start: they must not keep the session from being stopped
    try {
      this.forget(this.snapshot);
      rmSync(capturesIn(this.ownHome), { recursive: true, force: true });
    } catch {}
  }

  kill(): void {
    this.stop('stopped', 'The driver was stopped.');
  }

  private async tool(name: string, args: Json): Promise<Answer> {
    return answerOf(await this.request('tools/call', { name, arguments: args }));
  }

  /** A call that must succeed. */
  private async sure(name: string, args: Json): Promise<Answer> {
    const answer = await this.tool(name, args);
    if (answer.isError) throw new DriverError('refused', answer.text);
    return answer;
  }

  private static done({ meta, isError }: Answer): Done {
    return { confirmed: !isError && meta.state !== 'dispatched_unverified' };
  }

  /**
   * Typing and scrolling in front: Peekaboo has no accept_dispatched for them, and answers an error when the input went
   * but it cannot tell what it did.
   */
  private async dispatched(name: string, args: Json): Promise<Done> {
    const answer = await this.tool(name, args);
    const { state, mutation_dispatched: went } = answer.meta;
    if (answer.isError && !(went === true && (state === 'dispatched_unverified' || state === 'indeterminate'))) throw new DriverError('refused', answer.text);
    return Peekaboo.done(answer);
  }

  async permissions(): Promise<Record<Permission, boolean>> {
    // an error when one is missing, with the same data
    const { meta, text } = await this.tool('permissions', {});
    if (typeof meta.screen_recording !== 'boolean') throw new DriverError('refused', text);
    return { screen: meta.screen_recording, accessibility: meta.accessibility === true && meta.event_synthesizing === true };
  }

  async look(windowId: number): Promise<Look> {
    const file = path.join(this.pictures, `${randomUUID()}.png`);
    try {
      // the path, or the program leaves its picture among the temporary files
      // fresh, or the elements may be those of a moment ago; larger limits than its own, which cut most apps short
      // ponytail: a list still cut only withholds the picture
      const { meta, image, text, cut } = await this.sure('see', { window_id: windowId, include_elements: true, fresh: true, max_depth: 40, max_elements: 3000, max_children: 500, path: file });
      const context = isJson(meta.coordinate_context) ? meta.coordinate_context : {};
      const bounds = boundsOf(context.logical_bounds);
      const size = isJson(context.delivered_image_size) ? context.delivered_image_size : {};
      const snapshot = asString(meta.snapshot_id);
      this.forget(this.snapshot);
      this.snapshot = snapshot;
      this.forget(snapshot, ['raw.png', 'annotated.png']);
      if (!image || !bounds || !snapshot || !Number.isFinite(size.width) || !Number.isFinite(size.height)) {
        throw new DriverError('refused', `The driver gave no usable picture. ${text}`);
      }
      const { ratio, ...shown } = await fitted(Buffer.from(image.data, 'base64'), image.mimeType, { width: size.width as number, height: size.height as number }, `${file}.small.png`);
      this.ratio = ratio;
      return {
        ...shown,
        bounds,
        snapshot,
        elements: !cut && Array.isArray(meta.ui_elements) ? meta.ui_elements.filter(isJson).map(elementOf) : null,
      };
    } finally {
      await rm(file, { force: true });
    }
  }

  async click({ snapshot, x, y, button, double }: Parameters<Driver['click']>[0]): Promise<Done> {
    try {
      return Peekaboo.done(await this.sure('click', {
        coords: `${x * this.ratio},${y * this.ratio}`,
        coordinate_space: 'image_pixels',
        coordinate_reference: snapshot,
        snapshot,
        foreground: true,
        accept_dispatched: true,
        ...(button === 'left' ? {} : { [button]: true }),
        ...(double ? { double: true } : {}),
      }));
    } finally {
      this.forget(snapshot);
    }
  }

  type({ windowId, text }: Parameters<Driver['type']>[0]): Promise<Done> {
    return this.dispatched('type', { text, window_id: windowId, foreground: true });
  }

  async press({ windowId, keys }: Parameters<Driver['press']>[0]): Promise<Done> {
    return Peekaboo.done(await this.sure('press', { keys, window_id: windowId, foreground: true, accept_dispatched: true }));
  }

  async scroll({ x, y, direction, amount }: Parameters<Driver['scroll']>[0]): Promise<Done> {
    // a scroll in front goes where the pointer is
    await this.sure('move', { to: `${Math.round(x)},${Math.round(y)}`, foreground: true });
    return this.dispatched('scroll', { direction, amount, foreground: true });
  }

  async open(bundleId: string): Promise<void> {
    await perform(openCommand(this.env, ['-b', bundleId]), bareEnvironment(this.env), 'The app could not be opened.');
  }
}

/** Checks the program, starts it and waits until it answers. The caller ends it with kill(). */
export async function startDriver(folder: string, options: DriverOptions = {}): Promise<Driver> {
  const command = await programCommand(folder, ['mcp', 'serve', '--allow-foreground'], options);
  // what an earlier run left of the screen; then folders for the user only
  for (const each of [capturesIn(homeIn(folder)), picturesIn(folder)]) await rm(each, { recursive: true, force: true });
  for (const each of [homeIn(folder), picturesIn(folder)]) await mkdir(each, { recursive: true, mode: 0o700 });
  const driver = new Peekaboo(folder, command, options);
  try {
    await driver.initialize();
  } catch (error) {
    driver.kill();
    throw error;
  }
  return driver;
}
