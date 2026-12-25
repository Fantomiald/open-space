import { execFile } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { readdir } from 'node:fs/promises';
import type http from 'node:http';
import { homedir } from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import type { ComputerAnswer, ComputerApp, ComputerAsked, ComputerCard, ComputerMissing, ComputerPhase, ComputerState, ComputerSupport } from '../shared/computer.ts';
import { PICTURE_HEAD } from './browser.ts';
import type { AgreedApps } from './computer-agreed.ts';
import { askPermission, type Done, type Driver, type DriverElement, DriverError, driverInstalled, installDriver, type Look, openPane, type Permission, startDriver, type Target } from './computer-driver.ts';
import { type ComputerAction, hasSecureField, isBrowser, judge, overlap, type Reading, type Refusal, type ScreenWindow, userIsIn, type Verdict } from './computer-gate.ts';
import { Stage } from './computer-stage.ts';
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
};
const READING_MS = 5000;
/** the watcher reads the screen for a millisecond or two before it stamps a line: one stamped just after may be from before */
const STAMP_MS = 5;
/** how long the window of an app just opened is waited for */
const OPEN_MS = 2500;
/** a page that does not read its pictures fast enough skips some rather than piling them up */
const MAX_PENDING_BYTES = 2_000_000;
/** a longer text is typed in parts of this many characters, each judged: the user may go to another app meanwhile */
const TYPED_AT_ONCE = 200;

const MAX_CONTROLS = 150;

/** What the agent asks. Points are in the pixels of the last picture it was given, elements are numbered as in its list. */
export type ComputerRequest =
  | { kind: 'open'; app: string }
  | { kind: 'look' }
  | { kind: 'click'; at: { x: number; y: number } | { element: number }; button?: 'left' | 'right' | 'middle'; double?: boolean }
  | { kind: 'set'; element: number; text: string }
  | { kind: 'type'; text: string }
  | { kind: 'press'; keys: string[] }
  | { kind: 'scroll'; direction: 'up' | 'down' | 'left' | 'right'; amount?: number; x?: number; y?: number };

export interface Picture { data: Buffer; type: string; size: { width: number; height: number } }

/** Something of the window the agent can use, under the number it gives back. */
export interface Control { element: number; role: string; label: string; value: string }

type Blocked = Refusal | 'noPicture' | 'stalePicture' | 'noWindow' | 'outside' | 'noElement';

/** How a call ended. `typed`: the characters of a text already typed when it could not go on. */
export type ComputerOutcome =
  /** `unread`: it was done, but the driver could give no picture after it */
  | { done: 'ok'; app: ComputerApp | null; confirmed: boolean; picture: Picture | null; controls: Control[]; hidden: 'password' | null; unread?: true }
  | { done: 'waiting'; for: 'mouse' | 'user' | 'card'; holder: string | null; app?: ComputerApp; typed?: number }
  | { done: 'refused'; app: ComputerApp; typed?: number }
  | { done: 'blocked'; why: Blocked; typed?: number }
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

export type Watcher = Pick<ComputerWatch, 'start' | 'stop' | 'last'>;

export interface ComputersDeps {
  /** OFFICE_DIR/computer */
  folder: string;
  driver: ComputerDriver;
  watch: (onReading: (reading: Reading | null) => void) => Watcher;
  support: ComputerSupport;
  /** the program macOS gives the permissions to */
  host: string;
  planMode: (sessionId: string) => boolean;
  /** a page of Atrium is open in a web browser of this computer, on screen or not */
  atriumInBrowser: () => boolean;
  /** this address is Atrium's */
  isAtriumPage: (url: string) => boolean;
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
    ask: (permission) => askPermission(permission, { env }),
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

/** The last look the agent was given, which its next action names. */
interface View {
  target: Target;
  size: { width: number; height: number };
  snapshot: string;
  controls: readonly DriverElement[];
  /** a picture serves one action */
  used: boolean;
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
}

interface Session {
  on: boolean;
  agreed: Set<string>;
  card: Card | null;
  answered: Answered | null;
  app: ComputerApp | null;
  pid: number | null;
  hidden: 'password' | null;
  view: View | null;
  /** the app's window holds a page of Atrium */
  showsAtrium: boolean;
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
  on: false, agreed: new Set(), card: null, answered: null, app: null, pid: null, hidden: null, view: null, showsAtrium: false, picture: null,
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
    case 'set': case 'type': return { kind: 'type', text: visible(request.text) };
    case 'press': return { kind: 'press', keys: request.keys.map(visible).join(' ') };
    case 'scroll': return { kind: 'scroll', direction: request.direction };
    case 'click': {
      const { at, button = 'left', double = false } = request;
      const point = 'element' in at ? view?.controls[at.element]?.at : at;
      return { kind: 'click', button, double, ...(view && point ? { at: { ...point, ...view.size } } : {}) };
    }
    default: return { kind: request.kind };
  }
}

