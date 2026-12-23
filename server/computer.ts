// Computer use, on the server: which sessions have the apps of the Mac, what the user agreed to, who has the one mouse,
// the pause and Stop, the last picture. An action goes: the mouse, no pause and no card, a new reading of the screen, the
// rules (server/computer-gate.ts), the driver, then a look. All of it is kept in memory only.
// Whatever can end a call (Stop, off, the end of the turn, a watcher that died) goes through `cancel`: every wait of the
// call listens to the session's signal, and what the driver was asked is ended with the driver, never waited for.
import { execFile } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { rmSync } from 'node:fs';
import { readdir } from 'node:fs/promises';
import type http from 'node:http';
import { homedir } from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import type { ComputerAnswer, ComputerApp, ComputerAsked, ComputerCard, ComputerMissing, ComputerPhase, ComputerState, ComputerSupport } from '../shared/computer.ts';
import { PICTURE_HEAD } from './browser.ts';
import type { AgreedApps } from './computer-agreed.ts';
import { askPermission, type Done, type Driver, DriverError, driverInstalled, installDriver, type Look, openPane, type Permission, startDriver } from './computer-driver.ts';
import { type Bounds, type ComputerAction, hasSecureField, isAtrium, isBrowser, judge, overlap, type Point, type Reading, type Refusal, type ScreenWindow, takenBack, type Verdict } from './computer-gate.ts';
import { type ComputerWatch, shownName } from './computer-watch.ts';

const MINUTE_MS = 60_000;
const LIMITS = {
  /** how long a call waits for the mouse, the user or a card before it answers that it still waits */
  waitMs: 50_000,
  /** without an action, the mouse goes to the next one */
  mouseIdleMs: MINUTE_MS,
  driverIdleMs: 10 * MINUTE_MS,
  /** between two looks while someone watches */
  lookMs: 1000,
  /** after a click of the user in Atrium (a card, “Let it go on”): the hand still moving takes nothing back */
  settleMs: 3000,
};
const READING_MS = 5000;
/** the watcher reads the screen for a millisecond or two before it stamps a line: one stamped just after may be from before */
const STAMP_MS = 5;
/** how long an app is waited for, once opened or brought back in front */
const OPEN_MS = 10_000;
const FRONT_MS = 2000;
/** a page that does not read its pictures fast enough skips some rather than piling them up */
const MAX_PENDING_BYTES = 2_000_000;
/** a longer text is typed in parts of this many characters, each judged: the user may go to another app meanwhile */
const TYPED_AT_ONCE = 200;

/** What the agent asks. Points are in the pixels of the last picture it was given. */
export type ComputerRequest =
  | { kind: 'open'; app: string }
  | { kind: 'look' }
  | { kind: 'click'; x: number; y: number; button?: 'left' | 'right' | 'middle'; double?: boolean }
  | { kind: 'type'; text: string }
  | { kind: 'press'; keys: string[] }
  | { kind: 'scroll'; direction: 'up' | 'down' | 'left' | 'right'; amount?: number; x?: number; y?: number };

export interface Picture { data: Buffer; type: string; size: { width: number; height: number } }

type Blocked = Refusal | 'noPicture' | 'stalePicture' | 'noWindow' | 'outside';

/** How a call ended. `typed`: the characters of a text already typed when it could not go on. */
export type ComputerOutcome =
  /** `unread`: it was done, but the driver could give no picture after it */
  | { done: 'ok'; app: ComputerApp | null; confirmed: boolean; picture: Picture | null; hidden: 'password' | null; unread?: true }
  | { done: 'waiting'; for: 'mouse' | 'user' | 'card'; holder: string | null; app?: ComputerApp; typed?: number }
  | { done: 'refused'; app: ComputerApp; typed?: number }
  | { done: 'blocked'; why: Blocked; app?: ComputerApp; typed?: number }
  | { done: 'failed'; why: string; typed?: number }
  | { done: 'unknownApp'; close: string[] }
  | { done: 'missing'; missing: ComputerMissing[] }
  | { done: 'off' }
  | { done: 'stopped' };

export type AppSearch = { app: ComputerApp } | { close: string[] };

/** What Computers asks of the driver: computer-driver.ts, through macDriver. */
export interface ComputerDriver {
  installed(): Promise<boolean>;
  install(): Promise<void>;
  start(): Promise<Driver>;
  ask(permission: Permission): Promise<void>;
  openPane(permission: Permission): Promise<void>;
}

export type Watcher = Pick<ComputerWatch, 'start' | 'stop' | 'last' | 'secureName'>;

export interface ComputersDeps {
  /** OFFICE_DIR/computer */
  folder: string;
  driver: ComputerDriver;
  watch: (onReading: (reading: Reading | null) => void) => Watcher;
  support: ComputerSupport;
  /** the program macOS gives the permissions to */
  host: string;
  planMode: (sessionId: string) => boolean;
  /** a page of Atrium open on this computer has the focus */
  atriumInFront: () => boolean;
  /** one is on screen in a web browser of this computer */
  atriumShown: () => boolean;
  /** the session's turn is under way: nothing left behind by an earlier one acts */
  inTurn: (sessionId: string) => boolean;
  /** the apps macOS knows under a bundle id, for the card: computer-watch.ts */
  appNames: (bundleId: string) => Promise<[string, string][]>;
  /** the icon macOS shows for a bundle id */
  appIcon: (bundleId: string) => Promise<Buffer | null>;
  /** the apps agreed to for good */
  always: Pick<AgreedApps, 'list' | 'has' | 'add' | 'remove'>;
  onApps: (apps: ComputerApp[]) => void;
  /** ends the session's turn, for Stop: never waited for */
  interrupt: (sessionId: string) => unknown;
  onState: (sessionId: string, state: ComputerState | null) => void;
  findApp?: (name: string) => Promise<AppSearch>;
  now?: () => number;
  log?: (message: string, error: unknown) => void;
  /** the tests' */
  limits?: Partial<typeof LIMITS>;
}

