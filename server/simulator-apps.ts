// The app of a session's folder on its simulator: built by Xcode, installed, opened, its log followed, opened again when
// the session changed its code. The user and the agent launch the same one and read the same log.
//
// Building runs the code of the project (build scripts, packages), on the user's click or the agent's asking: never in a
// session held without its folder's settings (server/trust.ts), and with an environment of its own. Everything started for a
// session (the build, Metro, the log) is in process groups of its own, gone with its simulator.
import { spawn, type ChildProcess } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, realpathSync, statSync, writeFileSync } from 'node:fs';
import { mkdtemp, rm } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { type AppConfiguration, type AppFailure, type BesideState, type AppLog, type AppStep, BUNDLE_ID, type InstalledApp, type LogLevel, MAX_APP_LOGS, reloadsCode, type SimulatorApp, type SimulatorAppAction } from '../shared/simulator-app.ts';
import { isAndroid } from '../shared/simulator.ts';
import { appModules, builtApk, closeAndroid, devClientLink, gradleCommand, gradleErrors, gradleTask, installAndroid, installedAndroid, logcatLine, openAndroid, openLink, processOf, reachMetro, startsCodeOnAndroid, uninstallAndroid } from './android-apps.ts';
import type { Adb } from './android-settings.ts';
import { type BuiltApp, buildErrors, builtApp, compiledFile, installedApps, logPredicate, metroLine, printedLine, runningApps, type Said, schemeFor, schemesOf, startsCode, systemLine } from './ios-build.ts';
import { LaunchTimes } from './launch-times.ts';
import { findApps, type IosApp, projectIn, usesSwiftPackages, xcodeArguments } from './ios-apps.ts';
import { asJson, asString, type Json } from './json.ts';
import { signalTree } from './process-tree.ts';
import { binCommand, freePort, metroAt, metroCommand, packageBin, real, reloadApps, runningMetro } from './metro.ts';
import type { SimulatorState } from '../shared/simulator.ts';
import type { Run } from './simulators.ts';

const XCRUN = '/usr/bin/xcrun';
const XCODEBUILD = '/usr/bin/xcodebuild';
const PLUTIL = '/usr/bin/plutil';
const BUILD_MS = 60 * 60 * 1000;
const PREPARE_MS = 20 * 60 * 1000;
const METRO_MS = 60_000;
const SETTINGS_MS = 120_000;
const KILL_MS = 3000;
const LISTEN_MS = 5000;
/** log lines go to the pages at this pace, at most this many at a time: an app in a loop does not flood them */
const LOG_EVERY_MS = 200;
const MAX_BATCH = 200;
const MAX_OUTPUT = 6000;
const MAX_SOURCE = 5 * 1024 * 1024;
/** how far apart Metro and the system's log may tell the same line, whichever comes first */
const SAME_LINE_MS = 4000;
/** how long an app's code is waited for to start, before the app is told as it is */
const CODE_MS = 15_000;
/** an Android app gone this soon after an error fell by it */
const FELL_MS = 5000;
const LANGUAGE = 'en_US.UTF-8';
const MAX_CHOICES = 200;

export interface Started { child: ChildProcess; stop(): void; done: Promise<number | null> }
export type Start = (program: string, args: readonly string[], options: { cwd?: string; node?: string | null; onLine: (line: string) => void }) => Started;

/** Runs a program in a process group of its own, its lines given as they come. */
export function starter(environment: NodeJS.ProcessEnv): Start {
  return (program, args, { cwd, node, onLine }) => {
    const search = node ? { PATH: [node, environment.PATH].filter(Boolean).join(path.delimiter) } : {};
    // CocoaPods refuses to run without a UTF-8 language, which an app opened from the Dock has not
    const child = spawn(program, args, { cwd, env: { ...environment, ...search, LANG: environment.LANG?.includes('UTF-8') ? environment.LANG : LANGUAGE }, stdio: ['ignore', 'pipe', 'pipe'], detached: process.platform !== 'win32', windowsHide: true });
    for (const stream of [child.stdout, child.stderr]) {
      let rest = '';
      stream?.setEncoding('utf8').on('data', (text: string) => {
        const lines = (rest + text).split('\n');
        rest = lines.pop() ?? '';
        if (rest.length > 100_000) rest = '';
        for (const line of lines) onLine(line);
      });
      stream?.on('end', () => { if (rest) onLine(rest); });
    }
    const signal = (name: NodeJS.Signals) => signalTree(child.pid, name);
    const done = new Promise<number | null>((resolve) => { child.once('error', () => resolve(-1)); child.once('close', resolve); });
    return { child, done, stop: () => { signal('SIGTERM'); setTimeout(() => signal('SIGKILL'), KILL_MS).unref(); } };
  };
}

/** A Metro of ours: one per folder, shared by the sessions that run it, gone with the last of them. */
interface Metro { process: Started; port: number; root: string; users: Set<string>; said: string; ended: boolean }

/** The app on a device beside: what it is, and its process once it is open. */
interface Beside { bundleId: string; process: Started | null }

interface Session {
  folder: string;
  found: IosApp[];
  state: SimulatorApp;
  /** which launch is under way: an older one gives up at its next step */
  turn: number;
  /** the build, or what prepares it */
  work: Started | null;
  /** the end of the build stopped last: the next one waits for it, both write in the same folders */
  ending: Promise<unknown>;
  metro: Metro | null;
  port: number | null;
  /** the device the launch is for */
  udid: string | null;
  node: string | null;
  /** the app open: its process, and the log of its system */
  open: { app: BuiltApp; script: boolean; expo: boolean; id: string; configuration: AppConfiguration; process: Started; log: Started } | null;
  beside: Map<string, Beside>;
  logs: AppLog[];
  waiting: AppLog[];
  /** warnings Metro told before the system's log did, until when each is waited for */
  warnings: { text: string; until: number }[];
  sending?: NodeJS.Timeout;
  /** the app's code asked for, over once it starts or cannot (`onCode`): until then its screen is empty */
  code: Promise<void>;
  onCode?: () => void;
  /** told once no launch is under way */
  onEnd: (() => void)[];
  number: number;
  /** the launch under way, as its duration is kept: which app, whether it builds the whole of it, and how long its device took to start, in ms, left out of what is kept */
  timed: { app: string; whole: boolean; device: number };
  /** its files when the app was last launched, and whether a turn ended while it was */
  mark: string;
  again: boolean;
}

