// An iOS simulator per session, shown live beside its thread, that the user and the agent both touch.
//
// `xcrun simctl` lists, boots and shuts down the devices; the pictures and the touches go through a process apart
// (server/simulator-host.ts, serve-sim inside), started with the first device and stopped with the last one. A device
// belongs to one session at a time. Open Space shuts down only the devices it booted: one that was already on is left on.
import { execFile, fork, spawn } from 'node:child_process';
import { mkdtemp, readFile, rm, stat } from 'node:fs/promises';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { WebSocket } from 'ws';
import { randomUUID } from 'node:crypto';
import { type Film, filmScreen, turnFile } from './simulator-film.ts';
import { screenElements, toldChange, toldElements, toldTarget } from './simulator-elements.ts';
import { lateness, LightHost } from './simulator-light.ts';
import type { PictureQuality, ScreenElement, SimulatorAct, SimulatorAction, SimulatorButton, SimulatorDevice, SimulatorFailure, SimulatorFold, SimulatorInput, SimulatorOrientation, SimulatorState, SimulatorSupport } from '../shared/simulator.ts';
import { foldAt, MAX_FILM_MS, MAX_SIMULATORS, placeOfSimulator, sessionOfSimulator, simulatorId, simulatorsOf, SIMULATOR_UDID, TOO_LATE_CODE, uprightDelta, uprightPoint } from '../shared/simulator.ts';
import { appPort, hostEnvironment } from './app-port.ts';
import { asArray, asJson, asString } from './json.ts';

type Json = Record<string, unknown>;
import { type KeyEvent, layoutOf, namedEvents, shortcutEvents, textEvents } from './simulator-keys.ts';

const COMMAND_MS = 30_000;
const BOOT_MS = 180_000;
const HOST_MS = 20_000;
const PICTURE_MS = 20_000;
/** how often the devices shown are checked to be still on (closed from Xcode, say) */
const WATCH_MS = 10_000;
const UTF8 = 'en_US.UTF-8';
const KEYBOARD_MS = 3000;
const ACT_MS = 4_000;
const KEY_GAP_MS = 12;
const SWIPE_STEP_MS = 16;
const DEFAULT_SWIPE_MS = 300;
const HOLD_MS = 60;
const FOLD_MS = 5000;
/** from half open to flat, whose screen is given last */
const FOLDED_MS = 1500;
/** how long serve-sim takes to see that a foldable turned */
const TURN_MS = 3500;
/** a touch that starts this low goes to the home indicator (serve-sim's own band) */
const HOME_BAND = 0.93;
const BOTTOM_EDGE = 3;
const LEFT_EDGE = 1;
/** the longest side of the picture given to the agent */
const AGENT_PICTURE = 1000;
const MAX_OUTPUT = 40 * 1024 * 1024;

/** how long the screen may take to be still after a touch, and iOS to tell what is on it once an app opens */
const SETTLE_MS = 5000;
const ELEMENTS_MS = 10_000;
const ELEMENTS_AGAIN_MS = 700;
/** the longest answer about the screen worth reading */
const MAX_TOLD = 5_000_000;
/** a film is given to the next message, whose files weigh 200 MB at most */
const MAX_FILM_BYTES = 180 * 1024 * 1024;
const WATCH_FILM_MS = 2000;
/** what a page too slow for the video may be late by, in bytes: the host then skips frames rather than letting it fall behind */
const MAX_UNSENT = 1024 * 1024;

const TOUCH = 0x03, BUTTON = 0x04, PINCH = 0x05, KEY = 0x06, ORIENTATION = 0x07, SCROLL = 0x0b, FOLD = 0x0e;
/** what serve-sim says when the screen shown changes: its size, and the angle of a foldable's hinge */
const CONFIG = 0x82;
const RUNTIME = /SimRuntime\.iOS-(\d+)-(\d+)/;

/** serve-sim's names of the buttons, or their codes on a keyboard (HID, the consumer page) */
const BUTTONS: Record<SimulatorButton, object> = { lock: { button: 'lock' }, appSwitcher: { button: 'app_switcher' }, volumeUp: { page: 0x0c, usage: 0xe9 }, volumeDown: { page: 0x0c, usage: 0xea } };

export interface Ran { code: number; stdout: Buffer; stderr: string }
export type Run = (program: string, args: readonly string[], options?: { input?: string; timeout?: number; env?: NodeJS.ProcessEnv }) => Promise<Ran>;

export const run: Run = (program, args, { input, timeout = COMMAND_MS, env } = {}) => new Promise((resolve) => {
  const child = execFile(program, args, { timeout, env, encoding: 'buffer', maxBuffer: MAX_OUTPUT, windowsHide: true }, (error, stdout, stderr) => {
    const code = error ? (typeof error.code === 'number' ? error.code : 1) : 0;
    resolve({ code, stdout, stderr: error?.killed ? 'timeout' : stderr.toString().trim() });
  });
  child.stdin?.on('error', () => {});
  child.stdin?.end(input ?? '');
});

/** The same with an environment of its own: for a program that runs a project's code, which must not read the server's. */
export const runIn = (env: NodeJS.ProcessEnv): Run => (program, args, options) => run(program, args, { ...options, env });

/** Runs a program that outlives Open Space, which does not wait for it. */
export function runDetached(program: string, args: readonly string[]) {
  spawn(program, args, { stdio: 'ignore', detached: true }).on('error', () => {}).unref();
}

/** The process that shows the devices: its address once it listens; `onGone` when it stops on its own. */
export interface SimulatorHost {
  start(onGone: () => void): Promise<string>;
  stop(): void;
}

/** The host run by Node (`light`: its video capped), or by the app's main process when Open Space runs in the app. */
export function simulatorHost(script: string, light = false): SimulatorHost {
  let stopHost = () => {};
  let last = 0;
  let heard: ((id: number, address: string | null) => void) | undefined;
  const stopped = () => new Error('the simulator host stopped');
  return {
    start: (onGone) => new Promise((resolve, reject) => {
      let current = true;
      const over = (error: Error) => { current = false; clearTimeout(timer); reject(error); };
      const gone = () => { if (!current) return; over(stopped()); onGone(); };
      const listening = (address: string) => { if (!current) return; clearTimeout(timer); resolve(address); };
      const timer = setTimeout(() => { stopHost(); reject(new Error('the simulator host did not start')); }, HOST_MS);
      if (appPort) {
        const port = appPort, id = ++last;
        if (!heard) port.on('message', ({ data }) => { if (data.t === 'simulatorHost' && data.light === light) heard?.(data.id, data.address); });
        heard = (from, address) => { if (from !== id) return; if (address) listening(address); else gone(); };
        stopHost = () => { if (!current) return; over(stopped()); port.postMessage({ t: 'simulatorHost', id, light, on: false }); };
        port.postMessage({ t: 'simulatorHost', id, light, on: true });
        return;
      }
      const child = fork(script, [], { env: hostEnvironment(process.env, light), stdio: ['ignore', 'ignore', 'ignore', 'ipc'] });
      child.once('message', (message) => listening(asString(asJson(message).address)));
      child.once('error', gone);
      child.once('exit', gone);
      stopHost = () => { if (!current) return; over(stopped()); child.kill(); };
    }),
    stop: () => stopHost(),
  };
}