export function macDriver(folder: string, env: NodeJS.ProcessEnv = process.env): ComputerDriver {
  return {
    installed: () => driverInstalled(folder, { env }),
    install: () => installDriver(folder, { env }),
    start: () => startDriver(folder, { env }),
    ask: (permission) => askPermission(folder, permission, { env }),
    openPane: (permission) => openPane(permission, { env }),
  };
}

/** Where apps are looked for by their name; a place that ends in .app is one app. */
const APP_PLACES = [
  '/Applications', '/Applications/Utilities', '/System/Applications', '/System/Applications/Utilities', path.join(homedir(), 'Applications'),
  '/System/Library/CoreServices/Finder.app',
  // the iOS simulator
  '/Applications/Xcode.app/Contents/Developer/Applications',
];
const CLOSE_NAMES = 5;

async function plutil(app: string): Promise<string> {
  const args = ['-extract', 'CFBundleIdentifier', 'raw', '-o', '-', path.join(app, 'Contents', 'Info.plist')];
  return (await promisify(execFile)('/usr/bin/plutil', args)).stdout.trim();
}

async function appsIn(place: string): Promise<{ name: string; path: string }[]> {
  const files = place.endsWith('.app') ? [place] : (await readdir(place).catch(() => [])).map((each) => path.join(place, each));
  return files.filter((file) => file.endsWith('.app')).map((file) => ({ name: path.basename(file, '.app'), path: file }));
}

/** The app of this name, or the close names when none or more than one could be meant. */
export async function findApp(name: string, places: readonly string[] = APP_PLACES, bundleIdOf = plutil): Promise<AppSearch> {
  const wanted = name.trim().toLowerCase().replace(/\.app$/, '');
  if (!wanted) return { close: [] };
  const found = (await Promise.all(places.map(appsIn))).flat();
  const exact = found.filter((each) => each.name.toLowerCase() === wanted);
  const ids = new Set(await Promise.all(exact.map((each) => bundleIdOf(each.path).catch(() => ''))));
  ids.delete('');
  const [bundleId] = ids;
  if (ids.size === 1) return { app: { bundleId, name: exact[0].name } };
  const near = exact.length ? exact : found.filter((each) => {
    const other = each.name.toLowerCase();
    return other.includes(wanted) || wanted.includes(other);
  });
  return { close: [...new Set(near.map((each) => each.name))].slice(0, CLOSE_NAMES) };
}

/** The last look at a window, which a click names. */
interface View {
  windowId: number;
  /** the window in front then: the same, or one laid over it that the driver could not read */
  frontId: number;
  bounds: Bounds;
  size: { width: number; height: number };
  snapshot: string;
  /** a look the agent did not get found the window elsewhere: its points no longer hold */
  stale: boolean;
}

interface Card extends ComputerCard {
  /** the request it was opened for */
  request: string;
}

interface Answered {
  asked: string;
  app: ComputerApp;
  answer: ComputerAnswer;
  once: boolean;
  /** the user's click left Atrium in front: the app is to be brought back */
  raise: boolean;
}

interface Session {
  on: boolean;
  agreed: Set<string>;
  card: Card | null;
  answered: Answered | null;
  app: ComputerApp | null;
  hidden: 'password' | null;
  view: View | null;
  picture: Picture | null;
  /** the pages watching, each with the linked device it is on; null for this computer's */
  viewers: Map<http.ServerResponse, string | null>;
  /** ends every call under way */
  cancel: AbortController;
  calls: number;
  /** the calls of a session go one after the other */
  lane: Promise<unknown>;
  /** the state last told */
  told: string;
}

interface Call {
  id: string;
  session: Session;
  request: ComputerRequest;
  asked: string;
  signal: AbortSignal;
  deadline: number;
  app: ComputerApp | null;
  typed: number;
  confirmed: boolean;
}

type Step = Exclude<ComputerRequest, { kind: 'open' | 'press' }> | { kind: 'open' } | { kind: 'press'; keys: string[] };

class NoReading extends Error {}

const newSession = (): Session => ({
  on: false, agreed: new Set(), card: null, answered: null, app: null, hidden: null, view: null, picture: null,
  viewers: new Map(), cancel: new AbortController(), calls: 0, lane: Promise.resolve(), told: '',
});

/** The promise, given up as soon as the signal says so, whatever the promise does then. */
function abortable<T>(signal: AbortSignal, promise: Promise<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    const abort = () => reject(signal.reason);
    if (signal.aborted) abort();
    else signal.addEventListener('abort', abort, { once: true });
    promise.then(resolve, reject).finally(() => signal.removeEventListener('abort', abort));
  });
}

/** A text is typed up to each tab and return, which are pressed: they may lead anywhere, and what follows is judged again. */
function stepsOf(request: ComputerRequest): Step[] {
  if (request.kind === 'open') return [{ kind: 'open' }];
  if (request.kind !== 'type') return [request];
  const parts = request.text.replace(/\r\n?/g, '\n').split(/([\t\n])/).filter(Boolean);
  if (!parts.length) return [{ kind: 'look' }];
  return parts.flatMap((part): Step[] => {
    if (part === '\t') return [{ kind: 'press', keys: ['tab'] }];
    if (part === '\n') return [{ kind: 'press', keys: ['return'] }];
    const characters = [...part];
    return Array.from({ length: Math.ceil(characters.length / TYPED_AT_ONCE) }, (_, index) =>
      ({ kind: 'type', text: characters.slice(index * TYPED_AT_ONCE, (index + 1) * TYPED_AT_ONCE).join('') }));
  });
}

/** What a character nobody sees, or one that turns the text around, is on the card. */
const visible = (text: string) => text.replace(/\r\n?/g, '\n').replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu, (each) => (each === '\n' || each === '\t' ? each : `<U+${each.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')}>`));

/** The request as its card says it. */
function askedOf(request: ComputerRequest, view: View | null): ComputerAsked {
  switch (request.kind) {
    case 'type': return { kind: 'type', text: visible(request.text) };
    case 'press': return { kind: 'press', keys: request.keys.map(visible).join(' ') };
    case 'scroll': return { kind: 'scroll', direction: request.direction };
    case 'click': {
      const { x, y, button = 'left', double = false } = request;
      return { kind: 'click', button, double, ...(view ? { at: { x, y, ...view.size } } : {}) };
    }
    default: return { kind: request.kind };
  }
}

