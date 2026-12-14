// A review must not change the folder it reads. Open Space takes the folder's fingerprint before and after: when it
// moved, the report says so first. The chef may have written meanwhile, so it is a signal to check, not a proof.
import { execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { lstat, readlink } from 'node:fs/promises';
import path from 'node:path';
import { pipeline } from 'node:stream/promises';
import { promisify } from 'node:util';

const runFile = promisify(execFile);

const GIT_MAX_BUFFER = 10 * 1024 * 1024;

const git = async (cwd: string, args: string[]) => (await runFile('git', args, { cwd, maxBuffer: GIT_MAX_BUFFER, encoding: 'utf8', windowsHide: true })).stdout;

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