type Listed = Omit<SimulatorDevice, 'sessionId' | 'last'> & { type: string; runtime: string; bootedAt: string };

/** The iPhones and iPads of `simctl list devices available -j`, the newest iOS first, then as Xcode lists them, iPhones first. */
export function parseDevices(json: string): Listed[] {
  const runtimes = asJson(asJson(JSON.parse(json)).devices);
  return Object.entries(runtimes)
    .flatMap(([runtime, devices]) => {
      const version = RUNTIME.exec(runtime);
      if (!version) return [];
      const rank = Number(version[1]) * 1000 + Number(version[2]);
      return asArray(devices).map(asJson).filter((device) => asString(device.udid)).map((device) => ({
        rank, udid: asString(device.udid), name: asString(device.name), version: `iOS ${version[1]}.${version[2]}`,
        family: /iPad/.test(`${asString(device.deviceTypeIdentifier)} ${asString(device.name)}`) ? 'ipad' as const : 'iphone' as const,
        booted: asString(device.state) === 'Booted', bootedAt: asString(device.lastBootedAt), type: asString(device.deviceTypeIdentifier), runtime,
      }));
    })
    .sort((a, b) => b.rank - a.rank || Number(a.family === 'ipad') - Number(b.family === 'ipad'))
    .map(({ rank: _rank, ...device }) => device);
}

/** "iPhone 17" taken: "iPhone 17 (2)", or the next number free. */
export function copyName(name: string, taken: readonly string[]): string {
  const stem = name.replace(/ \(\d+\)$/, '');
  for (let number = 2; ; number++) if (!taken.includes(`${stem} (${number})`)) return `${stem} (${number})`;
}

interface Live {
  state: SimulatorState;
  socket: WebSocket | null;
  viewers: Set<{ destroy(): unknown }>;
  queue: Promise<void>;
  /** text typed and not sent yet, so that a burst of it goes at once */
  typed: string;
  bootedAt?: string;
  keyboard?: { name: Promise<string>; at: number };
  acting?: NodeJS.Timeout;
  /** the film under way, then the last one: each in a folder of its own */
  film: Filming | null;
  video: string | null;
  /** the screen in the points of the elements last given to the agent */
  points: { width: number; height: number } | null;
  /** its screens as simctl lists them, to tell it which one of a foldable's is shown */
  screens: string;
  /** a foldable just turned by us: what serve-sim says of its orientation meanwhile may be from before */
  turning?: NodeJS.Timeout;
  /** the last it said of its screen */
  told?: string;
}

interface Filming {
  process: Film;
  folder: string;
  /** how long the device was turned so far, counted up to `turnedAt` */
  sideways: number;
  turnedAt: number;
  asked: boolean;
  watch: NodeJS.Timeout;
  /** once it is kept or thrown away; rejects when it was to be kept and is not whole */
  over: Promise<void>;
}

/** The screen simctl calls by this number when a foldable has two: the one of the live picture's size. null with a single screen, which simctl finds by itself. */
export function displayShown(enumerated: string, size: { width: number; height: number }): string | null {
  const screens = [...enumerated.matchAll(/Screen ID: (\d+)(?:(?!Screen ID:)[\s\S])*?Screen Type: Integrated(?:(?!Screen ID:)[\s\S])*?Pixel Size: \{(\d+), (\d+)\}/g)]
    .map(([, id, width, height]) => ({ id, sides: [Number(width), Number(height)] }));
  if (screens.length < 2) return null;
  return screens.find(({ sides }) => Math.min(...sides) === size.width && Math.max(...sides) === size.height)?.id ?? null;
}

/** How what a screen shows is turned, among the two ways it is drawn here. */
const turnedAs = (told: unknown): SimulatorOrientation => (told === 'landscape_left' || told === 'landscape_right' ? 'landscape_left' : 'portrait');

/** How a device is held for its screen to show this: the inner screen of an iPhone Duo is a quarter turn away from it. */
const heldFor = (orientation: SimulatorOrientation, fold: SimulatorFold | undefined) => (!fold || fold === 'closed' ? orientation : orientation === 'portrait' ? 'landscape_right' : 'portrait');

/** The size of the screen shown, upright, in what serve-sim says of it. */
function sizeIn({ width, height }: Json): { width: number; height: number } | null {
  return typeof width === 'number' && typeof height === 'number' && width > 0 && height > 0 ? { width: Math.min(width, height), height: Math.max(width, height) } : null;
}

const sizeOf = (file: string) => { try { return statSync(file).size; } catch { return 0; } };

/** An answer of serve-sim. */
interface Told { ok: boolean; status: number; text: string; json: Json }

const REFUSED: Partial<Record<string, ElementError['why']>> = { offscreen: 'offscreen', stale_ref: 'gone', unknown_ref: 'gone', no_snapshot: 'gone', invalid_ref: 'gone', ax_unavailable: 'none' };

/** Why serve-sim did not do it, for the agent; its own words when it is none of the usual reasons. */
function refusal({ json }: Told): Error {
  const why = REFUSED[asString(json.error)];
  return why ? new ElementError(why) : new Error(asString(json.message).slice(0, 300) || 'serve-sim does not answer');
}

/** An element the agent names that cannot be touched: gone, out of the screen, or iOS tells none. */
export class ElementError extends Error {
  readonly why: 'gone' | 'offscreen' | 'none';
  constructor(why: 'gone' | 'offscreen' | 'none') { super(why); this.why = why; }
}

interface Saved { owned: { udid: string; at: number }[]; last: string | null }

export interface SimulatorDeps {
  platform: NodeJS.Platform;
  arch: string;
  /** where the devices Open Space booted are written down, to shut them down after a crash */
  file: string;
  host: SimulatorHost;
  /** the one of the light picture */
  lightHost?: SimulatorHost;
  run: Run;
  /** the Android emulators have one under this name (server/phones.ts) */
  held?: (sessionId: string) => boolean;
  runDetached: (program: string, args: readonly string[]) => void;
  film?: (udid: string, file: string, display: string | null) => Film;
  onState: (sessionId: string, state: SimulatorState | null) => void;
  onSupport: (support: SimulatorSupport) => void;
  log: (message: string, error?: unknown) => void;
  now?: () => number;
  pause?: (ms: number) => Promise<void>;
}

/** What the agent's tool gets back: a line, and a picture of the screen as shown. */
export interface SimulatorPicture { data: string; mediaType: 'image/jpeg' | 'image/png'; width: number; height: number }