/** The app's main window: its frontmost ordinary one. */
function frontWindow(reading: Reading): ScreenWindow | null {
  const pid = reading.front?.pid;
  return reading.windows.find((each) => each.pid === pid && each.layer === 0 && each.bounds.width > 1 && each.bounds.height > 1) ?? null;
}

/**
 * The larger window of the same app under this one. What an app lays over its window while one types (a suggestion) is a
 * window too, with no element for the driver to read; a sheet's elements are in the list of the window that holds it.
 */
function windowUnder(reading: Reading, top: ScreenWindow): ScreenWindow | undefined {
  const area = ({ bounds }: ScreenWindow) => bounds.width * bounds.height;
  const below = reading.windows.slice(reading.windows.indexOf(top) + 1);
  return below.find((each) => each.pid === top.pid && each.layer === 0 && overlap(each.bounds, top.bounds) && area(each) > area(top));
}

const takenSince = (reading: Reading, moment: number) => reading.at > moment + STAMP_MS;

/** From the pixels of a picture to the screen's points. */
const onScreen = ({ bounds, size }: View, x: number, y: number): Point =>
  ({ x: bounds.x + (x * bounds.width) / size.width, y: bounds.y + (y * bounds.height) / size.height });

const sameShot = (view: View, look: Look, windowId: number) => view.windowId === windowId
  && JSON.stringify([view.bounds, view.size]) === JSON.stringify([look.bounds, look.size]);

/** Why this click cannot be meant, before anything else is looked at. */
function badClick(call: Call): ComputerOutcome | null {
  const { request, session: { view } } = call;
  if (request.kind !== 'click') return null;
  if (!view) return { done: 'blocked', why: 'noPicture' };
  const { x, y } = request;
  const inside = x >= 0 && x < view.size.width && y >= 0 && y < view.size.height;
  return inside ? null : { done: 'blocked', why: 'outside' };
}

const head = (type: string) => PICTURE_HEAD.replace('image/jpeg', type);

function send(viewer: http.ServerResponse, { data, type }: Picture): void {
  if (viewer.writableLength <= MAX_PENDING_BYTES) viewer.write(Buffer.concat([data, Buffer.from(`\r\n${head(type)}`)]));
}

export class Computers {
  private readonly deps: ComputersDeps;
  private readonly limits: typeof LIMITS;
  private readonly now: () => number;
  private readonly watcher: Watcher;
  private readonly sessions = new Map<string, Session>();
  private readonly icons = new Map<string, Buffer>();
  private readonly waits = new Set<() => void>();
  private readonly looking: NodeJS.Timeout;

  private holder: string | null = null;
  private queue: string[] = [];
  /**
   * The user took the mouse back: no session acts until they say so, whatever frees the mouse meanwhile. It names the
   * session that shows it: the one with the mouse, else the last that had it.
   */
  private pausedOn: string | null = null;
  /** where the last action left the pointer, and since when; null when it says nothing (a card: the user moves to answer it) */
  private expected: Point | null = null;
  private since = 0;
  /** until when the user's hand may still move from a click in Atrium */
  private settling = 0;
  private acting = false;
  private mouseIdle: NodeJS.Timeout | undefined;

  private driver: { started: Promise<Driver>; ready?: Driver } | null = null;
  /** the session whose driver call is under way */
  private busy: string | null = null;
  private driverIdle: NodeJS.Timeout | undefined;
  private peeking: Promise<unknown> | null = null;

  private missing: ComputerMissing[] = [];
  private installing = false;
  private checking: Promise<void> | null = null;
  private noNpm = false;
  private failure: string | undefined;

  constructor(deps: ComputersDeps) {
    this.deps = deps;
    this.limits = { ...LIMITS, ...deps.limits };
    this.now = deps.now ?? Date.now;
    this.emptyPictures();
    this.watcher = deps.watch((reading) => this.read(reading));
    this.looking = setInterval(() => this.peek(), this.limits.lookMs);
    this.looking.unref();
  }

  // --- what the page does ---

  async turnOn(sessionId: string): Promise<void> {
    const session = this.sessions.get(sessionId) ?? newSession();
    this.sessions.set(sessionId, session);
    session.on = true;
    this.publish();
    await this.check();
  }

  /** Off, by the user (the switch or Stop): the pause goes too when it was this session's and nobody else is after the mouse. */
  turnOff(sessionId: string, outcome: ComputerOutcome = { done: 'off' }): void {
    this.end(sessionId, outcome);
    if (this.pausedOn === sessionId && !this.holder) this.resume();
  }

  /** The agreements and the pictures go with it. */
  private end(sessionId: string, outcome: ComputerOutcome = { done: 'off' }): void {
    const session = this.sessions.get(sessionId);
    if (!session) return;
    this.cancel(sessionId, outcome);
    for (const viewer of session.viewers.keys()) viewer.end();
    session.viewers.clear();
    Object.assign(session, { on: false, app: null, hidden: null, view: null, picture: null });
    session.agreed.clear();
    this.publish();
  }

  /** The Stop button: nothing of the agent or of the driver is waited for. */
  stop(sessionId: string): void {
    if (!this.sessions.get(sessionId)?.on) return;
    if (this.holder === sessionId) this.killDriver();
    this.turnOff(sessionId, { done: 'stopped' });
    Promise.resolve().then(() => this.deps.interrupt(sessionId)).catch((error) => this.deps.log?.('cannot interrupt the session', error));
  }

  resume(): void {
    if (!this.pausedOn) return;
    this.pausedOn = null;
    this.expected = null;
    this.settle();
    this.changed();
    this.publish();
  }

