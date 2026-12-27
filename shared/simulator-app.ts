// The app of a session's folder, built and run on its simulator (server/simulator-apps.ts): what the page shows of it.

/** `xcode` runs on iOS only, `gradle` on Android only, the others on both */
export type AppKind = 'expo' | 'react-native' | 'xcode' | 'gradle';
export type AppConfiguration = 'Debug' | 'Release';

/** An app found in the session's folder. `id`: where it is, then its target: how the page names it. */
export interface FoundApp { id: string; name: string; kind: AppKind }

/** What a launch is doing: the device starting, the iOS project written, its libraries, the code's server, then the build. */
export type AppStep = 'device' | 'project' | 'pods' | 'metro' | 'compile' | 'install' | 'open';

/** An error of the compiler; `file` relative to the session's folder, '' when it names none. */
export interface BuildError { file: string; line: number; message: string; code: string }

/** Why a launch failed: the compiler's errors, or the step that did not go through. */
export type AppFailure = 'build' | 'modules' | 'packages' | 'tool' | AppStep;

/** `failed`: it could not be installed, or opened */
export type BesideState = 'installing' | 'running' | 'stopped' | 'crashed' | 'failed';

/** A launch that went through: how long it took, how many files it compiled (tasks, for Gradle), and whether it built the whole app rather than what had changed. */
export interface PastLaunch { ms: number; built: number; whole: boolean }

export interface SimulatorApp {
  apps: FoundApp[];
  /** the one the button launches, null when the folder has none */
  chosen: string | null;
  configuration: AppConfiguration;
  /** its identifier, once built */
  bundleId: string | null;
  /** launched again once a turn of the session changed its files */
  relaunch: boolean;
  /** the app open is not the one chosen, or not in this version: only a launch shows the choice */
  outdated: boolean;
  /** of the app launched from Snowkite, on the device shown: one opened another way is not seen, so `idle` and `stopped` do not say that none runs */
  phase: 'idle' | 'launching' | 'running' | 'stopped' | 'crashed' | 'failed';
  step: AppStep | null;
  /** the file being compiled, '' between two */
  file: string;
  since: number;
  /** the files compiled since the launch (tasks, for Gradle); none from an older Snowkite */
  built?: number;
  /** a past launch like the one under way, null when none is known */
  usual?: PastLaunch | null;
  /** how long the launch that failed ran, in ms */
  took: number;
  failure: AppFailure | null;
  errors: BuildError[];
  /** the end of what the failed step printed */
  output: string;
  /** the code's server is Snowkite's, the user's own (never stopped), or none */
  metro: 'ours' | 'theirs' | null;
  /** the same app on the devices put beside the session's own, by their udid */
  beside: Record<string, BesideState>;
  /** what the log holds since the launch */
  warned: number;
  failed: number;
}

export type LogLevel = 'info' | 'warn' | 'error';
export interface AppLog { n: number; at: number; level: LogLevel; text: string }

/** An app on the device. */
export interface InstalledApp { bundleId: string; name: string; version: string; own: boolean; running: boolean }

export type SimulatorAppAction =
  | { kind: 'look' | 'launch' | 'reload' | 'stop' | 'installed' | 'pick' | 'clearLog' | 'readLog' }
  | { kind: 'choose'; app?: string; configuration?: AppConfiguration; relaunch?: boolean }
  | { kind: 'open' | 'close' | 'uninstall'; bundleId: string }
  | { kind: 'install'; upload: string };

/** An app's identifier: letters, digits, dots, dashes and underscores, never an option of a command. */
export const BUNDLE_ID = /^[A-Za-z0-9][A-Za-z0-9._-]{0,254}$/;
/** An app dropped on the page: the folder its files were sent under (server/dropped-apps.ts). */
export const APP_UPLOAD = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;

/** The lines the page and the server keep. */
export const MAX_APP_LOGS = 1000;
/** Whether the code reloads without a build: a JavaScript app in Debug. */
export const reloadsCode = (app: FoundApp | undefined, configuration: AppConfiguration) => !!app && app.kind !== 'xcode' && app.kind !== 'gradle' && configuration === 'Debug';

/** The steps a launch may go through, in their order; some are skipped when there is nothing to do. */
export function launchSteps(app: FoundApp | undefined, configuration: AppConfiguration, android: boolean): AppStep[] {
  const script = app?.kind === 'expo' || app?.kind === 'react-native';
  return ['device', ...(script ? ['project' as const, ...(android ? [] : ['pods' as const])] : []), ...(reloadsCode(app, configuration) ? ['metro' as const] : []), 'compile', 'install', 'open'];
}

/** An estimate never says the launch is over: the launch does. */
const NEARLY = 0.97;

/** How far a launch is, from a past one like it: `left` in ms and `share` from 0 to 1, null when nothing tells; `late`: longer than that one. */
export function launchProgress({ since, usual }: Pick<SimulatorApp, 'since' | 'usual'>, now: number): { elapsed: number; left: number | null; share: number | null; late: boolean } {
  const elapsed = Math.max(0, now - since);
  if (!usual || usual.ms <= 0) return { elapsed, left: null, share: null, late: false };
  const late = elapsed > usual.ms;
  return { elapsed, left: late ? null : usual.ms - elapsed, share: Math.min(NEARLY, elapsed / usual.ms), late };
}
