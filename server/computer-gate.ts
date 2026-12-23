// The rules of computer use: what an agent may do on the user's Mac, checked by Atrium before each action against the app
// really in front and under the point, never only told to the agent. Pure: the reading of the screen (the watcher's) and
// the time come in. In doubt (an old reading, no app in front, no window under the point) it asks or refuses.
// ponytail: windows are told apart by their app only, never by their title, so a page of Atrium in a second window of an
// agreed browser is only known by what the page itself says (atriumInFront, atriumShown). The caller keeps to the picture of the front window.
import type { ComputerApp, ComputerReason } from '../shared/computer.ts';

export interface Point { x: number; y: number }
/** In the screen's points, from the top left of the main screen, as CGWindowList gives them. */
export interface Bounds extends Point { width: number; height: number }

export interface ScreenWindow {
  /** its window number (kCGWindowNumber): what the driver is given to look at it or type in it */
  id: number;
  pid: number;
  /** '' when macOS gives the app none */
  bundleId: string;
  /** the app's name, never the window's title */
  owner: string;
  layer: number;
  bounds: Bounds;
}

export interface Reading {
  /** when it was read, in ms */
  at: number;
  pointer: Point;
  front: (ComputerApp & { pid: number }) | null;
  /** the windows on screen, front to back */
  windows: readonly ScreenWindow[];
  /** each screen without its menu bar and its Dock: NSScreen.visibleFrame, with y = main screen's height - origin.y - height */
  usable: readonly Bounds[];
  /** a password field has the focus (IsSecureEventInputEnabled) */
  secure: boolean;
}

export type ComputerAction =
  | { kind: 'open'; app: ComputerApp }
  | { kind: 'look' }
  | { kind: 'type' }
  /** one chord only, as the driver reads it ('cmd+shift+t', 'Return'): what it changes is judged before the next one */
  | { kind: 'press'; keys: readonly string[] }
  /** `at` in the screen's points */
  | { kind: 'click' | 'scroll'; at: Point };

export interface GateContext {
  now: number;
  planMode: boolean;
  /** a page of Atrium open on this computer (never a phone's) has the focus */
  atriumInFront: boolean;
  /** one is on screen in a web browser, whatever has the focus */
  atriumShown: boolean;
  /** a card waits, for this session or another */
  cardWaiting: boolean;
  /**
   * The app the user just allowed for this one action, on a card with `once`. Their click left Atrium in front: bring the
   * app back before judging the action again.
   */
  allowedOnce?: ComputerApp;
}

export type Refusal = 'stale' | 'cardWaiting' | 'noApp' | 'systemWindow' | 'planMode' | 'password' | 'shortcut' | 'sequence' | 'floating' | 'noTarget' | 'covered';

export type Verdict =
  | { do: 'allow' }
  | { do: 'ask'; app: ComputerApp; once: boolean; reason: ComputerReason }
  /** `app`: whose panel is in the way, for 'floating' */
  | { do: 'refuse'; why: Refusal; app?: ComputerApp };

/** An element of the driver's list, as far as the gate reads it. */
export interface ScreenElement { axRole: string | null; roleDescription: string | null }

const MAX_AGE_MS = 500;
const MOVED_PX = 4;

// The lists below hold bundle ids in lower case (macOS does not mind the case), each matched from its start.

/** Never, even asked: what asks the user for a password or a permission, and Spotlight, which opens anything. */
const NEVER = [
  'com.apple.securityagent', 'com.apple.usernotificationcenter', 'com.apple.localauthentication.uiagent', 'com.apple.loginwindow',
  'com.apple.spotlight', 'com.apple.accessibility.universalaccessauthwarn', 'com.apple.coreservices.uiagent',
];
/** The same by their process names, for a window macOS gives no bundle id. */
const NEVER_NAMES = new Set(['securityagent', 'usernotificationcenter', 'coreautha', 'loginwindow', 'spotlight', 'universalaccessauthwarn', 'coreservicesuiagent']);