/** The app's main window: its frontmost ordinary one on screen. */
function windowOf(reading: Reading, app: ComputerApp | null): ScreenWindow | null {
  return reading.windows.find((each) => each.bundleId === app?.bundleId && each.layer === 0 && each.bounds.width > 1 && each.bounds.height > 1) ?? null;
}

const inFront = (reading: Reading, app: ComputerApp | null) => !!app && reading.front?.bundleId === app.bundleId;

const aimsAtPoint = (step: Step) => step.kind === 'scroll' || (step.kind === 'click' && 'x' in step.at);

const targetOf = ({ id, pid }: ScreenWindow): Target => ({ pid, windowId: id });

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

/** Why what this names in the last picture cannot be used, before anything else is looked at. */
function badAim({ request, session: { view } }: Call): ComputerOutcome | null {
  if (request.kind !== 'click' && request.kind !== 'set' && request.kind !== 'scroll') return null;
  if (!view) return { done: 'blocked', why: 'noPicture' };
  const element = request.kind === 'set' ? request.element : request.kind === 'click' && 'element' in request.at ? request.at.element : null;
  if (element !== null) return view.controls[element] ? null : { done: 'blocked', why: 'noElement' };
  const point = request.kind === 'click' ? request.at as { x: number; y: number } : request.kind === 'scroll' && request.x !== undefined ? { x: request.x, y: request.y! } : null;
  const inside = !point || (point.x >= 0 && point.x < view.size.width && point.y >= 0 && point.y < view.size.height);
  return inside ? null : { done: 'blocked', why: 'outside' };
}

