// The Android SDK of this computer: where it is, the emulators made with it, and those that run. Read from its files where
// they say it, asked to `adb` otherwise.
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import type { AndroidSupport } from '../shared/simulator.ts';
import { st } from './i18n/index.ts';

const MAX_FILE = 200_000;

export interface AndroidSdk {
  root: string;
  adb: string;
  emulator: string;
  /** where the emulators are described */
  avds: string;
  /** where each one that runs writes how to reach it */
  running: string[];
}

export interface Avd {
  /** what `emulator -avd` takes */
  id: string;
  name: string;
  /** "Android 16" */
  version: string;
  api: number;
  tablet: boolean;
  /** its system image is there: without it, it cannot start */
  whole: boolean;
  /** its system image, as sdkmanager names the package to install; said unknown when it is none of the SDK's */
  image: string;
}

/** An emulator's name, as avdmanager takes them: never read as an option of a command. */
export const AVD_ID = /^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$/;

/** The versions whose number is not their API level less twenty. */
const VERSIONS: Record<number, string> = { 24: '7', 25: '7.1', 26: '8', 27: '8.1', 28: '9', 29: '10', 30: '11', 31: '12', 32: '12L', 33: '13' };
export const versionOf = (api: number) => (api ? `Android ${VERSIONS[api] ?? api - 20}` : 'Android');

/** Where the SDK is: what the environment says, else where Android Studio puts it. */
export function findSdk(env: NodeJS.ProcessEnv, platform: NodeJS.Platform, home = os.homedir()): AndroidSdk | null {
  const program = (folder: string, name: string) => path.join(folder, platform === 'win32' ? `${name}.exe` : name);
  const usual = platform === 'darwin' ? path.join(home, 'Library', 'Android', 'sdk') : platform === 'win32' ? path.join(env.LOCALAPPDATA ?? path.join(home, 'AppData', 'Local'), 'Android', 'Sdk') : path.join(home, 'Android', 'Sdk');
  const root = [env.ANDROID_HOME, env.ANDROID_SDK_ROOT, usual].find((folder) => folder && existsSync(program(path.join(folder, 'platform-tools'), 'adb')));
  if (!root) return null;
  const user = env.ANDROID_USER_HOME ?? path.join(home, '.android');
  const caches = platform === 'darwin' ? [path.join(home, 'Library', 'Caches', 'TemporaryItems')]
    : platform === 'win32' ? [path.join(env.LOCALAPPDATA ?? '', 'Temp')]
    : [env.XDG_RUNTIME_DIR ?? '', `/run/user/${process.getuid?.() ?? 0}`, path.join(user)];
  return {
    root, adb: program(path.join(root, 'platform-tools'), 'adb'), emulator: program(path.join(root, 'emulator'), 'emulator'),
    avds: env.ANDROID_AVD_HOME ?? path.join(user, 'avd'), running: caches.filter(Boolean).map((folder) => path.join(folder, 'avd', 'running')),
  };
}

export const androidSupport = (sdk: AndroidSdk | null): AndroidSupport => (!sdk ? 'noSdk' : existsSync(sdk.emulator) ? 'ready' : 'noEmulator');

/** A file of "key=value" lines. */
export function readIni(file: string): Record<string, string> {
  try {
    if (!statSync(file).isFile() || statSync(file).size > MAX_FILE) return {};
    return Object.fromEntries(readFileSync(file, 'utf8').split(/\r?\n/).flatMap((line) => { const at = line.indexOf('='); return at > 0 ? [[line.slice(0, at).trim(), line.slice(at + 1).trim()]] : []; }));
  } catch { return {}; }
}

/** A package of system images, as sdkmanager names them. */
const IMAGE_PACKAGE = /^system-images(?:;[A-Za-z0-9_.-]{1,100}){3}$/;