/** Asked at each action: what they hold or can do is too much to agree to once. */
const ASKED_EACH_TIME: readonly { reason: ComputerReason; ids: readonly string[] }[] = [
  // password managers, Apple's Keychain Access and Passwords: every account of the user
  {
    reason: 'passwords',
    ids: ['com.apple.keychainaccess', 'com.apple.passwords', 'com.1password.', 'com.agilebits.', 'com.bitwarden.', 'com.dashlane.',
      'com.lastpass.', 'org.keepassxc.', 'me.proton.pass', 'in.sinew.', 'com.nordpass.', 'com.markmcguill.strongbox', 'com.keepersecurity.', 'com.hicknhacksoftware.macpass'],
  },
  // System Settings: the permissions, the accounts, the security of the Mac
  { reason: 'system', ids: ['com.apple.systempreferences'] },
  // terminals: any command at all
  {
    reason: 'terminal',
    ids: ['com.apple.terminal', 'com.googlecode.iterm2', 'net.kovidgoyal.kitty', 'org.alacritty', 'io.alacritty', 'com.github.wez.wezterm',
      'dev.warp.', 'com.mitchellh.ghostty', 'co.zeit.hyper', 'org.tabby', 'com.raphaelamorim.rio', 'dev.commandline.waveterm', 'com.termius'],
  },
  // editors and coding agents: a terminal or a task of theirs runs any command
  {
    reason: 'code',
    ids: ['com.microsoft.vscode', 'com.vscodium', 'com.todesktop.230313mzl4w4u92', 'com.exafunction.windsurf', 'com.google.antigravity', 'dev.kiro.',
      'com.trae.', 'dev.zed.', 'com.apple.dt.xcode', 'com.jetbrains.', 'com.google.android.studio', 'com.sublimetext.', 'com.panic.nova',
      'org.vim.macvim', 'org.gnu.emacs', 'com.openai.codex', 'com.anthropic.claudefordesktop'],
  },
  // scripts and automations: they drive the other apps, past these rules
  { reason: 'automation', ids: ['com.apple.scripteditor', 'com.apple.automator', 'com.apple.shortcuts', 'com.raycast.', 'com.runningwithcrayons.alfred', 'org.hammerspoon.',
    'com.stairways.keyboardmaestro', 'com.hegenberg.bettertouchtool'] },
  // Atrium itself, installed or run from its code (Electron): an agent could approve its own requests there
  { reason: 'atrium', ids: ['io.github.fantomiald.open-space', 'com.github.electron'] },
];

const FINDER = 'com.apple.finder';
/** Where a page of Atrium may be on screen without the focus. */
const BROWSERS = [
  'com.google.chrome', 'org.chromium.', 'com.apple.safari', 'org.mozilla.', 'com.microsoft.edgemac', 'com.brave.', 'company.thebrowser.',
  'com.operasoftware.', 'com.vivaldi.', 'app.zen-browser.', 'com.kagi.', 'com.duckduckgo.',
];

/** The Dock lays a window nobody sees over its whole screen, at this level: clicks go through it, off the Dock's own strip. */
const DOCK = 'com.apple.dock';
const DOCK_OVERLAY_LAYER = 20;

const listed = (bundleId: string, ids: readonly string[]) => ids.some((id) => bundleId.toLowerCase().startsWith(id));
const isNever = (bundleId: string, name: string) => listed(bundleId, NEVER) || NEVER_NAMES.has(name.toLowerCase());
const groupOf = (bundleId: string): ComputerReason | null =>
  bundleId ? ASKED_EACH_TIME.find((group) => listed(bundleId, group.ids))?.reason ?? null : 'unidentified';

/** A web browser: the user's accounts are open in it, so it is never agreed to for good. */
export const isBrowser = (bundleId: string) => listed(bundleId, BROWSERS);

/** The card of an app agreed to for the session. */
const askOnce = ({ bundleId, name }: ComputerApp): Verdict =>
  ({ do: 'ask', app: { bundleId, name }, once: false, reason: bundleId.toLowerCase() === FINDER ? 'files' : 'new' });

const holds = (area: Bounds, point: Point) =>
  point.x >= area.x && point.x < area.x + area.width && point.y >= area.y && point.y < area.y + area.height;
