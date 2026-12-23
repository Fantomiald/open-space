// What Xcode's tools print, read: the file being compiled, the errors of a build, the settings of a target, the log of an
// app, the apps of a device. Pure functions, on real outputs of Xcode 27.3.
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import type { BuildError, InstalledApp, LogLevel } from '../shared/simulator-app.ts';
import { asArray, asJson, asString } from './json.ts';

const MAX_ERRORS = 50;
const MAX_MESSAGE = 2000;
/** The apps of iOS worth opening from the page; the others are its own workings. */
const SYSTEM_APPS = ['com.apple.Preferences', 'com.apple.mobilesafari', 'com.apple.mobileslideshow', 'com.apple.DocumentsApp', 'com.apple.Maps', 'com.apple.Health'];

/** The file a line of xcodebuild says it compiles, or null for any other line. */
export function compiledFile(line: string): string | null {
  const swift = /^SwiftCompile \S+ \S+ Compiling\\ (.+?\.swift)(?: |$)/.exec(line);
  if (swift) return swift[1].split(/,\\ /)[0].replace(/\\ /g, ' ');
  const c = /^CompileC \S+ (.+?\.(?:mm|m|cpp|cc|c)) normal /.exec(line);
  return c ? path.basename(c[1].replace(/\\ /g, ' ')) : null;
}

/** The errors of `xcresulttool get build-results`, each once; its lines count from 0. */
export function buildErrors(json: string, folders: readonly string[], read: (file: string) => string | null): BuildError[] {
  const errors = asArray(asJson(JSON.parse(json)).errors).map(asJson).map((error): BuildError => {
    const message = asString(error.message).slice(0, MAX_MESSAGE);
    let file = '', line = 0;
    try {
      const source = new URL(asString(error.sourceURL));
      if (source.protocol === 'file:') {
        const started = new URLSearchParams(source.hash.slice(1)).get('StartingLineNumber');
        source.hash = '';
        file = fileURLToPath(source);
        line = started === null ? 0 : Number(started) + 1;
      }
    } catch { /* it names no file */ }
    const code = file && line ? (read(file)?.split('\n')[line - 1] ?? '').trim().slice(0, 300) : '';
    return { file: shortPath(file, folders), line, message, code };
  });
  const seen = new Set<string>();
  return errors.filter((error) => {
    const key = `${error.file}:${error.line}:${error.message}`;
    return !seen.has(key) && seen.add(key);
  }).slice(0, MAX_ERRORS);
}

/** A path as read from one of the folders (the session's as given, and its real path), whole outside of them. */
function shortPath(file: string, folders: readonly string[]): string {
  const home = folders.find((folder) => file.startsWith(`${folder}${path.sep}`));
  return home ? path.relative(home, file) : file;
}

export interface BuiltApp { path: string; bundleId: string; executable: string }

/** The app a scheme builds, by `xcodebuild -showBuildSettings -json`. */
export function builtApp(json: string, scheme: string): BuiltApp | null {
  const apps = asArray(JSON.parse(json)).map(asJson).filter((each) => asString(asJson(each.buildSettings).PRODUCT_TYPE) === 'com.apple.product-type.application');
  const settings = asJson((apps.find((each) => each.target === scheme) ?? apps[0])?.buildSettings);
  const folder = asString(settings.TARGET_BUILD_DIR), name = asString(settings.FULL_PRODUCT_NAME), bundleId = asString(settings.PRODUCT_BUNDLE_IDENTIFIER);
  return folder && name && bundleId ? { path: path.join(folder, name), bundleId, executable: asString(settings.EXECUTABLE_NAME) || path.basename(name, '.app') } : null;
}

/** The schemes of `xcodebuild -list -json`, of a project or a workspace. */
export function schemesOf(json: string): string[] {
  const listed = asJson(JSON.parse(json));
  return asArray(asJson(listed.workspace ?? listed.project).schemes).map((each) => asString(each)).filter(Boolean);
}

/** The scheme that builds a target: its own, else one named after it ("App (Dev)"), else the project's only one. */
export const schemeFor = (target: string, schemes: readonly string[]): string | null =>
  schemes.find((each) => each === target) ?? schemes.find((each) => each.startsWith(target)) ?? (schemes.length === 1 ? schemes[0] : null);

export interface Said { level: LogLevel; text: string }

