// Notifications when a session needs the user and no tab of Open Space is in front: shown by the desktop app when
// the bridge runs inside it (desktop/main.ts), on macOS and Windows, or on macOS when the applet runs
// (scripts/macos-app.py), so they carry its name and icon and a click opens that session; otherwise on macOS by
// osascript itself. Elsewhere, only through the app.
import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { withoutFormats } from '../shared/plain-formats.ts';
import type { AttentionKind, SessionInfo } from '../shared/protocol.ts';
import { appPort } from './app-port.ts';
import { st } from './i18n/index.ts';

const APP = path.join(os.homedir(), 'Applications', 'Open Space.app');
const APP_ID = 'local.open-space';

/** The words of a notification: who and what, then what they said or ask (shortened). */
export function notificationText(session: SessionInfo, kind: AttentionKind): { title: string; body: string } {
  const asked = session.permissions[0];
  const body = kind === 'error' ? session.error ?? ''
    : kind === 'finished' ? withoutFormats(session.lastMessage)
      : asked?.questions?.[0]?.question ?? asked?.detail ?? '';
  return { title: `${session.title || session.name} ${st.notifier[kind]}`, body: body.replace(/\s+/g, ' ').trim().slice(0, 180) };
}

// the texts go as arguments, never inside the script, so nothing in them can be read as AppleScript; an app built
// before it could show notifications refuses showNotification, and osascript shows it instead
const VIA_APP = [
  'on run argv',
  '  try',
  `    if application id "${APP_ID}" is running then`,
  `      tell application id "${APP_ID}" to showNotification(item 1 of argv, item 2 of argv, item 3 of argv)`,
  '      return',
  '    end if',
  '  end try',
  '  display notification (item 2 of argv) with title (item 1 of argv)',
  'end run',
];
const PLAIN = ['on run argv', '  display notification (item 2 of argv) with title (item 1 of argv)', 'end run'];

export function notify(session: SessionInfo, kind: AttentionKind, log: (message: string, error?: unknown) => void) {
  const { title, body } = notificationText(session, kind);
  notifyText(title, body, log, session.id);
}

/** How a notice of Atrium reaches the user at this computer: a page in front shows it itself, else the desktop does. */
export interface Desk { pageInFront: boolean; toast: (text: string) => void; banner: (title: string, body: string) => void }

/** Tells the user at this computer: a toast in the page in front, under the title when the text does not name it, else a notification of the desktop. */
export function tellDesk(title: string, text: string, desk: Desk) {
  if (desk.pageInFront) desk.toast(text.includes(title) ? text : `${title}: ${text}`);
  else desk.banner(title, text);
}

/** A notification of the desktop, about a session (a click opens it) or about Open Space itself (`sessionId` ''). */
export function notifyText(title: string, body: string, log: (message: string, error?: unknown) => void, sessionId = '') {
  if (appPort) { appPort.postMessage({ t: 'notify', title, body, sessionId }); return; }
  if (process.platform !== 'darwin') return;
  const script = existsSync(APP) ? VIA_APP : PLAIN;
  execFile('/usr/bin/osascript', [...script.flatMap((line) => ['-e', line]), title, body, sessionId], { timeout: 10_000 }, (error) => {
    if (error) log('notification failed', error);
  });
}