type Choice = Partial<Pick<SimulatorApp, 'chosen' | 'configuration' | 'relaunch'>>;

export interface SimulatorAppsDeps {
  file?: string;
  /** where the durations of the launches are kept */
  timesFile?: string;
  nodeFor?: (root: string) => Promise<string | null>;
  run: Run;
  start: Start;
  /** the session's folder, null for one that may not run its code (not trusted, over, unknown) */
  folderOf: (sessionId: string) => string | null;
  /** the device live in a session, started if it has none, of the kind the app needs; throws why it cannot */
  device: (sessionId: string, kind?: 'ios' | 'android') => Promise<string>;
  /** asks `adb` about an Android emulator live in a session */
  adb?: (udid: string) => Adb;
  /** follows what `adb` prints about one */
  followAdb?: (udid: string, args: readonly string[], onLine: (line: string) => void) => Started;
  /** the device live in a session now */
  liveDevice: (sessionId: string) => string | null;
  /** the devices live beside it */
  beside: (sessionId: string) => string[];
  /** a folder's files as one text: another one means they changed */
  mark: (folder: string) => Promise<string>;
  onState: (sessionId: string, app: SimulatorApp | null) => void;
  onLog: (sessionId: string, entries: AppLog[], cleared: boolean) => void;
  log: (message: string, error?: unknown) => void;
  now?: () => number;
}

/** A step of a launch that did not go through, told in the app's state. */
class LaunchError extends Error {
  readonly failure: AppFailure;
  constructor(failure: AppFailure, output = '') { super(output || failure); this.failure = failure; }
}
/** The launch was stopped, or another one took its place: nothing to tell. */
class CalledOff extends Error {}

/** The system an app runs on, when it is one alone: Expo writes the project of either. */
function neededBy(app: IosApp): 'ios' | 'android' | undefined {
  if (app.kind === 'xcode') return 'ios';
  if (app.kind === 'gradle') return 'android';
  if (app.kind === 'expo') return undefined;
  const ios = existsSync(path.join(app.root, 'ios')), android = existsSync(path.join(app.root, 'android'));
  return ios === android ? undefined : ios ? 'ios' : 'android';
}

/** Whether Metro serves its code. */
const isScript = (app: IosApp) => app.kind === 'expo' || app.kind === 'react-native';
const androidFolder = (app: IosApp) => (isScript(app) ? path.join(app.root, 'android') : app.native);

export class SimulatorApps {
  private readonly deps: SimulatorAppsDeps;
  private readonly sessions = new Map<string, Session>();
  private readonly now: () => number;
  private readonly metros = new Map<string, Metro>();
  /** the last build of each native project: the next one in the same folder waits for it */
  private readonly builds = new Map<string, Promise<unknown>>();
  private readonly podsTried = new Map<string, string>();
  private readonly choices: Map<string, Choice>;
  private readonly times: LaunchTimes;

  constructor(deps: SimulatorAppsDeps) {
    this.deps = deps;
    this.now = deps.now ?? Date.now;
    this.choices = readChoices(deps.file);
    this.times = new LaunchTimes(deps.timesFile);
  }

  states(): Record<string, SimulatorApp> {
    return Object.fromEntries([...this.sessions].map(([id, session]) => [id, session.state]));
  }

  logs(sessionId: string): AppLog[] { return this.sessions.get(sessionId)?.logs ?? []; }

  /** The user's buttons; the apps installed are answered apart (`installed`). */
  async act(sessionId: string, action: SimulatorAppAction): Promise<void> {
    switch (action.kind) {
      case 'look': this.look(sessionId); return;
      case 'choose': this.choose(sessionId, action); return;
      case 'launch': await this.launch(sessionId); return;
      case 'reload': await this.reload(sessionId); return;
      case 'stop': this.stop(sessionId); return;
      case 'readLog': this.deps.onLog(sessionId, this.logs(sessionId), true); return;
      case 'clearLog': this.clearLog(sessionId); return;
      case 'open': case 'close': case 'uninstall': await this.manage(sessionId, action.kind, action.bundleId); return;
      case 'install': case 'pick': case 'installed': return;
    }
  }

  /** Looks for the apps of the session's folder; the one chosen stays while it is there. */
  look(sessionId: string): SimulatorApp | null {
    const folder = this.deps.folderOf(sessionId);
    if (!folder) return null;
    const found = findApps(folder);
    const apps = found.map(({ id, name, kind }) => ({ id, name, kind }));
    const known = this.sessions.get(sessionId);
    if (known) {
      known.found = found;
      this.change(sessionId, known, { apps, chosen: apps.some((app) => app.id === known.state.chosen) ? known.state.chosen : apps[0]?.id ?? null });
      return known.state;
    }
    const kept = this.choices.get(sessionId);
    const session: Session = {
      node: null, folder, found, turn: 0, work: null, ending: Promise.resolve(), metro: null, port: null, udid: null, open: null, beside: new Map(), logs: [], waiting: [], warnings: [], code: Promise.resolve(), onEnd: [], number: 0, timed: { app: '', whole: false, device: 0 }, mark: '', again: false,
      state: { apps, chosen: apps.find((app) => app.id === kept?.chosen)?.id ?? apps[0]?.id ?? null, configuration: kept?.configuration ?? 'Debug', bundleId: null, relaunch: kept?.relaunch ?? false, outdated: false, phase: 'idle', step: null, file: '', since: this.now(), took: 0, failure: null, errors: [], output: '', metro: null, beside: {}, warned: 0, failed: 0 },
    };
    this.sessions.set(sessionId, session);
    this.deps.onState(sessionId, session.state);
    return session.state;
  }

  choose(sessionId: string, { app, configuration, relaunch }: Omit<Extract<SimulatorAppAction, { kind: 'choose' }>, 'kind'>) {
    const session = this.sessions.get(sessionId);
    if (!session) return;
    this.change(sessionId, session, {
      ...(app !== undefined && session.found.some((each) => each.id === app) ? { chosen: app, ...(app === session.state.chosen ? {} : { bundleId: null }) } : {}),
      ...(configuration ? { configuration } : {}), ...(relaunch === undefined ? {} : { relaunch }),
    });
    this.change(sessionId, session, { outdated: !!session.open && !this.isOpen(session) });
    this.keepChoice(sessionId, session);
  }

