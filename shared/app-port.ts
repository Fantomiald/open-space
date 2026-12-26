// What the desktop app (desktop/main.ts) and its server say to each other: the app learns where to open the page, shows
// the notifications itself (its name, its icon, a click opens the session) and restarts on a new version when asked; it
// tells the server about that new version. It also seals and opens the values of the keys vault with safeStorage, which
// only the app's main process has. The server's side is server/src/keys/app_port.rs.
import type { AppUpdate } from './protocol.ts';

/** The cap of the light picture (server/src/simulators/host.rs), in Mb/s: a map being dragged weighs 0.2 MB/s instead of 2.1 (measured on iOS 27.3). */
const LIGHT_MBPS = 2;

/** What the process of the iOS simulators gets of the environment: enough for `xcrun`, none of the user's keys; `light`: serve-sim's cap on its video, in Mb/s. */
export const hostEnvironment = (source: Readonly<Record<string, string | undefined>>, light = false): Record<string, string | undefined> =>
  Object.fromEntries(['PATH', 'HOME', 'USER', 'TMPDIR', 'LANG', 'DEVELOPER_DIR'].flatMap((name) => (source[name] === undefined ? [] : [[name, source[name]]])).concat(light ? [['SERVE_SIM_MAX_BITRATE', String(LIGHT_MBPS)]] : []));

const DICTATION_VARIABLES = ['PATH', 'HOME', 'USERPROFILE', 'TMPDIR', 'TEMP', 'TMP', 'SystemRoot', 'LANG'];

/** What the process of the dictation gets of the environment (server/src/dictation/): none of the user's keys. */
export const dictationEnvironment = (source: Readonly<Record<string, string | undefined>>, model: string): Record<string, string | undefined> => ({
  ...Object.fromEntries(DICTATION_VARIABLES.flatMap((name) => (source[name] === undefined ? [] : [[name, source[name]]]))),
  DICTATION_MODEL: model,
});

/** From the server to the app. */
export type AppMessage =
  | { t: 'ready'; link: string }
  | { t: 'notify'; title: string; body: string; sessionId: string }
  | { t: 'restart' }
  /** how many sessions work, and whether that keeps the computer awake */
  | { t: 'host'; working: number; awake: boolean }
  | { t: 'check' }
  | { t: 'seal'; id: number; text: string }
  | { t: 'open'; id: number; sealed: string[] }
  /** starts or stops the process that shows the iOS simulators (desktop/simulator-host.mjs); `light`: the one of the light picture; `id`: which start, given back in what is told of it */
  | { t: 'simulatorHost'; id: number; light: boolean; on: boolean }
  /** starts or stops the process that hears the speech (desktop/dictation-host.mjs), its model in the folder `model` */
  | { t: 'dictationHost'; id: number; model: string; on: boolean };

/** From the app to the server: `sealed` in base64, null when sealing failed; `texts` null where a value could not be opened. */
export type AppNews =
  | { t: 'update'; update: AppUpdate }
  | { t: 'shutdown' }
  | { t: 'sealed'; id: number; sealed: string | null }
  | { t: 'opened'; id: number; texts: (string | null)[] }
  /** where that process listens; null once it stopped on its own */
  | { t: 'simulatorHost'; id: number; light: boolean; address: string | null }
  | { t: 'dictationHost'; id: number; address: string | null };