  answer(sessionId: string, cardId: string, answer: ComputerAnswer): void {
    const session = this.sessions.get(sessionId);
    if (session?.card?.id !== cardId) return;
    const { request: asked, app, once, always } = session.card;
    const allowed = answer !== 'refuse';
    if (answer === 'always' && always) this.agreeForGood(app);
    session.answered = { asked, app, once, answer: allowed ? 'allow' : 'refuse', raise: allowed };
    if (allowed && !once) session.agreed.add(app.bundleId);
    session.card = null;
    this.settle();
    this.armMouse();
    this.changed();
    this.publish();
  }

  apps(): ComputerApp[] {
    return this.deps.always.list();
  }

  private agreeForGood(app: ComputerApp): void {
    try {
      this.deps.always.add(app);
    } catch (error) {
      // the yes still holds for the session
      this.deps.log?.('cannot keep an app of the Mac', error);
    }
    this.deps.onApps(this.apps());
  }

  /** The app asks again, in the sessions under way too. */
  forgetApp(bundleId: string): void {
    this.deps.always.remove(bundleId);
    for (const { agreed } of this.sessions.values()) agreed.delete(bundleId);
    this.deps.onApps(this.apps());
  }

  /** The picture of the session as a stream (multipart/x-mixed-replace, which an <img> plays). */
  watch(sessionId: string, res: http.ServerResponse, deviceId: string | null = null): void {
    const session = this.sessions.get(sessionId);
    if (!session?.on) {
      res.writeHead(404).end();
      return;
    }
    res.writeHead(200, { 'Content-Type': 'multipart/x-mixed-replace; boundary=frame', 'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff' });
    res.write(head(session.picture?.type ?? 'image/png'));
    session.viewers.set(res, deviceId);
    res.on('close', () => session.viewers.delete(res));
    if (session.picture) send(res, session.picture);
  }

  /** The icon of the app the session is in or asks for, or of one agreed to for good, and of no other: the page is not to learn which apps are installed. */
  async icon(sessionId: string, bundleId: string): Promise<Buffer | null> {
    const session = this.sessions.get(sessionId);
    const shown = [session?.app, session?.card?.app, ...this.deps.always.list()];
    if (!bundleId || !shown.some((app) => app?.bundleId === bundleId)) return null;
    const known = this.icons.get(bundleId);
    if (known) return known;
    const icon = await this.deps.appIcon(bundleId).catch(() => null);
    if (icon) this.icons.set(bundleId, icon);
    return icon;
  }

  /** Devices just unlinked: their picture streams are cut at once, whatever they have read. */
  cutOff(deviceIds: readonly string[]): void {
    for (const { viewers } of this.sessions.values()) {
      for (const [viewer, deviceId] of viewers) {
        if (!deviceId || !deviceIds.includes(deviceId)) continue;
        viewers.delete(viewer);
        viewer.destroy();
      }
    }
  }

  state(sessionId: string): ComputerState | null {
    const session = this.sessions.get(sessionId);
    if (!session) return null;
    const { on, app, card, hidden } = session;
    return {
      on, app, hidden,
      phase: this.phaseOf(sessionId, session),
      card: card && { id: card.id, app: card.app, once: card.once, reason: card.reason, always: card.always, asked: card.asked },
      holder: this.holder,
      missing: on ? [...this.missing] : [],
      host: this.deps.host,
      failure: this.failure,
    };
  }

  states(): Record<string, ComputerState> {
    return Object.fromEntries([...this.sessions.keys()].map((id) => [id, this.state(id)!]));
  }

  // --- the driver and the permissions ---

  /** What is missing before an agent can act. */
  check(): Promise<void> {
    this.checking ??= this.findMissing()
      .catch((error: Error) => { this.failure = error.message; })
      .finally(() => {
        this.checking = null;
        this.publish();
      });
    return this.checking;
  }

  private async findMissing(): Promise<void> {
    if (this.deps.support !== 'yes') {
      this.missing = ['system'];
      return;
    }
    if (!(await this.deps.driver.installed())) {
      this.missing = this.noNpm ? ['npm', 'install'] : ['install'];
      return;
    }
    // one driver call at a time, and the session with the mouse was let through by the permissions
    if (this.holder) return;
    // macOS may tell a permission just given to a new process only
    this.killDriver();
    const given = await this.drive(null, new AbortController().signal, (driver) => driver.permissions());
    const missing: ComputerMissing[] = [];
    if (!given.screen) missing.push('screen');
    if (!given.accessibility) missing.push('accessibility');
    this.missing = missing;
    this.failure = undefined;
  }

  async install(): Promise<void> {
    if (this.installing) return;
    this.installing = true;
    this.failure = undefined;
    this.publish();
    try {
      await this.deps.driver.install();
      this.noNpm = false;
    } catch (error) {
      this.failure = (error as Error).message;
      this.noNpm = error instanceof DriverError && error.reason === 'npm';
    }
    this.installing = false;
    await this.checking;
    await this.check();
  }

  /** Only from a click of the user: macOS asks. */
  ask(permission: Permission): Promise<void> {
    return this.fromClick(() => this.deps.driver.ask(permission));
  }

  openPane(permission: Permission): Promise<void> {
    return this.fromClick(() => this.deps.driver.openPane(permission));
  }

  private async fromClick(action: () => Promise<void>): Promise<void> {
    try {
      await action();
    } catch (error) {
      this.failure = (error as Error).message;
      this.publish();
    }
  }

  // --- the end of things ---

  turnEnded(sessionId: string): void {
    this.cancel(sessionId, { done: 'failed', why: 'turnEnded' });
  }

  /** The session's process ends: not for the restart that gives it the tools. */
  rest(sessionId: string): void {
    this.end(sessionId);
  }

  forget(sessionId: string): void {
    if (!this.sessions.has(sessionId)) return;
    this.end(sessionId);
    this.sessions.delete(sessionId);
    this.deps.onState(sessionId, null);
  }

  shutdown(): void {
    clearInterval(this.looking);
    this.queue = [];
    for (const id of this.sessions.keys()) this.end(id);
    this.killDriver();
    this.watcher.stop();
    clearTimeout(this.driverIdle);
    this.emptyPictures();
  }

  private emptyPictures(): void {
    rmSync(path.join(this.deps.folder, 'pictures'), { recursive: true, force: true });
  }

