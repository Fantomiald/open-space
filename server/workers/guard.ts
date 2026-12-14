// A review must not change the folder it reads. Open Space takes the folder's fingerprint before and after: when it
// moved, the report says so first. The chef may have written meanwhile, so it is a signal to check, not a proof.
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { lstat, readdir, readlink } from 'node:fs/promises';
import path from 'node:path';
import { pipeline } from 'node:stream/promises';
import { workerGit as git } from './git.ts';

/** The paths `git status --porcelain=v1 -z` lists; a rename or copy also gives its source, which is skipped. */
function statusPaths(status: string): string[] {
  const entries = status.split('\0');
  const paths: string[] = [];
  for (let index = 0; index < entries.length; index++) {
    const entry = entries[index];
    if (entry.length < 4) continue;
    paths.push(entry.slice(3));
    if (entry[0] === 'R' || entry[0] === 'C') index++;
  }
  return paths;
}

async function fileDigest(file: string): Promise<string> {
  try {
    const stats = await lstat(file);
    if (stats.isSymbolicLink()) return `link:${await readlink(file)}`;
    if (!stats.isFile()) return 'other';
    const hash = createHash('sha1');
    await pipeline(createReadStream(file), hash);
    return hash.digest('hex');
  } catch {
    return 'missing';
  }
}

/** The files that make git or an agent run a program: git's config, hooks and info, and each agent's settings folder. */
const CONTROL_ROOTS = ['.git/config', '.git/hooks', '.git/info', '.claude', '.codex', '.agents', '.gemini'];

/** Folders under a control root that hold work, not settings: the worktrees Open Space keeps, installed packages. */
const SKIPPED_FOLDERS = new Set(['.claude/worktrees', 'node_modules']);

const CONTROL_FILES_MAX = 2_000;

async function collectControlFiles(cwd: string, relative: string, found: Map<string, string>): Promise<void> {
  if (found.size >= CONTROL_FILES_MAX || SKIPPED_FOLDERS.has(relative) || SKIPPED_FOLDERS.has(path.posix.basename(relative))) return;
  const absolute = path.join(cwd, relative);
  const stats = await lstat(absolute).catch(() => undefined);
  if (!stats) return;
  if (!stats.isDirectory()) {
    found.set(relative, await fileDigest(absolute));
    return;
  }
  const names = await readdir(absolute).catch(() => []);
  for (const name of names.sort()) await collectControlFiles(cwd, path.posix.join(relative, name), found);
}

/** Each control file of the folder, by its relative path, with a digest of its content; at most `CONTROL_FILES_MAX`. */
export async function controlFiles(cwd: string): Promise<Map<string, string>> {
  const found = new Map<string, string>();
  for (const root of CONTROL_ROOTS) await collectControlFiles(cwd, root, found);
  return found;
}

/** The control files written, created or removed between two snapshots, sorted. */
export function changedControlFiles(before: Map<string, string>, after: Map<string, string>): string[] {
  const names = new Set([...before.keys(), ...after.keys()]);
  return [...names].filter((name) => before.get(name) !== after.get(name)).sort();
}

/** Whether a path a worker reported writing is a control file. */
export function isControlFile(file: string): boolean {
  const relative = file.replaceAll('\\', '/').replace(/^\.\//, '');
  return CONTROL_ROOTS.some((root) => relative === root || relative.startsWith(`${root}/`));
}

/** A hash of the folder's commit, its status and the content of every file that status lists; '' outside git. */
export async function folderFingerprint(cwd: string): Promise<string> {
  let head: string;
  let status: string;
  try {
    head = await git(cwd, ['rev-parse', '--verify', '-q', 'HEAD']).catch(() => '');
    status = await git(cwd, ['status', '--porcelain=v1', '-z', '--untracked-files=all']);
  } catch {
    return '';
  }
  const hash = createHash('sha256').update(head).update('\0').update(status);
  for (const name of statusPaths(status)) hash.update(`\0${name}\0${await fileDigest(path.join(cwd, name))}`);
  return hash.digest('hex');
}
