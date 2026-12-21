// Checkpoints: what a session's repository held at the end of each of its turns, kept as commits under
// refs/atrium/<session>/<n>, so the user can bring its files back to a turn ("Revenir ici"). Nothing the user sees
// in git moves: the commits are made through a temporary index (a copy of theirs), never on a branch, and a restore
// only writes and removes files of the working tree; HEAD, the index, the branches and the stashes stay as they were.
// The untracked files git does not ignore are kept too, up to a size; the ignored ones are never touched.
import { spawn } from 'node:child_process';
import { copyFile, lstat, mkdtemp, rm, rmdir, stat, utimes, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';

/** Checkpoints kept per session: older ones are pruned after each new one. */
export const CHECKPOINT_LIMIT = 50;
/** An untracked file larger than this is left out of a checkpoint (and so never written nor removed by a restore). */
export const UNTRACKED_SIZE_LIMIT = 8 * 1024 * 1024;
/** At most this many untracked files per checkpoint. */
export const UNTRACKED_COUNT_LIMIT = 5000;
/** Git's empty tree: what a repository without any commit is compared with. */
const EMPTY_TREE = '4b825dc642cb6eb9a060e54bf8d69288fbee4904';
const NAMESPACE = 'refs/atrium';
/** The ref that holds what the working tree is known to be now: what the next checkpoint counts its files against. */
const CURRENT = 'current';
const IDENTITY = { GIT_AUTHOR_NAME: 'Atrium', GIT_AUTHOR_EMAIL: 'atrium@localhost', GIT_COMMITTER_NAME: 'Atrium', GIT_COMMITTER_EMAIL: 'atrium@localhost' };

export interface Checkpoint {
  /** its number in the session, from 1 */
  number: number;
  /** files that differ from the state before (the last checkpoint or restore, else the last commit) */
  files: number;
  /** the oldest checkpoint of the session still kept */
  oldest: number;
}

interface GitOptions { env?: Readonly<Record<string, string>>; input?: string }

function git(cwd: string, args: readonly string[], options: GitOptions = {}): Promise<string> {
  return new Promise((resolve, reject) => {
    const child = spawn('git', ['-c', 'core.quotepath=off', '-c', 'core.fsmonitor=false', ...args], {
      cwd,
      env: { ...process.env, GIT_OPTIONAL_LOCKS: '0', LC_ALL: 'C', GIT_TERMINAL_PROMPT: '0', ...options.env },
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    const out: Buffer[] = [];
    const err: Buffer[] = [];
    const timer = setTimeout(() => child.kill('SIGKILL'), 60_000);
    child.stdout.on('data', (chunk: Buffer) => out.push(chunk));
    child.stderr.on('data', (chunk: Buffer) => err.push(chunk));
    child.on('error', (error) => { clearTimeout(timer); reject(error); });
    child.on('close', (code) => {
      clearTimeout(timer);
      if (code === 0) resolve(Buffer.concat(out).toString('utf8'));
      else reject(new Error(Buffer.concat(err).toString('utf8').trim() || `git ${args[0]} exited with ${code}`));
    });
    child.stdin.on('error', () => {});
    child.stdin.end(options.input ?? '');
  });
}

/** Whether a session's id can name refs (it always can for Atrium's ids; anything else is refused rather than escaped). */
export const validSessionId = (id: string) => /^[A-Za-z0-9][\w-]{0,99}$/.test(id);

const refOf = (sessionId: string, name: number | string) => `${NAMESPACE}/${sessionId}/${name}`;

/** The repository's root for a folder, or null outside any git repository. */
export async function repositoryOf(cwd: string): Promise<string | null> {
  return git(cwd, ['rev-parse', '--show-toplevel']).then((top) => top.trim() || null, () => null);
}

/** The numbers of a session's checkpoints, oldest first. */
export async function checkpointNumbers(top: string, sessionId: string): Promise<number[]> {
  const listed = await git(top, ['for-each-ref', '--format=%(refname)', `${NAMESPACE}/${sessionId}/`]);
  return listed.split('\n').map((ref) => ref.slice(ref.lastIndexOf('/') + 1)).filter((name) => /^\d+$/.test(name)).map(Number).sort((a, b) => a - b);
}

const resolveCommit = (top: string, ref: string) => git(top, ['rev-parse', '--verify', '--quiet', `${ref}^{commit}`]).then((sha) => sha.trim() || null, () => null);

/** Runs `work` with a temporary index file, removed after. */
async function withIndex<T>(work: (index: string) => Promise<T>): Promise<T> {
  const folder = await mkdtemp(path.join(tmpdir(), 'atrium-checkpoint-'));
  try {
    return await work(path.join(folder, 'index'));
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
}

/** The untracked files git does not ignore, small enough to keep. */
async function keptUntracked(top: string): Promise<string[]> {
  const listed = (await git(top, ['ls-files', '-z', '--others', '--exclude-standard'])).split('\0').filter(Boolean);
  const kept: string[] = [];
  for (const file of listed) {
    if (kept.length >= UNTRACKED_COUNT_LIMIT) break;
    const info = await lstat(path.join(top, file)).catch(() => null);
    if (info && (info.isSymbolicLink() || (info.isFile() && info.size <= UNTRACKED_SIZE_LIMIT))) kept.push(file);
  }
  return kept;
}

/**
 * A copy of the user's index that keeps its modification time: git trusts the cached file times only when they are
 * older than the index itself, so a copy dated now would hide a file changed in the same second (racy git).
 */
async function copyIndex(from: string, to: string): Promise<boolean> {
  try {
    await copyFile(from, to);
    const { atime, mtime } = await stat(from);
    await utimes(to, atime, mtime);
    return true;
  } catch {
    return false;
  }
}

/** A commit of the working tree as it is now (tracked files, and the untracked ones kept), made without touching the user's index. */
async function commitWorkingTree(top: string, head: string | null): Promise<string> {
  const realIndex = path.resolve(top, (await git(top, ['rev-parse', '--git-path', 'index'])).trim());
  return withIndex(async (index) => {
    const env = { GIT_INDEX_FILE: index };
    const copied = await copyIndex(realIndex, index);
    if (!copied && head) await git(top, ['read-tree', head], { env });
    await git(top, ['add', '-u', '--', '.'], { env });
    const untracked = await keptUntracked(top);
    if (untracked.length) {
      const list = `${index}.paths`;
      await writeFile(list, `${untracked.join('\0')}\0`);
      await git(top, ['--literal-pathspecs', 'add', '--pathspec-from-file', list, '--pathspec-file-nul'], { env });
    }
    const tree = (await git(top, ['write-tree'], { env })).trim();
    return (await git(top, ['commit-tree', tree, ...(head ? ['-p', head] : []), '-m', 'Atrium checkpoint'], { env: IDENTITY })).trim();
  });
}

/** Files that differ between two commits (or trees), by status letter and path relative to the root. */
async function differences(top: string, from: string, to: string): Promise<{ status: string; file: string }[]> {
  const fields = (await git(top, ['diff-tree', '-r', '-z', '--no-renames', '--name-status', from, to])).split('\0');
  const found: { status: string; file: string }[] = [];
  for (let at = 0; at + 1 < fields.length; at += 2) if (fields[at]) found.push({ status: fields[at], file: fields[at + 1] });
  return found;
}

/** Keeps the last `keep` checkpoints of a session, deleting the older ones; returns the oldest kept (0: none). */
export async function pruneCheckpoints(top: string, sessionId: string, keep = CHECKPOINT_LIMIT): Promise<number> {
  const numbers = await checkpointNumbers(top, sessionId);
  const dropped = numbers.slice(0, Math.max(0, numbers.length - keep));
  if (dropped.length) await git(top, ['update-ref', '--stdin'], { input: dropped.map((number) => `delete ${refOf(sessionId, number)}\n`).join('') });
  return numbers[dropped.length] ?? 0;
}

/** Deletes every checkpoint of a session (it is switched off): their commits go with git's next gc. */
export async function dropCheckpoints(cwd: string, sessionId: string): Promise<void> {
  if (!validSessionId(sessionId)) return;
  const top = await repositoryOf(cwd);
  if (!top) return;
  const refs = (await git(top, ['for-each-ref', '--format=%(refname)', `${NAMESPACE}/${sessionId}/`])).split('\n').filter(Boolean);
  if (refs.length) await git(top, ['update-ref', '--stdin'], { input: refs.map((ref) => `delete ${ref}\n`).join('') });
}

/**
 * Keeps what the session's repository holds now as its next checkpoint. Null when its folder is not in a git
 * repository (no checkpoint there).
 */
export async function takeCheckpoint(cwd: string, sessionId: string, keep = CHECKPOINT_LIMIT): Promise<Checkpoint | null> {
  if (!validSessionId(sessionId)) return null;
  const top = await repositoryOf(cwd);
  if (!top) return null;
  const head = await resolveCommit(top, 'HEAD');
  const commit = await commitWorkingTree(top, head);
  const before = (await resolveCommit(top, refOf(sessionId, CURRENT))) ?? head ?? EMPTY_TREE;
  const files = (await differences(top, before, commit)).length;
  const number = ((await checkpointNumbers(top, sessionId)).at(-1) ?? 0) + 1;
  await git(top, ['update-ref', '--stdin'], { input: `update ${refOf(sessionId, number)} ${commit}\nupdate ${refOf(sessionId, CURRENT)} ${commit}\n` });
  const oldest = await pruneCheckpoints(top, sessionId, keep);
  return { number, files, oldest };
}

/** Removes a file and the folders it leaves empty, up to the repository's root. */
async function removeFile(top: string, file: string) {
  const target = path.resolve(top, file);
  if (!target.startsWith(top + path.sep)) return;
  await rm(target, { force: true });
  for (let folder = path.dirname(target); folder.startsWith(top + path.sep); folder = path.dirname(folder)) {
    if (!(await rmdir(folder).then(() => true, () => false))) break;
  }
}

export interface Restored {
  /** the checkpoint of the files as they were just before (to come back to them) */
  before: Checkpoint;
  /** files written or removed */
  files: number;
}

/**
 * Brings the files of the session's repository back to checkpoint `number`: what differs is written back, what was not
 * there is removed. The state before is kept first as a new checkpoint. Throws when the folder is not in a repository
 * or the checkpoint is gone.
 */
export async function restoreCheckpoint(cwd: string, sessionId: string, number: number, keep = CHECKPOINT_LIMIT): Promise<Restored> {
  if (!validSessionId(sessionId) || !Number.isInteger(number) || number < 1) throw new Error('unknown checkpoint');
  const top = await repositoryOf(cwd);
  if (!top) throw new Error('not a git repository');
  const target = await resolveCommit(top, refOf(sessionId, number));
  if (!target) throw new Error('checkpoint gone');
  const before = await takeCheckpoint(cwd, sessionId, keep + 1);
  if (!before) throw new Error('not a git repository');
  const current = await resolveCommit(top, refOf(sessionId, before.number));
  const changed = await differences(top, current ?? EMPTY_TREE, target);
  const written = changed.filter((change) => change.status !== 'D').map((change) => change.file);
  const removed = changed.filter((change) => change.status === 'D' || change.status === 'T').map((change) => change.file);
  for (const file of removed) await removeFile(top, file);
  if (written.length) {
    await withIndex(async (index) => {
      const env = { GIT_INDEX_FILE: index };
      await git(top, ['read-tree', target], { env });
      await git(top, ['checkout-index', '-f', '-z', '--stdin'], { env, input: `${written.join('\0')}\0` });
    });
  }
  await git(top, ['update-ref', refOf(sessionId, CURRENT), target]);
  const oldest = await pruneCheckpoints(top, sessionId, keep);
  return { before: { ...before, oldest }, files: changed.length };
}

const queues = new Map<string, Promise<unknown>>();

/** Runs the checkpoint work of one session one after the other (a turn's checkpoint, a restore, the drop when it goes). */
export function inTurn<T>(sessionId: string, work: () => Promise<T>): Promise<T> {
  const previous = queues.get(sessionId) ?? Promise.resolve();
  const next = previous.then(work, work);
  const settled = next.catch(() => undefined);
  queues.set(sessionId, settled);
  void settled.then(() => { if (queues.get(sessionId) === settled) queues.delete(sessionId); });
  return next;
}
