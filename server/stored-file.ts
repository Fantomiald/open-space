// The files of OFFICE_DIR that hold what cannot be made again (bots and their links, linked devices, settings): written
// whole or not at all, and never replaced when they cannot be read, but moved aside for the user to look at.
import { chmodSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import path from 'node:path';

/** Moves an unreadable file aside, to `<file>.corrupt-<time>`, so that the next write does not replace it; where it went, null when it could not be moved. */
export function setAside(file: string, now: number = Date.now()): string | null {
  const backup = `${file}.corrupt-${now}`;
  try {
    renameSync(file, backup);
    return backup;
  } catch {
    return null;
  }
}

/** The error a read gave: whether the file is simply not there yet. */
const missing = (error: unknown) => (error as NodeJS.ErrnoException | null)?.code === 'ENOENT';

/**
 * A stored JSON file, undefined when there is none. One that cannot be read or parsed, or whose content `valid` refuses,
 * is moved aside (setAside) and `log` told where: it reads as undefined, and what the next write puts there replaces nothing.
 */
export function readStoredJson(file: string, valid: (raw: unknown) => boolean, log: (message: string) => void): unknown {
  let text: string;
  try {
    text = readFileSync(file, 'utf8');
  } catch (error) {
    if (!missing(error)) log(`${path.basename(file)} cannot be read (${(error as Error).message}), moved to ${setAside(file) ?? 'nowhere'}`);
    return undefined;
  }
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    raw = undefined;
  }
  if (raw !== undefined && valid(raw)) return raw;
  log(`${path.basename(file)} is unreadable, moved to ${setAside(file) ?? 'nowhere'}`);
  return undefined;
}

/** Writes a file whole or not at all (a temporary file renamed over it), readable by the user's account only. */
export function writeWhole(file: string, text: string) {
  mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
  const temporary = `${file}.${process.pid}.tmp`;
  writeFileSync(temporary, text, { mode: 0o600 });
  chmodSync(temporary, 0o600);
  renameSync(temporary, file);
}
