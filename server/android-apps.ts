// The Android side of an app launched from the page (server/simulator-apps.ts): its Gradle module found, built, installed
// and opened on an emulator, its log and its errors read. What prints is read by pure functions.
import { existsSync, readdirSync, readFileSync, statSync, type Dirent } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { type AppConfiguration, type BuildError, BUNDLE_ID, type InstalledApp } from '../shared/simulator-app.ts';
import type { Adb } from './android-settings.ts';
import { SENT_MS, shellWord } from './android-settings.ts';
import { CODE_STARTS, type BuiltApp, metroLine, type Said } from './ios-build.ts';
import { asArray, asJson, asString } from './json.ts';

const MAX_FILE = 2 * 1024 * 1024;
const MAX_ERRORS = 50;
const MAX_MESSAGE = 2000;
const MAX_FOLDERS = 60;
/** where React Native looks for its code, on the device: sent on to the port that serves it */
const DEVICE_METRO = 8081;

const entriesOf = (folder: string): Dirent[] => { try { return readdirSync(folder, { withFileTypes: true }); } catch { return []; } };
/** A plain file only: a link could lead anywhere. */
function readPlain(folder: string, name: string): string {
  if (!entriesOf(folder).some((entry) => entry.name === name && entry.isFile())) return '';
  const file = path.join(folder, name);
  try { return statSync(file).size <= MAX_FILE ? readFileSync(file, 'utf8') : ''; } catch { return ''; }
}

const scriptOf = (folder: string, name: string) => readPlain(folder, `${name}.gradle.kts`) || readPlain(folder, `${name}.gradle`);

