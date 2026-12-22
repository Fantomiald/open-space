// Checkpoints: what a session's repository held at the end of each of its turns, kept as commits under
// refs/atrium/<session>/<n>, so the user can bring its files back to a turn ("Revenir ici"). Nothing the user sees
// in git moves: the commits are made through a temporary index (a copy of theirs), never on a branch, and a restore
// only writes and removes files of the working tree; HEAD, the index, the branches and the stashes stay as they were.
// The untracked files git does not ignore are kept too, up to a size; the ignored ones are never touched.
// Git runs without the repository's hooks and without signing, and not at all in a repository whose config names a
// filter (clean / smudge commands run on add and checkout), nor in the user's home folder or one that holds Atrium's
// data folder.
import { spawn } from 'node:child_process';
import { copyFile, lstat, mkdir, mkdtemp, realpath, rm, rmdir, stat, utimes, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { asArray, isJson } from './json.ts';

/** Checkpoints kept per session: older ones are pruned after each new one. */
export const CHECKPOINT_LIMIT = 50;
/** An untracked file larger than this is left out of a checkpoint (and so never written nor removed by a restore). */
export const UNTRACKED_SIZE_LIMIT = 8 * 1024 * 1024;
/** At most this many untracked files per checkpoint. */
export const UNTRACKED_COUNT_LIMIT = 5000;
/** At most this many bytes of untracked files per checkpoint, all of them together. */
export const UNTRACKED_TOTAL_LIMIT = 64 * 1024 * 1024;
/** Past this many bytes of modified tracked files, no checkpoint is kept: each one would copy them whole into `.git`. */
export const TRACKED_TOTAL_LIMIT = 32 * 1024 * 1024;
/**
 * Past this many bytes held by the checkpoints of a repository alone (all its sessions, compressed, what a branch, a tag
 * or a stash also holds not counted), the session that keeps one gives up its oldest ones, never the last.
 */
export const CHECKPOINT_TOTAL_LIMIT = 512 * 1024 * 1024;
/** The untracked files left out that a checkpoint names, at most: past it, it only says there were more. */
const SKIPPED_NAMED_LIMIT = 5000;
/** The mode git gives a submodule: a commit of another repository, never a file to write or remove. */
const SUBMODULE_MODE = '160000';
/** Where git looks for hooks: nowhere. */
const NO_HOOKS = process.platform === 'win32' ? 'NUL' : '/dev/null';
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

/** What a checkpoint stays out of (a repository that is the user's home folder, or that holds Atrium's data folder), and the size it stays under. */
export interface CheckpointGuard {
  home?: string;
  dataDir?: string;
  /** the bytes the checkpoints of a repository may hold; absent: CHECKPOINT_TOTAL_LIMIT */
  totalLimit?: number;
}

/** A restore that would overwrite or remove files the state before does not hold (ignored, too big, past the caps). */
export class RestoreBlocked extends Error {
  readonly paths: string[];

  constructor(paths: string[]) {
    super('files not kept in the way');
    this.paths = paths;
  }
}

/** The tracked files modified since the index weigh more than TRACKED_TOTAL_LIMIT: nothing is kept. */
export class CheckpointTooBig extends Error {
  constructor() {
    super('modified files too big');
  }
}

/** A restore that failed once it had begun: some files may be back and others not; `before` keeps them all as they were. */
export class RestoreInterrupted extends Error {
  readonly restored: Restored;

  constructor(restored: Restored, cause: unknown) {
    super(cause instanceof Error ? cause.message : String(cause), { cause });
    this.restored = restored;
  }
}

function git(cwd: string, args: readonly string[], options: GitOptions = {}): Promise<string> {
  return new Promise((resolve, reject) => {
    const child = spawn('git', ['-c', 'core.quotepath=off', '-c', 'core.fsmonitor=false', '-c', `core.hooksPath=${NO_HOOKS}`, '-c', 'commit.gpgSign=false', ...args], {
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
      else reject(Object.assign(new Error(Buffer.concat(err).toString('utf8').trim() || `git ${args[0]} exited with ${code}`), { exitCode: code }));
    });
    child.stdin.on('error', () => {});
    child.stdin.end(options.input ?? '');
  });
}

/** Whether a session's id can name refs (it always can for Atrium's ids; anything else is refused rather than escaped). */
export const validSessionId = (id: string) => /^[A-Za-z0-9][\w-]{0,99}$/.test(id);

const refOf = (sessionId: string, name: number | string) => `${NAMESPACE}/${sessionId}/${name}`;

/** The paths of a system: this one's, or Windows' in a test. */
type PathRules = Pick<typeof path, 'resolve' | 'sep'>;

/** A folder as git prints it (forward slashes, on Windows too), as this system writes it. */
export const nativeFolder = (printed: string, paths: PathRules = path) => paths.resolve(printed);

/** Where a file of the repository at `top` is on disk; null when its path leads outside. */
export function fileIn(top: string, file: string, paths: PathRules = path): string | null {
  const target = paths.resolve(top, file);
  return target.startsWith(top.endsWith(paths.sep) ? top : top + paths.sep) ? target : null;
}

/** The repository's root for a folder, or null outside any git repository. */
export async function repositoryOf(cwd: string): Promise<string | null> {
  return git(cwd, ['rev-parse', '--show-toplevel']).then((top) => (top.trim() ? nativeFolder(top.trim()) : null), () => null);
}

/** The config scopes that are the user's own, not the repository's. */
const USER_SCOPES: ReadonlySet<string> = new Set(['global', 'system']);

/**
 * Whether a config the repository controls (its own, its worktree's, what they include) names a filter: none means
 * exit 1. The user's global and system filters (git-lfs) are theirs, run in every repository anyway.
 */
async function namesFilters(top: string): Promise<boolean> {
  return git(top, ['config', '--show-scope', '--includes', '--get-regexp', String.raw`^filter\.`]).then(
    (found) => found.split('\n').some((line) => line.trim() !== '' && !USER_SCOPES.has(line.split('\t')[0] ?? '')),
    (error: { exitCode?: number }) => error.exitCode !== 1,
  );
}

const real = (folder: string) => realpath(folder).catch(() => path.resolve(folder));

/** Whether `inner` is `outer` or inside it. */
const within = (outer: string, inner: string) => {
  const relative = path.relative(outer, inner);
  return relative === '' || (!relative.startsWith('..') && !path.isAbsolute(relative));
};

/** Whether checkpoints may be kept in the repository at `top`: not the home folder, not around the data folder, no filter. */
async function checkpointable(top: string, guard: CheckpointGuard): Promise<boolean> {
  const root = await real(top);
  if (guard.home && root === await real(guard.home)) return false;
  if (guard.dataDir && within(root, await real(guard.dataDir))) return false;
  return !(await namesFilters(top));
}

/** What a checkpoint says of itself, in its commit's message. */
interface CheckpointNote {
  /** the repository's root it was made in: it is never restored in another (a worktree's, in its main checkout) */
  top: string;
  /** the untracked files that were there and it does not hold (too big, past the caps) */
  skipped: string[];
  /** more were left out than it names */
  more?: true;
}

const NOTE_TITLE = 'Atrium checkpoint';

/** The message of a checkpoint's commit: its note on one line of ASCII, whatever encoding git is told to write in. */
const noteMessage = (note: CheckpointNote) =>
  `${NOTE_TITLE}\n\n${JSON.stringify(note).replace(/[\u0080-\uffff]/g, (char) => `\\u${char.charCodeAt(0).toString(16).padStart(4, '0')}`)}\n`;

/** The note in a checkpoint's message; null when there is none to read. */
function parseNote(text: string): CheckpointNote | null {
  try {
    const raw: unknown = JSON.parse(text);
    if (!isJson(raw) || typeof raw.top !== 'string') return null;
    return { top: raw.top, skipped: asArray(raw.skipped).filter((file) => typeof file === 'string'), ...(raw.more === true ? { more: true as const } : {}) };
  } catch {
    return null;
  }
}

const noteOf = async (top: string, commit: string) => parseNote((await git(top, ['cat-file', 'commit', commit])).split(`\n\n${NOTE_TITLE}\n\n`)[1] ?? '');

/** A session's refs by their last name (a number, or CURRENT), each with whether it was made in the repository at `top`. */
async function sessionRefs(top: string, sessionId: string): Promise<Map<string, { own: boolean }>> {
  const refs = new Map<string, { own: boolean }>();
  let name = '';
  for (const line of (await git(top, ['for-each-ref', '--format=%(refname)%0a%(contents:body)', `${NAMESPACE}/${sessionId}/`])).split('\n')) {
    if (line.startsWith(`${NAMESPACE}/`)) {
      name = line.slice(line.lastIndexOf('/') + 1);
      refs.set(name, { own: false });
    } else if (line) refs.set(name, { own: parseNote(line)?.top === top });
  }
  return refs;
}

const numbersOf = (refs: ReadonlyMap<string, { own: boolean }>, own: boolean) =>
  [...refs].filter(([name, ref]) => /^\d+$/.test(name) && ref.own === own).map(([name]) => Number(name)).sort((a, b) => a - b);

/** The numbers of a session's checkpoints made in the repository at `top`, oldest first. */
export async function checkpointNumbers(top: string, sessionId: string): Promise<number[]> {
  return numbersOf(await sessionRefs(top, sessionId), true);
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

/** The untracked files git does not ignore: those small enough to keep, up to UNTRACKED_COUNT_LIMIT and UNTRACKED_TOTAL_LIMIT, and the others. */
async function untrackedFiles(top: string): Promise<{ kept: string[]; skipped: string[] }> {
  const listed = (await git(top, ['ls-files', '-z', '--others', '--exclude-standard'])).split('\0').filter(Boolean);
  const kept: string[] = [];
  const skipped: string[] = [];
  let total = 0;
  for (const file of listed) {
    if (kept.length >= UNTRACKED_COUNT_LIMIT) { skipped.push(file); continue; }
    const info = await lstat(path.join(top, file)).catch(() => null);
    if (!info || !(info.isSymbolicLink() || info.isFile())) continue;
    if (info.size > UNTRACKED_SIZE_LIMIT || total + info.size > UNTRACKED_TOTAL_LIMIT) { skipped.push(file); continue; }
    total += info.size;
    kept.push(file);
  }
  return { kept, skipped };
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

/** The bytes of the tracked files that differ from the index, as they are on disk. */
async function modifiedSize(top: string, env: Readonly<Record<string, string>>): Promise<number> {
  await git(top, ['update-index', '-q', '--refresh'], { env }).catch(() => '');
  const files = new Set((await git(top, ['diff-files', '-z', '--name-only', '--ignore-submodules'], { env })).split('\0').filter(Boolean));
  let total = 0;
  for (const file of files) {
    const info = await lstat(path.join(top, file)).catch(() => null);
    if (info?.isFile()) total += info.size;
  }
  return total;
}

/**
 * The tracked files the user told git not to look at (skip-worktree, assume-unchanged): what is on disk may be theirs
 * alone, and a checkpoint holds the index's version instead.
 */
async function hiddenFiles(top: string): Promise<Set<string>> {
  const listed = (await git(top, ['ls-files', '-v', '-z'])).split('\0').filter(Boolean);
  return new Set(listed.filter((entry) => entry[0] === 'S' || /[a-z]/.test(entry[0])).map((entry) => entry.slice(2)));
}

/** A commit of the working tree as it is now (tracked files, and the untracked ones kept), made without touching the user's index; throws CheckpointTooBig. */
async function commitWorkingTree(top: string, head: string | null): Promise<string> {
  const realIndex = path.resolve(top, (await git(top, ['rev-parse', '--git-path', 'index'])).trim());
  return withIndex(async (index) => {
    const env = { GIT_INDEX_FILE: index };
    const copied = await copyIndex(realIndex, index);
    if (!copied && head) await git(top, ['read-tree', head], { env });
    if (await modifiedSize(top, env) > TRACKED_TOTAL_LIMIT) throw new CheckpointTooBig();
    await git(top, ['add', '-u', '--', '.'], { env });
    const { kept: untracked, skipped } = await untrackedFiles(top);
    if (untracked.length) {
      const list = `${index}.paths`;
      await writeFile(list, `${untracked.join('\0')}\0`);
      await git(top, ['--literal-pathspecs', 'add', '--pathspec-from-file', list, '--pathspec-file-nul'], { env });
    }
    const tree = (await git(top, ['write-tree'], { env })).trim();
    const note: CheckpointNote = { top, skipped: skipped.slice(0, SKIPPED_NAMED_LIMIT), ...(skipped.length > SKIPPED_NAMED_LIMIT ? { more: true as const } : {}) };
    return (await git(top, ['commit-tree', tree, ...(head ? ['-p', head] : []), '-F', '-'], { env: IDENTITY, input: noteMessage(note) })).trim();
  });
}

interface Change {
  /** git's letter: A, M, D, T (another type) */
  status: string;
  file: string;
  /** the content on the side of `to` */
  blob: string;
  submodule: boolean;
}

/** Files that differ between two commits (or trees), by path relative to the root. */
async function differences(top: string, from: string, to: string): Promise<Change[]> {
  const fields = (await git(top, ['diff-tree', '-r', '-z', '--no-renames', '--raw', from, to])).split('\0');
  const start = fields.findIndex((field) => field.startsWith(':'));
  const found: Change[] = [];
  for (let at = start; at !== -1 && at + 1 < fields.length; at += 2) {
    const [oldMode, newMode, , blob, status] = fields[at].slice(1).split(' ');
    if (status) found.push({ status: status[0], file: fields[at + 1], blob, submodule: oldMode === SUBMODULE_MODE || newMode === SUBMODULE_MODE });
  }
  return found;
}

/** The bytes the commits `refs` name take on disk, without what a branch, a tag, a stash or HEAD also holds. */
async function sizeOf(top: string, refs: readonly string[]): Promise<number> {
  if (!refs.length) return 0;
  const size = await git(top, ['rev-list', '--objects', '--disk-usage', '--stdin', '--not', `--exclude=${NAMESPACE}/*`, '--all'], { input: `${refs.join('\n')}\n` });
  return Number(size.trim());
}

/** Those of a session's checkpoints (`numbers`, oldest first) that fit under `limit` with the others of the repository: the latest ones, one at least. */
async function fitting(top: string, sessionId: string, numbers: readonly number[], limit: number): Promise<readonly number[]> {
  const own = new Set(numbers.map((number) => refOf(sessionId, number)));
  const others = (await git(top, ['for-each-ref', '--format=%(refname)', `${NAMESPACE}/`])).split('\n').filter((ref) => ref && !own.has(ref));
  const fits = async (from: number) => await sizeOf(top, [...others, ...numbers.slice(from).map((number) => refOf(sessionId, number))]) <= limit;
  if (numbers.length < 2 || await fits(0)) return numbers;
  let low = 1;
  let high = numbers.length - 1;
  while (low < high) {
    const middle = Math.floor((low + high) / 2);
    if (await fits(middle)) high = middle;
    else low = middle + 1;
  }
  return numbers.slice(low);
}

/**
 * Keeps the last `keep` checkpoints of a session made in the repository at `top`, fewer when those of the repository
 * hold more than `totalLimit` bytes, deleting the older ones and those made in another folder; returns the oldest kept
 * (0: none).
 */
export async function pruneCheckpoints(top: string, sessionId: string, keep = CHECKPOINT_LIMIT, totalLimit = CHECKPOINT_TOTAL_LIMIT): Promise<number> {
  const refs = await sessionRefs(top, sessionId);
  const numbers = numbersOf(refs, true);
  const kept = await fitting(top, sessionId, numbers.slice(Math.max(0, numbers.length - keep)), totalLimit);
  const dropped = [...numbers.slice(0, numbers.length - kept.length), ...numbersOf(refs, false)];
  if (dropped.length) await git(top, ['update-ref', '--stdin'], { input: dropped.map((number) => `delete ${refOf(sessionId, number)}\n`).join('') });
  return kept[0] ?? 0;
}

/** A path as a disk that ignores case (macOS, Windows) compares it. */
const folded = (file: string) => file.normalize('NFC').toLowerCase();

/** The paths of a commit, by their folded name: two of them may differ by their case alone. */
function byFoldedName(files: Iterable<string>): Map<string, string[]> {
  const names = new Map<string, string[]>();
  for (const file of files) {
    const name = folded(file);
    const same = names.get(name);
    if (same) same.push(file);
    else names.set(name, [file]);
  }
  return names;
}

/** Whether two paths of the repository are one file on disk, told apart by their case alone. */
async function sameOnDisk(top: string, one: string, other: string): Promise<boolean> {
  const [first, second] = await Promise.all([one, other].map((file) => lstat(path.join(top, file), { bigint: true }).catch(() => null)));
  return !!first && !!second && first.dev === second.dev && first.ino === second.ino;
}

/** Whether one of the files `names` holds under another case is, on disk, the file at `file`. */
async function underAnotherCase(top: string, file: string, names: ReadonlyMap<string, readonly string[]>): Promise<boolean> {
  for (const other of names.get(folded(file)) ?? []) if (other !== file && await sameOnDisk(top, file, other)) return true;
  return false;
}

const filesOf = async (top: string, commit: string) => (await git(top, ['ls-tree', '-r', '-z', '--name-only', commit])).split('\0').filter(Boolean);

/** What is in the way of a restore: on disk, but not in the state before. `folder`: it is on the path of the file. */
interface Obstacle { step: string; folder: boolean; plain: boolean }

/**
 * The files a restore would write or remove whose path exists on disk while the state before (`current`) does not hold
 * it, a folder on their way included: files git ignores, untracked ones past the caps, `hidden` ones. A file it holds
 * under another case is not in the way: on a disk that ignores case, it answers to both names.
 */
async function obstacles(top: string, current: string, hidden: ReadonlySet<string>, files: readonly string[]): Promise<Map<string, Obstacle>> {
  const held = new Set((await filesOf(top, current)).filter((file) => !hidden.has(file)));
  const names = byFoldedName(held);
  const found = new Map<string, Obstacle>();
  for (const file of files) {
    const parts = file.split('/');
    for (let depth = 1; depth <= parts.length; depth++) {
      const step = parts.slice(0, depth).join('/');
      if (held.has(step)) continue;
      const info = await lstat(path.join(top, step)).catch(() => null);
      if (!info) break;
      if (!info.isDirectory() && await underAnotherCase(top, step, names)) continue;
      if (depth === parts.length || !info.isDirectory()) { found.set(file, { step, folder: depth < parts.length, plain: info.isFile() }); break; }
    }
  }
  return found;
}

/** Those of the changes whose file on disk already is what the restore would write. */
async function alreadyThere(top: string, changes: readonly Change[]): Promise<Set<string>> {
  const asked = changes.filter((change) => !change.file.includes('\n'));
  if (!asked.length) return new Set();
  const blobs = (await git(top, ['hash-object', '--stdin-paths'], { input: `${asked.map((change) => change.file).join('\n')}\n` })).split('\n');
  return new Set(asked.filter((change, index) => blobs[index] === change.blob).map((change) => change.file));
}

/** Those of `files` the .gitignore files of a commit ignore (and the user's own excludes), whatever the ones on disk say now. */
async function ignoredAt(top: string, commit: string, files: readonly string[]): Promise<Set<string>> {
  if (!files.length) return new Set();
  const rules = (await filesOf(top, commit)).filter((file) => path.posix.basename(file) === '.gitignore');
  const repository = (await git(top, ['rev-parse', '--absolute-git-dir'])).trim();
  return withIndex(async (index) => {
    const tree = path.join(path.dirname(index), 'tree');
    await mkdir(tree);
    if (rules.length) {
      await git(top, ['read-tree', commit], { env: { GIT_INDEX_FILE: index } });
      await git(top, ['checkout-index', '-f', `--prefix=${tree}/`, '-z', '--stdin'], { env: { GIT_INDEX_FILE: index }, input: `${rules.join('\0')}\0` });
    }
    const ignored = await git(tree, ['check-ignore', '--no-index', '-z', '--stdin'], { env: { GIT_DIR: repository, GIT_WORK_TREE: tree }, input: `${files.join('\0')}\0` })
      .catch((error: { exitCode?: number }) => { if (error.exitCode === 1) return ''; throw error; });
    return new Set(ignored.split('\0').filter(Boolean));
  });
}

/** Those of `files`, gone from `target`, that are on disk a file `target` still has under another case and that is not `written` again. */
async function keptUnderAnotherCase(top: string, target: string, files: readonly string[], written: ReadonlySet<string>): Promise<Set<string>> {
  if (!files.length) return new Set();
  const names = byFoldedName((await filesOf(top, target)).filter((file) => !written.has(file)));
  const found = new Set<string>();
  for (const file of files) if (await underAnotherCase(top, file, names)) found.add(file);
  return found;
}

/**
 * What a restore has to write and remove to go from the working tree (`current`, a commit of it) to `target`. Left as
 * they are: submodules, the files that were there at `target` without being kept (ignored then, or too big), those
 * already as they should be, the hidden ones missing on disk (a sparse checkout), and those `target` holds under another
 * case, on a disk that ignores it. Throws RestoreBlocked.
 */
async function restorePlan(top: string, current: string, target: string): Promise<{ written: string[]; removed: string[]; files: number }> {
  const hidden = await hiddenFiles(top);
  const changes: Change[] = [];
  for (const change of await differences(top, current, target)) {
    if (change.submodule || (hidden.has(change.file) && !(await lstat(path.join(top, change.file)).catch(() => null)))) continue;
    changes.push(change);
  }
  const gone = changes.filter((change) => change.status === 'D').map((change) => change.file);
  const note = await noteOf(top, target);
  const left = note?.more ? new Set(gone) : new Set([...(note?.skipped ?? []), ...await ignoredAt(top, target, gone)]);
  const wanted = changes.filter((change) => change.status !== 'D' || !left.has(change.file));
  const inTheWay = await obstacles(top, current, hidden, wanted.map((change) => change.file));
  const same = await alreadyThere(top, wanted.filter((change) => {
    const obstacle = inTheWay.get(change.file);
    return change.status !== 'D' && !!obstacle?.plain && !obstacle.folder;
  }));
  const blocked = new Set([...inTheWay].filter(([file]) => !same.has(file)).map(([, obstacle]) => obstacle.step));
  if (blocked.size) throw new RestoreBlocked([...blocked]);
  const written = new Set(wanted.filter((change) => change.status !== 'D' && !same.has(change.file)).map((change) => change.file));
  const recased = await keptUnderAnotherCase(top, target, wanted.filter((change) => change.status === 'D').map((change) => change.file), written);
  const kept = wanted.filter((change) => !same.has(change.file) && !recased.has(change.file));
  return {
    written: [...written],
    removed: kept.filter((change) => change.status === 'D' || change.status === 'T').map((change) => change.file),
    files: kept.length,
  };
}

/** Deletes every checkpoint of a session (it is switched off): their commits go with git's next gc. */
export async function dropCheckpoints(cwd: string, sessionId: string): Promise<void> {
  if (!validSessionId(sessionId)) return;
  const top = await repositoryOf(cwd);
  if (!top) return;
  const refs = (await git(top, ['for-each-ref', '--format=%(refname)', `${NAMESPACE}/${sessionId}/`])).split('\n').filter(Boolean);
  if (refs.length) await git(top, ['update-ref', '--stdin'], { input: refs.map((ref) => `delete ${ref}\n`).join('') });
}

/** Names `commit` the session's next checkpoint, past `floor` when it has none left (its thread may name older ones). */
async function record(top: string, sessionId: string, commit: string, head: string | null, keep: number, floor: () => Promise<number>, totalLimit?: number): Promise<Checkpoint> {
  const refs = await sessionRefs(top, sessionId);
  const known = [...numbersOf(refs, true), ...numbersOf(refs, false)];
  const before = (refs.get(CURRENT)?.own ? await resolveCommit(top, refOf(sessionId, CURRENT)) : null) ?? head ?? EMPTY_TREE;
  const files = (await differences(top, before, commit)).length;
  const number = (known.length ? Math.max(...known) : await floor()) + 1;
  await git(top, ['update-ref', '--stdin'], { input: `update ${refOf(sessionId, number)} ${commit}\nupdate ${refOf(sessionId, CURRENT)} ${commit}\n` });
  return { number, files, oldest: await pruneCheckpoints(top, sessionId, keep, totalLimit) };
}

const NO_FLOOR = () => Promise.resolve(0);

/**
 * Keeps what the session's repository holds now as its next checkpoint. Null when its folder is not in a git
 * repository, or in one where checkpoints are not kept (`guard`, a filter: checkpointable). `floor`: the highest number
 * its thread names, asked when none is left in the repository. Throws CheckpointTooBig.
 */
export async function takeCheckpoint(cwd: string, sessionId: string, keep = CHECKPOINT_LIMIT, guard: CheckpointGuard = {}, floor = NO_FLOOR): Promise<Checkpoint | null> {
  if (!validSessionId(sessionId)) return null;
  const top = await repositoryOf(cwd);
  if (!top || !(await checkpointable(top, guard))) return null;
  const head = await resolveCommit(top, 'HEAD');
  return record(top, sessionId, await commitWorkingTree(top, head), head, keep, floor, guard.totalLimit);
}

/** Removes a file and the folders it leaves empty, up to the repository's root. */
async function removeFile(top: string, file: string) {
  const target = fileIn(top, file);
  if (!target) return;
  await rm(target, { force: true });
  for (let folder = path.dirname(target); folder !== top && fileIn(top, folder); folder = path.dirname(folder)) {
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
 * there is removed (restorePlan says what is left alone). The state before is kept first as a new checkpoint. Throws
 * when the folder is not in a repository, checkpoints are not kept there ('checkpoints off'), the checkpoint is gone or
 * was made in another folder ('checkpoint elsewhere'), a file it would write or remove is not in the state before
 * (RestoreBlocked) or that state is too big to keep (CheckpointTooBig): nothing is written then. RestoreInterrupted
 * when it fails later.
 */
export async function restoreCheckpoint(cwd: string, sessionId: string, number: number, keep = CHECKPOINT_LIMIT, guard: CheckpointGuard = {}): Promise<Restored> {
  if (!validSessionId(sessionId) || !Number.isInteger(number) || number < 1) throw new Error('unknown checkpoint');
  const top = await repositoryOf(cwd);
  if (!top) throw new Error('not a git repository');
  if (!(await checkpointable(top, guard))) throw new Error('checkpoints off');
  const target = await resolveCommit(top, refOf(sessionId, number));
  if (!target) throw new Error('checkpoint gone');
  if ((await noteOf(top, target))?.top !== top) throw new Error('checkpoint elsewhere');
  const head = await resolveCommit(top, 'HEAD');
  const current = await commitWorkingTree(top, head);
  const { written, removed, files } = await restorePlan(top, current, target);
  const before = await record(top, sessionId, current, head, keep + 1, NO_FLOOR, guard.totalLimit);
  try {
    for (const file of removed) await removeFile(top, file);
    if (written.length) {
      await withIndex(async (index) => {
        const env = { GIT_INDEX_FILE: index };
        await git(top, ['read-tree', target], { env });
        await git(top, ['checkout-index', '-f', '-z', '--stdin'], { env, input: `${written.join('\0')}\0` });
      });
    }
    await git(top, ['update-ref', refOf(sessionId, CURRENT), target]);
    const oldest = await pruneCheckpoints(top, sessionId, keep, guard.totalLimit);
    return { before: { ...before, oldest }, files };
  } catch (error) {
    throw new RestoreInterrupted({ before, files }, error);
  }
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
