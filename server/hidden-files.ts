import { readdirSync, realpathSync } from 'node:fs';
import path from 'node:path';
import { isWithin } from './paths.ts';

/** The folders of OFFICE_DIR a session reads: the files the user sends and the mods (both --add-dir), the files kept for the thread. */
export const OPEN_FOLDERS: readonly string[] = ['uploads', 'mods', 'attachments'];

/** Open to the sessions, but not to the file explorer of a device without full access: the mobile app's updates, which a session publishes for the user, signed (mobile-updates.ts). */
const PUBLISHED_FOLDERS: readonly string[] = ['mobile-updates'];

/**
 * The added accounts' Claude Code folders (accounts.ts): a session on one is told its memory, plans, skills and kept tool
 * results by their paths there, so only who is signed in stays hidden (WRITTEN), in the accounts added later too.
 */
const ACCOUNTS = 'accounts';

const KEY_FILES: readonly string[] = [
  'secret', 'mcp-key', 'settings.json', 'apns.json', 'triggers.json', 'trigger-keys.json', 'mods-env.json', 'account-keys.json', 'messengers.json', 'push-vapid.json', 'devices.json', 'vault-keys.json', 'machines.json', 'tool-keys.json', 'connections.json',
];
const ACCOUNT_KEY_FILES: readonly string[] = ['accounts/*/.credentials.json*', 'accounts/*/.claude.json*', 'accounts/*/backups/.claude.json*'];

/** What Atrium writes in OFFICE_DIR at any time, hidden before it exists: a session started earlier must not reach it either. A `*` stands for any part of one name. */
const WRITTEN: readonly string[] = [
  ...KEY_FILES, ...ACCOUNT_KEY_FILES, 'browsers/', 'logs/', 'messenger-agent/', 'bin/', 'simulators.json', 'emulators.json', 'simulator-apps.json', 'simulator-launches.json', 'simulators-films/', 'emulators-films/',
];

/** The entries of a folder, a folder's name ending with "/"; none when it cannot be read. */
function entriesOf(folder: string): string[] {
  try { return readdirSync(folder, { withFileTypes: true }).map((entry) => (entry.isDirectory() ? `${entry.name}/` : entry.name)); } catch { return []; }
}

/** The real path of a folder, or the folder as given when it is not there yet. */
function realFolder(folder: string): string {
  try { return realpathSync(folder); } catch { return folder; }
}

const bothPaths = (dataDir: string) => [...new Set([path.resolve(dataDir), realFolder(dataDir)])];

/** Every entry of `dataDir` but OPEN_FOLDERS and PUBLISHED_FOLDERS (and, of ACCOUNTS, only what WRITTEN names), those found now and those Atrium writes later, under its path as given and its real one. */
export function hiddenPaths(dataDir: string): string[] {
  const names = [...new Set([...WRITTEN, ...entriesOf(dataDir)])].filter((name) => ![...OPEN_FOLDERS, ...PUBLISHED_FOLDERS, ACCOUNTS].includes(name.replace(/\/$/, '')));
  return bothPaths(dataDir).flatMap((folder) => names.map((name) => (name.endsWith('/') ? `${path.join(folder, name.slice(0, -1))}${path.sep}` : path.join(folder, name))));
}

export function keyPaths(dataDir: string): string[] {
  const names = [...KEY_FILES.flatMap((name) => [name, `${name}.*`]), ...ACCOUNT_KEY_FILES];
  return bothPaths(dataDir).flatMap((folder) => names.map((name) => path.join(folder, name)));
}

/** Whether a path is the one an entry names, its `*` as in Claude Code's rules (any part of one name). */
function named(entry: string, target: string): boolean {
  const pattern = entry.split('*').map((part) => part.replace(/[\\^$.|?+()[\]{}]/g, '\\$&')).join('[^/\\\\]*');
  return new RegExp(`^${pattern}$`).test(target);
}

/** Whether a path is one of `hidden` (hiddenPaths), or inside one of its folders; case aside, as the disks of a Mac and of Windows. */
export function isHiddenPath(file: string, hidden: readonly string[]): boolean {
  const target = path.resolve(file).toLowerCase();
  return hidden.some((each) => {
    const entry = path.resolve(each).toLowerCase();
    return each.endsWith(path.sep) ? isWithin(entry, target) : named(entry, target);
  });
}

/** Whether a real path is inside `dataDir` (a real path) but outside its OPEN_FOLDERS: what a device's file explorer never shows. Case aside on the disks of a Mac and of Windows, where a path written in other letters is the same file. */
export function inDataDir(real: string, dataDir: string, caseless = process.platform === 'darwin' || process.platform === 'win32'): boolean {
  const target = caseless ? real.toLowerCase() : real;
  const folder = caseless ? dataDir.toLowerCase() : dataDir;
  return isWithin(folder, target) && !OPEN_FOLDERS.some((open) => isWithin(path.join(folder, open), target));
}

export const closedToExplorer = (dataDir: string, keyFiles: readonly string[], fromDevice: boolean) => (real: string): boolean => (fromDevice ? inDataDir(real, dataDir) : isHiddenPath(real, keyFiles));