  private keepChoice(sessionId: string, { state: { chosen, configuration, relaunch } }: Session) {
    if (!this.deps.file) return;
    this.choices.delete(sessionId);
    this.choices.set(sessionId, { chosen, configuration, relaunch });
    const kept = [...this.choices].slice(-MAX_CHOICES);
    try { writeFileSync(this.deps.file, JSON.stringify(Object.fromEntries(kept)), { mode: 0o600 }); } catch (error) { this.deps.log('cannot write the apps chosen down', error); }
  }

  /** Whether the app open is the one chosen, in the version chosen. */
  private isOpen({ open, state }: Session) { return open?.id === state.chosen && open?.configuration === state.configuration; }

  /** Builds and opens the app chosen, on the session's device, started if need be. Resolves once it runs or has failed, its state saying which. */
  async launch(sessionId: string): Promise<SimulatorApp> {
    const session = this.look(sessionId) && this.sessions.get(sessionId);
    if (!session) throw new Error('this session may not run the code of its folder');
    const app = session.found.find((each) => each.id === session.state.chosen);
    if (!app) throw new Error('no app for a phone in this folder');
    this.close(session);
    this.halt(session);
    session.udid = null;
    session.again = false;
    const turn = ++session.turn;
    const step = (next: AppStep) => {
      if (session.turn !== turn) throw new CalledOff();
      if (next === 'project' || next === 'pods') this.expect(sessionId, session, { whole: true });
      this.change(sessionId, session, { step: next, file: '' });
    };
    this.wipe(sessionId, session);
    this.change(sessionId, session, { phase: 'launching', step: 'device', file: '', since: this.now(), built: 0, usual: null, failure: null, errors: [], output: '', outdated: false, warned: 0, failed: 0 });
    try {
      await session.ending;
      step('device');
      const udid = await this.deps.device(sessionId, neededBy(app)).catch((error: unknown) => { throw new LaunchError('device', error instanceof Error ? error.message : String(error)); });
      session.udid = udid;
      const device = this.now() - session.state.since;
      const current = () => session.turn === turn;
      session.node = isScript(app) ? await this.deps.nodeFor?.(app.root).catch(() => null) ?? null : null;
      const android = isAndroid(udid), native = android ? androidFolder(app) : app.native;
      const timed = [native, app.target || app.id, session.state.configuration].join('\n');
      this.expect(sessionId, session, { app: timed, whole: !this.times.knows(timed), device });
      if (isScript(app)) await this.alone(native, () => (android ? this.prepareAndroid(session, app, step) : this.prepare(session, app, step)));
      session.mark = await this.deps.mark(codeFolder(session)).catch(() => '');
      const reloads = reloadsCode(app, session.state.configuration);
      if (reloads) {
        step('metro');
        await this.serve(sessionId, session, app, current);
      }
      step('compile');
      const configuration = session.state.configuration;
      const built = await this.alone(native, () => {
        if (!current()) throw new CalledOff();
        return android ? this.buildAndroid(sessionId, session, app, udid, configuration, current) : this.build(sessionId, session, app, udid, configuration, current);
      });
      step('install');
      this.change(sessionId, session, { bundleId: built.bundleId });
      await this.installOn(udid, built.path);
      step('open');
      if (reloads) this.expectCode(session);
      if (reloads && !android) await this.deps.run(XCRUN, ['simctl', 'spawn', udid, 'defaults', 'write', built.bundleId, 'RCT_jsLocation', `localhost:${session.port}`]);
      if (android) await this.openOnAndroid(sessionId, session, app, udid, built, configuration, reloads, current);
      else await this.open(sessionId, session, app, udid, built, configuration, reloads, current);
      if (current() && session.state.phase === 'launching') {
        this.keepTime(session);
        this.change(sessionId, session, { phase: 'running', step: null, since: this.now() });
      }
      if (current()) for (const each of this.deps.beside(sessionId)) void this.openBeside(sessionId, each);
      await session.code;
    } catch (error) {
      if (error instanceof CalledOff || session.turn !== turn) return session.state;
      const failure = error instanceof LaunchError ? error.failure : session.state.step ?? 'tool';
      if (!(error instanceof LaunchError)) this.deps.log('cannot launch the app', error);
      this.change(sessionId, session, { phase: 'failed', step: null, took: this.now() - session.state.since, failure, output: (error instanceof Error ? error.message : String(error)).slice(-MAX_OUTPUT) });
    }
    if (session.again) void this.turnEnded(sessionId).catch((error: unknown) => this.deps.log('cannot launch the app again', error));
    return session.state;
  }

  private expectCode(session: Session) {
    session.onCode?.();
    session.code = new Promise((resolve) => {
      const timer = setTimeout(resolve, CODE_MS);
      session.onCode = () => { clearTimeout(timer); resolve(); };
    });
  }

  /** What the launch under way is, known better as it goes: how long it should take follows. */
  private expect(sessionId: string, session: Session, known: Partial<Session['timed']>) {
    session.timed = { ...session.timed, ...known };
    this.change(sessionId, session, { usual: this.usual(session, session.state.built ?? 0) });
  }

  /** A past launch like the one under way, as long as it would be with the start of this one's device. */
  private usual({ timed: { app, whole, device } }: Session, built: number) {
    const past = this.times.usual(app, whole, built);
    return past && { ...past, ms: past.ms + device };
  }

  private keepTime({ timed: { app, whole, device }, state }: Session) {
    try { this.times.add(app, { ms: this.now() - state.since - device, built: state.built ?? 0, whole }); } catch (error) { this.deps.log('cannot write down how long the launch took', error); }
  }

  /** A file (a task, for Gradle) more is compiled: told to the pages at their pace. */
  private compiled(sessionId: string, session: Session, file: string, last: { at: number; count: number }) {
    last.count++;
    if (this.now() - last.at < LOG_EVERY_MS) return;
    last.at = this.now();
    this.change(sessionId, session, { file, built: last.count, usual: this.usual(session, last.count) });
  }

  private adb(udid: string): Adb {
    if (!this.deps.adb) throw new Error('no Android here');
    return this.deps.adb(udid);
  }

  private async installOn(udid: string, app: string) {
    if (!isAndroid(udid)) return this.must('install', XCRUN, ['simctl', 'install', udid, app]);
    await installAndroid(this.adb(udid), app).catch((error: unknown) => { throw new LaunchError('install', error instanceof Error ? error.message : String(error)); });
  }

