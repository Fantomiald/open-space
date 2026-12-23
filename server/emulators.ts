// An Android emulator per session, shown and touched as an iOS simulator is (server/simulators.ts), on macOS, Windows and
// Linux: the same calls, answered with the tools of the Android SDK already on this computer.
//
// The emulator runs with no window of its own. Its picture is what its `screenrecord` films (server/android-video.ts), its
// touches go by its gRPC service (server/android-control.ts), or by `adb` when it was started elsewhere and keeps that
// service to itself. A device belongs to one session at a time; Open Space shuts down only those it started.
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { mkdtemp, readFile, rm, stat, writeFile } from 'node:fs/promises';
import type http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { WebSocket } from 'ws';
import {
  AVD_PREFIX, MAX_FILM_MS, MAX_SIMULATORS, type PictureQuality, placeOfSimulator, type ScreenElement, sessionOfSimulator, SIMULATOR_KEYS, type SimulatorAct, type SimulatorAction, type SimulatorDevice, type SimulatorFailure,
  type SimulatorFold, simulatorId, type SimulatorInput, type SimulatorKey, type SimulatorOrientation, simulatorsOf, type SimulatorState, TOO_LATE_CODE, type AndroidSupport,
} from '../shared/simulator.ts';
import { EmulatorControl, type Finger, keyEvent, textEvent, touchEvent } from './android-control.ts';
import { androidElements, type Named, named, toldDifference, toldNamed } from './android-elements.ts';
import { type AndroidSdk, androidEnvironment, androidSupport, type Avd, controlOf, findSdk, listAvds, runningSerials } from './android-sdk.ts';
import { lightSize, record, type Record as RecordScreen, type Recorder } from './android-video.ts';
import { asArray, asJson, asString } from './json.ts';
import { quoted } from './simulator-elements.ts';
import { lateness } from './simulator-light.ts';
import { ElementError, type Ran, type Run, type SimulatorPicture } from './simulators.ts';

const BOOT_MS = 180_000;
const ASK_MS = 30_000;
const OFF_MS = 30_000;
/** a recorder that lasted this long ended by its own limit, not by a refusal */
const RECORDED_MS = 5000;
/** what `screenrecord` takes at most before Android 14, in seconds */
const OLD_LIMIT = 180;
const LIMITLESS_API = 34;
const POLL_MS = 1000;
const ACT_MS = 4000;
const HOLD_MS = 60;
const SWIPE_STEP_MS = 16;
const DEFAULT_SWIPE_MS = 300;
/** how often a device shown is looked at: whether it is still on, and how it is turned */
const WATCH_MS = 2000;
/** the wheel is a finger that drags: lifted once the wheel rests */
const WHEEL_REST_MS = 140;
/** how long the screen may take to be still after a touch */
const SETTLE_MS = 5000;
const SETTLE_STEP_MS = 400;
const MAX_UNSENT = 1024 * 1024;
const SHARP_BITS = 8_000_000, LIGHT_BITS = 2_000_000, LIGHT_WIDTH = 540;
/** between two pictures for a browser that decodes no video */
const PICTURE_MS = 500;
const MAX_FILM_BYTES = 180 * 1024 * 1024;
const FILM_START_MS = 10_000;
const FILM_ON_DEVICE = '/data/local/tmp/atrium-film.mp4';

/** The keys by the names the emulator takes, and by the numbers `adb` does. */
const BUTTONS = { home: ['GoHome', 3], back: ['GoBack', 4], appSwitcher: ['AppSwitch', 187], lock: ['Power', 26], volumeUp: ['AudioVolumeUp', 24], volumeDown: ['AudioVolumeDown', 25] } as const;
type Button = keyof typeof BUTTONS;
const KEYS: { [key in SimulatorKey]: number } = { Enter: 66, Escape: 111, Backspace: 67, Delete: 112, Tab: 61, ArrowUp: 19, ArrowDown: 20, ArrowLeft: 21, ArrowRight: 22 };
const CTRL = 113, PASTE = 279, LETTER_A = 29;

interface Filming { folder: string; id: string; since: number; over: Promise<void>; stop: () => void; asked: boolean }

interface Live {
  state: SimulatorState;
  /** its screen as it was made, and how many quarters what it shows is turned from there */
  natural: { width: number; height: number };
  quarters: number;
  api: number;
  /** the process started here: ended by it while no name reaches the device yet, waited for before it is started again */
  process?: { kill: () => void; ended: Promise<void> };
  avd: string;
  serial: string;
  /** it was not among those that run, the last time they were looked at */
  missed?: boolean;
  control: EmulatorControl | null;
  viewers: Set<{ destroy(): unknown }>;
  queue: Promise<unknown>;
  acting?: NodeJS.Timeout;
  film: Filming | null;
  video: string | null;
  names: { all: Named[]; next: number };
  /** where the finger of the wheel is, while it drags */
  wheel: { x: number; y: number; rest: NodeJS.Timeout } | null;
  /** the last place of a finger that moves, for `adb`, which takes them one by one */
  moving: string | null;
}

export interface EmulatorsDeps {
  platform: NodeJS.Platform;
  env: NodeJS.ProcessEnv;
  /** where the devices Open Space started are written down, to shut them down after a crash */
  file: string;
  run: Run;
  runDetached: (program: string, args: readonly string[]) => void;
  /** starts an emulator, which lives on its own; `onEnd` once it is over, with the end of what it said */
  launch?: (program: string, args: readonly string[], env: NodeJS.ProcessEnv, onEnd: (said: string) => void) => () => void;
  record?: RecordScreen;
  connect?: (port: number, token: string) => EmulatorControl;
  /** another engine has a device under this name: its place is taken, and one may be put beside it */
  held: (sessionId: string) => boolean;
  onState: (sessionId: string, state: SimulatorState | null) => void;
  onSupport: (support: AndroidSupport) => void;
  log: (message: string, error?: unknown) => void;
  now?: () => number;
  pause?: (ms: number) => Promise<void>;
}