  /** Ends the calls of a session with `outcome`, closes its card and frees the mouse. */
  private cancel(sessionId: string, outcome: ComputerOutcome): void {
    const session = this.sessions.get(sessionId);
    if (!session) return;
    // what the driver was asked must not happen later
    if (this.busy === sessionId) this.killDriver();
    session.cancel.abort(outcome);
    Object.assign(session, { cancel: new AbortController(), lane: Promise.resolve(), card: null, answered: null });
    this.release(sessionId);
  }

  // --- the mouse ---

  private grant(): void {
    if (!this.holder && this.queue.length) {
      this.holder = this.queue.shift()!;
      if (this.pausedOn) this.pausedOn = this.holder;
      this.expected = null;
      this.watcher.start();
      this.armMouse();
    }
    this.changed();
    this.publish();
  }

  private release(sessionId: string): void {
    this.queue = this.queue.filter((each) => each !== sessionId);
    if (this.holder === sessionId) {
      this.holder = null;
      this.expected = null;
      clearTimeout(this.mouseIdle);
      if (!this.queue.length) this.watcher.stop();
    }
    this.grant();
  }

  private settle(): void {
    this.settling = this.now() + this.limits.settleMs;
  }

  /** Counts down while the holder asks nothing. */
  private armMouse(): void {
    clearTimeout(this.mouseIdle);
    const id = this.holder;
    if (!id || this.sessions.get(id)?.calls) return;
    this.mouseIdle = setTimeout(() => this.cancel(id, { done: 'failed', why: 'idle' }), this.limits.mouseIdleMs);
    this.mouseIdle.unref();
  }

  // --- the screen ---

  private read(reading: Reading | null): void {
    const session = this.holder ? this.sessions.get(this.holder) : undefined;
    if (!reading) {
      // nothing goes on without a reading
      if (this.holder) this.cancel(this.holder, { done: 'failed', why: 'noReading' });
    } else if (session) {
      if (reading.secure) this.hide(session);
      if (!this.pausedOn && takenSince(reading, this.since)) this.follow(reading);
    }
    this.changed();
  }

  /** Pauses when the user moved the mouse; just after their click in Atrium, takes the pointer where it is instead. */
  private follow({ at, pointer }: Reading): void {
    if (at < this.settling) {
      if (this.expected) this.expected = pointer;
    } else if (takenBack(this.expected, pointer, this.acting)) {
      this.pausedOn = this.holder;
      this.publish();
    }
  }

  /** Whether `done` became true within `ms`; it is asked at each change. */
  private wait(done: () => boolean, ms: number, signal: AbortSignal): Promise<boolean> {
    return abortable(signal, new Promise<boolean>((resolve) => {
      const finish = (met: boolean) => {
        clearTimeout(timer);
        this.waits.delete(check);
        signal.removeEventListener('abort', aborted);
        resolve(met);
      };
      const check = () => { if (done()) finish(true); };
      const aborted = () => finish(false);
      const timer = setTimeout(finish, Math.max(ms, 0), false);
      this.waits.add(check);
      signal.addEventListener('abort', aborted, { once: true });
      if (signal.aborted) aborted();
      else check();
    }));
  }

  private changed(): void {
    for (const check of this.waits) check();
  }

  /** A reading taken from now on. */
  private async fresh(signal: AbortSignal): Promise<Reading> {
    const from = this.now();
    const read = () => {
      const last = this.watcher.last();
      return !!last && takenSince(last, from);
    };
    if (!(await this.wait(read, READING_MS, signal))) throw new NoReading();
    return this.watcher.last()!;
  }

  /** Waits for the app to be in front, as long as `ms`: what follows judges what is there. */
  private async front(signal: AbortSignal, bundleId: string, ms: number): Promise<void> {
    const from = this.now();
    await this.wait(() => {
      const reading = this.watcher.last();
      return !!reading && takenSince(reading, from) && reading.front?.bundleId === bundleId && !!frontWindow(reading) && !this.deps.atriumInFront();
    }, ms, signal);
  }

  private verdict(sessionId: string, reading: Reading, action: ComputerAction, allowedOnce?: ComputerApp, planMode = this.deps.planMode(sessionId)): Verdict {
    return judge(reading, action, this.sessions.get(sessionId)!.agreed, {
      now: this.now(),
      planMode,
      atriumInFront: this.deps.atriumInFront(),
      atriumShown: this.deps.atriumShown(),
      cardWaiting: [...this.sessions.values()].some((each) => each.card),
      allowedOnce,
    });
  }

  // --- the driver ---

  private ensureDriver(): Promise<Driver> {
    if (this.driver?.ready && !this.driver.ready.alive) this.killDriver();
    if (!this.driver) {
      const driver: NonNullable<Computers['driver']> = { started: this.deps.driver.start() };
      driver.started.then((ready) => { driver.ready = ready; }, () => { if (this.driver === driver) this.driver = null; });
      this.driver = driver;
    }
    return this.driver.started;
  }

  private killDriver(): void {
    const driver = this.driver;
    this.driver = null;
    // the pictures the agent had name captures of this one
    for (const session of this.sessions.values()) session.view = null;
    if (driver?.ready) this.quit(driver.ready);
    else driver?.started.then((late) => this.quit(late), () => {});
  }

  /** Whatever goes wrong here, what comes next (Stop) goes on. */
  private quit(driver: Driver): void {
    try { driver.kill(); } catch (error) { this.deps.log?.('cannot stop the driver', error); }
  }

  /** One call to the driver, which is started for it if need be. */
  private async drive<T>(sessionId: string | null, signal: AbortSignal, call: (driver: Driver) => Promise<T>): Promise<T> {
    clearTimeout(this.driverIdle);
    const driver = await abortable(signal, this.ensureDriver());
    signal.throwIfAborted();
    if (sessionId) this.busy = sessionId;
    try {
      return await abortable(signal, call(driver));
    } finally {
      if (this.busy === sessionId) this.busy = null;
      this.armDriver();
    }
  }

