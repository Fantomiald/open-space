// The driver of computer use, and the only file that knows it: Peekaboo (MIT, https://github.com/openclaw/Peekaboo),
// installed with npm on the user's Mac, its program checked against the expected one, then run as an MCP server over its
// stdio. Each call here is written from its docs/MCP.md and its tools' source at tag v4.11.0. Whether an action may be
// done is not decided here: server/computer-gate.ts.
// OFFICE_COMPUTER_DRIVER names another program to run in its place, as CLAUDE_BIN does: nothing is installed or checked,
// and what would go to /usr/bin/open goes to that program too, so that a try never touches the Mac.
import { type ChildProcess, execFile, spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { mkdir, rm } from 'node:fs/promises';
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
  /** what a click on this picture names */
  snapshot: string;
  /** null when the driver gave no list: hasSecureField then withholds the picture */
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
  if (error.code === 'ENOENT') return new DriverError('npm', 'npm was not found: install Node.js, then try again.');
  const said = error.stderr ?? '';
  if (/ENOTFOUND|EAI_AGAIN|ECONNREFUSED|ECONNRESET|ETIMEDOUT|ENETUNREACH/.test(said)) {
    return new DriverError('network', 'Peekaboo could not be downloaded: check the network, then try again.');
  }
  return new DriverError('install', `Peekaboo could not be installed. ${said.trim().slice(-500) || error.message}`);
}

/** Downloads the pinned version into `folder`, with no script of it run, and checks the program. */
export async function installDriver(folder: string, { env = process.env, sha256 = SHA256 }: DriverOptions = {}): Promise<void> {
  if (env.OFFICE_COMPUTER_DRIVER) return;
  // npm would leave a changed program as it is
  await rm(path.join(folder, 'node_modules'), { recursive: true, force: true });
  await mkdir(folder, { recursive: true, mode: 0o700 });
  const args = ['install', '--ignore-scripts', '--no-audit', '--no-fund', '--prefix', folder, `${PACKAGE}@${VERSION}`];
  try {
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
    PEEKABOO_ALLOW_TOOLS: 'see,click,type,press,scroll,move,app,permissions',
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

/** Makes macOS ask for a permission. Only from a click of the user. */
export async function askPermission(folder: string, permission: Permission, options: DriverOptions = {}): Promise<void> {
  const [file, args] = await programCommand(folder, ['permissions', 'request', REQUESTS[permission]], options);
  await run(file, args, { env: driverEnvironment(folder, options.env ?? process.env), timeout: CALL_TIMEOUT_MS });
}

/** Opens macOS's settings at a permission. Only from a click of the user. */
export async function openPane(permission: Permission, { env = process.env }: DriverOptions = {}): Promise<void> {
  await run(...openCommand(env, [PANES[permission]]), { env: bareEnvironment(env), timeout: CALL_TIMEOUT_MS });
}

interface Answer { text: string; meta: Json; image: { data: string; mimeType: string } | null; isError: boolean }

function answerOf(result: unknown): Answer {
  const { content, _meta, isError } = isJson(result) ? result : {};
  const blocks = asArray(content).filter(isJson);
  const image = blocks.find((block) => block.type === 'image');
  return {
    text: blocks.map((block) => asString(block.text)).join(' ').trim().slice(0, 500),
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
  private readonly env: NodeJS.ProcessEnv;
  private readonly timeoutMs: number;
  private readonly pending = new Map<number, Pending>();
  private lastId = 0;
  /** the end of what it wrote on its standard error, to say why it stopped */
  private said = '';

  constructor(folder: string, [file, args]: [string, string[]], { env = process.env, timeoutMs = CALL_TIMEOUT_MS }: DriverOptions) {
    this.env = env;
    this.timeoutMs = timeoutMs;
    this.pictures = path.join(folder, 'pictures');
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

  private stop(reason: DriverReason, message: string): void {
    if (!this.alive) return;
    this.alive = false;
    signalTree(this.child.pid, 'SIGKILL');
    for (const { reject, timer } of this.pending.values()) {
      clearTimeout(timer);
      reject(new DriverError(reason, message));
    }
    this.pending.clear();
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
      const { meta, image, text } = await this.sure('see', { window_id: windowId, include_elements: true, path: file });
      const context = isJson(meta.coordinate_context) ? meta.coordinate_context : {};
      const bounds = boundsOf(context.logical_bounds);
      const size = isJson(context.delivered_image_size) ? context.delivered_image_size : {};
      const snapshot = asString(meta.snapshot_id);
      if (!image || !bounds || !snapshot || !Number.isFinite(size.width) || !Number.isFinite(size.height)) {
        throw new DriverError('refused', `The driver gave no usable picture. ${text}`);
      }
      return {
        picture: Buffer.from(image.data, 'base64'),
        type: image.mimeType,
        size: { width: size.width as number, height: size.height as number },
        bounds,
        snapshot,
        elements: Array.isArray(meta.ui_elements) ? meta.ui_elements.filter(isJson).map(elementOf) : null,
      };
    } finally {
      await rm(file, { force: true });
    }
  }

  async click({ snapshot, x, y, button, double }: Parameters<Driver['click']>[0]): Promise<Done> {
    return Peekaboo.done(await this.sure('click', {
      coords: `${x},${y}`,
      coordinate_space: 'image_pixels',
      coordinate_reference: snapshot,
      snapshot,
      foreground: true,
      accept_dispatched: true,
      ...(button === 'left' ? {} : { [button]: true }),
      ...(double ? { double: true } : {}),
    }));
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
    try {
      await run(...openCommand(this.env, ['-b', bundleId]), { env: bareEnvironment(this.env), timeout: CALL_TIMEOUT_MS });
    } catch (error) {
      throw new DriverError('refused', `The app could not be opened. ${(error as Error).message}`);
    }
  }
}

/** Checks the program, starts it and waits until it answers. The caller ends it with kill(). */
export async function startDriver(folder: string, options: DriverOptions = {}): Promise<Driver> {
  const command = await programCommand(folder, ['mcp', 'serve', '--allow-foreground'], options);
  // the pictures hold the screen: for the user only
  await mkdir(path.join(folder, 'pictures'), { recursive: true, mode: 0o700 });
  const driver = new Peekaboo(folder, command, options);
  try {
    await driver.initialize();
  } catch (error) {
    driver.kill();
    throw error;
  }
  return driver;
}