  /** The Android project of a JavaScript app, written when Expo has not yet; Gradle brings its libraries by itself. */
  private async prepareAndroid(session: Session, app: IosApp, step: (next: AppStep) => void) {
    if (!packageBin(app.root, app.kind === 'expo' ? 'expo' : 'react-native')) throw new LaunchError('modules');
    if (app.kind !== 'expo' || existsSync(path.join(app.root, 'android'))) return;
    step('project');
    await this.work(session, 'project', ...binCommand(app.root, packageBin(app.root, 'expo')!, ['prebuild', '-p', 'android', '--no-install']), app.root);
  }

  private async buildAndroid(sessionId: string, session: Session, app: IosApp, udid: string, configuration: AppConfiguration, current: () => boolean): Promise<BuiltApp> {
    const native = androidFolder(app), module = app.kind === 'gradle' ? app.target : appModules(native)[0];
    if (module === undefined) throw new LaunchError('project');
    const said = (await this.adb(udid)(['shell', 'getprop', 'ro.product.cpu.abi'])).stdout.toString().trim(), abi = /^[\w-]+$/.test(said) ? said : null;
    const command = gradleCommand(native, module, configuration, isScript(app) ? abi : null);
    if (!command) throw new LaunchError('tool', 'gradlew');
    if (!current()) throw new CalledOff();
    let output = '', printed = '';
    const last = { at: 0, count: 0 };
    const process = this.deps.start(command[0], command[1], { cwd: native, node: session.node, onLine: (line) => {
      output = `${output}${line}\n`.slice(-MAX_OUTPUT);
      if (printed.length < MAX_SOURCE && /error|^e: /i.test(line)) printed += `${line}\n`;
      const file = gradleTask(line);
      if (file && current()) this.compiled(sessionId, session, file, last);
    } });
    session.work = process;
    const timer = setTimeout(() => process.stop(), BUILD_MS);
    const code = await process.done;
    clearTimeout(timer);
    if (session.work === process) session.work = null;
    if (!current()) throw new CalledOff();
    this.change(sessionId, session, { built: last.count });
    if (code !== 0) {
      this.change(sessionId, session, { errors: gradleErrors(printed, folderNames(session.folder), (file) => readSource(session.folder, file)) });
      throw new LaunchError('build', output);
    }
    const built = builtApk(path.join(native, module), configuration, abi);
    if (!built) throw new LaunchError('tool', output);
    return built;
  }

  /** Opens the app on an emulator. Its log is that of its process, from its first line: Android keeps them. */
  private async openOnAndroid(sessionId: string, session: Session, app: IosApp, udid: string, built: BuiltApp, configuration: AppConfiguration, reloads: boolean, current: () => boolean) {
    const adb = this.adb(udid), script = isScript(app);
    if (reloads) await reachMetro(adb, session.port!);
    await openAndroid(adb, built.bundleId);
    const link = reloads && app.kind === 'expo' ? devClientLink(androidFolder(app)) : null;
    if (link) await openLink(adb, link);
    const pid = await processOf(adb, built.bundleId);
    if (!current()) { await closeAndroid(adb, built.bundleId); throw new CalledOff(); }
    if (!pid) {
      const last = (await adb(['logcat', '-d', '-t', '200', '-v', 'tag', 'AndroidRuntime:E', '*:S'])).stdout.toString();
      const fell = last.split('\n').flatMap((line) => logcatLine(line, script) ?? []);
      for (const each of fell) this.say(sessionId, session, each);
      this.change(sessionId, session, { phase: 'crashed', step: null, since: this.now(), output: fell.map((each) => each.text).join('\n').slice(0, MAX_OUTPUT) });
      return;
    }
    const log = this.deps.followAdb!(udid, ['logcat', '-v', 'tag', `--pid=${pid}`], (line) => {
      if (startsCodeOnAndroid(line)) session.onCode?.();
      const said = logcatLine(line, script);
      if (said) this.say(sessionId, session, said);
    });
    const process = this.whileOpen(udid, built.bundleId, pid);
    const open = { app: built, script: reloads, expo: app.kind === 'expo', id: app.id, configuration, process, log };
    session.open = open;
    void process.done.then(() => {
      if (session.open !== open) return;
      session.open = null;
      session.onCode?.();
      log.stop();
      const fell = session.logs.filter((entry) => entry.level === 'error' && this.now() - entry.at < FELL_MS).map((entry) => entry.text);
      this.change(sessionId, session, { phase: fell.length ? 'crashed' : 'stopped', step: null, since: this.now(), outdated: false, output: fell.join('\n').slice(-MAX_OUTPUT) });
    });
  }

  /** An app's process on an emulator, over when it is; stopped, the app closes. */
  private whileOpen(udid: string, bundleId: string, pid: string): Started {
    const follow = this.deps.followAdb!(udid, ['shell', `while [ -d /proc/${pid} ]; do sleep 1; done`], () => {});
    return { ...follow, stop: () => { void closeAndroid(this.adb(udid), bundleId).catch(() => {}); follow.stop(); } };
  }

  /** Runs what writes in a native project once nothing else of ours does. */
  private alone<T>(native: string, task: () => Promise<T>): Promise<T> {
    const mine = (this.builds.get(native) ?? Promise.resolve()).then(task);
    const over = mine.catch(() => {}).then(() => { if (this.builds.get(native) === over) this.builds.delete(native); });
    this.builds.set(native, over);
    return mine;
  }

  /** The iOS project of a JavaScript app: written when Expo has not yet, its libraries installed when they changed. */
  private async prepare(session: Session, app: IosApp, step: (next: AppStep) => void) {
    if (!packageBin(app.root, app.kind === 'expo' ? 'expo' : 'react-native')) throw new LaunchError('modules');
    if (app.kind === 'expo' && !projectIn(app.native)) {
      step('project');
      await this.work(session, 'project', packageBin(app.root, 'expo')!, ['prebuild', '-p', 'ios', '--no-install'], app.root);
    }
    const podfile = path.join(app.native, 'Podfile');
    const lock = (file: string) => { try { return readFileSync(path.join(app.native, file), 'utf8'); } catch { return null; } };
    if (usesSwiftPackages(app.native)) {
      if (!existsSync(path.join(app.native, 'build', 'generated', 'autolinking', 'Package.swift'))) {
        step('pods');
        await this.work(session, 'packages', packageBin(app.root, 'react-native')!, ['spm', 'update'], app.root);
      }
    } else if (existsSync(podfile)) {
      const locked = lock('Podfile.lock'), missing = missingPods(app.root, locked ?? '').join(' ');
      if (locked === null || locked !== lock('Pods/Manifest.lock') || (missing && this.podsTried.get(app.native) !== missing)) {
        step('pods');
        await this.work(session, 'pods', 'pod', ['install'], app.native);
        this.podsTried.set(app.native, missing);
      }
    }
    app.target = projectIn(app.native)?.targets[0] ?? '';
  }