  private armDriver(): void {
    clearTimeout(this.driverIdle);
    this.driverIdle = setTimeout(() => this.killDriver(), this.limits.driverIdleMs);
    this.driverIdle.unref();
  }

  // --- an action ---

  async act(sessionId: string, request: ComputerRequest): Promise<ComputerOutcome> {
    const session = this.sessions.get(sessionId);
    if (!session?.on) return { done: 'off' };
    if (!this.deps.inTurn(sessionId)) return { done: 'failed', why: 'turnEnded' };
    const call: Call = {
      id: sessionId, session, request, asked: JSON.stringify(request), signal: session.cancel.signal,
      deadline: this.now() + this.limits.waitMs, app: null, typed: 0, confirmed: true,
    };
    const before = session.lane;
    let leave = () => {};
    const mine = new Promise<void>((resolve) => { leave = resolve; });
    session.lane = before.then(() => mine);
    session.calls += 1;
    if (this.holder === sessionId) clearTimeout(this.mouseIdle);
    let outcome: ComputerOutcome;
    try {
      await abortable(call.signal, before);
      outcome = await this.perform(call);
    } catch (error) {
      outcome = this.failed(call, error);
    } finally {
      leave();
      session.calls -= 1;
      if (this.holder === sessionId) this.armMouse();
    }
    // a yes for one action does not outlive it; an app agreed for good and still to bring back is kept for the next call
    if (outcome.done !== 'waiting' && !(session.answered?.raise && !session.answered.once)) session.answered = null;
    this.publish();
    return call.typed && outcome.done !== 'ok' ? { ...outcome, typed: call.typed } as ComputerOutcome : outcome;
  }

  private failed(call: Call, error: unknown): ComputerOutcome {
    if (call.signal.aborted) return call.signal.reason as ComputerOutcome;
    const dead = error instanceof DriverError && (error.reason === 'stopped' || error.reason === 'timeout');
    if (dead) this.killDriver();
    if (dead || error instanceof NoReading) this.release(call.id);
    if (error instanceof NoReading) return { done: 'failed', why: 'noReading' };
    return { done: 'failed', why: (error as Error).message };
  }

  private async perform(call: Call): Promise<ComputerOutcome> {
    await abortable(call.signal, this.checking ?? Promise.resolve());
    if (this.missing.length) return { done: 'missing', missing: [...this.missing] };
    if (call.request.kind === 'open') {
      const found = await abortable(call.signal, (this.deps.findApp ?? findApp)(call.request.app));
      if ('close' in found) return { done: 'unknownApp', close: found.close };
      call.app = found.app;
    }
    const wrong = badClick(call);
    if (wrong) return wrong;
    for (const step of stepsOf(call.request)) {
      const stopped = await this.step(call, step);
      if (stopped) return stopped;
    }
    return this.seeAfter(call);
  }

  /** Waits for the mouse, the user and the card: null when the session may act. */
  private async ready(call: Call): Promise<ComputerOutcome | null> {
    const { id, session } = call;
    if (this.holder !== id) {
      if (!this.queue.includes(id)) this.queue.push(id);
      this.grant();
    }
    const may = () => this.holder === id && !this.pausedOn && !session.card;
    if (await this.wait(may, call.deadline - this.now(), call.signal)) return null;
    if (this.holder !== id) return { done: 'waiting', for: 'mouse', holder: this.holder };
    if (this.pausedOn) return { done: 'waiting', for: 'user', holder: id };
    return { done: 'waiting', for: 'card', holder: id, app: session.card!.app };
  }

  /** One thing done on the screen, once the rules allow it on a new reading: null when done, else why not. */
  private async step(call: Call, step: Step): Promise<ComputerOutcome | null> {
    const tried = { left: false };
    for (;;) {
      const waiting = await this.ready(call);
      if (waiting) return waiting;
      await abortable(call.signal, Promise.all([this.peeking, this.checking]));
      const reading = await this.screenForDriver(call.signal);
      const back = await this.comeBack(call, step, reading, tried);
      if (back === 'again') continue;
      if (back) return back;
      const action = this.actionOf(call, step, reading);
      if (typeof action === 'string') return this.blocked(call.session, action);
      const verdict = this.verdict(call.id, reading, action, this.allowedOnce(call));
      if (verdict.do === 'allow') return this.carryOut(call, step, action, reading);
      if (verdict.do === 'refuse') return this.blocked(call.session, verdict.why, verdict.app);
      const stopped = await this.askUser(call, verdict);
      if (stopped) return stopped;
    }
  }

  /**
   * A new reading, the driver started before it: a start takes a while, in which a password field may get the focus or
   * the user take the mouse.
   */
  private async screenForDriver(signal: AbortSignal): Promise<Reading> {
    const driver = await abortable(signal, this.ensureDriver());
    this.armDriver();
    const reading = await this.fresh(signal);
    // another one would be started after the judging
    if (!driver.alive) throw new DriverError('stopped', 'The driver stopped.');
    return reading;
  }

  private blocked(session: Session, why: Blocked, app?: ComputerApp): ComputerOutcome {
    if (why === 'password') this.hide(session);
    return { done: 'blocked', why, ...(app ? { app } : {}) };
  }

  /** The action as the rules judge it, or why there is none. */
  private actionOf(call: Call, step: Step, reading: Reading): ComputerAction | 'noPicture' | 'noWindow' {
    const { view } = call.session;
    if (step.kind === 'open') return { kind: 'open', app: call.app! };
    // a driver started again has none of the pictures the agent was given
    if (step.kind === 'click') return view ? { kind: 'click', at: onScreen(view, step.x, step.y) } : 'noPicture';
    if (step.kind === 'scroll') {
      if (view && step.x !== undefined && step.y !== undefined) return { kind: 'scroll', at: onScreen(view, step.x, step.y) };
      const bounds = frontWindow(reading)?.bounds;
      return bounds ? { kind: 'scroll', at: { x: bounds.x + bounds.width / 2, y: bounds.y + bounds.height / 2 } } : 'noWindow';
    }
    return step.kind === 'press' ? { kind: 'press', keys: step.keys } : { kind: step.kind };
  }