const udidOf = (avd: string) => `${AVD_PREFIX}${avd}`;
const avdOf = (udid: string) => udid.slice(AVD_PREFIX.length);

/** Lets an emulator live apart, its last words kept to say why it would not start. */
const launch: NonNullable<EmulatorsDeps['launch']> = (program, args, env, onEnd) => {
  const child = spawn(program, args, { env, stdio: ['ignore', 'pipe', 'pipe'], detached: true, windowsHide: true });
  let said = '', over = false;
  const hear = (piece: Buffer) => { said = (said + piece.toString()).slice(-4000); };
  child.stdout.on('data', hear);
  child.stderr.on('data', hear);
  const end = () => { if (over) return; over = true; onEnd(said.split('\n').filter((line) => /ERROR|FATAL|PANIC/.test(line)).join('\n') || said.trim().slice(-500)); };
  child.once('error', (error) => { said += String(error); end(); });
  child.once('exit', end);
  child.unref();
  return () => { child.kill(); };
};

export class Emulators {
  private readonly deps: EmulatorsDeps;
  private readonly now: () => number;
  private readonly pause: (ms: number) => Promise<void>;
  private readonly live = new Map<string, Live>();
  private readonly turns = new Map<string, number>();
  private readonly stops = new Map<string, number>();
  private readonly joining = new Set<string>();
  private readonly goingOff = new Map<string, Promise<void>>();
  private readonly films: string;
  private sdk: AndroidSdk | null = null;
  private supported: AndroidSupport = 'noSdk';
  private saved: { owned: string[]; last: string | null };
  private watching: NodeJS.Timeout | undefined;

  constructor(deps: EmulatorsDeps) {
    this.deps = deps;
    this.now = deps.now ?? Date.now;
    this.pause = deps.pause ?? ((ms) => new Promise((resolve) => setTimeout(resolve, ms)));
    this.films = `${deps.file.replace(/\.json$/, '')}-films`;
    this.saved = this.read();
  }

  get support(): AndroidSupport { return this.supported; }
  has(sessionId: string): boolean { return this.live.has(sessionId); }
  states(): Record<string, SimulatorState> { return Object.fromEntries([...this.live].map(([id, live]) => [id, live.state])); }

  /** Looks for the SDK, then shuts down what an Open Space that crashed left on. `adb` is only asked when there was one: it would start its own server. */
  async init() {
    this.check();
    rmSync(this.films, { recursive: true, force: true });
    const { owned } = this.saved;
    this.save({ owned: [] });
    if (!owned.length || this.supported !== 'ready') return;
    for (const { serial, avd } of await this.running()) if (owned.includes(avd)) await this.adb(serial, ['emu', 'kill']);
  }

  check(): AndroidSupport {
    this.sdk = findSdk(this.deps.env, this.deps.platform);
    const support = androidSupport(this.sdk);
    if (support !== this.supported) { this.supported = support; this.deps.onSupport(support); }
    return support;
  }

  async devices(): Promise<SimulatorDevice[]> {
    if (this.check() !== 'ready') return [];
    const on = new Set((await this.running().catch(() => [])).map(({ avd }) => avd));
    const holders = new Map([...this.live].map(([sessionId, live]) => [live.avd, sessionOfSimulator(sessionId)]));
    return this.avds().map((avd) => ({
      udid: udidOf(avd.id), name: avd.name, version: avd.version, platform: 'android', family: avd.tablet ? 'ipad' : 'iphone', booted: on.has(avd.id) && !this.goingOff.has(avd.id),
      sessionId: holders.get(avd.id) ?? null, last: avd.id === this.saved.last, ...(avd.whole ? {} : { broken: true as const }),
    }));
  }

  async act(sessionId: string, action: SimulatorAction) {
    switch (action.kind) {
      case 'start': if (action.beside) await this.startBeside(sessionId, action.udid); else await this.start(sessionId, action.udid); return;
      case 'copy': throw new Error('an emulator is copied in Android Studio');
      case 'fold': return this.fold();
      case 'stop': return this.stop(sessionId);
      case 'rotate': return this.rotate(sessionId, action.to);
      case 'check': this.check(); return;
      case 'devices': case 'elements': return;
      case 'film': return this.startFilm(sessionId);
      case 'cut': return this.cutFilm(sessionId);
      case 'dropVideo': this.dropVideo(sessionId); return;
      default: this.press(this.shown(sessionId), action.kind);
    }
  }