export class Simulators {
  private readonly deps: SimulatorDeps;
  private readonly live = new Map<string, Live>();
  /** what each session was last asked, a start or a stop: an older start still under way gives up */
  private readonly turns = new Map<string, number>();
  private readonly stops = new Map<string, number>();
  /** the devices going down, which `simctl` still lists as on */
  private readonly goingOff = new Map<string, Promise<void>>();
  /** the places beside a session's own that a device is on its way to */
  private readonly joining = new Set<string>();
  private readonly now: () => number;
  private readonly pause: (ms: number) => Promise<void>;
  private saved: Saved;
  private supported: SimulatorSupport;
  private host: Promise<string> | null = null;
  /** where the films are, emptied at each start */
  private readonly films: string;
  private watching: NodeJS.Timeout | undefined;
  private readonly lightHost: LightHost | null;

  constructor(deps: SimulatorDeps) {
    this.deps = deps;
    this.lightHost = deps.lightHost ? new LightHost(deps.lightHost) : null;
    this.now = deps.now ?? Date.now;
    this.pause = deps.pause ?? ((ms) => new Promise((resolve) => setTimeout(resolve, ms)));
    this.supported = deps.platform !== 'darwin' ? 'notMac' : deps.arch !== 'arm64' ? 'intel' : 'noXcode';
    this.saved = this.read();
    this.films = `${deps.file.replace(/\.json$/, '')}-films`;
  }

  get support(): SimulatorSupport { return this.supported; }

  has(sessionId: string): boolean { return this.live.has(sessionId); }

  states(): Record<string, SimulatorState> {
    return Object.fromEntries([...this.live].map(([sessionId, live]) => [sessionId, live.state]));
  }

  /** Looks for Xcode, then shuts down what an Open Space that crashed left on since the computer started. */
  async init() {
    if (await this.check() !== 'ready') return;
    const started = this.now() - os.uptime() * 1000;
    const recent = this.saved.owned.filter((each) => each.at > started);
    const all = recent.length ? await this.list().catch(() => []) : [];
    const left = recent.filter(({ udid, at }) => !(Date.parse(all.find((each) => each.udid === udid)?.bootedAt ?? '') > at));
    this.save({ owned: [] });
    await this.clearFilms();
    await Promise.all(left.map(({ udid }) => this.turnOff(udid)));
  }

  /**
   * Whether simulators run here. `xcode-select -p` goes first: without any developer tools, `xcrun` opens a window of
   * macOS asking to install them.
   */
  async check(): Promise<SimulatorSupport> {
    if (this.supported === 'notMac' || this.supported === 'intel') return this.supported;
    const tools = await this.deps.run('/usr/bin/xcode-select', ['-p']);
    const found = tools.code === 0 && (await this.deps.run('/usr/bin/xcrun', ['--find', 'simctl'])).code === 0;
    const support = found ? 'ready' : 'noXcode';
    if (support !== this.supported) { this.supported = support; this.deps.onSupport(support); }
    return support;
  }

  async devices(): Promise<SimulatorDevice[]> {
    const all = await this.list();
    const holders = new Map([...this.live].map(([sessionId, live]) => [live.state.udid, sessionId]));
    return all.map(({ type: _type, runtime: _runtime, bootedAt: _bootedAt, ...device }) => ({
      ...device, booted: device.booted && !this.goingOff.has(device.udid), sessionId: holders.has(device.udid) ? sessionOfSimulator(holders.get(device.udid)!) : null, last: device.udid === this.saved.last,
    }));
  }

  /** The user's buttons, but the list of devices, answered apart. */
  async act(sessionId: string, action: SimulatorAction) {
    switch (action.kind) {
      case 'start': if (action.beside) await this.startBeside(sessionId, action.udid); else await this.start(sessionId, action.udid); return;
      case 'copy': if (action.beside) await this.startBeside(sessionId, action.udid, true); else await this.startCopy(sessionId, action.udid); return;
      case 'stop': return this.stop(sessionId);
      case 'home': return this.home(sessionId);
      case 'back': return;
      case 'rotate': return this.rotate(sessionId, action.to);
      case 'fold': return this.fold(sessionId, action.to);
      case 'check': await this.check(); return;
      case 'devices': case 'elements': return;
      case 'film': return this.startFilm(sessionId);
      case 'cut': return this.cutFilm(sessionId);
      case 'dropVideo': this.dropVideo(sessionId); return;
      default: this.sendTo(this.shown(sessionId), BUTTON, BUTTONS[action.kind]);
    }
  }

  /**
   * Shows a device in a session, booted if it is off; the one it had goes first. Resolves once it is live or has failed,
   * the session's state saying which, or once a later start or stop of the session took its place. Refused when another
   * session holds the device: from the check to the reservation nothing waits, so two sessions never get the same one.
   */
  async start(sessionId: string, udid: string): Promise<void> {
    if (this.supported !== 'ready') throw new Error(`no simulator here: ${this.supported}`);
    const place = placeOfSimulator(sessionId);
    if (!Number.isInteger(place) || place < 0 || place >= MAX_SIMULATORS) throw new Error('unknown device');
    if (place && !this.holds(sessionOfSimulator(sessionId))) throw new Error('this session has no device to put another one beside');
    const turn = this.nextTurn(sessionId);
    const device = (await this.list()).find((each) => each.udid === udid);
    if (this.turns.get(sessionId) !== turn) return;
    if (!device) throw new Error('unknown device');
    const holder = [...this.live].find(([, live]) => live.state.udid === udid)?.[0];
    if (holder && holder !== sessionId) throw new Error(sessionOfSimulator(holder) === sessionOfSimulator(sessionId) ? 'this device is already beside' : 'this device is used by another session');
    const before = this.live.get(sessionId);
    const again = before?.state.udid === udid;
    if (again && before.state.phase !== 'failed') return;
    const goingOff = this.goingOff.get(udid);
    const booted = device.booted && !goingOff;
    const owned = (again && before.state.owned) || !booted;
    if (before) this.release(sessionId, before, again);

    const live: Live = {
      state: { udid, name: device.name, version: device.version, family: device.family, phase: 'starting', step: booted ? 'picture' : 'boot', since: this.now(), owned, orientation: 'portrait', size: null, pointer: null, act: null, film: null, video: null },
      socket: null, viewers: new Set(), queue: Promise.resolve(), typed: '', film: null, video: null, points: null, screens: '',
    };
    this.live.set(sessionId, live);
    this.save({ ...(place ? {} : { last: udid }), ...(owned ? { owned: [...this.saved.owned.filter((each) => each.udid !== udid), { udid, at: this.now() }] } : {}) });
    this.tell(sessionId, live);

    if (!booted) {
      await goingOff;
      if (this.live.get(sessionId) !== live) return;
      const failed = await this.boot(udid);
      if (this.live.get(sessionId) !== live) {
        // stopped before simctl had begun to boot it: its shutdown came too early
        if (![...this.live.values()].some((each) => each.state.udid === udid)) await this.turnOff(udid);
        return;
      }
      this.save({ owned: this.saved.owned.map((each) => (each.udid === udid ? { udid, at: this.now() } : each)) });
      if (failed) { this.fail(sessionId, live, failed.reason, failed.detail); return; }
      this.change(sessionId, live, { step: 'picture' });
    }
    try {
      const size = await this.connect(sessionId, live);
      if (this.live.get(sessionId) !== live) return;
      this.change(sessionId, live, { phase: 'live', size });
      this.watchDevices();
    } catch (error) {
      if (this.live.get(sessionId) === live) this.fail(sessionId, live, 'picture', error instanceof Error ? error.message : String(error));
    }
  }