  private async carryOut(call: Call, step: Step, action: ComputerAction, reading: Reading): Promise<ComputerOutcome | null> {
    // judge allows nothing but `open` without an app in front
    call.session.app = action.kind === 'open' ? action.app : { bundleId: reading.front!.bundleId, name: reading.front!.name };
    this.publish();
    if (step.kind === 'look') return null;
    const window = frontWindow(reading);
    const view = call.session.view;
    if ((step.kind === 'type' || step.kind === 'press') && !window) return { done: 'blocked', why: 'noWindow' };
    // a picture serves one click, on the window it shows
    if (step.kind === 'click' && (!view || view.stale || !window || (view.windowId !== window.id && view.frontId !== window.id))) return { done: 'blocked', why: 'stalePicture' };
    const windowId = view && view.frontId === window?.id ? view.windowId : window?.id ?? 0;
    this.acting = true;
    this.expected = null;
    try {
      const done = await this.drive(call.id, call.signal, (driver) => this.send(driver, call, step, action, windowId, view));
      call.confirmed &&= done.confirmed;
      if (step.kind === 'type') call.typed += step.text.length;
      this.expected = action.kind === 'click' || action.kind === 'scroll' ? action.at : reading.pointer;
      this.since = this.now();
    } finally {
      this.acting = false;
    }
    return null;
  }

  private async send(driver: Driver, call: Call, step: Step, action: ComputerAction, windowId: number, view: View | null): Promise<Done> {
    switch (step.kind) {
      case 'click':
        view!.stale = true;
        return driver.click({ snapshot: view!.snapshot, x: step.x, y: step.y, button: step.button ?? 'left', double: step.double ?? false });
      case 'scroll': {
        const { at } = action as Extract<ComputerAction, { at: Point }>;
        return driver.scroll({ ...at, direction: step.direction, amount: step.amount ?? 3 });
      }
      case 'type': return driver.type({ windowId, text: step.text });
      case 'press': return driver.press({ windowId, keys: step.keys });
      default:
        await driver.open(call.app!.bundleId);
        return { confirmed: true };
    }
  }

  /** The yes given to this very request, for an app that is asked at each action. */
  private allowedOnce({ session, asked }: Call): ComputerApp | undefined {
    const { answered } = session;
    return answered?.answer === 'allow' && answered.once && answered.asked === asked ? answered.app : undefined;
  }

  /**
   * Brings to the front the app the agent is due back in, once the rules allow it as they would `open`: 'again' when the
   * screen is to be read anew, null when there is nothing to bring back, else why the action ends here.
   */
  private async comeBack(call: Call, step: Step, reading: Reading, tried: { left: boolean }): Promise<'again' | ComputerOutcome | null> {
    // paused by this very reading: wait for the user, then read again
    if (this.pausedOn) return 'again';
    const raised = this.toRaise(call);
    const app = raised ?? (tried.left ? null : this.leftForAtrium(call, step, reading));
    if (!app) return null;
    if (raised && reading.secure !== false && reading.front?.bundleId === app.bundleId) {
      // in front already, on a password field of its own: the action is judged there
      call.session.answered!.raise = false;
      return null;
    }
    const verdict = this.mayComeBack(call, step, reading, app);
    // a yes still to serve is kept: the app comes back once what refused it is gone
    if (verdict.do === 'refuse') return this.blocked(call.session, verdict.why, verdict.app);
    if (verdict.do === 'ask') return (await this.askUser(call, verdict)) ?? 'again';
    if (raised) call.session.answered!.raise = false;
    else tried.left = true;
    await this.bringBack(call, app.bundleId);
    return 'again';
  }

  /** Whether the app may be brought to the front for this step: not when the step would be refused there anyway. */
  private mayComeBack(call: Call, step: Step, reading: Reading, app: ComputerApp): Verdict | { do: 'refuse'; why: Blocked; app?: ComputerApp } {
    const once = this.allowedOnce(call);
    // plan mode only looks, and a look needs its app in front
    const planMode = step.kind !== 'look' && this.deps.planMode(call.id);
    const opening = this.verdict(call.id, reading, { kind: 'open', app }, once, planMode);
    if (opening.do === 'refuse') return opening;
    if (step.kind === 'click' && (!call.session.view || call.session.view.stale)) return { do: 'refuse', why: 'stalePicture' };
    if (step.kind !== 'type' && step.kind !== 'press') return opening;
    const action: ComputerAction = step.kind === 'press' ? { kind: 'press', keys: step.keys } : { kind: 'type' };
    // the ordinary windows now over the app go behind it with Atrium's
    const windows = reading.windows.filter((each) => each.layer > 0);
    const there = this.verdict(call.id, { ...reading, windows, front: { pid: 0, ...app } }, action, once);
    return there.do === 'refuse' ? there : opening;
  }

  /** The app the user just allowed on its card, still to bring back: their click left Atrium in front. */
  private toRaise(call: Call): ComputerApp | null {
    const { answered } = call.session;
    if (!answered?.raise || (answered.once && answered.asked !== call.asked)) return null;
    if (answered.app.bundleId && call.request.kind !== 'open') return answered.app;
    // `open` brings it itself, and an app with no bundle id cannot be
    answered.raise = false;
    return null;
  }

  private async bringBack(call: Call, bundleId: string): Promise<void> {
    await this.drive(call.id, call.signal, (driver) => driver.open(bundleId));
    await this.front(call.signal, bundleId, FRONT_MS);
  }

  /**
   * The app this session was in, when only Atrium is in front of it: the user sends a message or lets the agent go on
   * from there, which is not another app to ask about. Not when the session is in Atrium itself.
   */
  private leftForAtrium(call: Call, step: Step, reading: Reading): ComputerApp | null {
    const { app } = call.session;
    const front = reading.front?.bundleId ?? '';
    if (step.kind === 'open' || !app?.bundleId || isAtrium(app.bundleId) || front === app.bundleId) return null;
    return this.deps.atriumInFront() || isAtrium(front) ? app : null;
  }