export const overlap = (a: Bounds, b: Bounds) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
/** macOS's menu bar, one a screen. */
const isMenuBar = ({ bundleId, owner, layer }: ScreenWindow) => !bundleId && owner === 'Window Server' && layer === 24;
const within = (area: Bounds, bounds: Bounds) => bounds.x >= area.x && bounds.y >= area.y
  && bounds.x + bounds.width <= area.x + area.width && bounds.y + bounds.height <= area.y + area.height;
/**
 * Off the menu bars and the Dock: an icon up there is not a window on screen. The usable areas are not enough to tell:
 * that of a second screen holds its menu bar.
 */
const inSight = (reading: Reading, window: ScreenWindow) => reading.usable.some((area) => overlap(area, window.bounds))
  && !reading.windows.some((each) => isMenuBar(each) && within(each.bounds, window.bounds));

type Running = ComputerApp & { pid: number };
const running = (window: ScreenWindow): Running => ({ pid: window.pid, bundleId: window.bundleId, name: window.owner });
const sameApp = (a: Running, b: Running) => (a.bundleId && b.bundleId ? a.bundleId === b.bundleId : a.pid === b.pid);

/**
 * The window a click at this point would reach, or null: the first one holding it, past the Dock's overlay. None in the
 * menu bar, on the Dock or off the screens, where the windows do not tell who gets the click.
 */
export function ownerAt(reading: Reading, point: Point): ScreenWindow | null {
  if (!reading.usable.some((area) => holds(area, point))) return null;
  return reading.windows.find((each) => holds(each.bounds, point) && !(each.bundleId === DOCK && each.layer === DOCK_OVERLAY_LAYER)) ?? null;
}

/** Atrium's own app, installed or run from its code. */
export const isAtrium = (bundleId: string) => groupOf(bundleId) === 'atrium';

const refuse = (why: Refusal): Verdict => ({ do: 'refuse', why });

/** What stops an action whatever app it is for. */
function blocked(reading: Reading, action: ComputerAction, context: GateContext): Refusal | null {
  if (context.cardWaiting) return 'cardWaiting';
  const front = reading.front;
  if (!front?.name && !front?.bundleId) return 'noApp';
  if (isNever(front.bundleId, front.name) || reading.windows.some((each) => isNever(each.bundleId, each.owner) && inSight(reading, each))) return 'systemWindow';
  if (context.planMode && action.kind !== 'look') return 'planMode';
  // Anything but a plain false counts as a password field. Only a click or a scroll in the app in front goes on: the rest
  // would reach the field, picture it or take its focus away
  if (reading.secure !== false && action.kind !== 'click' && action.kind !== 'scroll') return 'password';
  if (action.kind === 'press' && leavesTheApp(action.keys)) return 'shortcut';
  // a chord may move to another tab, field or app: the next one is judged on a new reading
  if (action.kind === 'press' && action.keys.length > 1) return 'sequence';
  return null;
}

/** What macOS lays over the screen without taking the keys. Anything else that floats may take them: a launcher does, and never comes in front. */
const KEYLESS = [
  'com.apple.notificationcenterui', 'com.apple.windowmanager', 'com.apple.osduihelper', 'com.apple.screencaptureui',
  'com.apple.textinputmenuagent', 'com.apple.textinputui.xpc.cursoruiviewservice',
  // the save panel of the app in front: the keys are for it
  'com.apple.appkit.xpc.openandsavepanelservice',
  // its window can be kept on top, and its pages say themselves when they have the focus
  'io.github.fantomiald.open-space',
];

function takesNoKeys({ bundleId, owner, layer }: ScreenWindow): boolean {
  if (bundleId.toLowerCase() === DOCK) return layer === DOCK_OVERLAY_LAYER;
  // macOS asks every input method for this word in its bundle id
  return listed(bundleId, KEYLESS) || /\.inputmethod\./i.test(bundleId) || (!bundleId && owner === 'Window Server');
}

