// Which of the sessions' folders hold an app for a phone, iOS or Android: only those show the Simulator tab and get the simulator tool.
import { closeSync, openSync, readdirSync, readSync, type Dirent } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

/** how deep a project is looked for under the session's folder (a monorepo's apps/mobile/ios) */
const MAX_DEPTH = 3;
/** the folders read at most for one session: a huge tree is given up on, never walked */
const MAX_FOLDERS = 200;
const MAX_READ = 100_000;
/** an Android app's module, or the project around it */
const ANDROID_APP = /com\.android\.application|libs\.plugins\.android\.?[aA]pplication/;
const SKIPPED = new Set(['node_modules', 'Pods', 'DerivedData', 'build', 'dist', 'out', 'vendor', 'target']);
/** a folder is looked at again after this: an app may have been created there since */
const FRESH_MS = 60_000;

/** Only its start is read: a repository is not to be trusted with the server's time. */
function says(file: string, what: RegExp): boolean {
  let opened: number | undefined;
  try {
    opened = openSync(file, 'r');
    const start = Buffer.alloc(MAX_READ);
    return what.test(start.toString('utf8', 0, readSync(opened, start, 0, MAX_READ, 0)));
  } catch {
    return false;
  } finally {
    if (opened !== undefined) closeSync(opened);
  }
}

/**
 * Whether the folder holds an Xcode project, a Podfile, an Android app, or an Expo app (which has no Xcode project of its own until
 * built). Links are never followed: one could lead to an endless file, such as /dev/zero. Never the home folder: it is no project, and macOS asks the user before its Desktop and Documents are read.
 */
export function isIosProject(folder: string): boolean {
  if (path.resolve(folder) === os.homedir()) return false;
  let level = [folder];
  let read = 0;
  for (let depth = 0; depth <= MAX_DEPTH && level.length; depth++) {
    const next: string[] = [];
    for (const each of level) {
      if (++read > MAX_FOLDERS) return false;
      let entries: Dirent[];
      try { entries = readdirSync(each, { withFileTypes: true }); } catch { continue; }
      for (const entry of entries) {
        if (entry.isDirectory()) {
          if (/\.(?:xcodeproj|xcworkspace)$/.test(entry.name)) return true;
          if (!entry.name.startsWith('.') && !SKIPPED.has(entry.name)) next.push(path.join(each, entry.name));
        } else if (!entry.isFile()) continue;
        else if (entry.name === 'Podfile') return true;
        else if ((entry.name === 'app.json' || entry.name === 'package.json') && says(path.join(each, entry.name), /"expo"\s*:/)) return true;
        else if (/^build\.gradle(?:\.kts)?$/.test(entry.name) && says(path.join(each, entry.name), ANDROID_APP)) return true;
      }
    }
    level = next;
  }
  return false;
}

/** The iOS folders among those asked about, each looked at once a minute at most. */
export class IosProjects {
  private seen = new Map<string, { ios: boolean; at: number }>();
  private readonly look: (folder: string) => boolean;
  private readonly now: () => number;

  constructor(look: (folder: string) => boolean = isIosProject, now: () => number = Date.now) {
    this.look = look;
    this.now = now;
  }

  has(folder: string): boolean {
    const known = this.seen.get(folder);
    if (known && (known.ios || this.now() - known.at < FRESH_MS)) return known.ios;
    const ios = this.look(folder);
    this.seen.set(folder, { ios, at: this.now() });
    return ios;
  }

  among(folders: Iterable<string>): string[] {
    return [...new Set(folders)].filter((folder) => this.has(folder)).sort();
  }
}

export class SessionPlaces {
  private readonly places = new Map<string, string | null>();
  private readonly now: () => number;
  private lookedAt = -Infinity;

  constructor(now: () => number = Date.now) { this.now = now; }

  moved(sessionId: string, folder: string | null): boolean {
    const same = this.places.has(sessionId) && this.places.get(sessionId) === folder;
    if (same && this.now() - this.lookedAt < FRESH_MS) return false;
    this.places.set(sessionId, folder);
    this.lookedAt = this.now();
    return true;
  }

  forget(sessionId: string) { this.places.delete(sessionId); }
}