  /** The app's code served: by the user's own Metro when one serves this folder, else by ours, kept from a launch to the next. */
  private async serve(sessionId: string, session: Session, app: IosApp, current: () => boolean) {
    const root = real(app.root);
    if (session.metro && session.metro.root !== root) this.release(sessionId, session);
    let metro = this.metros.get(root);
    while (!metro) {
      const theirs = await runningMetro(app.root);
      if (theirs !== null && !this.metros.has(root)) {
        session.port = theirs;
        this.change(sessionId, session, { metro: 'theirs' });
        return;
      }
      const taken = () => new Set([...this.metros.values()].map((each) => each.port));
      const port = await freePort(taken());
      if (!current()) throw new CalledOff();
      metro = this.metros.get(root) ?? (taken().has(port) ? undefined : this.startMetro(app, root, port, session.node));
    }
    metro.users.add(sessionId);
    session.metro = metro;
    session.port = metro.port;
    const deadline = this.now() + METRO_MS;
    for (;;) {
      const served = metro.ended ? null : await metroAt(metro.port);
      if (!current()) throw new CalledOff();
      if (metro.ended || this.now() > deadline) throw new LaunchError('metro', metro.said);
      if (served === '' || (served !== null && real(served) === root)) break;
      await new Promise((resolve) => setTimeout(resolve, 300));
    }
    this.change(sessionId, session, { metro: 'ours' });
  }

  private startMetro(app: IosApp, root: string, port: number, node: string | null): Metro {
    const command = metroCommand(app, port);
    if (!command) throw new LaunchError('modules');
    const users = new Set<string>();
    const each = (tell: (sessionId: string, session: Session) => void) => { for (const id of users) { const session = this.sessions.get(id); if (session) tell(id, session); } };
    const process = this.deps.start(command[0], command[1], { cwd: app.root, node, onLine: (line) => {
      metro.said = `${metro.said}${line}\n`.slice(-MAX_OUTPUT);
      const heard = metroLine(line);
      if (heard) each((id, session) => this.hearMetro(id, session, heard));
    } });
    const metro: Metro = { process, port, root, users, said: '', ended: false };
    this.metros.set(root, metro);
    void process.done.then(() => {
      metro.ended = true;
      if (this.metros.get(root) === metro) this.metros.delete(root);
      each((id, session) => {
        if (session.metro !== metro) return;
        session.metro = null;
        this.change(id, session, { metro: null });
      });
    });
    return metro;
  }

  private async build(sessionId: string, session: Session, app: IosApp, udid: string, configuration: AppConfiguration, current: () => boolean): Promise<BuiltApp> {
    const container = xcodeArguments(app.native);
    if (!container) throw new LaunchError('project');
    const project = projectIn(app.native);
    const listed = await this.deps.run(XCODEBUILD, ['-list', '-json', ...(project ? ['-project', project.project] : container)], { timeout: SETTINGS_MS });
    const scheme = listed.code === 0 ? schemeFor(app.target, schemesOf(listed.stdout.toString())) : null;
    if (!scheme) throw new LaunchError('tool', listed.stderr);
    if (!current()) throw new CalledOff();
    const what = [...container, '-scheme', scheme, '-configuration', configuration, '-destination', `id=${udid}`];
    const results = await mkdtemp(path.join(os.tmpdir(), 'atrium-build-'));
    try {
      if (!current()) throw new CalledOff();
      const bundle = path.join(results, 'build.xcresult');
      let output = '';
      const last = { at: 0, count: 0 };
      const process = this.deps.start(XCODEBUILD, [...what, '-resultBundlePath', bundle, 'ENABLE_ONLY_ACTIVE_RESOURCES=NO', 'build'], { cwd: app.native, node: session.node, onLine: (line) => {
        output = `${output}${line}\n`.slice(-MAX_OUTPUT);
        const file = compiledFile(line);
        if (file && current()) this.compiled(sessionId, session, file, last);
      } });
      session.work = process;
      const timer = setTimeout(() => process.stop(), BUILD_MS);
      const code = await process.done;
      clearTimeout(timer);
      if (session.work === process) session.work = null;
      if (!current()) throw new CalledOff();
      this.change(sessionId, session, { built: last.count });
      if (code !== 0) {
        const read = await this.deps.run(XCRUN, ['xcresulttool', 'get', 'build-results', '--path', bundle, '--compact'], { timeout: SETTINGS_MS });
        let errors: SimulatorApp['errors'] = [];
        try { errors = buildErrors(read.stdout.toString(), folderNames(session.folder), (file) => readSource(session.folder, file)); } catch { /* the output says what went wrong */ }
        this.change(sessionId, session, { errors });
        throw new LaunchError('build', output);
      }
      const settings = await this.deps.run(XCODEBUILD, [...what, '-showBuildSettings', '-json'], { timeout: SETTINGS_MS });
      const built = settings.code === 0 ? builtApp(settings.stdout.toString(), app.target) : null;
      if (!built || !BUNDLE_ID.test(built.bundleId)) throw new LaunchError('tool', settings.stderr);
      return built;
    } finally {
      await rm(results, { recursive: true, force: true });
    }
  }