/** "system-images/android-36/default/arm64-v8a/" as the package it comes in: "system-images;android-36;default;arm64-v8a". Nothing else a file says is repeated to the agent or the page. */
function imagePackage(folder: string): string {
  const name = folder.split(/[\\/]/).filter(Boolean).join(';');
  return IMAGE_PACKAGE.test(name) ? name : st.simulator.unknownImage;
}

/** The emulators made on this computer, the newest Android first: phones and tablets, no watch, television nor car. */
export function listAvds(sdk: AndroidSdk): Avd[] {
  let files: string[];
  try { files = readdirSync(sdk.avds); } catch { return []; }
  return files.filter((file) => file.endsWith('.ini')).flatMap((file): Avd[] => {
    const id = file.slice(0, -'.ini'.length), where = readIni(path.join(sdk.avds, file));
    const config = readIni(path.join(where.path || path.join(sdk.avds, `${id}.avd`), 'config.ini'));
    const image = config['image.sysdir.1'];
    if (!AVD_ID.test(id) || !image || /wear|-tv|google-tv|automotive|glasses|xr/.test(`${config['tag.id']} ${config['tag.ids']}`)) return [];
    const api = Number(/android-(\d+)/.exec(image)?.[1] ?? /android-(\d+)/.exec(where.target ?? '')?.[1] ?? 0);
    const width = Number(config['hw.lcd.width']), height = Number(config['hw.lcd.height']), density = Number(config['hw.lcd.density']);
    const folder = path.isAbsolute(image) ? image : path.join(sdk.root, image);
    return [{
      id, name: config['avd.ini.displayname'] || id.replaceAll('_', ' '), version: versionOf(api), api,
      tablet: Math.min(width, height) / (density / 160) >= 600, whole: existsSync(path.join(folder, 'system.img')), image: imagePackage(image),
    }];
  }).sort((a, b) => b.api - a.api || a.name.localeCompare(b.name));
}

/** The serials of the emulators in what `adb devices` prints; those still starting are "offline". */
export const runningSerials = (printed: string): { serial: string; ready: boolean }[] =>
  [...printed.matchAll(/^(emulator-\d+)\s+(\w+)/gm)].map(([, serial, state]) => ({ serial, ready: state === 'device' }));

/** How to reach the gRPC service of an emulator that runs, by its adb serial; null when it asks for more than its token. */
export function controlOf(sdk: AndroidSdk, serial: string): { port: number; token: string } | null {
  for (const folder of sdk.running) {
    let files: string[];
    try { files = readdirSync(folder); } catch { continue; }
    for (const file of files) {
      if (!/^pid_\d+\.ini$/.test(file)) continue;
      const said = readIni(path.join(folder, file)), port = Number(said['grpc.port']), token = said['grpc.token'];
      if (`emulator-${said['port.serial']}` === serial && port > 0 && token) return { port, token };
    }
  }
  return null;
}

/** Where Gradle finds the SDK, for a project that does not say it itself, and the Java of the user's shell. */
export function androidHome(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  const sdk = findSdk(env, process.platform);
  return { ...(sdk ? { ANDROID_HOME: sdk.root } : {}), ...(env.JAVA_HOME ? { JAVA_HOME: env.JAVA_HOME } : {}) };
}

/** What an emulator and `adb` get of the environment: none of the user's keys. */
export function androidEnvironment(source: NodeJS.ProcessEnv, sdk: AndroidSdk | null): NodeJS.ProcessEnv {
  const kept = ['PATH', 'HOME', 'USER', 'TMPDIR', 'LANG', 'DISPLAY', 'WAYLAND_DISPLAY', 'XAUTHORITY', 'XDG_RUNTIME_DIR', 'ANDROID_AVD_HOME', 'ANDROID_USER_HOME', 'SystemRoot', 'SYSTEMROOT', 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'TEMP', 'TMP'];
  return { ...Object.fromEntries(kept.flatMap((name) => (source[name] === undefined ? [] : [[name, source[name]]]))), ...(sdk ? { ANDROID_HOME: sdk.root, ANDROID_SDK_ROOT: sdk.root } : {}) };
}