/** What an app prints: a line as it is, or an NSLog without its date and process, which the page shows its own way. */
export function printedLine(line: string): Said | null {
  const text = line.replace(/\r$/, '').replace(/^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+ [^[]+\[\d+:\d+\] /, '');
  if (!text.trim() || /^[\w.-]+: \d+$/.test(text)) return null;
  return { level: /\bFatal error\b|Terminating app due to uncaught exception/.test(text) ? 'error' : 'info', text: text.slice(0, MAX_MESSAGE) };
}

/** where React Native's console goes in the system's log */
const JS_CONSOLE = 'com.facebook.react.log';
/** what React Native says as it runs the app's code */
export const CODE_STARTS = 'Running "';
const JS_LEVELS: Record<string, LogLevel> = { LOG: 'info', INFO: 'info', DEBUG: 'info', WARN: 'warn', ERROR: 'error' };
const COLOURS = new RegExp(`${String.fromCharCode(27)}\\[[0-9;?]*[A-Za-z]`, 'g');

/**
 * What the code's server prints: the app's console (" WARN  text"), or code it cannot read (`broken`), which the app never
 * says; null for its progress and its banner.
 */
export function metroLine(line: string): (Said & { broken?: boolean }) | null {
  const text = line.replace(COLOURS, '').replace(/\s+$/, '');
  const said = /^ (LOG|INFO|DEBUG|WARN|ERROR) {2}(.*)$/s.exec(text);
  const words = (said ? said[2] : text).trim().slice(0, MAX_MESSAGE);
  if (/^(?:iOS |Android )?Bundling failed|^SyntaxError:|^Unable to resolve /.test(words)) return { level: 'error', text: words, broken: true };
  return said && words ? { level: JS_LEVELS[said[1]], text: words } : null;
}

/** Whether an entry of the system's log says that an app's JavaScript starts: at its launch, and at each reload. */
export function startsCode(line: string): boolean {
  let entry: ReturnType<typeof asJson>;
  try { entry = asJson(JSON.parse(line)); } catch { return false; }
  return asString(entry.subsystem) === JS_CONSOLE && asString(entry.eventMessage).startsWith(CODE_STARTS);
}

/** An entry of `log stream --style ndjson`, already narrowed to the app's own code; null for its first lines, which are no JSON. */
export function systemLine(line: string): Said | null {
  let entry: ReturnType<typeof asJson>;
  try { entry = asJson(JSON.parse(line)); } catch { return null; }
  const text = asString(entry.eventMessage);
  if (!text.trim()) return null;
  const type = asString(entry.messageType);
  if (asString(entry.subsystem) === JS_CONSOLE && text.startsWith(CODE_STARTS)) return null;
  return { level: type === 'Error' || type === 'Fault' ? 'error' : 'info', text: text.trim().slice(0, MAX_MESSAGE) };
}

/** What narrows `log stream` to an app: what its own binaries say, not Apple's; of a JavaScript app, its console and its errors, not its libraries' chatter. */
export function logPredicate(executable: string, script: boolean): string {
  const own = `process == "${executable.replace(/["\\]/g, '')}" AND senderImagePath CONTAINS ".app/"`;
  return script ? `${own} AND ((subsystem == "${JS_CONSOLE}" AND category == "javascript") OR (subsystem != "${JS_CONSOLE}" AND (messageType == error OR messageType == fault)))` : own;
}

/** The apps of `simctl listapps` (as JSON): the user's own first, then the few of iOS worth opening. */
export function installedApps(json: string, running: readonly string[]): InstalledApp[] {
  const apps = Object.values(asJson(JSON.parse(json))).map(asJson).map((app): InstalledApp => ({
    bundleId: asString(app.CFBundleIdentifier),
    name: asString(app.CFBundleDisplayName) || asString(app.CFBundleName) || asString(app.CFBundleIdentifier),
    version: [asString(app.CFBundleShortVersionString), asString(app.CFBundleVersion) && `(${asString(app.CFBundleVersion)})`].filter(Boolean).join(' '),
    own: asString(app.ApplicationType) === 'User',
    running: running.includes(asString(app.CFBundleIdentifier)),
  }));
  const own = apps.filter((app) => app.own).sort((a, b) => a.name.localeCompare(b.name));
  return [...own, ...SYSTEM_APPS.flatMap((id) => apps.filter((app) => !app.own && app.bundleId === id))];
}

/** The apps on screen or behind, by `launchctl list` in the device. */
export const runningApps = (listed: string): string[] => [...listed.matchAll(/UIKitApplication:([\w.-]+)\[/g)].map((match) => match[1]);