  /** Opens the app, its lines followed until it ends. */
  private async open(sessionId: string, session: Session, app: IosApp, udid: string, built: BuiltApp, configuration: AppConfiguration, reloads: boolean, current: () => boolean) {
    const script = isScript(app);
    let listens = () => {};
    const listening = new Promise<void>((resolve) => { listens = resolve; });
    const log = this.deps.start(XCRUN, ['simctl', 'spawn', udid, 'log', 'stream', '--style', 'ndjson', '--level', 'info', '--predicate', logPredicate(built.executable, script)], { onLine: (line) => {
      if (line.startsWith('Filtering the log data')) listens();
      if (startsCode(line)) session.onCode?.();
      const said = systemLine(line);
      if (said) this.say(sessionId, session, said);
    } });
    // the stream says its filter once it listens: opened before, the app's first lines would be lost
    await Promise.race([listening, new Promise((resolve) => setTimeout(resolve, LISTEN_MS))]);
    if (!current()) { log.stop(); throw new CalledOff(); }
    let printed = '';
    const process = this.deps.start(XCRUN, ['simctl', 'launch', '--console-pty', '--terminate-running-process', udid, built.bundleId], { onLine: (line) => {
      printed = `${printed}${line}\n`.slice(-MAX_OUTPUT);
      const said = printedLine(line);
      // a JavaScript app's own words come through its console: what else it prints is its libraries'
      if (said && (!script || said.level === 'error')) this.say(sessionId, session, said);
    } });
    const open = { app: built, script: reloads, expo: app.kind === 'expo', id: app.id, configuration, process, log };
    session.open = open;
    void process.done.then(async (code) => {
      if (session.open !== open) return;
      session.open = null;
      session.onCode?.();
      log.stop();
      const crashed = code !== 0 || session.logs.some((entry) => entry.level === 'error' && this.now() - entry.at < 3000);
      this.change(sessionId, session, { phase: crashed ? 'crashed' : 'stopped', step: null, since: this.now(), outdated: false, output: crashed ? printed : '' });
    });
    if (reloads && app.kind === 'expo') await this.openDevClient(udid, built, session.port!);
  }

  /** The app just launched, on a device put beside the session's own: installed and opened as it is, followed until it ends, its log left aside. */
  async openBeside(sessionId: string, udid: string) {
    const session = this.sessions.get(sessionId), open = session?.open;
    // what was built for one system does not run on the other
    if (!session || !open || session.state.phase !== 'running' || udid === session.udid || isAndroid(udid) !== isAndroid(session.udid ?? '')) return;
    const slot: Beside = { bundleId: open.app.bundleId, process: null };
    session.beside.get(udid)?.process?.stop();
    session.beside.set(udid, slot);
    const there = () => session.beside.get(udid) === slot;
    const tell = (phase: BesideState) => { if (there()) this.change(sessionId, session, { beside: { ...session.state.beside, [udid]: phase } }); };
    tell('installing');
    try {
      await this.installOn(udid, open.app.path);
      if (!there()) return;
      if (isAndroid(udid)) {
        const adb = this.adb(udid);
        if (open.script && session.port !== null) await reachMetro(adb, session.port);
        await openAndroid(adb, open.app.bundleId);
        const pid = await processOf(adb, open.app.bundleId);
        if (!there()) { await closeAndroid(adb, open.app.bundleId); return; }
        if (!pid) throw new Error('the app closed at once');
        const process = this.whileOpen(udid, open.app.bundleId, pid);
        slot.process = process;
        void process.done.then(() => { tell('stopped'); if (there()) session.beside.delete(udid); });
        tell('running');
        return;
      }
      if (open.script) await this.deps.run(XCRUN, ['simctl', 'spawn', udid, 'defaults', 'write', open.app.bundleId, 'RCT_jsLocation', `localhost:${session.port}`]);
      if (!there()) return;
      let opened = () => {};
      const runs = new Promise<true>((resolve) => { opened = () => resolve(true); });
      const process = this.deps.start(XCRUN, ['simctl', 'launch', '--console-pty', '--terminate-running-process', udid, open.app.bundleId], { onLine: () => opened() });
      slot.process = process;
      // its first line is simctl's, once the app is open
      if (await Promise.race([runs, process.done]) !== true) throw new Error('simctl launch');
      void process.done.then((code) => { tell(code === 0 ? 'stopped' : 'crashed'); if (there()) session.beside.delete(udid); });
      if (open.script && open.expo && session.port !== null) await this.openDevClient(udid, open.app, session.port);
      tell('running');
    } catch (error) {
      this.deps.log('cannot launch the app on the device beside', error);
      tell('failed');
    }
  }

  /** The app ends on the devices beside: all of them, or one; what is told of it goes too, or says it stopped. */
  private closeBeside(session: Session, only?: string) {
    for (const [udid, { process }] of session.beside) {
      if (only !== undefined && udid !== only) continue;
      session.beside.delete(udid);
      process?.stop();
    }
    const { [only ?? '']: _one, ...others } = session.state.beside;
    session.state = { ...session.state, beside: only === undefined ? {} : others };
  }

  /** A device beside the session's own came or left: the app running is launched there too. */
  besideChanged(sessionId: string, simulator: Pick<SimulatorState, 'udid' | 'phase'> | null) {
    const session = this.sessions.get(sessionId);
    if (!session) return;
    const live = this.deps.beside(sessionId), gone = Object.keys(session.state.beside).filter((udid) => !live.includes(udid));
    for (const udid of gone) this.closeBeside(session, udid);
    if (gone.length) this.change(sessionId, session, {});
    if (simulator?.phase === 'live' && !(simulator.udid in session.state.beside)) void this.openBeside(sessionId, simulator.udid);
  }

