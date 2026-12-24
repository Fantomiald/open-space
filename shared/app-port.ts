// What the desktop app (desktop/main.ts) and its server say to each other: the app learns where to open the page, shows
// the notifications itself (its name, its icon, a click opens the session) and restarts on a new version when asked; it
// tells the server about that new version. It also seals and opens the values of the keys vault with safeStorage, which
// only the app's main process has. The server's side is server-rs/src/keys/app_port.rs.
import type { AppUpdate } from './protocol.ts';

/** From the server to the app. */
export type AppMessage =
  | { t: 'ready'; link: string }
  | { t: 'notify'; title: string; body: string; sessionId: string }
  | { t: 'restart' }
  | { t: 'check' }
  | { t: 'seal'; id: number; text: string }
  | { t: 'open'; id: number; sealed: string[] };

/** From the app to the server: `sealed` in base64, null when sealing failed; `texts` null where a value could not be opened. */
export type AppNews =
  | { t: 'update'; update: AppUpdate }
  | { t: 'shutdown' }
  | { t: 'sealed'; id: number; sealed: string | null }
  | { t: 'opened'; id: number; texts: (string | null)[] };