/** The app modules of a Gradle project, "app" for ":app": its folders one level down, or the project itself (''). */
export function appModules(root: string): string[] {
  if (!entriesOf(root).some((entry) => entry.isFile() && /^settings\.gradle(?:\.kts)?$/.test(entry.name))) return [];
  const isApp = (folder: string) => {
    const script = scriptOf(folder, 'build');
    return /com\.android\.application["')]|libs\.plugins\.android\.?[aA]pplication/.test(script) && !/(?:com\.android\.application["')]+|plugins\.android\.?[aA]pplication\))[^\n]*apply\s*\(?\s*false/.test(script);
  };
  const folders = entriesOf(root).filter((entry) => entry.isDirectory() && /^[\w-]+$/.test(entry.name) && entry.name !== 'build').slice(0, MAX_FOLDERS).map((entry) => entry.name);
  return [...(isApp(root) ? [''] : []), ...folders.filter((name) => isApp(path.join(root, name)))];
}

/** The command that builds an app: its project's own Gradle, which `sh` runs where the file is no program. */
export function gradleCommand(native: string, module: string, configuration: AppConfiguration, abi: string | null, platform = process.platform): [string, string[]] | null {
  const windows = platform === 'win32';
  if (!existsSync(path.join(native, windows ? 'gradlew.bat' : 'gradlew'))) return null;
  const asked = [`${module ? `:${module}` : ''}:assemble${configuration}`, '--console=plain', ...(abi ? [`-PreactNativeArchitectures=${abi}`] : [])];
  return windows ? ['cmd.exe', ['/d', '/c', 'gradlew.bat', ...asked]] : ['/bin/sh', ['gradlew', ...asked]];
}

/** The task Gradle says it is at: "app:compileDebugKotlin". */
export const gradleTask = (line: string): string | null => /^> Task :(\S+)$/.exec(line.trim())?.[1] ?? null;

/** The errors of Kotlin, Java, the resources and JavaScript in what Gradle printed, each once. */
export function gradleErrors(output: string, folders: readonly string[], read: (file: string) => string | null): BuildError[] {
  const found: BuildError[] = [];
  const add = (raw: string, line: string, message: string) => {
    let file = raw.trim();
    try { if (file.startsWith('file:')) file = fileURLToPath(file); } catch { return; }
    const home = folders.find((folder) => file.startsWith(`${folder}${path.sep}`)), number = Number(line);
    const code = home ? (read(file)?.split('\n')[number - 1] ?? '').trim().slice(0, 300) : '';
    found.push({ file: home ? path.relative(home, file) : file, line: number, message: message.trim().slice(0, MAX_MESSAGE), code });
  };
  for (const line of output.split('\n')) {
    const kotlin = /^e: (file:\/\/\S+?|(?:[A-Za-z]:)?[^:]+?\.kts?):(\d+):\d+:? (.+)$/.exec(line);
    const java = /^((?:[A-Za-z]:)?[^:\s][^:]*\.java):(\d+): error: (.+)$/.exec(line);
    const resource = /^(?:ERROR: ?)?((?:[A-Za-z]:)?[^:\s][^:]*\.xml):(\d+)(?::\d+)?: (?:AAPT: )?error: (.+)$/i.exec(line);
    const match = kotlin ?? java ?? resource;
    if (match) add(match[1], match[2], match[3]);
  }
  const seen = new Set<string>();
  return found.filter((error) => { const key = `${error.file}:${error.line}:${error.message}`; return !seen.has(key) && seen.add(key); }).slice(0, MAX_ERRORS);
}

/** The processor a package is for, null when it is for all. */
const abiOf = (element: ReturnType<typeof asJson>) => asArray(element.filters).map(asJson).filter((each) => each.filterType === 'ABI').map((each) => asString(each.value))[0] ?? null;

/** The package Gradle just made, by the description it leaves beside it: the newest of the variant's, whatever its flavour, and of those cut by processor the device's own (`abi`), else the one for all. */
export function builtApk(module: string, configuration: AppConfiguration, abi: string | null = null): BuiltApp | null {
  const found: { app: BuiltApp; at: number }[] = [];
  const visit = (folder: string, depth: number) => {
    const text = readPlain(folder, 'output-metadata.json');
    try {
      const said = asJson(text ? JSON.parse(text) : null), elements = asArray(said.elements).map(asJson), name = asString((elements.find((each) => abiOf(each) === abi) ?? elements.find((each) => abiOf(each) === null) ?? elements[0])?.outputFile), bundleId = asString(said.applicationId);
      const file = path.join(folder, path.basename(name));
      if (name.endsWith('.apk') && BUNDLE_ID.test(bundleId) && asString(said.variantName).toLowerCase().endsWith(configuration.toLowerCase())) found.push({ app: { path: file, bundleId, executable: '' }, at: statSync(file).mtimeMs });
    } catch { /* another file under this name, or its package is gone */ }
    if (depth < 3) for (const entry of entriesOf(folder)) if (entry.isDirectory()) visit(path.join(folder, entry.name), depth + 1);
  };
  visit(path.join(module, 'build', 'outputs', 'apk'), 0);
  return found.sort((a, b) => b.at - a.at)[0]?.app ?? null;
}

/** What Android's own code says inside of every app: nothing the app wrote. */
const NOISE = /^(?:art|ashmem|chromium|cr_\w+|dalvikvm|zygote\w*|Zygote|libEGL|libGLESv\w*|EGL_emulation|HWUI|OpenGLRenderer|Choreographer|ViewRootImpl.*|InsetsController|InputMethodManager|ImeTracker|ImeFocusController|WindowOnBackDispatcher|CompatChangeReporter|ActivityThread|ResourcesManager|AssetManager2?|ApplicationLoaders|nativeloader|GraphicsEnvironment|DesktopModeFlags\w*|DesktopExperienceFlags|Gralloc\w*|BufferQueue\w*|BLASTBufferQueue|SurfaceView|Surface\w*|VRI\[.*|InteractionJankMonitor|ProfileInstaller|studio\.deploy|System|LoadedApk|FrameTracker|OnBackInvokedCallback|WM-\w+|AppCompatDelegate|ziparchive|linker|cutils-trace|DecorView|AutofillManager|Compatibility\w*|QUIC|TetheringManager|ConnectivityManager|NetworkSecurityConfig|SoLoader|ReactNative|unknown:\w+|hw-ProcessState|Process|HWComposer|PerformanceTracer|InputTransport|InputEventReceiver)$/;

/** A line of `logcat -v tag` ("W/Randos( ...): text", "W/Randos: text"): the app's own, or how it fell; of a JavaScript app, its console alone. */
/** Whether a line of logcat says that an app's JavaScript starts: at its launch, and at each reload. */
export const startsCodeOnAndroid = (line: string): boolean => new RegExp(`^\\w/ReactNativeJS\\s*: ?${CODE_STARTS}`).test(line);

export function logcatLine(line: string, script: boolean): Said | null {
  const [, mark, tag, words] = /^([VDIWEF])\/(unknown:\S+?|.+?)\s*: ?(.*)$/.exec(line.replace(/\r$/, '')) ?? [];
  if (!mark || !words.trim()) return null;
  const level = mark === 'E' || mark === 'F' ? 'error' : mark === 'W' ? 'warn' : 'info', text = words.slice(0, MAX_MESSAGE);
  if (tag === 'AndroidRuntime') return level === 'error' ? { level, text } : null;
  if (tag === 'ReactNativeJS') return text.startsWith(CODE_STARTS) ? null : { level: metroLine(text)?.level ?? level, text };
  return script ? (level === 'error' && !NOISE.test(tag) ? { level, text: `${tag}: ${text}` } : null) : NOISE.test(tag) ? null : { level, text: `${tag}: ${text}` };
}

/** What opens an app: its first screen, as its icon would. */
async function firstScreen(adb: Adb, bundleId: string): Promise<string> {
  const said = (await adb(['shell', 'cmd', 'package', 'resolve-activity', '--brief', '-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LAUNCHER', bundleId])).stdout.toString();
  const screen = said.trim().split(/\r?\n/).at(-1) ?? '';
  if (!/^[\w.]+\/[\w.$]+$/.test(screen)) throw new Error('this app has no screen to open');
  return screen;
}

export async function openAndroid(adb: Adb, bundleId: string): Promise<void> {
  const done = await adb(['shell', 'am', 'start', '-W', '-S', '-n', shellWord(await firstScreen(adb, bundleId))]), said = done.stdout.toString();
  if (done.code || /^Error/m.test(said)) throw new Error(done.stderr || said.trim().slice(-500));
}

export const closeAndroid = (adb: Adb, bundleId: string) => adb(['shell', 'am', 'force-stop', bundleId]);

export async function processOf(adb: Adb, bundleId: string): Promise<string | null> {
  return /^\d+/.exec((await adb(['shell', 'pidof', '-s', bundleId])).stdout.toString().trim())?.[0] ?? null;
}

export async function installAndroid(adb: Adb, file: string): Promise<void> {
  const done = await adb(['install', '-r', '-t', '-d', file], SENT_MS), said = `${done.stdout}${done.stderr}`;
  if (done.code || !/^Success/m.test(said)) throw new Error(/Failure \[.*|adb: .*/.exec(said)?.[0] ?? (said.trim().slice(-500) || 'adb install'));
}

export async function uninstallAndroid(adb: Adb, bundleId: string): Promise<void> {
  const said = (await adb(['shell', 'pm', 'uninstall', bundleId])).stdout.toString();
  if (!/^Success/m.test(said)) throw new Error(said.trim().slice(-300) || 'pm uninstall');
}

/** The app's code, asked on the device at React Native's usual port, comes from the one that serves it here. */
export const reachMetro = (adb: Adb, port: number) => adb(['reverse', `tcp:${DEVICE_METRO}`, `tcp:${port}`]);

/** An app with Expo's development client opens on a list of servers: the link that sends it to ours, by its manifest. */
export function devClientLink(native: string): string | null {
  const scheme = /android:scheme="(exp\+[\w.-]+)"/.exec(readPlain(path.join(native, 'app', 'src', 'main'), 'AndroidManifest.xml'))?.[1];
  return scheme ? `${scheme}://expo-development-client/?url=${encodeURIComponent(`http://localhost:${DEVICE_METRO}`)}` : null;
}

export const openLink = (adb: Adb, url: string) => adb(['shell', 'am', 'start', '-a', 'android.intent.action.VIEW', '-d', shellWord(url)]);

/** Android's own apps worth opening from the page. */
const SYSTEM_APPS: Record<string, string> = { 'com.android.settings': 'Settings', 'com.android.chrome': 'Chrome', 'com.google.android.apps.photos': 'Photos', 'com.google.android.apps.maps': 'Maps' };

/** The apps of `pm list packages`, the user's own first; Android gives no name there: the end of the identifier stands for it. */
export function androidApps(own: string, all: string, running: string): InstalledApp[] {
  const listed = (text: string) => [...text.matchAll(/^package:(\S+?)(?: versionCode:(\d+))?\s*$/gm)].map(([, bundleId, version]) => ({ bundleId, version: version ? `(${version})` : '' })).filter(({ bundleId }) => BUNDLE_ID.test(bundleId));
  const runs = new Set(running.split(/\r?\n/).map((name) => name.trim()));
  const mine = listed(own), system = listed(all).filter(({ bundleId }) => bundleId in SYSTEM_APPS);
  const shown = (own_: boolean) => ({ bundleId, version }: { bundleId: string; version: string }): InstalledApp => ({ bundleId, version, name: SYSTEM_APPS[bundleId] ?? bundleId.split('.').at(-1) ?? bundleId, own: own_, running: runs.has(bundleId) });
  return [...mine.map(shown(true)), ...system.map(shown(false))];
}

export async function installedAndroid(adb: Adb): Promise<InstalledApp[]> {
  const [own, all, running] = await Promise.all([adb(['shell', 'pm', 'list', 'packages', '-3', '--show-versioncode']), adb(['shell', 'pm', 'list', 'packages', '--show-versioncode']), adb(['shell', 'ps', '-A', '-o', 'NAME'])]);
  if (all.code) throw new Error(all.stderr || 'adb does not answer');
  return androidApps(own.stdout.toString(), all.stdout.toString(), running.stdout.toString());
}
