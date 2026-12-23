import { type ChildProcess, execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { mkdir, rm, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { promisify } from 'node:util';
import { type Bounds, driverKeys } from './computer-gate.ts';
import { asArray, asString, isJson, type Json } from './json.ts';
import { signalTree } from './process-tree.ts';

const VERSION = '0.85.0';
export interface Release { archive: string; archiveSha256: string; programSha256: string }
const RELEASES: Partial<Record<NodeJS.Architecture, Release>> = {
  arm64: {
    archive: `cua-driver-rs-${VERSION}-darwin-arm64-cli.tar.gz`,
    archiveSha256: '88d4c8f6171045948f8a67896ba61e52db949a586f45d9952456d53639704d9b',
    programSha256: '95f900a27f79447684d10549370fae033d1f946fe75e6ed62c1871cebfd2dd11',
  },
  x64: {
    archive: `cua-driver-rs-${VERSION}-darwin-x86_64-cli.tar.gz`,
    archiveSha256: '995b04cb00c815bcf3b117065d49263c107fb0cef78aca9344df31aa250022ac',
    programSha256: '34bc85d4466c70d23762182138d2b6eddbb8a749ce704c39a25f2a0011d42483',
  },
};
const DOWNLOADS = `https://github.com/trycua/cua/releases/download/cua-driver-rs-v${VERSION}`;
const LEFT_BY_PEEKABOO = ['node_modules', 'package.json', 'package-lock.json', 'home', 'config', 'pictures'];
const CALL_TIMEOUT_MS = 20_000;
const ASK_TIMEOUT_MS = 20_000;
const DOWNLOAD_TIMEOUT_MS = 10 * 60_000;
const MAX_ELEMENTS = 3000;
const PANES = {
  screen: 'x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture',
  accessibility: 'x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility',
};
const REQUESTS = {
  screen: `
ObjC.import('CoreGraphics');
ObjC.bindFunction('CGRequestScreenCaptureAccess', ['bool', []]);
$.CGRequestScreenCaptureAccess();
`,
  accessibility: `
ObjC.import('ApplicationServices');
ObjC.bindFunction('AXIsProcessTrustedWithOptions', ['bool', ['id']]);
$.AXIsProcessTrustedWithOptions($({ AXTrustedCheckOptionPrompt: true }));
`,
};

/** Starts an app hidden and keeps it so while it settles: some put themselves in front as they start. */
const QUIET_START = `
ObjC.import('AppKit');
function run([bundleId]) {
  const TICK_S = 0.01, SETTLED_MS = 1200, LIMIT_MS = 10000;
  const find = () => ObjC.unwrap($.NSRunningApplication.runningApplicationsWithBundleIdentifier(bundleId))[0];
  if (find()) return String(find().processIdentifier);
  $.NSTask.launchedTaskWithLaunchPathArguments('/usr/bin/open', $(['-g', '-j', '-b', bundleId]));
  const limit = Date.now() + LIMIT_MS;
  let quietSince = null;
  while (Date.now() < limit && (quietSince === null || Date.now() - quietSince < SETTLED_MS)) {
    $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(TICK_S));
    const app = find();
    if (!app) continue;
    if (app.active || !app.hidden) {
      app.hide;
      quietSince = null;
    }
    if (app.finishedLaunching && quietSince === null) quietSince = Date.now();
  }
  return find() ? String(find().processIdentifier) : '';
}
`;

const SHOW = `
ObjC.import('AppKit');
function run([pid]) {
  const app = $.NSRunningApplication.runningApplicationWithProcessIdentifier(Number(pid));
  if (!app.isNil() && app.hidden) app.unhide;
}
`;

/** Leaves the agent's screen touching the others by a corner only: the user's pointer does not wander there. */
const CORNER = `
ObjC.import('CoreGraphics');
ObjC.import('AppKit');
ObjC.bindFunction('CGBeginDisplayConfiguration', ['int', ['void**']]);
ObjC.bindFunction('CGConfigureDisplayOrigin', ['int', ['void*', 'unsigned int', 'int', 'int']]);
ObjC.bindFunction('CGCompleteDisplayConfiguration', ['int', ['void*', 'unsigned int']]);
function run([id]) {
  const FOR_SESSION = 1;
  const others = ObjC.unwrap($.NSScreen.screens).map((screen) => screen.deviceDescription.objectForKey('NSScreenNumber').intValue)
    .filter((each) => each !== Number(id)).map((each) => $.CGDisplayBounds(each));
  const right = Math.max(...others.map(({ origin, size }) => origin.x + size.width));
  const bottom = Math.max(...others.map(({ origin, size }) => origin.y + size.height));
  const config = Ref();
  $.CGBeginDisplayConfiguration(config);
  $.CGConfigureDisplayOrigin(config[0], Number(id), right, bottom);
  $.CGCompleteDisplayConfiguration(config[0], FOR_SESSION);
}
`;
const MAC_SCRIPTS = { start: QUIET_START, show: SHOW, corner: CORNER };

export type Permission = keyof typeof PANES;

export type DriverReason = 'network' | 'install' | 'checksum' | 'refused' | 'timeout' | 'stopped';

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
  release?: Release;
  download?: (url: string) => Promise<Buffer>;
  timeoutMs?: number;
}

export interface DriverElement {
  id: string;
  role: string;
  subrole: string;
  label: string;
  value: string;
  url: string;
  actionable: boolean;
  /** the middle of it, in the pixels of the picture */
  at: { x: number; y: number } | null;
}

export interface Target { pid: number; windowId: number }

export interface AppWindow { id: number; title: string; layer: number; bounds: Bounds }

/** Each keeps its own pictures and elements: a look for the viewers leaves the agent's usable. */
export type Looker = 'agent' | 'viewers';

export interface Look {
  picture: Buffer;
  type: string;
  size: { width: number; height: number };
  snapshot: string;
  /** null when the driver gave no list, or not all of it */
  elements: DriverElement[] | null;
}

/** `confirmed` false: the input was sent, and only a new picture tells what it did. */
export interface Done { confirmed: boolean }

export type Spot = { element: string } | { snapshot: string; x: number; y: number };

export interface Driver {
  /** false once it stopped: start another one */
  readonly alive: boolean;
  permissions(): Promise<Record<Permission, boolean>>;
  look(target: Target, looker: Looker): Promise<Look>;
  elements(target: Target): Promise<DriverElement[] | null>;
  click(target: Target, click: { spot: Spot; button: 'left' | 'right' | 'middle'; double: boolean }): Promise<Done>;
  setValue(target: Target, element: string, value: string): Promise<Done>;
  type(target: Target, text: string): Promise<Done>;
  press(target: Target, chord: string): Promise<Done>;
  scroll(target: Target, scroll: { x: number; y: number; direction: 'up' | 'down' | 'left' | 'right'; amount: number }): Promise<Done>;
  /** starts the app, still hidden, or finds it running, without bringing it to the front: its process */
  open(bundleId: string): Promise<number>;
  /** the main window of an app, on screen or not: minimized, hidden or on another desktop */
  mainWindow(pid: number): Promise<Target | null>;
  windows(pid: number): Promise<AppWindow[]>;
  setFrame(target: Target, bounds: Bounds): Promise<void>;
  /** shows an app that was hidden, without bringing it to the front */
  show(pid: number): Promise<void>;
  /** the screen nobody sees, for the windows the agent uses: null when there is none */
  agentScreen(): Promise<Bounds | null>;
  addAgentScreen(size: { width: number; height: number }): Promise<Bounds>;
  removeAgentScreen(): Promise<void>;
  /** ends it and all it started at once, and fails every call under way */
  kill(): void;
}

const run = promisify(execFile);

const appIn = (folder: string) => path.join(folder, 'cua-driver');
const programIn = (folder: string) => path.join(appIn(folder), 'CuaDriver.app', 'Contents', 'MacOS', 'cua-driver');
const homeIn = (folder: string) => path.join(folder, 'driver-home');

function replacement(env: NodeJS.ProcessEnv, args: string[]): [string, string[]] | null {
  const other = env.OFFICE_COMPUTER_DRIVER;
  if (!other) return null;
  return /\.[cm]?js$/.test(other) ? [process.execPath, [other, ...args]] : [other, args];
}

export function openCommand(env: NodeJS.ProcessEnv, args: string[]): [string, string[]] {
  return replacement(env, ['open', ...args]) ?? ['/usr/bin/open', args];
}

export function askCommand(env: NodeJS.ProcessEnv, permission: Permission): [string, string[]] {
  return replacement(env, ['permissions', permission]) ?? ['/usr/bin/osascript', ['-l', 'JavaScript', '-e', REQUESTS[permission]]];
}

export function macCommand(env: NodeJS.ProcessEnv, script: keyof typeof MAC_SCRIPTS, argument: string): [string, string[]] {
  return replacement(env, [script, argument]) ?? ['/usr/bin/osascript', ['-l', 'JavaScript', '-e', MAC_SCRIPTS[script], '--', argument]];
}

const releaseFor = ({ release }: DriverOptions): Release | undefined => release ?? RELEASES[process.arch];

async function sha256Of(file: string): Promise<string> {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest('hex');
}

/** Why the installed program may not be run, or null. */
async function unfit(folder: string, options: DriverOptions): Promise<DriverError | null> {
  try {
    if (await sha256Of(programIn(folder)) === releaseFor(options)?.programSha256) return null;
  } catch {
    return new DriverError('install', 'Cua Driver is not installed.');
  }
  return new DriverError('checksum', `The installed program is not the expected one of Cua Driver ${VERSION}: it was not started.`);
}

export async function driverInstalled(folder: string, options: DriverOptions = {}): Promise<boolean> {
  return !!(options.env ?? process.env).OFFICE_COMPUTER_DRIVER || !(await unfit(folder, options));
}

async function fetched(url: string): Promise<Buffer> {
  const response = await fetch(url, { signal: AbortSignal.timeout(DOWNLOAD_TIMEOUT_MS) });
  if (!response.ok) throw new Error(`${response.status} ${response.statusText}`);
  return Buffer.from(await response.arrayBuffer());
}

/** Downloads the pinned release into `folder` and checks the archive, then the program in it. */
export async function installDriver(folder: string, options: DriverOptions = {}): Promise<void> {
  if ((options.env ?? process.env).OFFICE_COMPUTER_DRIVER) return;
  const release = releaseFor(options);
  if (!release) throw new DriverError('install', `Cua Driver has no program for ${process.arch}.`);
  let archive: Buffer;
  try {
    archive = await (options.download ?? fetched)(`${DOWNLOADS}/${release.archive}`);
  } catch (error) {
    throw new DriverError('network', `Cua Driver could not be downloaded. ${(error as Error).message}`);
  }
  if (createHash('sha256').update(archive).digest('hex') !== release.archiveSha256) {
    throw new DriverError('checksum', `The download is not the expected one of Cua Driver ${VERSION}: it was not installed.`);
  }
  const file = path.join(folder, release.archive);
  try {
    for (const each of LEFT_BY_PEEKABOO) await rm(path.join(folder, each), { recursive: true, force: true });
    await rm(appIn(folder), { recursive: true, force: true });
    await mkdir(appIn(folder), { recursive: true, mode: 0o700 });
    await writeFile(file, archive, { mode: 0o600 });
    await run('/usr/bin/tar', ['-xzf', file, '-C', appIn(folder), '--strip-components', '1']);
  } catch (error) {
    throw new DriverError('install', `Cua Driver could not be installed. ${(error as Error).message}`);
  } finally {
    await rm(file, { force: true }).catch(() => {});
  }
  const wrong = await unfit(folder, options);
  if (wrong) throw wrong;
}

/** Built from nothing: no variable of the user's, no key. */
function bareEnvironment(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  return {
    HOME: env.HOME,
    TMPDIR: env.TMPDIR,
    PATH: '/usr/bin:/bin:/usr/sbin:/sbin',
    ...(env.OFFICE_COMPUTER_DRIVER ? { FAKE_COMPUTER: env.FAKE_COMPUTER } : {}),
  };
}

function driverEnvironment(folder: string, env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  return {
    ...bareEnvironment(env),
    HOME: homeIn(folder),
    CFFIXED_USER_HOME: homeIn(folder),
    CUA_DRIVER_EMBEDDED: '1',
    CUA_DRIVER_RS_TELEMETRY_ENABLED: 'false',
    CUA_TELEMETRY_ENABLED: 'false',
    CUA_DRIVER_RS_UPDATE_CHECK: 'false',
  };
}

async function programCommand(folder: string, args: string[], options: DriverOptions): Promise<[string, string[]]> {
  const other = replacement(options.env ?? process.env, args);
  if (other) return other;
  const wrong = await unfit(folder, options);
  if (wrong) throw wrong;
  return [programIn(folder), args];
}

async function perform([file, args]: [string, string[]], env: NodeJS.ProcessEnv, failure: string): Promise<string> {
  try {
    return (await run(file, args, { env, timeout: ASK_TIMEOUT_MS })).stdout.trim();
  } catch (error) {
    throw new DriverError('refused', `${failure} ${(error as Error).message.trim()}`);
  }
}

/** Makes macOS ask for a permission. Only from a click of the user. */
export async function askPermission(permission: Permission, { env = process.env }: DriverOptions = {}): Promise<void> {
  await perform(askCommand(env, permission), bareEnvironment(env), 'The permission could not be asked.');
}

/** Opens macOS's settings at a permission. Only from a click of the user. */
export async function openPane(permission: Permission, { env = process.env }: DriverOptions = {}): Promise<void> {
  await perform(openCommand(env, [PANES[permission]]), bareEnvironment(env), 'The settings could not be opened.');
}

interface Answer { text: string; data: Json; image: { data: string; mimeType: string } | null; isError: boolean }

function answerOf(result: unknown): Answer {
  const { content, structuredContent, isError } = isJson(result) ? result : {};
  const blocks = asArray(content).filter(isJson);
  const image = blocks.find((block) => block.type === 'image');
  const said = blocks.map((block) => asString(block.text)).join(' ').trim();
  return {
    text: said.slice(0, 500) || 'The driver said no more.',
    data: isJson(structuredContent) ? structuredContent : {},
    image: image ? { data: asString(image.data), mimeType: asString(image.mimeType) } : null,
    isError: isError === true,
  };
}

function boundsOf(value: unknown): Bounds | null {
  if (!isJson(value)) return null;
  const { x, y, width, height } = value;
  return [x, y, width, height].every(Number.isFinite) ? { x, y, width, height } as Bounds : null;
}

function middleOf(frame: unknown): DriverElement['at'] {
  if (!isJson(frame)) return null;
  const { x, y, w, h } = frame;
  if (![x, y, w, h].every(Number.isFinite)) return null;
  return { x: (x as number) + (w as number) / 2, y: (y as number) + (h as number) / 2 };
}

const ACTIONS = new Set(['AXPress', 'AXConfirm', 'AXPick', 'AXIncrement']);

const elementOf = (row: Json): DriverElement => ({
  id: asString(row.element_token),
  role: asString(row.role),
  subrole: asString(row.subrole),
  label: asString(row.label) || asString(row.title) || asString(row.placeholder),
  value: asString(row.value),
  url: asString(row.url),
  actionable: row.enabled !== false && asArray(row.actions).some((action) => ACTIONS.has(asString(action))),
  at: middleOf(row.screenshot_frame),
});

const elementsOf = ({ elements, truncated }: Json): DriverElement[] | null =>
  (truncated === false && Array.isArray(elements) ? elements.filter(isJson).map(elementOf) : null);

const doneOf = ({ data }: Answer): Done => ({ confirmed: data.effect === 'confirmed' });

interface Pending { resolve: (result: unknown) => void; reject: (error: DriverError) => void; timer: NodeJS.Timeout }

class CuaDriver implements Driver {
  alive = true;
  private readonly child: ChildProcess;
  private readonly env: NodeJS.ProcessEnv;
  private readonly timeoutMs: number;
  private readonly pending = new Map<number, Pending>();
  private lastId = 0;
  private said = '';

  constructor(folder: string, [file, args]: [string, string[]], { env = process.env, timeoutMs = CALL_TIMEOUT_MS }: DriverOptions) {
    this.env = env;
    this.timeoutMs = timeoutMs;
    this.child = spawn(file, args, { env: driverEnvironment(folder, env), stdio: ['pipe', 'pipe', 'pipe'], detached: true });
    this.read();
    this.child.stderr!.on('data', (chunk) => { this.said = `${this.said}${chunk}`.slice(-500); });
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

  private async tool(name: string, args: Json, accepted?: string): Promise<Answer> {
    const answer = answerOf(await this.request('tools/call', { name, arguments: args }));
    if (answer.isError && !(accepted && answer.data.code === accepted)) throw new DriverError('refused', answer.text);
    return answer;
  }

  private act(name: string, { pid, windowId }: Target, args: Json, accepted?: string): Promise<Done> {
    return this.tool(name, { session: 'agent', pid, window_id: windowId, delivery_mode: 'background', ...args }, accepted).then(doneOf);
  }

  async permissions(): Promise<Record<Permission, boolean>> {
    const { data, text } = await this.tool('check_permissions', {});
    if (typeof data.screen_recording !== 'boolean') throw new DriverError('refused', text);
    return { screen: data.screen_recording, accessibility: data.accessibility === true };
  }

  private windowState({ pid, windowId }: Target, looker: Looker, picture: boolean): Promise<Answer> {
    return this.tool('get_window_state', { session: looker, pid, window_id: windowId, tree_format: 'elements', max_elements: MAX_ELEMENTS, include_screenshot: picture });
  }

  async look(target: Target, looker: Looker): Promise<Look> {
    const { data, image, text } = await this.windowState(target, looker, true);
    const { screenshot_width: width, screenshot_height: height, capture_id: snapshot } = data;
    if (!image || !Number.isFinite(width) || !Number.isFinite(height) || !asString(snapshot)) {
      throw new DriverError('refused', `The driver gave no usable picture. ${text}`);
    }
    return {
      picture: Buffer.from(image.data, 'base64'),
      type: image.mimeType,
      size: { width: width as number, height: height as number },
      snapshot: asString(snapshot),
      elements: elementsOf(data),
    };
  }

  async elements(target: Target): Promise<DriverElement[] | null> {
    return elementsOf((await this.windowState(target, 'viewers', false)).data);
  }

  click(target: Target, { spot, button, double }: Parameters<Driver['click']>[1]): Promise<Done> {
    if ('element' in spot) return this.act(double ? 'double_click' : 'click', target, { element_token: spot.element, ...(double ? {} : { button }) });
    const { snapshot, x, y } = spot;
    if (double) return this.act('double_click', target, { x, y });
    if (button === 'right') return this.act('right_click', target, { x, y });
    return this.act('click', target, { x, y, button, capture_id: snapshot });
  }

  setValue({ pid, windowId }: Target, element: string, value: string): Promise<Done> {
    return this.tool('set_value', { session: 'agent', pid, window_id: windowId, element_token: element, value }).then(doneOf);
  }

  type(target: Target, text: string): Promise<Done> {
    return this.act('type_text', target, { text });
  }

  press(target: Target, chord: string): Promise<Done> {
    const keys = driverKeys(chord);
    return keys.length > 1 ? this.act('hotkey', target, { keys }) : this.act('press_key', target, { key: keys[0] });
  }

  scroll(target: Target, { x, y, direction, amount }: Parameters<Driver['scroll']>[1]): Promise<Done> {
    // Electron's windows often scroll although the driver could not see it: the next picture tells
    return this.act('scroll', target, { x, y, direction, amount }, 'background_unavailable');
  }

  async open(bundleId: string): Promise<number> {
    const running = Number(await this.onMac('start', bundleId, 'The app could not be started.'));
    // launch_app asks a running app for its window again, and some then put themselves in front
    if (running && await this.mainWindow(running)) return running;
    const { data, text } = await this.tool('launch_app', { session: 'agent', bundle_id: bundleId });
    if (!Number.isInteger(data.pid)) throw new DriverError('refused', text);
    return data.pid as number;
  }

  async mainWindow(pid: number): Promise<Target | null> {
    const area = ({ bounds }: AppWindow) => bounds.width * bounds.height;
    const windows = (await this.windows(pid)).filter((each) => each.layer === 0 && each.title && area(each) > 1);
    const largest = windows.sort((a, b) => area(b) - area(a))[0];
    return largest ? { pid, windowId: largest.id } : null;
  }

  async windows(pid: number): Promise<AppWindow[]> {
    const { data } = await this.tool('list_windows', { pid });
    return asArray(data.windows).filter(isJson).flatMap((each) => {
      const bounds = boundsOf(each.bounds);
      return bounds ? [{ id: each.window_id as number, title: asString(each.title), layer: Number(each.layer), bounds }] : [];
    });
  }

  async setFrame({ pid, windowId }: Target, bounds: Bounds): Promise<void> {
    await this.tool('set_window_frame', { session: 'agent', pid, window_id: windowId, ...bounds });
  }

  private onMac(script: keyof typeof MAC_SCRIPTS, argument: string, failure: string): Promise<string> {
    return perform(macCommand(this.env, script, argument), bareEnvironment(this.env), failure);
  }

  async show(pid: number): Promise<void> {
    await this.onMac('show', String(pid), 'The app could not be shown.');
  }

  private async agentScreens(): Promise<Json[]> {
    const { data } = await this.tool('agent_display', { session: 'agent', action: 'list' });
    return asArray(data.displays).filter(isJson);
  }

  async agentScreen(): Promise<Bounds | null> {
    return boundsOf((await this.agentScreens())[0]);
  }

  async addAgentScreen(size: { width: number; height: number }): Promise<Bounds> {
    const { data, text } = await this.tool('agent_display', { session: 'agent', action: 'create', name: 'Atrium', ...size });
    await this.onMac('corner', String(data.display_id), 'The screen could not be put aside.').catch(() => '');
    const bounds = await this.agentScreen();
    if (!bounds) throw new DriverError('refused', text);
    return bounds;
  }

  async removeAgentScreen(): Promise<void> {
    for (const { display_id } of await this.agentScreens()) await this.tool('agent_display', { session: 'agent', action: 'remove', display_id });
  }
}

/** Checks the program, starts it and waits until it answers. The caller ends it with kill(). */
export async function startDriver(folder: string, options: DriverOptions = {}): Promise<Driver> {
  const command = await programCommand(folder, ['mcp', '--embedded', '--direct'], options);
  await rm(homeIn(folder), { recursive: true, force: true });
  await mkdir(homeIn(folder), { recursive: true, mode: 0o700 });
  const driver = new CuaDriver(folder, command, options);
  try {
    await driver.initialize();
  } catch (error) {
    driver.kill();
    throw error;
  }
  return driver;
}