  /** As Simulators.start: resolves once the device is live or has failed, or once a later start or stop of the session took its place. */
  async start(sessionId: string, udid: string, blank = false): Promise<void> {
    if (this.check() !== 'ready') throw new Error(`no emulator here: ${this.supported}`);
    const place = placeOfSimulator(sessionId);
    if (!Number.isInteger(place) || place < 0 || place >= MAX_SIMULATORS) throw new Error('unknown device');
    if (place && !this.holds(sessionOfSimulator(sessionId))) throw new Error('this session has no device to put another one beside');
    const turn = this.nextTurn(sessionId);
    const id = avdOf(udid), avd = this.avds().find((each) => each.id === id);
    if (!avd) throw new Error('unknown device');
    const running = await this.running();
    if (this.turns.get(sessionId) !== turn) return;
    const holder = [...this.live].find(([, live]) => live.avd === id)?.[0];
    if (holder && holder !== sessionId) throw new Error(sessionOfSimulator(holder) === sessionOfSimulator(sessionId) ? 'this device is already beside' : 'this device is used by another session');
    const before = this.live.get(sessionId), again = before?.avd === id;
    if (again && before.state.phase !== 'failed') return;
    const goingOff = this.goingOff.get(id), found = goingOff ? undefined : running.find((each) => each.avd === id);
    const owned = (again && before.state.owned) || !found;
    if (before) this.release(sessionId, before, again);

    const live: Live = {
      state: { udid, name: avd.name, version: avd.version, platform: 'android', family: avd.tablet ? 'ipad' : 'iphone', phase: 'starting', step: found ? 'picture' : 'boot', since: this.now(), owned, orientation: 'portrait', size: null, pointer: null, act: null, film: null, video: null },
      natural: { width: 1, height: 1 }, quarters: 0, api: avd.api, avd: id, serial: found?.serial ?? '', control: null, viewers: new Set(), queue: Promise.resolve(), film: null, video: null, names: { all: [], next: 0 }, wheel: null, moving: null,
    };
    this.live.set(sessionId, live);
    this.save({ ...(place ? {} : { last: id }), ...(owned ? { owned: [...new Set([...this.saved.owned, id])] } : {}) });
    this.deps.onState(sessionId, live.state);
    const current = () => this.live.get(sessionId) === live;
    if (!avd.whole) { this.fail(sessionId, live, 'boot', `system image missing: ${avd.image}`); return; }
    try {
      if (!found) {
        await goingOff;
        if (!current()) return;
        live.serial = await this.boot(avd, live, current, blank);
      }
      if (!current()) return;
      this.change(sessionId, live, { step: 'picture' });
      const reach = this.reach(live.serial);
      live.control = reach && (this.deps.connect ?? ((port, token) => new EmulatorControl(port, token)))(reach.port, reach.token);
      const shown = await this.screen(live);
      if (!current()) { live.control?.close(); return; }
      if (!shown) throw new Error('no picture of the emulator');
      this.change(sessionId, live, { phase: 'live', ...shown });
      this.watching ??= setInterval(() => { void this.watchAll(); }, WATCH_MS);
      this.watching.unref();
    } catch (error) {
      if (current()) this.fail(sessionId, live, error instanceof BootError ? error.reason : 'picture', error instanceof Error ? error.message : String(error));
    }
  }

  /** Starts an emulator and waits for its home screen; its adb serial. */
  private async boot(avd: Avd, live: Live, current: () => boolean, blank: boolean): Promise<string> {
    let over: string | null = null;
    // no sound: with it, macOS asks the user for their microphone
    let ends = () => {};
    const ended = new Promise<void>((resolve) => { ends = resolve; });
    const kill = (this.deps.launch ?? launch)(this.sdk!.emulator, ['-avd', avd.id, '-no-window', '-no-audio', '-no-boot-anim', '-no-snapshot-save', '-grpc-use-token', ...(blank ? ['-wipe-data'] : [])], this.environment(), (said) => { over = said; ends(); });
    live.process = { kill, ended };
    const deadline = this.now() + BOOT_MS;
    while (current()) {
      if (over !== null) throw new BootError('boot', over);
      if (this.now() > deadline) throw new BootError('timeout', `emulator: ${BOOT_MS / 1000} s`);
      const found = (await this.running().catch(() => [])).find((each) => each.avd === avd.id);
      live.serial = found?.serial ?? live.serial;
      if (found && (await this.adb(found.serial, ['shell', 'getprop', 'sys.boot_completed'])).stdout.toString().trim() === '1') return found.serial;
      await this.pause(POLL_MS);
    }
    return '';
  }

  async ensure(sessionId: string): Promise<string> {
    const shown = this.live.get(sessionId)?.state;
    if (shown?.phase !== 'live') {
      const stops = this.stops.get(sessionId);
      const free = (await this.devices()).filter((device) => !device.broken && !device.booted && (!device.sessionId || device.sessionId === sessionId));
      const device = shown ? { udid: shown.udid } : free.find((each) => each.last) ?? free.find((each) => each.family === 'iphone') ?? free[0];
      if (this.stops.get(sessionId) !== stops) throw new Error('the emulator was stopped');
      if (!device) throw new Error('no device to start');
      await this.start(sessionId, device.udid);
      for (let waited = 0; this.live.get(sessionId)?.state.phase === 'starting' && waited < BOOT_MS; waited += 250) await this.pause(250);
    }
    const state = this.live.get(sessionId)?.state;
    if (state?.phase !== 'live') throw new Error(state?.failure?.detail || state?.failure?.reason || 'the emulator was stopped');
    return state.udid;
  }

  /** Has a device under this name, or is about to. */
  holding(sessionId: string) { return this.live.has(sessionId) || this.joining.has(sessionId); }

  private holds(sessionId: string) { return this.live.has(sessionId) || this.deps.held(sessionId); }

  async startBeside(sessionId: string, udid: string): Promise<string | null> {
    const owner = sessionOfSimulator(sessionId);
    const id = Array.from({ length: MAX_SIMULATORS - 1 }, (_, place) => simulatorId(owner, place + 1)).find((each) => !this.holds(each) && !this.joining.has(each));
    if (!id || !this.holds(owner)) return null;
    this.joining.add(id);
    try { await this.start(id, udid); } finally { this.joining.delete(id); }
    return id;
  }

  liveOf(sessionId: string): string[] {
    return simulatorsOf([...this.live.keys()], sessionId).filter((id) => this.live.get(id)?.state.phase === 'live');
  }

  async stopAll(sessionId: string) {
    await Promise.all([...new Set([sessionId, ...simulatorsOf([...this.live.keys(), ...this.turns.keys()], sessionId)])].map((id) => this.stopOne(id)));
  }