/**
 * The window of another app that may take the keys although `front` is in front: one that floats, or an ordinary one laid
 * over its window.
 * ponytail: a harmless panel of an app (a recorder's bar) cannot be told from a launcher's by the list of windows, so the
 * user is asked to close it. Who has the keys is only known through Accessibility, should this refuse too much.
 */
function panelOver(reading: Reading, front: Running): ScreenWindow | undefined {
  const main = reading.windows.findIndex((each) => each.layer === 0 && sameApp(running(each), front));
  return reading.windows.find((each, index) => {
    const above = each.layer > 0 || (each.layer === 0 && index < main && overlap(each.bounds, reading.windows[main].bounds));
    return above && !sameApp(running(each), front) && !takesNoKeys(each) && inSight(reading, each);
  });
}

/** The card to show before acting on this app, or null when it may be acted on. */
function cardFor(app: ComputerApp, agreed: ReadonlySet<string>, context: GateContext, showsAtrium: boolean): Verdict | null {
  const { bundleId, name } = app;
  const once = context.allowedOnce;
  if (once?.bundleId === bundleId && (bundleId || once.name === name)) return null;
  const protectedAs = showsAtrium ? 'atrium' : groupOf(bundleId);
  if (protectedAs) return { do: 'ask', app: { bundleId, name }, once: true, reason: protectedAs };
  return agreed.has(bundleId) ? null : askOnce(app);
}

/** A click or a scroll must reach the app in front: a card for the other one only when agreeing to it would help. */
function judgePoint(reading: Reading, point: Point, front: Running, agreed: ReadonlySet<string>): Verdict {
  const target = ownerAt(reading, point);
  if (!target) return refuse('noTarget');
  if (sameApp(running(target), front)) return { do: 'allow' };
  if (groupOf(target.bundleId) || agreed.has(target.bundleId)) return refuse('covered');
  return askOnce({ bundleId: target.bundleId, name: target.owner });
}

export function judge(reading: Reading | null, action: ComputerAction, agreed: ReadonlySet<string>, context: GateContext): Verdict {
  const age = reading ? context.now - reading.at : Number.NaN;
  // without the usable areas, a window on screen cannot be told from an icon of the menu bar: no reading at all
  if (!reading?.usable.length || !(age >= 0 && age < MAX_AGE_MS)) return refuse('stale');
  const why = blocked(reading, action, context);
  if (why) return refuse(why);
  const front = reading.front!;
  const panel = action.kind === 'type' || action.kind === 'press' ? panelOver(reading, front) : undefined;
  if (panel) return { do: 'refuse', why: 'floating', app: { bundleId: panel.bundleId, name: panel.owner } };
  if (action.kind === 'open') {
    const { bundleId, name } = action.app;
    if (isNever(bundleId, name)) return refuse('systemWindow');
    return bundleId ? cardFor(action.app, agreed, context, false) ?? { do: 'allow' } : refuse('noApp');
  }
  const card = cardFor(front, agreed, context, context.atriumInFront || (context.atriumShown && isBrowser(front.bundleId)));
  if (card) return card;
  return action.kind === 'click' || action.kind === 'scroll' ? judgePoint(reading, action.at, front, agreed) : { do: 'allow' };
}

