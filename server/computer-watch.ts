// Atrium's own eyes on the Mac, apart from the driver: a program that writes one JSON line per tick, what is in front,
// where the pointer is and whether a password field has the focus. The rules (server/computer-gate.ts) judge each action
// on the last one. It only looks, and needs no permission of macOS.
import { type ChildProcess, execFile, spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { promisify } from 'node:util';
import type { ComputerApp } from '../shared/computer.ts';
import type { Reading } from './computer-gate.ts';
import { isJson, type Json } from './json.ts';

/**
 * The watcher itself, in JavaScript for Automation. It never takes the windows' titles. The wait between two ticks runs
 * the run loop: after a plain sleep, the app in front would never change.
 * ponytail: what CoreGraphics hands over is not released by hand; the process only lives while a session has the mouse.
 */
export const WATCH_SCRIPT = `
ObjC.import('CoreGraphics');
ObjC.import('AppKit');
ObjC.bindFunction('IsSecureEventInputEnabled', ['bool', []]);
const out = $.NSFileHandle.fileHandleWithStandardOutput;
const bundleOf = (app) => (app.isNil() ? '' : ObjC.unwrap(app.bundleIdentifier) || '');
let bundles = new Map();
let secureName = ObjC.unwrap($.NSAccessibilityRoleDescription($('AXTextField'), $('AXSecureTextField')));
for (;;) {
  const kept = new Map();
  const windows = (ObjC.deepUnwrap(ObjC.castRefToObject($.CGWindowListCopyWindowInfo(1 | 16, 0))) || []).map((each) => {
    const pid = each.kCGWindowOwnerPID;
    const bundleId = bundles.get(pid) || bundleOf($.NSRunningApplication.runningApplicationWithProcessIdentifier(pid));
    // kept while the app has a window: its number may go to another one later
    if (bundleId) kept.set(pid, bundleId);
    const at = each.kCGWindowBounds;
    return { id: each.kCGWindowNumber, pid, bundleId, owner: each.kCGWindowOwnerName || '', layer: each.kCGWindowLayer, bounds: { x: at.X, y: at.Y, width: at.Width, height: at.Height } };
  });
  bundles = kept;
  const app = $.NSWorkspace.sharedWorkspace.frontmostApplication;
  const front = app.isNil() ? null : { pid: app.processIdentifier, bundleId: bundleOf(app), name: ObjC.unwrap(app.localizedName) || '' };
  const screens = $.NSScreen.screens;
  const usable = [];
  for (let index = 0; index < screens.count; index += 1) {
    const { origin, size } = screens.objectAtIndex(index).visibleFrame;
    const height = screens.objectAtIndex(0).frame.size.height;
    usable.push({ x: origin.x, y: height - origin.y - size.height, width: size.width, height: size.height });
  }
  const point = $.CGEventGetLocation($.CGEventCreate($()));
  const line = JSON.stringify({ at: Date.now(), pointer: { x: point.x, y: point.y }, front, windows, usable, secure: $.IsSecureEventInputEnabled(), secureName });
  out.writeData($(line + '\\n').dataUsingEncoding($.NSUTF8StringEncoding));
  secureName = undefined;
  $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(0.2));
}
`;

/** Every app macOS knows under a bundle id, the one it opens first: the name it shows, then the file's. */
const NAMES_SCRIPT = `
ObjC.import('AppKit');
function run([bundleId]) {
  const apps = $.NSWorkspace.sharedWorkspace;
  const first = apps.URLForApplicationWithBundleIdentifier(bundleId);
  if (first.isNil()) return '[]';
  const paths = [first, ...ObjC.unwrap(apps.URLsForApplicationsWithBundleIdentifier(bundleId))].map((url) => ObjC.unwrap(url.path));
  const short = (name) => name.replace(/\\.app$/i, '');
  return JSON.stringify([...new Set(paths)].map((path) => [short(ObjC.unwrap($.NSFileManager.defaultManager.displayNameAtPath(path))), short(path.split('/').pop())]));
}
`;
/** The icon of the app macOS opens under a bundle id, as the Finder draws it: a PNG in base64. */
const ICON_SCRIPT = `
ObjC.import('AppKit');
function run([bundleId]) {
  const apps = $.NSWorkspace.sharedWorkspace;
  const app = apps.URLForApplicationWithBundleIdentifier(bundleId);
  if (app.isNil()) return '';
  const side = 128;
  const picture = $.NSBitmapImageRep.alloc.initWithBitmapDataPlanesPixelsWidePixelsHighBitsPerSampleSamplesPerPixelHasAlphaIsPlanarColorSpaceNameBytesPerRowBitsPerPixel(null, side, side, 8, 4, true, false, $.NSCalibratedRGBColorSpace, 0, 0);
  $.NSGraphicsContext.setCurrentContext($.NSGraphicsContext.graphicsContextWithBitmapImageRep(picture));
  apps.iconForFile(app.path).drawInRect($.NSMakeRect(0, 0, side, side));
  return ObjC.unwrap(picture.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $()).base64EncodedStringWithOptions(0));
}
`;
const ASK_MS = 3000;
const MAX_NAMES = 4;

/**
 * What a card calls an app: the name of the one macOS opens under its bundle id, then of any other that bears the same id
 * (`names`, from NAMES_SCRIPT). An app can take the id of another one: a yes counts for the id, so the card says them all.
 */
export function shownName({ bundleId, name }: ComputerApp, names: readonly (readonly [string, string])[]): string {
  if (!names.length) return `${name} (${bundleId})`;
  const known = names.some((each) => each.includes(name));
  const all = [...new Set([names[0][0], ...(known ? [] : [name]), ...names.map(([shown]) => shown)])];
  return all.length > MAX_NAMES ? `${all.slice(0, MAX_NAMES).join(' / ')}…` : all.join(' / ');
}

/** What one of these scripts says of a bundle id; nothing in the tests, which ask nothing of the Mac. */
async function askMac(script: string, bundleId: string, env: NodeJS.ProcessEnv): Promise<string> {
  if (env.OFFICE_COMPUTER_WATCH || !/^[\w.-]+$/.test(bundleId)) return '';
  const { stdout } = await promisify(execFile)('/usr/bin/osascript', ['-l', 'JavaScript', '-e', script, '--', bundleId], { timeout: ASK_MS });
  return stdout.trim();
}

/** The names NAMES_SCRIPT gives; none when macOS does not say, nor in the tests. */
export async function appNames(bundleId: string, env: NodeJS.ProcessEnv = process.env): Promise<[string, string][]> {
  return JSON.parse(await askMac(NAMES_SCRIPT, bundleId, env) || '[]') as [string, string][];
}

/** The app's icon, null when macOS has none. */
export async function appIcon(bundleId: string, env: NodeJS.ProcessEnv = process.env): Promise<Buffer | null> {
  const icon = await askMac(ICON_SCRIPT, bundleId, env);
  return icon ? Buffer.from(icon, 'base64') : null;
}

/** OFFICE_COMPUTER_WATCH names another program, for the tests. */
export function watchCommand(env: NodeJS.ProcessEnv): [string, string[]] {
  const other = env.OFFICE_COMPUTER_WATCH;
  if (!other) return ['/usr/bin/osascript', ['-l', 'JavaScript', '-e', WATCH_SCRIPT]];
  return /\.[cm]?js$/.test(other) ? [process.execPath, [other]] : [other, []];
}

const hasNumbers = (value: unknown, ...keys: string[]): value is Json => isJson(value) && keys.every((key) => Number.isFinite(value[key]));
const hasStrings = (value: Json, ...keys: string[]) => keys.every((key) => typeof value[key] === 'string');
const isBounds = (value: unknown) => hasNumbers(value, 'x', 'y', 'width', 'height');
const isFront = (value: unknown) => value === null || (hasNumbers(value, 'pid') && hasStrings(value, 'bundleId', 'name'));
const isWindow = (value: unknown) => hasNumbers(value, 'id', 'pid', 'layer') && hasStrings(value, 'bundleId', 'owner') && isBounds(value.bounds);
const isListOf = (value: unknown, each: (item: unknown) => boolean) => Array.isArray(value) && value.every(each);

/** The line as a reading, or null when anything of it is missing: the rules then refuse. */
function parse(line: string): { reading: Reading; secureName: unknown } | null {
  let raw: unknown;
  try { raw = JSON.parse(line); } catch { return null; }
  if (!hasNumbers(raw, 'at') || !hasNumbers(raw.pointer, 'x', 'y') || typeof raw.secure !== 'boolean') return null;
  if (!isFront(raw.front) || !isListOf(raw.windows, isWindow) || !isListOf(raw.usable, isBounds)) return null;
  const { secureName, ...reading } = raw;
  return { reading: reading as unknown as Reading, secureName };
}

export class ComputerWatch {
  private child: ChildProcess | null = null;
  private reading: Reading | null = null;
  private passwordField = '';
  private readonly onReading: (reading: Reading | null) => void;
  private readonly env: NodeJS.ProcessEnv;

  /** `onReading` gets each line as it comes, and null when one cannot be read or the program ends by itself. */
  constructor(onReading: (reading: Reading | null) => void, env: NodeJS.ProcessEnv = process.env) {
    this.onReading = onReading;
    this.env = env;
  }

  start(): void {
    if (this.child) return;
    const child = spawn(...watchCommand(this.env), { env: this.env, stdio: ['ignore', 'pipe', 'ignore'] });
    this.child = child;
    createInterface({ input: child.stdout! }).on('line', (line) => {
      // what a stopped one had still to say is dropped
      if (this.child !== child) return;
      const parsed = parse(line);
      // macOS's name of a password field, given by the first line
      if (typeof parsed?.secureName === 'string') this.passwordField = parsed.secureName;
      this.tell(parsed?.reading ?? null);
    });
    const ended = () => {
      if (this.child !== child) return;
      this.forget();
      this.tell(null);
    };
    child.on('error', ended);
    child.on('close', ended);
  }

  stop(): void {
    const child = this.child;
    this.forget();
    child?.kill('SIGKILL');
  }

  /** The last line's reading; null when it could not be read or nothing runs. Its age is the rules' to check. */
  last(): Reading | null {
    return this.reading;
  }

  /** What this Mac calls a password field, '' until the program said it (hasSecureField then withholds the picture). */
  secureName(): string {
    return this.passwordField;
  }

  private forget(): void {
    this.child = null;
    this.reading = null;
    this.passwordField = '';
  }

  private tell(reading: Reading | null): void {
    this.reading = reading;
    this.onReading(reading);
  }
}
