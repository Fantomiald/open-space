import type { ComputerApp, ComputerReason } from '../shared/computer.ts';

/** In the screen's points, from the top left of the main screen, as CGWindowList gives them. */
export interface Bounds { x: number; y: number; width: number; height: number }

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
  front: (ComputerApp & { pid: number }) | null;
  /** the windows on screen, front to back */
  windows: readonly ScreenWindow[];
  /** a password field has the focus (IsSecureEventInputEnabled) */
  secure: boolean;
  /** how long since the user last touched the mouse or the keyboard, in ms */
  idleMs: number;
}

/** An element of the driver's list, as far as the gate reads it. */
export interface ScreenElement { role: string; subrole: string }

export type ComputerAction =
  | { kind: 'open'; app: ComputerApp }
  | { kind: 'look' }
  | { kind: 'type' | 'set' | 'click' | 'scroll' }
  /** one chord only, as the driver reads it ('cmd+shift+t', 'Return'): what it changes is judged before the next one */
  | { kind: 'press'; keys: readonly string[] };

export interface GateContext {
  now: number;
  planMode: boolean;
  /** a page of Atrium is in the window the agent uses, or may be: one is open in a web browser of this computer and this is a browser */
  showsAtrium: boolean;
  /** a card waits, for this session or another */
  cardWaiting: boolean;
  /** the app the user just allowed for this one action, on a card with `once` */
  allowedOnce?: ComputerApp;
}

export type Refusal = 'stale' | 'cardWaiting' | 'noApp' | 'systemWindow' | 'planMode' | 'password' | 'shortcut' | 'sequence';

export type Verdict =
  | { do: 'allow' }
  | { do: 'ask'; app: ComputerApp; once: boolean; reason: ComputerReason }
  | { do: 'refuse'; why: Refusal };

const MAX_AGE_MS = 500;
/** the user is at it while they touched the mouse or the keyboard less than this ago */
const USER_MS = 2000;

// The lists below hold bundle ids in lower case (macOS does not mind the case), each matched from its start.

/** Never, even asked: what asks the user for a password or a permission, and Spotlight, which opens anything. */
const NEVER = [
  'com.apple.securityagent', 'com.apple.usernotificationcenter', 'com.apple.localauthentication.uiagent', 'com.apple.loginwindow',
  'com.apple.spotlight', 'com.apple.accessibility.universalaccessauthwarn', 'com.apple.coreservices.uiagent',
];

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
const BROWSERS = [
  'com.google.chrome', 'org.chromium.', 'com.apple.safari', 'org.mozilla.', 'com.microsoft.edgemac', 'com.brave.', 'company.thebrowser.',
  'com.operasoftware.', 'com.vivaldi.', 'app.zen-browser.', 'com.kagi.', 'com.duckduckgo.',
];

const listed = (bundleId: string, ids: readonly string[]) => ids.some((id) => bundleId.toLowerCase().startsWith(id));
const isNever = (bundleId: string) => listed(bundleId, NEVER);
const groupOf = (bundleId: string): ComputerReason | null => ASKED_EACH_TIME.find((group) => listed(bundleId, group.ids))?.reason ?? null;

/** A web browser: the user's accounts are open in it, so it is never agreed to for good. */
export const isBrowser = (bundleId: string) => listed(bundleId, BROWSERS);

/** The card of an app agreed to for the session. */
const askOnce = ({ bundleId, name }: ComputerApp): Verdict =>
  ({ do: 'ask', app: { bundleId, name }, once: false, reason: bundleId.toLowerCase() === FINDER ? 'files' : 'new' });

export const overlap = (a: Bounds, b: Bounds) => a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;

const refuse = (why: Refusal): Verdict => ({ do: 'refuse', why });

/** Whether the user is using this app right now: the agent waits until they pause or leave it. */
export const userIsIn = (reading: Reading | null, app: ComputerApp | null): boolean =>
  !!app && !!reading && reading.front?.bundleId === app.bundleId && reading.idleMs < USER_MS;