  /** The session's live device, started if it has none: the last one used, else the newest iPhone that is off. Throws why it cannot. */
  async ensure(sessionId: string): Promise<string> {
    const shown = this.live.get(sessionId)?.state;
    if (shown?.phase !== 'live') {
      const stops = this.stops.get(sessionId);
      const free = (await this.devices()).filter((device) => !device.booted && (!device.sessionId || device.sessionId === sessionId));
      const device = shown ? { udid: shown.udid } : free.find((each) => each.last) ?? free.find((each) => each.family === 'iphone') ?? free[0];
      if (this.stops.get(sessionId) !== stops) throw new Error('the simulator was stopped');
      if (!device) throw new Error('no device to start');
      await this.start(sessionId, device.udid);
      // a start asked just before by someone else: the same one is waited for
      for (let waited = 0; this.live.get(sessionId)?.state.phase === 'starting' && waited < BOOT_MS; waited += 250) await this.pause(250);
    }
    const state = this.live.get(sessionId)?.state;
    if (state?.phase !== 'live') throw new Error(state?.failure?.detail || state?.failure?.reason || 'the simulator was stopped');
    return state.udid;
  }

  /** Has a device under this name, or is about to. */
  holding(sessionId: string) { return this.live.has(sessionId) || this.joining.has(sessionId); }

  private holds(sessionId: string) { return this.live.has(sessionId) || !!this.deps.held?.(sessionId); }

  /** A device put beside a session's own, in the first place free, held from now on; null when there is none. Resolves to which one it is. */
  async startBeside(sessionId: string, udid: string, copy = false): Promise<string | null> {
    const owner = sessionOfSimulator(sessionId);
    const id = Array.from({ length: MAX_SIMULATORS - 1 }, (_, place) => simulatorId(owner, place + 1)).find((each) => !this.holds(each) && !this.joining.has(each));
    if (!id || !this.holds(owner)) return null;
    this.joining.add(id);
    try { await (copy ? this.startCopy(id, udid) : this.start(id, udid)); } finally { this.joining.delete(id); }
    return id;
  }

  /** The devices of a session that are live, its own first. */
  liveOf(sessionId: string): string[] {
    return simulatorsOf([...this.live.keys()], sessionId).filter((id) => this.live.get(id)?.state.phase === 'live');
  }

  /** Every device of a session leaves it. */
  async stopAll(sessionId: string) {
    await Promise.all([...new Set([sessionId, ...simulatorsOf([...this.live.keys(), ...this.turns.keys()], sessionId)])].map((id) => this.stopOne(id)));
  }

  /** The device leaves the session, shut down if Open Space booted it; a start still under way is called off. Those put beside it leave with the session's own. */
  async stop(sessionId: string) {
    await (placeOfSimulator(sessionId) ? this.stopOne(sessionId) : this.stopAll(sessionId));
  }

  /** `quietly`: another device takes its place at once, whose state says so. */
  async stopOne(sessionId: string, quietly = false) {
    this.nextTurn(sessionId);
    this.stops.set(sessionId, (this.stops.get(sessionId) ?? 0) + 1);
    const live = this.live.get(sessionId);
    if (!live) return;
    this.release(sessionId, live, false);
    if (!quietly) this.deps.onState(sessionId, null);
    if (!this.live.size) this.stopHost();
    await this.goingOff.get(live.state.udid);
  }

  /** The session's device made blank, then started again; only one Open Space turned on, which it may turn off. It stays the session's meanwhile. */
  async erase(sessionId: string) {
    const live = this.shown(sessionId);
    const { udid, owned } = live.state;
    if (!owned) throw new Error('this device was turned on elsewhere');
    this.nextTurn(sessionId);
    this.close(live);
    this.change(sessionId, live, { phase: 'starting', step: 'erase', since: this.now(), size: null, pointer: null, act: null, film: null, video: null });
    await this.simctl('shutdown', udid);
    const erased = this.live.get(sessionId) === live ? await this.simctl('erase', udid) : null;
    if (this.live.get(sessionId) !== live || !erased) return;
    live.state = { ...live.state, phase: 'failed' };
    await this.start(sessionId, udid);
    if (erased.code) throw new Error(erased.stderr || 'simctl erase');
  }

  private nextTurn(sessionId: string): number {
    const turn = (this.turns.get(sessionId) ?? 0) + 1;
    this.turns.set(sessionId, turn);
    return turn;
  }

  /** At once, without waiting: the session no longer has the device, which starts going down if it was ours (`keepOn`: it is shown again). */
  private release(sessionId: string, live: Live, keepOn: boolean) {
    this.live.delete(sessionId);
    this.close(live);
    if (live.state.owned && !keepOn) void this.turnOff(live.state.udid);
  }

  private turnOff(udid: string): Promise<void> {
    const off: Promise<void> = this.simctl('shutdown', udid).then(async ({ code, stderr }) => {
      const stillOn = code !== 0 && await this.list().then((all) => all.some((each) => each.udid === udid && each.booted), () => true);
      if (this.goingOff.get(udid) !== off) return;
      this.goingOff.delete(udid);
      if (stillOn) { this.deps.log(`cannot shut the simulator ${udid} down`, stderr); return; }
      if (![...this.live.values()].some((each) => each.state.udid === udid)) this.save({ owned: this.saved.owned.filter((each) => each.udid !== udid) });
    });
    this.goingOff.set(udid, off);
    return off;
  }

  /** A blank device of the same model, for the session; deleted if the session was stopped while it was made. */
  private async startCopy(sessionId: string, udid: string) {
    const turn = this.nextTurn(sessionId);
    const made = await this.copy(udid);
    if (this.turns.get(sessionId) === turn) await this.start(sessionId, made);
    else await this.simctl('delete', made);
  }

  /** Open Space stops: the devices it booted go down on their own, without making it wait. */
  shutdown() {
    const owned = this.saved.owned.map((each) => each.udid);
    // written down as gone: the user may turn one on themselves before the next launch, which must then leave it alone
    this.save({ owned: [] });
    for (const live of this.live.values()) this.close(live);
    this.live.clear();
    this.stopHost();
    for (const udid of owned) this.deps.runDetached('/usr/bin/xcrun', ['simctl', 'shutdown', udid]);
  }