  async stop(sessionId: string) { await (placeOfSimulator(sessionId) ? this.stopOne(sessionId) : this.stopAll(sessionId)); }

  /** `quietly`: another device takes its place at once, whose state says so. */
  async stopOne(sessionId: string, quietly = false) {
    this.nextTurn(sessionId);
    this.stops.set(sessionId, (this.stops.get(sessionId) ?? 0) + 1);
    const live = this.live.get(sessionId);
    if (!live) return;
    this.release(sessionId, live, false);
    if (!quietly) this.deps.onState(sessionId, null);
    if (!this.live.size) { clearInterval(this.watching); this.watching = undefined; }
    await this.goingOff.get(live.avd);
  }

  /** The device made blank, then started again; only one Open Space started. */
  async erase(sessionId: string) {
    const live = this.shown(sessionId);
    if (!live.state.owned) throw new Error('this device was turned on elsewhere');
    this.nextTurn(sessionId);
    this.close(live);
    this.change(sessionId, live, { phase: 'starting', step: 'erase', since: this.now(), size: null, pointer: null, act: null, film: null, video: null });
    await this.turnOff(live);
    if (this.live.get(sessionId) !== live) return;
    live.state = { ...live.state, phase: 'failed' };
    await this.start(sessionId, live.state.udid, true);
  }

  private nextTurn(sessionId: string): number {
    const turn = (this.turns.get(sessionId) ?? 0) + 1;
    this.turns.set(sessionId, turn);
    return turn;
  }

  private release(sessionId: string, live: Live, keepOn: boolean) {
    this.live.delete(sessionId);
    this.close(live);
    if (live.state.owned && !keepOn) void this.turnOff(live);
  }

  /** Down, and gone from `adb`'s list: started again before that, it would be refused. */
  private turnOff({ avd, serial, process }: Live): Promise<void> {
    const off: Promise<void> = (async () => {
      if (!serial) process?.kill();
      else if ((await this.running()).some((each) => each.serial === serial && each.avd === avd)) await this.adb(serial, ['emu', 'kill']);
      const late = new Promise<void>((resolve) => { setTimeout(resolve, OFF_MS).unref(); });
      await Promise.race([process?.ended, late]);
      for (let waited = 0; waited < OFF_MS && (await this.running()).some((each) => each.avd === avd); waited += 500) await this.pause(500);
    })().catch((error: unknown) => this.deps.log('cannot shut an emulator down', error)).then(() => {
      if (this.goingOff.get(avd) !== off) return;
      this.goingOff.delete(avd);
      if (![...this.live.values()].some((each) => each.avd === avd)) this.save({ owned: this.saved.owned.filter((each) => each !== avd) });
    });
    this.goingOff.set(avd, off);
    return off;
  }

  shutdown() {
    clearInterval(this.watching);
    // one still starting may outlive its process: the next Atrium looks for it
    this.save({ owned: [...this.live.values()].filter((live) => live.state.owned && !live.serial).map((live) => live.avd) });
    for (const live of this.live.values()) {
      this.close(live);
      if (live.state.owned && !live.serial) live.process?.kill();
      if (live.state.owned && live.serial && this.sdk) this.deps.runDetached(this.sdk.adb, ['-s', live.serial, 'emu', 'kill']);
    }
    this.live.clear();
    rmSync(this.films, { recursive: true, force: true });
  }

  /** The live screen, filmed for this page alone, in the size and weight it asks for; again from now when it falls behind or the screen turns. */
  async stream(sessionId: string, socket: WebSocket, quality: PictureQuality = 'sharp') {
    const live = this.live.get(sessionId);
    if (live?.state.phase !== 'live' || !this.sdk || socket.readyState !== WebSocket.OPEN) { socket.close(); return; }
    const light = quality === 'light', late = lateness(this.now);
    let recorder: Recorder | null = null, behind = false;
    const start = () => {
      const since = this.now();
      recorder = (this.deps.record ?? record)({
        adb: this.sdk!.adb, env: this.environment(), serial: live.serial, bitRate: light ? LIGHT_BITS : SHARP_BITS, ...(light && live.state.size ? { size: lightSize(live.state.size, LIGHT_WIDTH) } : {}),
        limit: live.api >= LIMITLESS_API ? 0 : OLD_LIMIT,
        onEnd: () => { if (!behind && this.now() - since > RECORDED_MS && this.live.get(sessionId) === live) start(); else socket.close(); },
        onFrame: (piece) => {
          if (behind) return;
          socket.send(piece, () => {
            if (!behind || socket.bufferedAmount >= MAX_UNSENT / 2) return;
            if (late.resumed() && quality === 'auto') { socket.close(TOO_LATE_CODE); return; }
            behind = false;
            start();
          });
          if (socket.bufferedAmount < MAX_UNSENT) return;
          // a frame is told from the one before: none can be left out, so it starts again once the page has caught up
          behind = true;
          late.stopped();
          recorder?.stop();
        },
      });
    };
    const viewer = { destroy: () => socket.close() };
    live.viewers.add(viewer);
    socket.on('error', () => {});
    socket.on('close', () => { behind = true; live.viewers.delete(viewer); recorder?.stop(); });
    start();
  }