/** The card to show before acting on this app, or null when it may be acted on. */
function cardFor(app: ComputerApp, agreed: ReadonlySet<string>, { allowedOnce, showsAtrium }: GateContext, opening: boolean): Verdict | null {
  const { bundleId, name } = app;
  if (allowedOnce?.bundleId === bundleId) return null;
  const protectedAs = showsAtrium && !opening ? 'atrium' : groupOf(bundleId);
  if (protectedAs) return { do: 'ask', app: { bundleId, name }, once: true, reason: protectedAs };
  return agreed.has(bundleId) ? null : askOnce(app);
}

/** What stops an action in this app, agreed or not. */
function blocked(reading: Reading, app: ComputerApp, action: ComputerAction, context: GateContext): Refusal | null {
  if (context.cardWaiting) return 'cardWaiting';
  if (!app.bundleId) return 'noApp';
  if (isNever(app.bundleId)) return 'systemWindow';
  if (context.planMode && action.kind !== 'look') return 'planMode';
  // Anything but a plain false counts as a password field, in the app in front: this one, or one that cannot be told
  const inFront = !reading.front?.bundleId || reading.front.bundleId === app.bundleId;
  if (inFront && reading.secure !== false && action.kind !== 'open') return 'password';
  if (action.kind !== 'press') return null;
  if (leavesTheApp(action.keys)) return 'shortcut';
  return action.keys.length > 1 ? 'sequence' : null;
}

/** `app` is the one the session opened: the driver acts in it alone, wherever its window is. */
export function judge(reading: Reading | null, app: ComputerApp | null, action: ComputerAction, agreed: ReadonlySet<string>, context: GateContext): Verdict {
  const age = reading ? context.now - reading.at : Number.NaN;
  if (!reading || !(age >= 0 && age < MAX_AGE_MS)) return refuse('stale');
  const target = action.kind === 'open' ? action.app : app;
  if (!target) return refuse('noApp');
  const why = blocked(reading, target, action, context);
  if (why) return refuse(why);
  return cardFor(target, agreed, context, action.kind === 'open') ?? { do: 'allow' };
}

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

function partsOf(chord: string) {
  const parts = chord.split('+').map((part) => part.trim().toLowerCase());
  const last = parts.pop() ?? '';
  return { key: ALIASES.get(last) ?? last, mods: parts.map((part) => MODIFIERS.get(part)) };
}

const SIGNS = new Map([...ALIASES].flatMap(([sign, name]) => (sign.length === 1 ? [[name, sign]] : [])));
/** A chord judged already, as the keys the driver names: the modifiers, then the key. */
export function driverKeys(chord: string): string[] {
  const { key, mods } = partsOf(chord);
  return [...mods.map(String), SIGNS.get(key) ?? key];
}

function chordLeaves(chord: string): boolean {
  const { key, mods: held } = partsOf(chord);
  const mods = new Set(held);
  // what cannot be read is refused; fn is macOS's own modifier (Quick Note, Control Center, the desktop)
  if (!KEYS.has(key) || mods.has(undefined) || mods.size !== held.length || mods.has('fn')) return true;
  return LEAVING.some((shortcut) => shortcut.keys.includes(key) && shortcut.mods.every((mod) => mods.has(mod)));
}

/** Whether pressing these chords, one after the other, could leave the app. Anything that is not a list of chords could. */
export function leavesTheApp(keys: readonly string[]): boolean {
  return !Array.isArray(keys) || !keys.length || keys.some((chord) => typeof chord !== 'string' || chordLeaves(chord));
}

/** Whether a window holds a password field. Without the list, yes: its picture is withheld. */
export const hasSecureField = (elements: readonly ScreenElement[] | null): boolean =>
  !elements || elements.some((each) => each.role === 'AXSecureTextField' || each.subrole === 'AXSecureTextField');