  /**
   * The live screen as a video (H.264, see src/lib/live-video.ts), passed on from the host while the page watches. By a
   * WebSocket: a browser opens six other connections at most to one address, which six screens would hold for good.
   */
  async stream(sessionId: string, socket: WebSocket, quality: PictureQuality = 'sharp') {
    const live = this.live.get(sessionId);
    if (live?.state.phase !== 'live') { socket.close(); return; }
    const viewer = { destroy: () => socket.close() };
    const light = quality === 'light' && this.lightHost ? this.lightHost.enter() : null;
    const gone = () => this.live.get(sessionId) !== live;
    const lighter = await light?.address.catch(() => null);
    // without its device, asking for the sharp one would start its process again for nobody
    const base = gone() ? null : lighter ?? await this.address().catch(() => null);
    if (!base || gone()) { light?.leave(); socket.close(); return; }
    const late = lateness(this.now);
    const request = http.get(`${base}/helper/${live.state.udid}/stream.avcc`, (video) => {
      if (video.statusCode !== 200) { video.resume(); socket.close(); return; }
      video.on('data', (piece: Buffer) => {
        socket.send(piece, () => {
          if (!video.isPaused() || socket.bufferedAmount >= MAX_UNSENT) return;
          if (late.resumed() && quality === 'auto') socket.close(TOO_LATE_CODE);
          else video.resume();
        });
        if (socket.bufferedAmount >= MAX_UNSENT && !video.isPaused()) { late.stopped(); video.pause(); }
      });
      video.on('close', () => socket.close());
      video.on('error', () => socket.close());
    });
    request.on('error', () => socket.close());
    live.viewers.add(viewer);
    const over = () => { live.viewers.delete(viewer); request.destroy(); light?.leave(); };
    socket.on('error', () => {});
    if (socket.readyState === WebSocket.OPEN) socket.on('close', over);
    else over();
  }

  /** The same as pictures (MJPEG), for a browser that decodes no video. */
  async watch(sessionId: string, res: http.ServerResponse) {
    const live = this.live.get(sessionId);
    if (live?.state.phase !== 'live') { res.writeHead(404).end(); return; }
    const request = http.get(`${await this.address()}/helper/${live.state.udid}/stream.mjpeg`, (picture) => {
      if (picture.statusCode !== 200) { picture.resume(); res.writeHead(502).end(); return; }
      res.writeHead(200, { 'Content-Type': picture.headers['content-type'] ?? 'application/octet-stream', 'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff' });
      picture.pipe(res);
      picture.on('error', () => res.destroy());
    });
    request.on('error', () => { if (res.headersSent) res.destroy(); else res.writeHead(502).end(); });
    live.viewers.add(res);
    res.on('close', () => { live.viewers.delete(res); request.destroy(); });
  }

  /** What the user does over the picture. */
  async input(sessionId: string, input: SimulatorInput) {
    const live = this.shown(sessionId);
    switch (input.kind) {
      case 'touch': this.touchAt(live, input.type, input.x, input.y); return;
      case 'pinch': {
        const { orientation } = live.state, finger = uprightPoint(orientation, input.x, input.y), other = uprightPoint(orientation, 1 - input.x, 1 - input.y);
        this.sendTo(live, PINCH, { type: input.type, x1: finger.x, y1: finger.y, x2: other.x, y2: other.y });
        return;
      }
      case 'wheel': {
        const at = uprightPoint(live.state.orientation, input.x, input.y);
        this.sendTo(live, SCROLL, { ...at, ...uprightDelta(live.state.orientation, input.dx, input.dy) });
        return;
      }
      case 'key': return this.next(live, () => this.press(live, namedEvents(input.key)));
      case 'shortcut': return this.next(live, () => this.shortcut(live, input.letter));
      case 'text': return this.type(live, input.text);
    }
  }

  async home(sessionId: string) {
    this.sendTo(this.shown(sessionId), BUTTON, { button: 'home' });
  }

  /** Turned to a side given, or to the other one. */
  async rotate(sessionId: string, to?: SimulatorOrientation) {
    const live = this.shown(sessionId);
    if (to === live.state.orientation) return;
    const orientation: SimulatorOrientation = to ?? (live.state.orientation === 'portrait' ? 'landscape_left' : 'portrait');
    this.sendTo(live, ORIENTATION, { orientation: heldFor(orientation, live.state.fold) });
    if (live.state.fold) this.waitTurn(sessionId, live);
    if (live.film) this.countSideways(live, live.film);
    if (live.points) live.points = { width: live.points.height, height: live.points.width };
    this.change(sessionId, live, { orientation, pointer: null });
  }

  /** Folds an iPhone Duo, whose other screen then shows: the size of the picture changes once it does (reshape). */
  async fold(sessionId: string, to: SimulatorFold) {
    const live = this.shown(sessionId);
    if (!live.state.fold) throw new Error('this device does not fold');
    if (to === live.state.fold) return;
    this.sendTo(live, FOLD, { pose: to });
  }

  /** The same for the agent, whose touches wait for the other screen. */
  async foldAndWait(sessionId: string, to: SimulatorFold) {
    const live = this.acting(sessionId, 'fold');
    await this.fold(sessionId, to);
    for (let waited = 0; live.state.fold !== to && waited < FOLD_MS; waited += 100) await this.pause(100);
    if (live.state.fold !== to) throw new Error('the device did not fold');
    await this.pause(FOLDED_MS);
  }

  /** The agent's touch, held `ms`, its pointer shown to the user. */
  async touch(sessionId: string, x: number, y: number, ms = HOLD_MS) {
    const live = this.acting(sessionId, 'touch', { x, y });
    await this.next(live, async () => {
      this.touchAt(live, 'begin', x, y);
      await this.pause(ms);
      this.touchAt(live, 'end', x, y);
    });
  }

  async swipe(sessionId: string, from: { x: number; y: number }, to: { x: number; y: number }, ms = DEFAULT_SWIPE_MS) {
    const live = this.acting(sessionId, 'swipe', from);
    await this.next(live, async () => {
      const steps = Math.max(2, Math.round(ms / SWIPE_STEP_MS));
      this.touchAt(live, 'begin', from.x, from.y);
      for (let step = 1; step <= steps; step++) {
        await this.pause(SWIPE_STEP_MS);
        this.touchAt(live, 'move', from.x + ((to.x - from.x) * step) / steps, from.y + ((to.y - from.y) * step) / steps);
      }
      this.touchAt(live, 'end', to.x, to.y);
    });
    this.acting(sessionId, 'swipe', to);
  }

  async write(sessionId: string, text: string) { await this.type(this.acting(sessionId, 'type'), text); }

  /** Home or rotate, as the agent. */
  async button(sessionId: string, button: 'home' | 'rotate') {
    this.acting(sessionId, button);
    await this[button](sessionId);
  }

  /** The screen as shown, in full, for the user's message. */
  async capture(sessionId: string): Promise<Buffer> {
    return this.picture(this.shown(sessionId), ['-s', 'format', 'png'], 'png');
  }