const roleOf = ({ role }: DriverElement) => role.replace(/^AX/, '');
const controlsOf = (elements: readonly DriverElement[]) =>
  elements.filter((each) => each.at && (each.actionable || /Text(Field|Area)$|ComboBox$/.test(each.role))).slice(0, MAX_CONTROLS);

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
  private readonly stage: Stage;
  private closing: Promise<void> = Promise.resolve();

  private holder: string | null = null;
  private queue: string[] = [];
  /** the user is using the app of the session that acts */
  private userInApp = false;
  private mouseIdle: NodeJS.Timeout | undefined;

  private driver: { started: Promise<Driver>; ready?: Driver } | null = null;
  /** the session whose driver call is under way */
  private busy: string | null = null;
  private driverIdle: NodeJS.Timeout | undefined;
  private peeking: Promise<unknown> | null = null;

  private missing: ComputerMissing[] = [];
  private installing = false;
  private checking: Promise<void> | null = null;
  private failure: string | undefined;

  constructor(deps: ComputersDeps) {
    this.deps = deps;
    this.limits = { ...LIMITS, ...deps.limits };
    this.now = deps.now ?? Date.now;
    this.watcher = deps.watch((reading) => this.read(reading));
    this.stage = new Stage(() => deps.driver.start(), (message, error) => deps.log?.(message, error));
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

  /** The agreements and the pictures go with it. */
  turnOff(sessionId: string, outcome: ComputerOutcome = { done: 'off' }): void {
    const session = this.sessions.get(sessionId);
    if (!session) return;
    this.cancel(sessionId, outcome);
    for (const viewer of session.viewers.keys()) viewer.end();
    session.viewers.clear();
    Object.assign(session, { on: false, app: null, pid: null, hidden: null, view: null, picture: null });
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

  answer(sessionId: string, cardId: string, answer: ComputerAnswer): void {
    const session = this.sessions.get(sessionId);
    if (session?.card?.id !== cardId) return;
    const { request: asked, app, once, always } = session.card;
    const allowed = answer !== 'refuse';
    if (answer === 'always' && always) this.agreeForGood(app);
    session.answered = { asked, app, once, answer: allowed ? 'allow' : 'refuse' };
    if (allowed && !once) session.agreed.add(app.bundleId);
    session.card = null;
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
      this.missing = ['install'];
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
    } catch (error) {
      this.failure = (error as Error).message;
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
    this.turnOff(sessionId);
  }

  forget(sessionId: string): void {
    if (!this.sessions.has(sessionId)) return;
    this.turnOff(sessionId);
    this.sessions.delete(sessionId);
    this.deps.onState(sessionId, null);
  }

  /** Over once the user's windows are back. */
  shutdown(): Promise<void> {
    clearInterval(this.looking);
    this.queue = [];
    for (const id of this.sessions.keys()) this.turnOff(id);
    this.killDriver();
    this.watcher.stop();
    clearTimeout(this.driverIdle);
    return this.closing;
  }

  private closeStage(): void {
    this.closing = this.stage.close().catch((error) => this.deps.log?.('cannot give the windows back', error));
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
      this.userInApp = false;
      this.closeStage();
      clearTimeout(this.mouseIdle);
      if (!this.queue.length) this.watcher.stop();
    }
    this.grant();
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
      if (reading.secure && reading.front?.bundleId === session.app?.bundleId) this.hide(session);
      this.userInApp = userIsIn(reading, session.app);
      if (inFront(reading, session.app) && !this.stage.empty) void this.stage.giveBack();
      this.publish();
    }
    this.changed();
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

  private async windowOnScreen(signal: AbortSignal, app: ComputerApp, ms: number): Promise<void> {
    const from = this.now();
    await this.wait(() => {
      const reading = this.watcher.last();
      return !!reading && takenSince(reading, from) && !!windowOf(reading, app);
    }, ms, signal);
  }

  private verdict(sessionId: string, reading: Reading, action: ComputerAction, allowedOnce?: ComputerApp): Verdict {
    const { agreed, app, showsAtrium } = this.sessions.get(sessionId)!;
    return judge(reading, app, action, agreed, {
      now: this.now(),
      planMode: this.deps.planMode(sessionId),
      showsAtrium: showsAtrium || (!!app && isBrowser(app.bundleId) && this.deps.atriumInBrowser()),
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
    // a yes for one action does not outlive it
    if (outcome.done !== 'waiting') session.answered = null;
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
    const wrong = badAim(call);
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
    const may = () => this.holder === id && !session.card && (!this.userInApp || call.request.kind === 'look' || call.request.kind === 'open');
    if (await this.wait(may, call.deadline - this.now(), call.signal)) return null;
    if (this.holder !== id) return { done: 'waiting', for: 'mouse', holder: this.holder };
    if (session.card) return { done: 'waiting', for: 'card', holder: id, app: session.card.app };
    return { done: 'waiting', for: 'user', holder: id };
  }

  /** One thing done in the app, once the rules allow it on a new reading: null when done, else why not. */
  private async step(call: Call, step: Step): Promise<ComputerOutcome | null> {
    for (;;) {
      const waiting = await this.ready(call);
      if (waiting) return waiting;
      await abortable(call.signal, Promise.all([this.peeking, this.checking]));
      const reading = await this.screenForDriver(call.signal);
      if (this.userInApp && step.kind !== 'look' && step.kind !== 'open') continue;
      const action: ComputerAction = step.kind === 'open' ? { kind: 'open', app: call.app! } : step.kind === 'press' ? step : { kind: step.kind };
      const verdict = this.verdict(call.id, reading, action, this.allowedOnce(call));
      if (verdict.do === 'allow') return this.carryOut(call, step, reading);
      if (verdict.do === 'refuse') return this.blocked(call.session, verdict.why);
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

  private blocked(session: Session, why: Blocked): ComputerOutcome {
    if (why === 'password') this.hide(session);
    return { done: 'blocked', why };
  }

  private async carryOut(call: Call, step: Step, reading: Reading): Promise<ComputerOutcome | null> {
    const { id, session, signal } = call;
    if (step.kind === 'look') return null;
    if (step.kind === 'open') {
      Object.assign(session, { app: call.app, pid: null, view: null, showsAtrium: false, picture: null, hidden: null });
      this.publish();
      const pid = await this.drive(id, signal, (driver) => driver.open(call.app!.bundleId));
      session.pid = pid;
      const main = await this.drive(id, signal, (driver) => driver.mainWindow(pid));
      if (main) await this.setAside(signal, session, main);
      await this.drive(id, signal, (driver) => driver.show(pid));
      return null;
    }
    const { view } = session;
    const target = await this.targetFor(call, step, reading);
    if (typeof target === 'string') return { done: 'blocked', why: target };
    const moved = await this.setAside(signal, session, target);
    if (moved && aimsAtPoint(step)) return { done: 'blocked', why: 'stalePicture' };
    if (step.kind !== 'click' && step.kind !== 'scroll') {
      const elements = await this.drive(id, signal, (driver) => driver.elements(target));
      if (hasSecureField(elements)) return this.blocked(session, 'password');
      if (!session.showsAtrium && this.holdsAtrium(elements!)) {
        session.showsAtrium = true;
        return this.step(call, step);
      }
    }
    if (view) view.used = true;
    const done = await this.drive(id, signal, (driver) => this.send(driver, step, target, view));
    call.confirmed &&= done.confirmed;
    if (step.kind === 'type') call.typed += step.text.length;
    return null;
  }

  /** The window goes to the screen nobody sees, unless the user has the app in front: whether it moved. */
  private setAside(signal: AbortSignal, { app }: Session, target: Target): Promise<boolean> {
    const reading = this.watcher.last();
    return !reading || inFront(reading, app) ? Promise.resolve(false) : abortable(signal, this.stage.place(target));
  }

  private holdsAtrium(elements: readonly DriverElement[]): boolean {
    return elements.some((each) => !!each.url && this.deps.isAtriumPage(each.url));
  }

  /** The window an action goes to: the one of the last picture when the action aims at something in it. */
  private async targetFor({ id, session, signal }: Call, step: Step, reading: Reading): Promise<Target | Blocked> {
    const { app, view, pid } = session;
    const onScreen = windowOf(reading, app);
    const current = onScreen ? targetOf(onScreen) : pid === null ? null : await this.drive(id, signal, (driver) => driver.mainWindow(pid));
    if (!current) return 'noWindow';
    if (step.kind === 'type' || step.kind === 'press') return view && this.stillThere(view, reading, current) ? view.target : current;
    if (!view) return 'noPicture';
    return view.used || !this.stillThere(view, reading, current) ? 'stalePicture' : view.target;
  }

  /** Whether the window of the picture is still the app's main one, or the one under a suggestion laid over it. */
  private stillThere({ target }: View, reading: Reading, current: Target): boolean {
    if (target.windowId === current.windowId) return true;
    const top = reading.windows.find((each) => each.id === current.windowId);
    return !!top && windowUnder(reading, top)?.id === target.windowId;
  }

  private send(driver: Driver, step: Exclude<Step, { kind: 'open' | 'look' }>, target: Target, view: View | null): Promise<Done> {
    switch (step.kind) {
      case 'click': {
        const { at, button = 'left', double = false } = step;
        return driver.click(target, { spot: 'element' in at ? { element: view!.controls[at.element].id } : { ...at, snapshot: view!.snapshot }, button, double });
      }
      case 'set': return driver.setValue(target, view!.controls[step.element].id, step.text);
      case 'scroll': {
        const { width, height } = view!.size;
        return driver.scroll(target, { x: step.x ?? width / 2, y: step.y ?? height / 2, direction: step.direction, amount: step.amount ?? 3 });
      }
      case 'type': return driver.type(target, step.text);
      case 'press': return driver.press(target, step.keys[0]);
    }
  }

  /** The yes given to this very request, for an app that is asked at each action. */
  private allowedOnce({ session, asked }: Call): ComputerApp | undefined {
    const { answered } = session;
    return answered?.answer === 'allow' && answered.once && answered.asked === asked ? answered.app : undefined;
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
    if (call.request.kind === 'open') await this.windowOnScreen(signal, call.app!, OPEN_MS);
    const done = { done: 'ok' as const, app: session.app, confirmed: call.confirmed };
    try {
      const picture = await this.look(call.id, session, signal, this.allowedOnce(call));
      const controls = (picture && session.view?.controls) || [];
      return { ...done, picture, controls: controls.map((each, element) => ({ element, role: roleOf(each), label: each.label, value: each.value })), hidden: session.hidden };
    } catch (error) {
      // what was done is done: told as failed, the agent would do it again
      if (call.request.kind === 'look' || signal.aborted || !(error instanceof DriverError)) throw error;
      return { ...done, picture: null, controls: [], hidden: session.hidden, unread: true };
    }
  }

  /** A picture of this window, or of the one under it when it is none for the driver; else it is tried once more. */
  private async lookAt(sessionId: string, signal: AbortSignal, window: ScreenWindow | Target, reading: Reading, forViewers: boolean): Promise<{ target: Target; look: Look }> {
    const take = async (target: Target) => ({ target, look: await this.drive(sessionId, signal, (driver) => driver.look(target, forViewers ? 'viewers' : 'agent')) });
    if ('windowId' in window) return take(window);
    try {
      return await take(targetOf(window));
    } catch (error) {
      if (!(error instanceof DriverError) || error.reason !== 'refused') throw error;
      return take(targetOf(windowUnder(reading, window) ?? window));
    }
  }

  /**
   * A picture of the app's window, when the rules let it be seen and it holds no password field. `once` is the agent's
   * look right after an action; without it, the look is for the viewers only.
   */
  private async look(sessionId: string, session: Session, signal: AbortSignal, once?: ComputerApp, forViewers = false): Promise<Picture | null> {
    const allowed = async () => {
      const reading = await this.fresh(signal);
      const verdict = this.verdict(sessionId, reading, { kind: 'look' }, once);
      if (verdict.do === 'refuse' && verdict.why === 'password') this.hide(session);
      if (verdict.do !== 'allow') return null;
      const { app, pid } = session;
      const window = windowOf(reading, app) ?? (pid === null ? null : await this.drive(sessionId, signal, (driver) => driver.mainWindow(pid)));
      return window && { window, reading, id: 'windowId' in window ? window.windowId : window.id };
    };
    const shoot = async () => {
      const before = await allowed();
      if (!before) return null;
      if (!forViewers) await this.setAside(signal, session, 'windowId' in before.window ? before.window : targetOf(before.window));
      const shot = await this.lookAt(sessionId, signal, before.window, before.reading, forViewers);
      const now = await allowed();
      return now && { ...shot, moved: now.id !== before.id };
    };
    let shot = await shoot();
    // a suggestion that came or went over the window: once more
    if (shot?.moved) shot = await shoot();
    if (!shot || shot.moved) return null;
    const { target, look } = shot;
    if (!look.elements || hasSecureField(look.elements)) {
      this.hide(session);
      return null;
    }
    session.showsAtrium = this.holdsAtrium(look.elements);
    if (!forViewers) session.view = { target, size: look.size, snapshot: look.snapshot, controls: controlsOf(look.elements), used: false };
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
    if (this.holder !== sessionId) return this.queue.includes(sessionId) ? 'waiting' : 'ready';
    if (session.card) return 'waiting';
    return this.userInApp ? 'paused' : 'acting';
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