  /** Opens a card and waits for the answer: null when the user allowed it. */
  private async askUser(call: Call, { app, once, reason }: Extract<Verdict, { do: 'ask' }>): Promise<ComputerOutcome | null> {
    const { id, session, asked } = call;
    const refused = () => session.answered?.answer === 'refuse' && session.answered.asked === asked && session.answered.app.bundleId === app.bundleId;
    if (refused()) return { done: 'refused', app };
    const { app: named, alone } = await this.named(app, call.signal);
    // never the Finder, which opens programs, a browser, signed in everywhere, nor an app that asks each time
    const always = reason === 'new' && alone && !isBrowser(app.bundleId);
    if (always && this.deps.always.has(named)) {
      session.agreed.add(app.bundleId);
      return null;
    }
    const card: Card = { id: randomUUID(), app: named, once, reason, always, asked: askedOf(call.request, session.view), request: asked };
    session.card = card;
    this.expected = null;
    this.publish();
    if (!(await this.wait(() => !session.card, call.deadline - this.now(), call.signal))) return { done: 'waiting', for: 'card', holder: id, app };
    return refused() ? { done: 'refused', app } : null;
  }

  /** The app as its card names it, and whether no other bears its identifier: one macOS cannot identify keeps its own name. */
  private async named(app: ComputerApp, signal: AbortSignal): Promise<{ app: ComputerApp; alone: boolean }> {
    if (!app.bundleId) return { app, alone: false };
    const names = await abortable(signal, this.deps.appNames(app.bundleId).catch(() => []));
    const name = shownName(app, names);
    return { app: { ...app, name }, alone: names.length > 0 && name === names[0][0] };
  }

  /** The picture that goes back with an action. */
  private async seeAfter(call: Call): Promise<ComputerOutcome> {
    const { session, signal } = call;
    if (call.request.kind === 'open') await this.front(signal, call.app!.bundleId, OPEN_MS);
    const done = { done: 'ok' as const, app: session.app, confirmed: call.confirmed };
    try {
      const picture = await this.look(call.id, session, signal, this.allowedOnce(call));
      return { ...done, picture, hidden: session.hidden };
    } catch (error) {
      // what was done is done: told as failed, the agent would do it again
      if (call.request.kind === 'look' || signal.aborted || !(error instanceof DriverError)) throw error;
      return { ...done, picture: null, hidden: session.hidden, unread: true };
    }
  }

  /** A picture of this window, or of the one under it when it is none for the driver; else it is tried once more. */
  private async lookAt(sessionId: string, signal: AbortSignal, window: ScreenWindow, reading: Reading): Promise<{ id: number; look: Look }> {
    const take = async (id: number) => ({ id, look: await this.drive(sessionId, signal, (driver) => driver.look(id)) });
    try {
      return await take(window.id);
    } catch (error) {
      if (!(error instanceof DriverError) || error.reason !== 'refused') throw error;
      return take((windowUnder(reading, window) ?? window).id);
    }
  }

  /**
   * A picture of the window in front, when the rules let its app be seen and it holds no password field. `once` is the
   * agent's look right after an action; without it, the look is for the viewers only.
   */
  private async look(sessionId: string, session: Session, signal: AbortSignal, once?: ComputerApp, forViewers = false): Promise<Picture | null> {
    const allowed = async () => {
      const reading = await this.fresh(signal);
      const verdict = this.verdict(sessionId, reading, { kind: 'look' }, once);
      if (verdict.do === 'refuse' && verdict.why === 'password') this.hide(session);
      const window = verdict.do === 'allow' ? frontWindow(reading) : null;
      return window && { window, reading };
    };
    const shoot = async () => {
      const before = await allowed();
      if (!before) return null;
      const shot = await this.lookAt(sessionId, signal, before.window, before.reading);
      // again: what came in front or got the focus while the picture was taken
      const now = await allowed();
      return now && { ...shot, frontId: before.window.id, moved: now.window.id !== before.window.id };
    };
    let shot = await shoot();
    // a suggestion that came or went over the window: once more
    if (shot?.moved) shot = await shoot();
    if (!shot || shot.moved) return null;
    const { id: windowId, frontId, look } = shot;
    if (hasSecureField(look.elements, this.watcher.secureName())) {
      this.hide(session);
      return null;
    }
    const prior = session.view;
    const view = { windowId, frontId, bounds: look.bounds, size: look.size, snapshot: look.snapshot };
    if (!forViewers) session.view = { ...view, stale: false };
    else if (prior) session.view = { ...view, stale: prior.stale || !sameShot(prior, look, windowId) };
    session.hidden = null;
    session.picture = { data: look.picture, type: look.type, size: look.size };
    for (const viewer of session.viewers.keys()) send(viewer, session.picture);
    this.publish();
    return session.picture;
  }

  /** One look for the viewers, when the session with the mouse is not using it. */
  private peek(): void {
    const id = this.holder;
    const session = id ? this.sessions.get(id) : undefined;
    if (!id || !session?.viewers.size || session.calls || session.card || this.peeking) return;
    this.peeking = this.look(id, session, session.cancel.signal, undefined, true)
      .catch((error) => { if (!session.cancel.signal.aborted) this.deps.log?.('cannot look at the screen', error); })
      .finally(() => { this.peeking = null; });
  }

  private hide(session: Session): void {
    if (session.hidden && !session.picture) return;
    Object.assign(session, { hidden: 'password', picture: null, view: null });
    this.publish();
  }

  private phaseOf(sessionId: string, session: Session): ComputerPhase {
    if (!session.on) return 'off';
    if (this.installing) return 'installing';
    if (this.missing.length) return 'missing';
    if (this.pausedOn === sessionId) return 'paused';
    if (this.holder !== sessionId) return this.queue.includes(sessionId) ? 'waiting' : 'ready';
    return session.card ? 'waiting' : 'acting';
  }

  /** Tells each session's state when it changed. */
  private publish(): void {
    for (const [id, session] of this.sessions) {
      const state = this.state(id)!;
      const text = JSON.stringify(state);
      if (text === session.told) continue;
      session.told = text;
      this.deps.onState(id, state);
    }
  }
}