// A chord as the driver reads it (Peekaboo 4.11.0, KeyboardChord): modifiers then one key, joined by '+', any case.
const MODIFIERS = new Map([['cmd', 'cmd'], ['command', 'cmd'], ['shift', 'shift'], ['option', 'alt'], ['alt', 'alt'], ['ctrl', 'ctrl'], ['control', 'ctrl'], ['fn', 'fn']]);
const ALIASES = new Map([
  ['enter', 'return'], ['esc', 'escape'], ['backspace', 'delete'], ['del', 'delete'], ['spacebar', 'space'], ['page_up', 'pageup'],
  ['page_down', 'pagedown'], ['forward_delete', 'forwarddelete'], ['arrow_left', 'left'], ['arrow_right', 'right'], ['arrow_down', 'down'],
  ['arrow_up', 'up'], ['left_bracket', 'leftbracket'], ['[', 'leftbracket'], ['right_bracket', 'rightbracket'], [']', 'rightbracket'],
  ['=', 'equal'], ['-', 'minus'], ["'", 'quote'], [';', 'semicolon'], ['\\', 'backslash'], [',', 'comma'], ['/', 'slash'], ['.', 'period'],
  ['`', 'grave'], ['caps_lock', 'capslock'],
]);
const ARROWS = ['left', 'right', 'up', 'down'];
const FUNCTION_KEYS = Array.from({ length: 12 }, (_, index) => `f${index + 1}`);
const KEYS = new Set([
  'return', 'tab', 'space', 'delete', 'escape', 'capslock', 'clear', 'help', 'home', 'end', 'pageup', 'pagedown', 'forwarddelete',
  ...ARROWS, 'equal', 'minus', 'rightbracket', 'leftbracket', 'quote', 'semicolon', 'backslash', 'comma', 'slash', 'period', 'grave',
  ...FUNCTION_KEYS, ...'abcdefghijklmnopqrstuvwxyz0123456789',
]);

/** macOS's own shortcuts that bring up something else than the app: each holds these modifiers, more or not, and one of these keys. */
const LEAVING: readonly { mods: readonly string[]; keys: readonly string[] }[] = [
  // the app switcher
  { mods: ['cmd'], keys: ['tab'] },
  // Spotlight, the Finder's search, the input menu, the launchers
  { mods: ['cmd'], keys: ['space'] },
  { mods: ['alt'], keys: ['space'] },
  { mods: ['ctrl'], keys: ['space'] },
  // Mission Control and the spaces, the menu bar and the Dock by the keyboard
  { mods: ['ctrl'], keys: [...ARROWS, ...FUNCTION_KEYS] },
  // Mission Control and the desktop
  { mods: [], keys: ['f3', 'f11'] },
  // Force Quit
  { mods: ['cmd', 'alt'], keys: ['escape'] },
  // hide or quit the app, which brings another one forward; with more modifiers, lock the screen and log out
  { mods: ['cmd'], keys: ['h', 'q'] },
  // screen captures
  { mods: ['cmd', 'shift'], keys: ['3', '4', '5', '6'] },
];

function chordLeaves(chord: string): boolean {
  const parts = chord.split('+').map((part) => part.trim().toLowerCase());
  const last = parts.pop() ?? '';
  const key = ALIASES.get(last) ?? last;
  const mods = new Set(parts.map((part) => MODIFIERS.get(part)));
  // what cannot be read is refused; fn is macOS's own modifier (Quick Note, Control Center, the desktop)
  if (!KEYS.has(key) || mods.has(undefined) || mods.size !== parts.length || mods.has('fn')) return true;
  return LEAVING.some((shortcut) => shortcut.keys.includes(key) && shortcut.mods.every((mod) => mods.has(mod)));
}

/** Whether pressing these chords, one after the other, could leave the app. Anything that is not a list of chords could. */
export function leavesTheApp(keys: readonly string[]): boolean {
  return !Array.isArray(keys) || !keys.length || keys.some((chord) => typeof chord !== 'string' || chordLeaves(chord));
}

/**
 * Whether the driver's element list holds a password field: its role, or `secureName`, what this Mac calls one (and the
 * English name, for an app running in English). Without the list or the name, yes: the picture is withheld.
 */
export function hasSecureField(elements: readonly ScreenElement[] | null | undefined, secureName: string): boolean {
  if (!elements || !secureName) return true;
  const names = new Set([secureName.toLowerCase(), 'secure text field']);
  return elements.some((each) => each.axRole === 'AXSecureTextField' || names.has(each.roleDescription?.toLowerCase() ?? ''));
}

/** Whether the user moved the mouse: it is away from where the last action left it, and no action is under way. */
export function takenBack(expected: Point | null, pointer: Point, acting: boolean): boolean {
  if (acting || !expected) return false;
  const moved = Math.hypot(pointer.x - expected.x, pointer.y - expected.y);
  // an unreadable pointer counts as moved
  return Number.isNaN(moved) || moved > MOVED_PX;
}