  /** An app with Expo's development client opens on a list of servers: it is sent to ours. */
  private async openDevClient(udid: string, built: BuiltApp, port: number) {
    const info = await this.deps.run(PLUTIL, ['-extract', 'CFBundleURLTypes', 'json', '-o', '-', path.join(built.path, 'Info.plist')]);
    const scheme = /"(exp\+[\w.-]+)"/.exec(info.stdout.toString())?.[1];
    if (scheme) await this.deps.run(XCRUN, ['simctl', 'openurl', udid, `${scheme}://expo-development-client/?url=${encodeURIComponent(`http://localhost:${port}`)}`]);
  }

  /** The code read again without a build, or a new launch where that cannot be. */
  async reload(sessionId: string): Promise<SimulatorApp> {
    const session = this.sessions.get(sessionId);
    const app = session?.found.find((each) => each.id === session.state.chosen);
    if (!session?.open || !this.isOpen(session) || session.port === null || !reloadsCode(app, session.state.configuration)) return this.launch(sessionId);
    this.expectCode(session);
    if (!await reloadApps(session.port)) return this.launch(sessionId);
    await session.code;
    return session.state;
  }

  /** Resolves once no launch is under way in the session, nor the code of its app about to start. */
  async ended(sessionId: string): Promise<void> {
    const session = this.sessions.get(sessionId);
    if (session?.state.phase === 'launching') await new Promise<void>((resolve) => { session.onEnd.push(resolve); });
    await session?.code;
  }

  /** The launch under way is called off, or the app closed; Metro stays for the next launch. */
  stop(sessionId: string) {
    const session = this.sessions.get(sessionId);
    if (!session) return;
    session.turn++;
    session.again = false;
    this.halt(session);
    this.close(session);
    if (session.state.phase === 'launching' || session.state.phase === 'running') this.change(sessionId, session, { phase: 'stopped', step: null, file: '', outdated: false, since: this.now() });
  }

  /** The session's simulator is gone, or the session itself (`forget`): nothing started for it stays. */
  leave(sessionId: string, forget = false) {
    const session = this.sessions.get(sessionId);
    if (!session) return;
    this.stop(sessionId);
    this.release(sessionId, session);
    session.port = null;
    session.udid = null;
    if (!forget) { this.change(sessionId, session, { metro: null, bundleId: null, ...(session.state.phase === 'stopped' ? { phase: 'idle' } : {}) }); return; }
    clearTimeout(session.sending);
    this.sessions.delete(sessionId);
    this.deps.onState(sessionId, null);
  }

  shutdown() { for (const sessionId of [...this.sessions.keys()]) this.leave(sessionId, true); }

  /** A turn of the session ended: its app is launched again if the user asked for it and its files changed since. */
  async turnEnded(sessionId: string) {
    const session = this.sessions.get(sessionId);
    if (!session?.state.relaunch) return;
    if (session.state.phase === 'launching') { session.again = true; return; }
    if (!['running', 'crashed', 'failed'].includes(session.state.phase)) return;
    const { turn, mark } = session;
    const now = await this.deps.mark(codeFolder(session)).catch(() => mark);
    if (now === mark || session.turn !== turn || session.state.phase === 'stopped' || !this.deps.liveDevice(sessionId)) return;
    session.mark = now;
    await this.reload(sessionId);
  }

  async installed(sessionId: string): Promise<InstalledApp[]> {
    const udid = this.needDevice(sessionId);
    if (isAndroid(udid)) return installedAndroid(this.adb(udid));
    const [listed, running] = await Promise.all([this.deps.run(XCRUN, ['simctl', 'listapps', udid]), this.deps.run(XCRUN, ['simctl', 'spawn', udid, 'launchctl', 'list'])]);
    if (listed.code) throw new Error(listed.stderr || 'simctl does not answer');
    const json = await this.deps.run(PLUTIL, ['-convert', 'json', '-o', '-', '-'], { input: listed.stdout.toString() });
    if (json.code) throw new Error(json.stderr || 'the apps could not be read');
    return installedApps(json.stdout.toString(), runningApps(running.stdout.toString()));
  }

  /** Installs an app built elsewhere, and opens it. */
  async install(sessionId: string, app: string) {
    const udid = this.needDevice(sessionId);
    if (isAndroid(udid) !== app.endsWith('.apk')) throw new Error(isAndroid(udid) ? 'this is no Android app (.apk)' : 'this is no iOS app');
    if (isAndroid(udid)) return this.installOn(udid, app);
    const read = await this.deps.run(PLUTIL, ['-extract', 'CFBundleIdentifier', 'raw', '-o', '-', path.join(app, 'Info.plist')]);
    const bundleId = read.stdout.toString().trim();
    if (read.code || !BUNDLE_ID.test(bundleId)) throw new Error('this is no iOS app');
    if (this.sessions.get(sessionId)?.open?.app.bundleId === bundleId) this.stop(sessionId);
    await this.must('install', XCRUN, ['simctl', 'install', udid, app]);
    await this.manage(sessionId, 'open', bundleId);
  }

  private async manage(sessionId: string, what: 'open' | 'close' | 'uninstall', bundleId: string) {
    const udid = this.needDevice(sessionId);
    const session = this.sessions.get(sessionId);
    // the app launched here ends by its own process: its state then says stopped, not crashed
    if (what !== 'open' && session?.open?.app.bundleId === bundleId) this.stop(sessionId);
    if (what !== 'open') for (const [id, each] of this.sessions) {
      if (each.beside.get(udid)?.bundleId !== bundleId) continue;
      this.closeBeside(each, udid);
      this.change(id, each, { beside: { ...each.state.beside, [udid]: 'stopped' } });
    }
    if (isAndroid(udid)) { await { open: openAndroid, close: closeAndroid, uninstall: uninstallAndroid }[what](this.adb(udid), bundleId); return; }
    const verb = what === 'open' ? 'launch' : what === 'close' ? 'terminate' : 'uninstall';
    const done = await this.deps.run(XCRUN, ['simctl', verb, udid, bundleId]);
    if (done.code && what !== 'close') throw new Error(done.stderr || `simctl ${verb}`);
  }

  private needDevice(sessionId: string): string {
    const udid = this.deps.liveDevice(sessionId);
    if (!udid) throw new Error('no simulator is live in this session');
    return udid;
  }

  /** Stops the build under way; the next one waits for its end. */
  private halt(session: Session) {
    if (!session.work) return;
    session.work.stop();
    session.ending = session.work.done;
    session.work = null;
  }

  /** The session no longer runs its Metro, which ends with the last that does. */
  private release(sessionId: string, session: Session) {
    const { metro } = session;
    session.metro = null;
    if (!metro) return;
    metro.users.delete(sessionId);
    if (metro.users.size) return;
    if (this.metros.get(metro.root) === metro) this.metros.delete(metro.root);
    metro.process.stop();
  }

  /** The device of a session as it is now: what was launched on another one, or on one that failed, is over. */
  deviceChanged(sessionId: string, simulator: Pick<SimulatorState, 'udid' | 'phase'> | null) {
    const session = this.sessions.get(sessionId);
    if (!session) return;
    const waiting = session.state.phase === 'launching' && session.udid === null;
    if (simulator && waiting) return;
    if (simulator?.phase !== 'live' || (session.udid !== null && simulator.udid !== session.udid)) this.leave(sessionId);
  }

  private close(session: Session) {
    this.closeBeside(session);
    session.onCode?.();
    const { open } = session;
    if (!open) return;
    session.open = null;
    open.log.stop();
    // simctl passes the signal on: the app ends with it
    open.process.stop();
  }

  private async work(session: Session, step: AppFailure, program: string, args: readonly string[], cwd: string) {
    let output = '';
    const process = this.deps.start(program, args, { cwd, node: session.node, onLine: (line) => { output = `${output}${line}\n`.slice(-MAX_OUTPUT); } });
    session.work = process;
    const timer = setTimeout(() => process.stop(), PREPARE_MS);
    const code = await process.done;
    clearTimeout(timer);
    if (session.work === process) session.work = null;
    if (code !== 0) throw new LaunchError(step, output);
  }

  private async must(step: AppFailure, program: string, args: readonly string[]) {
    const done = await this.deps.run(program, args, { timeout: SETTINGS_MS });
    if (done.code) throw new LaunchError(step, done.stderr);
  }

  /** Metro knows a warning from a plain line, one line at a time, which the system's log does not; and it alone tells code that does not read. */
  private hearMetro(sessionId: string, session: Session, { level, text, broken }: Said & { broken?: boolean }) {
    if (broken) { session.onCode?.(); this.say(sessionId, session, { level, text }); return; }
    if (level !== 'warn') return;
    const entry = session.logs.findLast((each) => each.level === 'info' && firstLine(each.text) === firstLine(text) && this.now() - each.at < SAME_LINE_MS);
    if (!entry) {
      session.warnings = [...session.warnings.filter((each) => each.until > this.now()), { text, until: this.now() + SAME_LINE_MS }].slice(-MAX_BATCH);
      return;
    }
    entry.level = 'warn';
    this.send(sessionId, session, entry);
    this.change(sessionId, session, { warned: session.state.warned + 1 });
  }

  private say(sessionId: string, session: Session, { level: told, text }: Said) {
    const known = told === 'info' ? session.warnings.findIndex((each) => firstLine(each.text) === firstLine(text) && each.until > this.now()) : -1;
    if (known >= 0) session.warnings.splice(known, 1);
    const level = known >= 0 ? 'warn' : told;
    const entry: AppLog = { n: ++session.number, at: this.now(), level, text };
    session.logs.push(entry);
    if (session.logs.length > MAX_APP_LOGS) session.logs.splice(0, session.logs.length - MAX_APP_LOGS);
    this.send(sessionId, session, entry);
    const counted: Partial<Record<LogLevel, 'warned' | 'failed'>> = { warn: 'warned', error: 'failed' };
    const count = counted[level];
    if (count) session.state = { ...session.state, [count]: session.state[count] + 1 };
  }

  private send(sessionId: string, session: Session, entry: AppLog) {
    if (!session.waiting.includes(entry)) session.waiting.push(entry);
    if (session.waiting.length > MAX_APP_LOGS) session.waiting.shift();
    session.sending ??= setTimeout(() => {
      session.sending = undefined;
      const entries = session.waiting.splice(0, MAX_BATCH);
      this.deps.onLog(sessionId, entries, false);
      if (entries.some((each) => each.level !== 'info')) this.deps.onState(sessionId, session.state);
      if (session.waiting.length) this.send(sessionId, session, session.waiting[0]);
    }, LOG_EVERY_MS);
  }

  private clearLog(sessionId: string) {
    const session = this.sessions.get(sessionId);
    if (!session) return;
    this.wipe(sessionId, session);
    this.change(sessionId, session, { warned: 0, failed: 0 });
  }

  private wipe(sessionId: string, session: Session) {
    session.logs = [];
    session.waiting = [];
    this.deps.onLog(sessionId, [], true);
  }

  private change(sessionId: string, session: Session, changes: Partial<SimulatorApp>) {
    if (this.sessions.get(sessionId) !== session) return;
    session.state = { ...session.state, ...changes };
    this.deps.onState(sessionId, session.state);
    if (session.state.phase === 'crashed' || session.state.phase === 'failed') session.onCode?.();
    if (session.state.phase !== 'launching') for (const tell of session.onEnd.splice(0)) tell();
  }
}

/** What a text of the console has in common with what Metro prints of it: Metro's lines come one by one. */
const firstLine = (text: string) => text.split('\n', 1)[0].trim();

function readChoices(file: string | undefined): Map<string, Choice> {
  if (!file) return new Map();
  try {
    return new Map(Object.entries(asJson(JSON.parse(readFileSync(file, 'utf8')))).map(([id, raw]) => {
      const { chosen, configuration, relaunch } = asJson(raw);
      return [id, { chosen: asString(chosen) || null, configuration: configuration === 'Release' ? 'Release' : 'Debug', relaunch: relaunch === true }];
    }));
  } catch { return new Map(); }
}

function codeFolder({ folder, found, state }: Session): string {
  const app = found.find((each) => each.id === state.chosen);
  if (!app) return folder;
  for (let at = app.root; at !== folder && at.startsWith(folder); at = path.dirname(at)) if (existsSync(path.join(at, '.git'))) return at;
  for (let at = folder; ; at = path.dirname(at)) {
    if (existsSync(path.join(at, '.git'))) return folder;
    if (path.dirname(at) === at) return app.root;
  }
}

function missingPods(root: string, locked: string): string[] {
  let manifest: Json;
  try { manifest = asJson(JSON.parse(readFileSync(path.join(root, 'package.json'), 'utf8'))); } catch { return []; }
  return Object.keys(asJson(manifest.dependencies)).filter((name) => {
    if (new RegExp(`node_modules/${name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?=[/"\\s]|$)`, 'm').test(locked)) return false;
    return ['', 'ios'].some((place) => { try { return readdirSync(path.join(root, 'node_modules', name, place)).some((file) => file.endsWith('.podspec')); } catch { return false; } });
  }).sort();
}

/** A folder as given and by its real path: Xcode names files by either. */
function folderNames(folder: string): string[] {
  let real = folder;
  try { real = realpathSync(folder); } catch { /* as given */ }
  // /private/tmp and /tmp are one folder, and Xcode says the short one
  return [...new Set([folder, real, real.replace(/^\/private(?=\/)/, '')])];
}

/** A source the compiler names, when it is a plain file of the session's folder: a project can make it name any other. */
function readSource(folder: string, named: string): string | null {
  try {
    const file = realpathSync(named), { size } = statSync(file);
    return file.startsWith(`${realpathSync(folder)}${path.sep}`) && statSync(file).isFile() && size < MAX_SOURCE ? readFileSync(file, 'utf8') : null;
  } catch { return null; }
}
