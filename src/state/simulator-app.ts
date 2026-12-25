// The app of a session's folder on its simulator (SimulatorApp.tsx): its log, and an app dropped on the screen. Pure functions.
import { type AppLog, type LogLevel, MAX_APP_LOGS, type SimulatorApp } from '../../shared/simulator-app.ts';

/** The lines known with those just told: a line sent again (its level known better) takes its own place. */
export function mergeLogs(known: readonly AppLog[], told: readonly AppLog[]): AppLog[] {
  const again = new Map(told.map((entry) => [entry.n, entry]));
  const kept = known.map((entry) => {
    const newer = again.get(entry.n);
    if (newer) again.delete(entry.n);
    return newer ?? entry;
  });
  return [...kept, ...again.values()].slice(-MAX_APP_LOGS);
}

export type LogFilter = 'all' | Exclude<LogLevel, 'info'>;

/** The lines of a level that hold what is searched, whatever its case. */
export function shownLogs(entries: readonly AppLog[], filter: LogFilter, query: string): AppLog[] {
  const wanted = query.trim().toLowerCase();
  return entries.filter((entry) => (filter === 'all' || entry.level === filter) && entry.text.toLowerCase().includes(wanted));
}

const TEN_SECONDS = 10;
const HALF_MINUTE = 30;

/** The time left as an estimate deserves, in seconds: to the half minute, to ten seconds under a minute, and counted down over the last ten. */
export function roundLeft(ms: number): number {
  const seconds = ms / 1000;
  if (seconds <= TEN_SECONDS) return Math.max(1, Math.ceil(seconds));
  return seconds < 55 ? Math.ceil(seconds / TEN_SECONDS) * TEN_SECONDS : Math.max(2, Math.round(seconds / HALF_MINUTE)) * HALF_MINUTE;
}

const MAX_TOLD = 10;
const MAX_TEXT = 4000;

/** What went wrong, for the session to read: the compiler's errors, else the end of what the step printed, else the log's errors. */
export function troubleOf(app: Pick<SimulatorApp, 'phase' | 'errors' | 'output'>, logs: readonly AppLog[]): string {
  if (app.phase === 'failed' && app.errors.length) {
    const told = app.errors.slice(0, MAX_TOLD).map((error) => `${error.file ? `${error.file}${error.line ? `:${error.line}` : ''} ` : ''}${error.message}`);
    return told.join('\n').slice(0, MAX_TEXT);
  }
  const errors = logs.filter((entry) => entry.level === 'error').slice(-MAX_TOLD).map((entry) => entry.text).join('\n');
  const text = app.phase === 'failed' ? app.output : errors || app.output;
  return text.trim().slice(-MAX_TEXT);
}

/** Files are dragged over the page: whether one may be an app (a folder, which has no type), rather than a picture for the message. */
/** An app of the Mac is a folder, which has no type; an Android one has its own, where the browser knows it. */
export const isAppType = (type: string) => type === '' || type === 'application/vnd.android.package-archive';
export const mayHoldApp = (items: Iterable<{ kind: string; type: string }>) => [...items].some((item) => item.kind === 'file' && isAppType(item.type));

export interface Dropped { isDirectory: boolean; isFile: boolean; name: string }
interface DroppedFolder extends Dropped { createReader(): { readEntries(done: (entries: Dropped[]) => void, failed: (error: unknown) => void): void } }
interface DroppedFile extends Dropped { file(done: (file: File) => void, failed: (error: unknown) => void): void }

/** Every file of a dropped app, with its path from the app's own folder: "Randos.app/Info.plist". A folder is read a part at a time, until an empty one. */
export async function filesOf(entry: Dropped, above = ''): Promise<{ path: string; file: File }[]> {
  const path = `${above}${entry.name}`;
  if (entry.isFile) return [{ path, file: await new Promise<File>((done, failed) => (entry as DroppedFile).file(done, failed)) }];
  const reader = (entry as DroppedFolder).createReader();
  const found: { path: string; file: File }[] = [];
  for (;;) {
    const part = await new Promise<Dropped[]>((done, failed) => reader.readEntries(done, failed));
    if (!part.length) return found;
    for (const each of part) found.push(...await filesOf(each, `${path}/`));
  }
}