  /** The screen as shown, small enough for the agent, whose touches are then given in its pixels. */
  async look(sessionId: string): Promise<SimulatorPicture> {
    const live = this.acting(sessionId, 'screenshot');
    const data = await this.picture(live, ['-Z', String(AGENT_PICTURE), '-s', 'format', 'jpeg', '-s', 'formatOptions', '80'], 'jpg');
    return { data: data.toString('base64'), mediaType: 'image/jpeg', ...this.agentSize(sessionId) };
  }

  /** What is on the screen, for the page; null while iOS does not tell. */
  async elements(sessionId: string): Promise<{ udid: string; elements: ScreenElement[] | null }> {
    const live = this.shown(sessionId), { udid, family } = live.state;
    const answer = await this.ask(sessionId, live, '/ax');
    return { udid, elements: answer.ok ? screenElements(answer.text, family) : null };
  }

  /** The same for the agent, each with the name it is touched by. An app just opened tells nothing for a few seconds: asked again meanwhile. */
  async listElements(sessionId: string): Promise<string> {
    const { screen, nodes } = await this.patiently(sessionId, this.acting(sessionId, 'elements'), '/ax/snapshot');
    const { width, height } = asJson(screen), live = this.shown(sessionId);
    if (typeof width === 'number' && typeof height === 'number' && width > 0 && height > 0) live.points = { width, height };
    return toldElements(nodes);
  }

  /** The agent's touch of an element, by its name: where it is now, or not at all; then what it changed, once the screen is still. */
  async touchElement(sessionId: string, ref: string, long: boolean): Promise<string> {
    const live = this.acting(sessionId, 'touch');
    let target: unknown;
    // only the touch holds back what else is typed or touched: the screen may take long to be still
    await this.next(live, async () => {
      const answer = await this.ask(sessionId, live, '/ax/act', { ref, action: long ? 'longpress' : 'tap' });
      if (!answer.ok) throw refusal(answer);
      ({ target } = answer.json);
      const { x, y } = asJson(asJson(target).center);
      if (live.points && typeof x === 'number' && typeof y === 'number') this.acting(sessionId, 'touch', { x: x / live.points.width, y: y / live.points.height });
    });
    return `touched ${toldTarget(target)}\n${await this.settle(sessionId).catch((error: unknown) => { if (error instanceof ElementError) return 'screen: nothing told yet'; throw error; })}`;
  }

  /** Waits until the screen stops moving; what changed since the agent last looked. */
  async settle(sessionId: string): Promise<string> {
    return toldChange(await this.patiently(sessionId, this.acting(sessionId, 'wait'), `/ax/settle?timeoutMs=${SETTLE_MS}`));
  }

  private async patiently(sessionId: string, live: Live, path: string): Promise<Json> {
    const deadline = this.now() + ELEMENTS_MS;
    for (;;) {
      const answer = await this.ask(sessionId, live, path);
      if (answer.ok) return answer.json;
      const why = refusal(answer);
      if (!(why instanceof ElementError) || this.now() > deadline) throw why;
      await this.pause(ELEMENTS_AGAIN_MS);
    }
  }