  /** The same as pictures, one after the other, for a browser that decodes no video. */
  async watch(sessionId: string, res: http.ServerResponse) {
    const live = this.live.get(sessionId);
    if (live?.state.phase !== 'live') { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'Content-Type': 'multipart/x-mixed-replace; boundary=frame', 'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff' });
    live.viewers.add(res);
    let over = false;
    res.on('close', () => { over = true; live.viewers.delete(res); });
    let before: Buffer = Buffer.alloc(0);
    while (!over) {
      const picture: Buffer | null = await this.picture(live).catch(() => null);
      if (!picture) { res.destroy(); return; }
      if (!before.equals(picture)) res.write(Buffer.concat([Buffer.from(`--frame\r\nContent-Type: image/png\r\nContent-Length: ${picture.length}\r\n\r\n`), picture, Buffer.from('\r\n')]));
      before = picture;
      await this.pause(PICTURE_MS);
    }
  }

  async input(sessionId: string, input: SimulatorInput) {
    const live = this.shown(sessionId);
    switch (input.kind) {
      case 'touch': this.fingers(live, [{ x: input.x, y: input.y }], input.type); return;
      case 'pinch': this.fingers(live, [{ x: input.x, y: input.y }, { x: 1 - input.x, y: 1 - input.y }], input.type); return;
      case 'wheel': this.wheel(live, input); return;
      case 'key': this.key(live, input.key, KEYS[input.key]); return;
      case 'shortcut': {
        const letter = input.letter.charCodeAt(0) - 97;
        if (letter >= 0 && letter < 26) await this.next(live, () => this.adb(live.serial, ['shell', 'input', 'keycombination', String(CTRL), String(LETTER_A + letter)]));
        return;
      }
      case 'text': await this.next(live, () => this.type(live, input.text)); return;
    }
  }

  async home(sessionId: string) { this.press(this.shown(sessionId), 'home'); }

  /** Turned as a hand would: an app that keeps to one side stays as it is. */
  async rotate(sessionId: string, to?: SimulatorOrientation) {
    const live = this.shown(sessionId);
    const orientation: SimulatorOrientation = to ?? (live.state.orientation === 'portrait' ? 'landscape_left' : 'portrait');
    const upright: SimulatorOrientation = live.natural.width <= live.natural.height ? 'portrait' : 'landscape_left';
    if (live.control) await live.control.turn(orientation === upright ? 0 : 90);
    else {
      await this.adb(live.serial, ['shell', 'settings', 'put', 'system', 'accelerometer_rotation', '0']);
      await this.adb(live.serial, ['shell', 'settings', 'put', 'system', 'user_rotation', orientation === upright ? '0' : '1']);
    }
    for (let waited = 0; waited < 2000 && this.live.get(sessionId) === live && live.state.orientation !== orientation; waited += 300) { await this.pause(300); await this.follow(sessionId, live); }
  }

  async fold(): Promise<void> { throw new Error('this device does not fold'); }
  async foldAndWait(_sessionId: string, _to: SimulatorFold): Promise<void> { return this.fold(); }

  async touch(sessionId: string, x: number, y: number, ms = HOLD_MS) {
    const live = this.acting(sessionId, 'touch', { x, y });
    await this.next(live, async () => {
      this.fingers(live, [{ x, y }], 'begin');
      await this.pause(ms);
      this.fingers(live, [{ x, y }], 'end');
    });
  }

  async swipe(sessionId: string, from: { x: number; y: number }, to: { x: number; y: number }, ms = DEFAULT_SWIPE_MS) {
    const live = this.acting(sessionId, 'swipe', from);
    await this.next(live, async () => {
      const steps = Math.max(2, Math.round(ms / SWIPE_STEP_MS));
      this.fingers(live, [from], 'begin');
      for (let step = 1; step <= steps; step++) {
        await this.pause(SWIPE_STEP_MS);
        this.fingers(live, [{ x: from.x + (to.x - from.x) * step / steps, y: from.y + (to.y - from.y) * step / steps }], step === steps ? 'end' : 'move');
      }
    });
    this.acting(sessionId, 'swipe', to);
  }

  async write(sessionId: string, text: string) { const live = this.acting(sessionId, 'type'); await this.next(live, () => this.type(live, text)); }

  async button(sessionId: string, button: 'home' | 'rotate' | 'back') {
    const live = this.acting(sessionId, button);
    if (button === 'rotate') await this.rotate(sessionId);
    else this.press(live, button);
  }

  capture(sessionId: string): Promise<Buffer> { return this.picture(this.shown(sessionId)); }

  async look(sessionId: string): Promise<SimulatorPicture> {
    const live = this.acting(sessionId, 'screenshot');
    await this.follow(sessionId, live);
    const whole = await this.picture(live), size = this.agentSize(sessionId);
    if (this.deps.platform !== 'darwin') return { data: whole.toString('base64'), mediaType: 'image/png', ...size };
    const folder = await mkdtemp(path.join(os.tmpdir(), 'atrium-emulator-'));
    try {
      const shot = path.join(folder, 'screen.png'), made = path.join(folder, 'shown.jpg');
      await writeFile(shot, whole);
      const converted = await this.deps.run('/usr/bin/sips', ['-Z', String(Math.max(size.width, size.height)), '-s', 'format', 'jpeg', '-s', 'formatOptions', '80', shot, '--out', made]);
      if (converted.code) throw new Error(converted.stderr || 'no picture');
      return { data: (await readFile(made)).toString('base64'), mediaType: 'image/jpeg', ...size };
    } finally { await rm(folder, { recursive: true, force: true }); }
  }

  /** The size of the picture the agent sees: whole where nothing here makes it smaller. */
  agentSize(sessionId: string): { width: number; height: number } {
    const { size, orientation } = this.shown(sessionId).state, { width, height } = size!;
    const scale = this.deps.platform === 'darwin' ? Math.min(1, 1000 / height) : 1, upright = { width: Math.round(width * scale), height: Math.round(height * scale) };
    return orientation === 'portrait' ? upright : { width: upright.height, height: upright.width };
  }

  async elements(sessionId: string): Promise<{ udid: string; elements: ScreenElement[] | null }> {
    const live = this.shown(sessionId);
    await this.follow(sessionId, live);
    return { udid: live.state.udid, elements: await this.onScreen(live) };
  }

  async listElements(sessionId: string): Promise<string> {
    const live = this.acting(sessionId, 'elements');
    await this.follow(sessionId, live);
    return (await this.name(live)).map(toldNamed).join('\n');
  }

  /** As Simulators.touchElement: touched where it is now, then what that changed. */
  async touchElement(sessionId: string, ref: string, long: boolean): Promise<string> {
    const live = this.acting(sessionId, 'touch');
    await this.follow(sessionId, live);
    const target = (await this.name(live)).find((each) => each.ref === ref)?.element;
    if (!target) throw new ElementError('gone');
    await this.touch(sessionId, target.x + target.width / 2, target.y + target.height / 2, long ? 800 : HOLD_MS);
    return `touched ${target.type} ${quoted(target.label)}\n${await this.settle(sessionId)}`;
  }

  async settle(sessionId: string): Promise<string> {
    const live = this.acting(sessionId, 'wait'), before = live.names.all, deadline = this.now() + SETTLE_MS;
    let last = JSON.stringify(await this.onScreen(live)), still = false;
    while (!still && this.now() < deadline) {
      await this.pause(SETTLE_STEP_MS);
      const next = JSON.stringify(await this.onScreen(live));
      still = next === last && next !== 'null';
      last = next;
    }
    const elements = JSON.parse(last) as ScreenElement[] | null;
    if (!elements) return 'screen: nothing told yet';
    live.names = named(elements, before, live.names.next);
    return toldDifference(before, live.names.all, still);
  }

  private async name(live: Live): Promise<Named[]> {
    const elements = await this.onScreen(live);
    if (!elements) throw new ElementError('none');
    live.names = named(elements, live.names.all, live.names.next);
    return live.names.all;
  }

  /** What is on the screen; null while Android does not tell (an animation without end, a screen locked). */
  private async onScreen(live: Live): Promise<ScreenElement[] | null> {
    const dump = await this.adb(live.serial, ['exec-out', 'uiautomator', 'dump', '/dev/tty']);
    return androidElements(dump.stdout.toString(), shownSize(live.state));
  }

  film(sessionId: string): string | null {
    const live = this.live.get(sessionId);
    return live?.video ? path.join(live.video, 'film.mp4') : null;
  }

  private async startFilm(sessionId: string) {
    const live = this.shown(sessionId);
    if (live.film) return;
    this.dropVideo(sessionId);
    mkdirSync(this.films, { recursive: true });
    const folder = mkdtempSync(path.join(this.films, 'film-'));
    let pid = '', over = false;
    const stop = () => { if (pid && !over) void this.adb(live.serial, ['shell', 'kill', '-INT', pid]); };
    const film: Filming = { folder, id: randomUUID(), since: this.now(), stop, asked: false, over: Promise.resolve() };
    live.film = film;
    this.change(sessionId, live, { film: { phase: 'starting', since: this.now() } });
    // its number first, to end this film and none of those the pages watch
    const written = `/data/local/tmp/atrium-film-${film.id}.pid`, limit = live.api >= LIMITLESS_API ? MAX_FILM_MS / 1000 : OLD_LIMIT;
    const filming = this.adb(live.serial, ['shell', `screenrecord --time-limit ${limit} --bit-rate ${SHARP_BITS} ${FILM_ON_DEVICE} & echo $! > ${written}; wait`], MAX_FILM_MS + ASK_MS).then((done) => { over = true; return done; });
    film.over = filming.then((done) => this.keepFilm(sessionId, live, film, done.code === 0 || film.asked));
    film.over.catch(() => {});
    for (let waited = 0; !pid && !over && waited < FILM_START_MS; waited += 200) {
      await this.pause(200);
      pid = /^\d+$/.exec((await this.adb(live.serial, ['shell', 'cat', written])).stdout.toString().trim())?.[0] ?? '';
    }
    if (live.film !== film) { stop(); return; }
    if (!pid || over) { await film.over; return; }
    await this.adb(live.serial, ['shell', 'rm', '-f', written]);
    if (live.film === film) this.change(sessionId, live, { film: { phase: 'on', since: this.now() } });
  }

  private async cutFilm(sessionId: string) {
    const live = this.shown(sessionId), { film } = live;
    if (film && live.state.film?.phase === 'on') {
      film.asked = true;
      this.change(sessionId, live, { film: { ...live.state.film, phase: 'ending' } });
      film.stop();
    }
    await film?.over;
  }

  /** The film is over: brought here and kept for the page, while the session still has the device. */
  private async keepFilm(sessionId: string, live: Live, film: Filming, whole: boolean) {
    const file = path.join(film.folder, 'film.mp4'), here = () => live.film === film && this.live.get(sessionId) === live;
    const since = live.state.film?.since ?? film.since, ms = this.now() - since;
    const pulled = whole && here() ? await this.adb(live.serial, ['pull', FILM_ON_DEVICE, file], 120_000) : null;
    void this.adb(live.serial, ['shell', 'rm', '-f', FILM_ON_DEVICE]);
    const size = pulled?.code === 0 ? await stat(file).then((each) => each.size, () => 0) : 0;
    const kept = here() && size > 0 && size <= MAX_FILM_BYTES;
    if (!kept) rmSync(film.folder, { recursive: true, force: true });
    if (!here()) return;
    live.film = null;
    if (kept) live.video = film.folder;
    this.change(sessionId, live, { film: null, video: kept ? { id: film.id, ms, size } : null });
    if (!kept) throw new Error(pulled?.stderr || 'screenrecord');
  }

  private dropVideo(sessionId: string) {
    const live = this.shown(sessionId);
    if (!live.video) return;
    rmSync(live.video, { recursive: true, force: true });
    live.video = null;
    this.change(sessionId, live, { video: null });
  }

  /** `adb` for a device live in a session: its app, its settings. */
  adbOf(udid: string): (args: readonly string[], timeout?: number) => Promise<Ran> {
    return async (args, timeout) => {
      const live = [...this.live.values()].find((each) => each.state.udid === udid && each.state.phase === 'live');
      if (!live) throw new Error('no simulator is live in this session');
      return this.adb(live.serial, args, timeout);
    };
  }

  /** How to follow `adb` about a device live in a session. */
  adbFor(udid: string): { program: string; before: string[]; env: NodeJS.ProcessEnv } {
    const live = [...this.live.values()].find((each) => each.state.udid === udid);
    if (!live || !this.sdk) throw new Error('no simulator is live in this session');
    return { program: this.sdk.adb, before: ['-s', live.serial], env: this.environment() };
  }

  /** Asks `adb` about a device. */
  adb(serial: string, args: readonly string[], timeout = ASK_MS) {
    return this.deps.run(this.sdk!.adb, ['-s', serial, ...args], { timeout, env: this.environment() });
  }

  get tools(): { sdk: AndroidSdk; env: NodeJS.ProcessEnv } | null { return this.sdk && { sdk: this.sdk, env: this.environment() }; }

  private reach(serial: string) { return controlOf(this.sdk!, serial); }
  private environment() { return androidEnvironment(this.deps.env, this.sdk); }
  private avds() { return this.sdk ? listAvds(this.sdk) : []; }

  /** The emulators on, by name: those started elsewhere too. */
  private async running(): Promise<{ serial: string; avd: string }[]> {
    if (!this.sdk) return [];
    const said = await this.deps.run(this.sdk.adb, ['devices'], { env: this.environment(), timeout: ASK_MS });
    if (said.code) throw new Error(said.stderr || 'adb does not answer');
    const listed = runningSerials(said.stdout.toString()).filter(({ ready }) => ready);
    return (await Promise.all(listed.map(async ({ serial }) => ({ serial, avd: (await this.adb(serial, ['emu', 'avd', 'name'])).stdout.toString().split(/\r?\n/)[0].trim() })))).filter(({ avd }) => avd);
  }

  /** The screen's pixels, upright, and how it is turned. */
  private async screen(live: Live): Promise<Pick<SimulatorState, 'size' | 'orientation'> | null> {
    const said = (await this.adb(live.serial, ['shell', 'wm size; dumpsys window displays | grep -oE "mCurrentRotation=[A-Z_0-9]+"'])).stdout.toString();
    const sizes = [...said.matchAll(/(?:Physical|Override) size: (\d+)x(\d+)/g)].at(-1);
    if (!sizes) return null;
    const [width, height] = [Number(sizes[1]), Number(sizes[2])];
    live.natural = { width, height };
    live.quarters = Number(/ROTATION_(\d+)/.exec(said)?.[1] ?? 0) / 90;
    return { size: { width: Math.min(width, height), height: Math.max(width, height) }, orientation: (live.quarters % 2 === 1) === (width <= height) ? 'landscape_left' : 'portrait' };
  }

  private async watchAll() {
    const running = await this.running().catch(() => null);
    if (!running) return;
    for (const [sessionId, live] of [...this.live]) {
      if (live.state.phase !== 'live') continue;
      const gone = !running.some((each) => each.serial === live.serial && each.avd === live.avd), before = live.missed;
      live.missed = gone;
      // once may be `adb` starting again
      if (gone && before) {
        this.save({ owned: this.saved.owned.filter((each) => each !== live.avd) });
        this.change(sessionId, live, { owned: false });
        this.fail(sessionId, live, 'off', '');
      }
      else if (gone) continue;
      else if (live.viewers.size) await this.follow(sessionId, live).catch(() => {});
    }
  }

  /** The screen as it is turned now: the pages' videos start again, whose size is given once. */
  private async follow(sessionId: string, live: Live) {
    const quarters = live.quarters, shown = await this.screen(live);
    if (!shown?.size || this.live.get(sessionId) !== live || (quarters === live.quarters && shown.size.width === live.state.size?.width)) return;
    this.change(sessionId, live, { ...shown, pointer: null });
    for (const viewer of [...live.viewers]) if (!('writeHead' in viewer)) viewer.destroy();
  }

  private async picture(live: Live): Promise<Buffer> {
    const shot = await this.adb(live.serial, ['exec-out', 'screencap', '-p']);
    if (shot.code || shot.stdout.subarray(1, 4).toString() !== 'PNG') throw new Error(shot.stderr || 'no screenshot');
    return shot.stdout;
  }

  /** Fingers at fractions of the screen as shown. */
  private fingers(live: Live, at: readonly { x: number; y: number }[], type: 'begin' | 'move' | 'end') {
    const { width, height } = live.natural;
    if (live.control) {
      live.control.input(touchEvent(at.map((each): Finger => {
        const { x, y } = madePoint(live.quarters, each);
        return { x: Math.min(width - 1, Math.round(x * width)), y: Math.min(height - 1, Math.round(y * height)), down: type !== 'end' };
      })));
      return;
    }
    // one finger, in the pixels of the screen as shown; a move not sent yet gives its place to the next
    const shown = shownSize(live.state), place = `${Math.round(at[0].x * shown.width)} ${Math.round(at[0].y * shown.height)}`;
    const waiting = live.moving !== null;
    if (type === 'move') { live.moving = place; if (waiting) return; }
    void this.next(live, async () => {
      const [x, y] = (type === 'move' ? live.moving ?? place : place).split(' ');
      if (type === 'move') live.moving = null;
      await this.adb(live.serial, ['shell', 'cmd', 'input', 'motionevent', { begin: 'DOWN', move: 'MOVE', end: 'UP' }[type], x, y]);
    }).catch(() => {});
  }

  private wheel(live: Live, { x, y, dx, dy }: { x: number; y: number; dx: number; dy: number }) {
    const within = (value: number) => Math.min(0.98, Math.max(0.02, value));
    if (live.wheel) clearTimeout(live.wheel.rest);
    else this.fingers(live, [{ x: within(x), y: within(y) }], 'begin');
    const from = live.wheel ?? { x: within(x), y: within(y) }, to = { x: from.x - dx, y: from.y - dy };
    const lift = () => { const at = live.wheel; live.wheel = null; if (at && live.state.phase === 'live') this.fingers(live, [at], 'end'); };
    if (within(to.x) !== to.x || within(to.y) !== to.y) {
      live.wheel = { x: within(from.x), y: within(from.y), rest: setTimeout(() => {}, 0) };
      lift();
      return;
    }
    this.fingers(live, [to], 'move');
    live.wheel = { ...to, rest: setTimeout(lift, WHEEL_REST_MS) };
  }

  private key(live: Live, name: string, code: number) {
    if (live.control) live.control.input(keyEvent(name));
    else void this.next(live, () => this.adb(live.serial, ['shell', 'input', 'keyevent', String(code)]));
  }

  private press(live: Live, button: Button) { const [name, code] = BUTTONS[button]; this.key(live, name, code); }

  /** Text as typed; what a keyboard of the United States has not goes by the clipboard. */
  private async type(live: Live, text: string) {
    for (const [index, line] of text.split(/\r?\n/).entries()) {
      if (index) this.key(live, SIMULATOR_KEYS[0], KEYS.Enter);
      if (!line) continue;
      const plain = /^[\x20-\x7e]*$/.test(line);
      if (live.control && plain) { live.control.input(textEvent(line)); continue; }
      if (live.control) {
        await live.control.paste(line);
        await this.adb(live.serial, ['shell', 'input', 'keyevent', String(PASTE)]);
        continue;
      }
      if (!plain) throw new Error('this emulator was started elsewhere: it takes plain letters only');
      // for the device's own shell: whole in single quotes, and a space as `input` wants it
      // "%s" is a space for `input`: a real one is typed in two parts
      for (const part of line.split(/(?<=%)(?=s)/)) await this.adb(live.serial, ['shell', 'input', 'text', `'${part.replaceAll("'", "'\\''").replaceAll(' ', '%s')}'`]);
    }
  }

  private next<T>(live: Live, task: () => Promise<T>): Promise<T> {
    const mine = live.queue.then(task);
    live.queue = mine.catch(() => {});
    return mine;
  }

  private shown(sessionId: string): Live {
    const live = this.live.get(sessionId);
    if (live?.state.phase !== 'live') throw new Error('no simulator is live in this session');
    return live;
  }

  /** The agent at work in it, seen by the user for a few seconds. */
  private acting(sessionId: string, act: SimulatorAct, at?: { x: number; y: number }): Live {
    const live = this.shown(sessionId);
    clearTimeout(live.acting);
    live.acting = setTimeout(() => { if (this.live.get(sessionId) === live) this.change(sessionId, live, { act: null }); }, ACT_MS);
    live.acting.unref();
    const pointer = at ? { ...at, touches: (live.state.pointer?.touches ?? 0) + 1 } : live.state.pointer;
    this.change(sessionId, live, { act, pointer });
    return live;
  }

  private change(sessionId: string, live: Live, changes: Partial<SimulatorState>) {
    live.state = { ...live.state, ...changes };
    if (this.live.get(sessionId) === live) this.deps.onState(sessionId, live.state);
  }

  private fail(sessionId: string, live: Live, reason: SimulatorFailure, detail: string) {
    this.close(live);
    this.change(sessionId, live, { phase: 'failed', failure: { reason, detail: detail.slice(-1000) }, act: null, film: null, video: null });
  }

  private close(live: Live) {
    clearTimeout(live.acting);
    if (live.wheel) clearTimeout(live.wheel.rest);
    live.wheel = null;
    live.control?.close();
    live.control = null;
    for (const viewer of [...live.viewers]) viewer.destroy();
    live.film?.stop();
    live.film = null;
    if (live.video) rmSync(live.video, { recursive: true, force: true });
    live.video = null;
  }

  private read(): { owned: string[]; last: string | null } {
    try {
      const saved = asJson(JSON.parse(readFileSync(this.deps.file, 'utf8')));
      return { owned: asArray(saved.owned).map((each) => asString(each)).filter(Boolean), last: asString(saved.last) || null };
    } catch { return { owned: [], last: null }; }
  }

  private save(changes: Partial<{ owned: string[]; last: string | null }>) {
    this.saved = { ...this.saved, ...changes };
    try { writeFileSync(this.deps.file, JSON.stringify(this.saved), { mode: 0o600 }); } catch (error) { this.deps.log('cannot write down the emulators', error); }
  }
}

class BootError extends Error {
  readonly reason: SimulatorFailure;
  constructor(reason: SimulatorFailure, detail: string) { super(detail || reason); this.reason = reason; }
}

/** A point of the screen as shown, on the screen as it was made. */
export function madePoint(quarters: number, { x, y }: { x: number; y: number }): { x: number; y: number } {
  return [{ x, y }, { x: 1 - y, y: x }, { x: 1 - x, y: 1 - y }, { x: y, y: 1 - x }][quarters] ?? { x, y };
}

/** The screen's pixels as it is turned. */
function shownSize({ size, orientation }: SimulatorState): { width: number; height: number } {
  return orientation === 'portrait' ? size! : { width: size!.height, height: size!.width };
}
