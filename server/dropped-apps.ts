// An app (.app, a folder on the Mac) the user drops on the simulator: its files come one by one from the page, and are put
// back together in a folder of their own, gone once the app is installed.
import { existsSync, rmSync } from 'node:fs';
import { mkdir, mkdtemp, readdir, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { APP_UPLOAD } from '../shared/simulator-app.ts';

export const MAX_APP_BYTES = 1024 * 1024 * 1024;
const MAX_FILES = 20_000;
/** apps being sent at the same time */
const MAX_UPLOADS = 2;
const KEPT_MS = 10 * 60 * 1000;

interface Dropped { folder: Promise<string>; at?: string; bytes: number; files: number; timer: NodeJS.Timeout }

/** "Randos.app/Assets.car", "randos.apk": names only, under one .app or an .apk alone, never up nor absolute. */
export function droppedPath(raw: string): string[] | null {
  const parts = raw.split('/');
  const plain = parts.every((part) => part !== '' && part !== '.' && part !== '..' && part.length <= 255 && !/[\\\0]/.test(part));
  return plain && (parts.length === 1 ? parts[0].endsWith('.apk') : parts.length <= 40 && parts[0].endsWith('.app')) ? parts : null;
}

export class DroppedApps {
  private readonly dropped = new Map<string, Dropped>();

  /** Keeps a file of an app being sent; false when it is refused (its name, or an app too big). */
  async add(upload: string, name: string, bytes: Buffer): Promise<boolean> {
    const parts = droppedPath(name);
    if (!APP_UPLOAD.test(upload) || !parts) return false;
    let app = this.dropped.get(upload);
    if (!app) {
      if (this.dropped.size >= MAX_UPLOADS) return false;
      app = { folder: mkdtemp(path.join(os.tmpdir(), 'atrium-app-')), bytes: 0, files: 0, timer: setTimeout(() => { void this.drop(upload); }, KEPT_MS) };
      app.timer.unref();
      const made = app;
      void app.folder.then((folder) => { made.at = folder; });
      this.dropped.set(upload, app);
    }
    app.bytes += bytes.length;
    app.files++;
    if (app.bytes > MAX_APP_BYTES || app.files > MAX_FILES) { await this.drop(upload); return false; }
    const file = path.join(await app.folder, ...parts);
    if (this.dropped.get(upload) !== app) return false;
    await mkdir(path.dirname(file), { recursive: true });
    // the page cannot tell which files are programs: the app's own must be one for iOS to open it
    await writeFile(file, bytes, { mode: 0o755 });
    return true;
  }

  /** The app sent under this id, or null when it is not a whole one. */
  async path(upload: string): Promise<string | null> {
    const folder = await this.dropped.get(upload)?.folder;
    if (!folder) return null;
    const [name] = await readdir(folder);
    const app = name && path.join(folder, name);
    return app && (app.endsWith('.apk') || existsSync(path.join(app, 'Info.plist'))) ? app : null;
  }

  async drop(upload: string) {
    const app = this.dropped.get(upload);
    if (!app) return;
    this.dropped.delete(upload);
    clearTimeout(app.timer);
    await rm(await app.folder, { recursive: true, force: true });
  }

  /** Atrium stops: nothing half sent stays on the disk. */
  shutdown() {
    for (const app of this.dropped.values()) {
      clearTimeout(app.timer);
      if (app.at) rmSync(app.at, { recursive: true, force: true });
    }
    this.dropped.clear();
  }
}