  /** Asks serve-sim about the device while the session still has it, without ever starting it again. */
  private async ask(sessionId: string, live: Live, path: string, body?: object): Promise<Told> {
    if (this.live.get(sessionId) !== live || live.state.phase !== 'live' || !this.host) throw new Error('no simulator is live in this session');
    const answer = await fetch(`${await this.host}/helper/${live.state.udid}${path}`, {
      signal: AbortSignal.timeout(SETTLE_MS + 20_000), ...(body ? { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) } : {}),
    });
    const text = await answer.text();
    let json: Json | null = null;
    try { if (text.length < MAX_TOLD) json = asJson(JSON.parse(text)); } catch { /* not its own words: its process stopped halfway */ }
    return { ok: answer.ok && json !== null, status: answer.status, text, json: json ?? {} };
  }

  private async startFilm(sessionId: string) {
    const live = this.shown(sessionId);
    if (live.film) return;
    this.dropVideo(sessionId);
    mkdirSync(this.films, { recursive: true });
    const folder = mkdtempSync(path.join(this.films, 'film-')), file = path.join(folder, 'film.mp4');
    const display = this.displayOf(live);
    const process = (this.deps.film ?? filmScreen)(live.state.udid, file, display);
    const film: Filming = { process, folder, sideways: 0, turnedAt: this.now(), asked: false, watch: setInterval(() => {
      if (this.now() - (live.state.film?.since ?? this.now()) > MAX_FILM_MS || sizeOf(file) > MAX_FILM_BYTES) this.endFilm(sessionId, live);
    }, WATCH_FILM_MS), over: Promise.resolve() };
    film.watch.unref();
    live.film = film;
    film.over = process.ended.then((whole) => this.keepFilm(sessionId, live, film, whole));
    film.over.catch(() => {});
    this.change(sessionId, live, { film: { phase: 'starting', since: this.now() } });
    await process.started.catch(async (error: unknown) => { await film.over.catch(() => {}); throw error; });
    if (live.film !== film) return;
    film.sideways = 0;
    film.turnedAt = this.now();
    this.change(sessionId, live, { film: { phase: 'on', since: this.now() } });
    film.over.catch((error: unknown) => { if (!film.asked) this.deps.log('the film stopped on its own', error); });
    if (this.displayOf(live) !== display) this.endFilm(sessionId, live);
  }

  /** Asks for the end of the film: it is kept once simctl is done with it. */
  private endFilm(sessionId: string, live: Live) {
    const { film } = live;
    if (!film || live.state.film?.phase !== 'on') return;
    film.asked = true;
    film.process.stop();
    this.change(sessionId, live, { film: { ...live.state.film, phase: 'ending' } });
  }

  private async cutFilm(sessionId: string) {
    const live = this.shown(sessionId), { film } = live;
    this.endFilm(sessionId, live);
    await film?.over;
  }

  /** The film is over: kept for the page if it is whole and the session still has the device, thrown away otherwise. */
  private async keepFilm(sessionId: string, live: Live, film: Filming, whole: boolean) {
    clearInterval(film.watch);
    const shown = () => live.film === film && this.live.get(sessionId) === live;
    const file = path.join(film.folder, 'film.mp4');
    const ms = this.now() - (live.state.film?.since ?? this.now());
    this.countSideways(live, film);
    let video: SimulatorState['video'] = null, failure: unknown;
    try {
      if (!whole) throw new Error('simctl recordVideo');
      if (shown() && film.sideways > ms / 2) await turnFile(file);
      video = { id: randomUUID(), ms, size: (await stat(file)).size };
    } catch (error) { failure = error; }
    if (!shown() || !video) rmSync(film.folder, { recursive: true, force: true });
    if (!shown()) return;
    live.film = null;
    if (video) live.video = film.folder;
    this.change(sessionId, live, { film: null, video });
    if (failure) throw failure;
  }

  /** How long the device was turned while it is filmed: the film is turned as it was for the longest. */
  private countSideways(live: Live, film: Filming) {
    const now = this.now();
    if (live.state.orientation !== 'portrait') film.sideways += now - film.turnedAt;
    film.turnedAt = now;
  }

  /** Where the last film is, for the page to play, or null. */
  film(sessionId: string): string | null {
    const folder = this.live.get(sessionId)?.video;
    return folder ? path.join(folder, 'film.mp4') : null;
  }

  private dropVideo(sessionId: string) {
    const live = this.live.get(sessionId);
    if (!live?.video) return;
    rmSync(live.video, { recursive: true, force: true });
    live.video = null;
    this.change(sessionId, live, { video: null });
  }

  /** The device leaves: its film ends, thrown away once simctl is done with it. */
  private forgetFilms(live: Live) {
    if (live.video) rmSync(live.video, { recursive: true, force: true });
    live.film?.process.stop();
    live.film = null;
    live.video = null;
  }

  /** The films an Open Space that crashed left: one may still be going on, by the only path it can have. */
  private async clearFilms() {
    if (!existsSync(this.films)) return;
    await this.deps.run('/usr/bin/pkill', ['-INT', '-f', this.films.replace(/[^\w/-]/g, '.')]);
    rmSync(this.films, { recursive: true, force: true });
  }

  /** The size of the picture the agent sees: its touches are pixels of it. */
  agentSize(sessionId: string): { width: number; height: number } {
    const { size, orientation } = this.shown(sessionId).state;
    const { width, height } = size!;
    const scale = Math.min(1, AGENT_PICTURE / Math.max(width, height));
    const upright = { width: Math.round(width * scale), height: Math.round(height * scale) };
    return orientation === 'portrait' ? upright : { width: upright.height, height: upright.width };
  }

  private displayOf({ screens, state }: Live) { return state.size && displayShown(screens, state.size); }

  private async picture(live: Live, convert: readonly string[], extension: string): Promise<Buffer> {
    const display = this.displayOf(live);
    const folder = await mkdtemp(path.join(os.tmpdir(), 'atrium-simulator-'));
    try {
      const shot = path.join(folder, 'screen.png'), made = path.join(folder, `shown.${extension}`);
      const taken = await this.simctl('io', live.state.udid, 'screenshot', '--type=png', ...(display ? [`--display=${display}`] : []), shot);
      if (taken.code) throw new Error(taken.stderr || 'no screenshot');
      const turned = live.state.orientation === 'landscape_left' ? ['-r', '90'] : [];
      const converted = await this.deps.run('/usr/bin/sips', [...turned, ...convert, shot, '--out', made]);
      if (converted.code) throw new Error(converted.stderr || 'no picture');
      return await readFile(made);
    } finally {
      await rm(folder, { recursive: true, force: true });
    }
  }

  private shown(sessionId: string): Live {
    const live = this.live.get(sessionId);
    if (live?.state.phase !== 'live') throw new Error('no simulator is live in this session');
    return live;
  }

  /** The agent does something in it: said for a few seconds, with where it touches. */
  private acting(sessionId: string, act: SimulatorAct, at?: { x: number; y: number }): Live {
    const live = this.shown(sessionId);
    clearTimeout(live.acting);
    live.acting = setTimeout(() => { if (this.live.get(sessionId) === live) this.change(sessionId, live, { act: null }); }, ACT_MS);
    live.acting.unref();
    this.change(sessionId, live, { act, ...(at ? { pointer: { ...at, touches: (live.state.pointer?.touches ?? 0) + 1 } } : {}) });
    return live;
  }

  private touchAt(live: Live, type: 'begin' | 'move' | 'end', x: number, y: number) {
    const { orientation } = live.state;
    const edge = type === 'begin' && y >= HOME_BAND ? { edge: orientation === 'portrait' ? BOTTOM_EDGE : LEFT_EDGE } : {};
    this.sendTo(live, TOUCH, { type, ...uprightPoint(orientation, x, y), ...edge });
  }

  private type(live: Live, text: string): Promise<void> {
    const waiting = live.typed !== '';
    live.typed += text;
    if (waiting) return live.queue;
    return this.next(live, async () => {
      const all = live.typed;
      live.typed = '';
      const layout = layoutOf(await this.keyboard(live)), events = layout && textEvents(all, layout);
      await (events ? this.press(live, events) : this.paste(live, all));
    });
  }

  private async paste(live: Live, text: string) {
    const copied = await this.deps.run('/usr/bin/xcrun', ['simctl', 'pbcopy', live.state.udid], { input: text, timeout: 15_000, env: { ...process.env, LANG: UTF8, LC_ALL: UTF8 } });
    if (copied.code) throw new Error(copied.stderr || 'the text could not be pasted');
    await this.shortcut(live, 'v');
  }

  private async shortcut(live: Live, letter: string) {
    await this.press(live, shortcutEvents(letter, layoutOf(await this.keyboard(live)) ?? undefined));
  }

  private keyboard(live: Live): Promise<string> {
    const read = () => this.simctl('spawn', live.state.udid, 'defaults', 'read', 'com.apple.keyboard.preferences', 'KeyboardsCurrentAndNext').then(({ code, stdout }) => (code ? '' : /"([^"]+)"/.exec(stdout.toString())?.[1] ?? ''));
    if (!live.keyboard) live.keyboard = { name: read(), at: this.now() };
    else if (this.now() - live.keyboard.at > KEYBOARD_MS) {
      const { name } = live.keyboard, next = read();
      live.keyboard = { name, at: this.now() };
      void next.then(() => { if (live.keyboard) live.keyboard.name = next; });
    }
    return live.keyboard.name;
  }

  private async press(live: Live, events: readonly KeyEvent[]) {
    for (const event of events) {
      this.sendTo(live, KEY, event);
      await this.pause(KEY_GAP_MS);
    }
  }

  /** One thing at a time in a device, in order; a failure is told to who asked and holds nothing back. */
  private next(live: Live, work: () => Promise<void>): Promise<void> {
    const done = live.queue.then(work);
    live.queue = done.catch(() => {});
    return done;
  }

  private sendTo(live: Live, tag: number, body: object) {
    if (live.socket?.readyState !== WebSocket.OPEN) return;
    live.socket.send(Buffer.concat([Buffer.from([tag]), Buffer.from(JSON.stringify(body))]));
  }

  private async list(): Promise<Listed[]> {
    const listed = await this.simctl('list', 'devices', 'available', '-j');
    if (listed.code) throw new Error(listed.stderr || 'simctl does not answer');
    return parseDevices(listed.stdout.toString());
  }

  /** A new device of the same model and iOS, blank: a device that is on cannot be cloned. */
  private async copy(udid: string): Promise<string> {
    const all = await this.list();
    const model = all.find((each) => each.udid === udid);
    if (!model) throw new Error('unknown device');
    const made = await this.simctl('create', copyName(model.name, all.map((each) => each.name)), model.type, model.runtime);
    if (made.code) throw new Error(made.stderr || 'the device could not be created');
    return made.stdout.toString().trim();
  }

  private async boot(udid: string): Promise<{ reason: SimulatorFailure; detail: string } | null> {
    const ready = await this.deps.run('/usr/bin/xcrun', ['simctl', 'bootstatus', udid, '-b'], { timeout: BOOT_MS });
    if (ready.code === 0) return null;
    // bootstatus may give up on a device that is on (serve-sim saw it with Xcode 27)
    const on = await this.list().then((all) => all.find((each) => each.udid === udid)?.booted, () => false);
    if (ready.stderr !== 'timeout' && on) return null;
    return ready.stderr === 'timeout' ? { reason: 'timeout', detail: `simctl bootstatus: ${BOOT_MS / 1000} s` } : { reason: 'boot', detail: ready.stderr || ready.stdout.toString().trim().slice(-500) };
  }

  /** The device's input, and its size with its first picture. */
  private async connect(sessionId: string, live: Live): Promise<{ width: number; height: number }> {
    const host = await this.address();
    const address = `${host}/helper/${live.state.udid}`;
    const deadline = this.now() + PICTURE_MS;
    let size: { width: number; height: number } | null = null;
    while (!size) {
      const answer = await fetch(`${address}/config`, { signal: AbortSignal.timeout(5_000) }).then((each) => (each.ok ? each.json() : null), () => null);
      size = sizeIn(asJson(answer));
      if (size) break;
      if (this.now() > deadline) throw new Error('no picture of the simulator');
      else await this.pause(250);
      if (this.live.get(sessionId) !== live || !this.host) throw new Error('serve-sim');
    }
    const screens = await this.simctl('io', live.state.udid, 'enumerate');
    if (this.live.get(sessionId) !== live || !this.host) throw new Error('serve-sim');
    live.screens = screens.code ? '' : screens.stdout.toString();
    const socket = new WebSocket(`${address.replace('http', 'ws')}/ws`);
    live.socket = socket;
    socket.on('message', (data: Buffer) => { if (data[0] === CONFIG) this.reshape(sessionId, live, data.subarray(1).toString()); });
    await new Promise<void>((resolve, reject) => { socket.once('open', resolve); socket.once('error', reject); });
    socket.on('error', () => {});
    socket.on('close', () => { if (this.live.get(sessionId) === live && live.socket === socket) this.fail(sessionId, live, 'picture', 'serve-sim'); });
    return size;
  }

  private waitTurn(sessionId: string, live: Live) {
    clearTimeout(live.turning);
    live.turning = setTimeout(() => { live.turning = undefined; if (live.told) this.reshape(sessionId, live, live.told); }, TURN_MS);
    live.turning.unref();
  }

  /** The screen shown is another one, or a foldable is folded or turned otherwise. */
  private reshape(sessionId: string, live: Live, told: string) {
    if (this.live.get(sessionId) !== live) return;
    live.told = told;
    let config: Json;
    try { config = asJson(JSON.parse(told)); } catch { return; }
    const size = sizeIn(config), fold = typeof config.hingeDegrees === 'number' ? foldAt(config.hingeDegrees) : live.state.fold;
    const resized = !!size && !!live.state.size && size.width !== live.state.size.width;
    const orientation = fold && !live.turning ? turnedAs(config.orientation) : live.state.orientation;
    const moved = resized || orientation !== live.state.orientation;
    if (!moved && fold === live.state.fold) return;
    if (moved && live.film) this.countSideways(live, live.film);
    if (resized) this.endFilm(sessionId, live);
    if (moved) live.points = null;
    this.change(sessionId, live, { ...(fold ? { fold } : {}), ...(resized ? { size } : {}), ...(moved ? { orientation, pointer: null } : {}) });
  }

  private address(): Promise<string> {
    if (this.host) return this.host;
    const host: Promise<string> = this.deps.host.start(() => {
      if (this.host === host) this.host = null;
      for (const [sessionId, live] of this.live) if (live.state.phase === 'live') this.fail(sessionId, live, 'picture', 'serve-sim');
    }).catch((error: unknown) => { if (this.host === host) this.host = null; throw error; });
    this.host = host;
    return host;
  }

  private stopHost() {
    clearInterval(this.watching);
    this.watching = undefined;
    this.lightHost?.stop();
    if (!this.host) return;
    this.host = null;
    this.deps.host.stop();
  }

  private watchDevices() {
    this.watching ??= setInterval(() => { void this.lookForOff(); }, WATCH_MS);
    this.watching.unref();
  }

  /** The live devices that are no longer on, shut down from Xcode or by a command, say so. */
  async lookForOff() {
    const before = [...this.live].filter(([, live]) => live.state.phase === 'live' || (live.state.owned && live.state.failure?.reason === 'picture'));
    const all = await this.list().catch(() => null);
    if (!all) return;
    for (const [sessionId, live] of before) {
      if (this.live.get(sessionId) !== live || live.state.phase === 'starting') continue;
      const device = all.find((each) => each.udid === live.state.udid && each.booted);
      if (device) live.bootedAt ??= device.bootedAt;
      if (!device || device.bootedAt !== live.bootedAt) this.disown(sessionId, live);
      if (!device && live.state.phase === 'live') this.fail(sessionId, live, 'off', '');
    }
  }

  private disown(sessionId: string, live: Live) {
    if (!live.state.owned) return;
    this.save({ owned: this.saved.owned.filter((each) => each.udid !== live.state.udid) });
    this.change(sessionId, live, { owned: false });
  }

  private close(live: Live) {
    clearTimeout(live.acting);
    clearTimeout(live.turning);
    const { socket } = live;
    live.socket = null;
    socket?.close();
    for (const res of live.viewers) res.destroy();
    this.forgetFilms(live);
  }

  private fail(sessionId: string, live: Live, reason: SimulatorFailure, detail: string) {
    this.close(live);
    this.deps.log(`simulator ${live.state.name}: ${reason}`, detail);
    this.change(sessionId, live, { phase: 'failed', failure: { reason, detail: detail.slice(0, 500) }, act: null });
  }

  private change(sessionId: string, live: Live, changes: Partial<SimulatorState>) {
    live.state = { ...live.state, ...changes };
    this.tell(sessionId, live);
  }

  private tell(sessionId: string, live: Live) { this.deps.onState(sessionId, live.state); }

  private simctl(...args: string[]) { return this.deps.run('/usr/bin/xcrun', ['simctl', ...args]); }

  private read(): Saved {
    try {
      const saved = asJson(JSON.parse(readFileSync(this.deps.file, 'utf8')));
      const owned = asArray(saved.owned).map(asJson).flatMap(({ udid, at }) => (typeof udid === 'string' && SIMULATOR_UDID.test(udid) && typeof at === 'number' ? [{ udid, at }] : []));
      return { owned, last: asString(saved.last) || null };
    } catch {
      return { owned: [], last: null };
    }
  }

  private save(changes: Partial<Saved>) {
    this.saved = { ...this.saved, ...changes };
    try { writeFileSync(this.deps.file, JSON.stringify(this.saved), { mode: 0o600 }); } catch (error) { this.deps.log('cannot write the simulators down', error); }
  }
}
