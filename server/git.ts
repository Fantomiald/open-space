// The repositories a session works in, for the Git panel: what is not committed (its own files apart from the others),
// the branch's commits, how far it is from its base, and what the user does there: commit the files they ticked, push,
// take the base in, put a file back. Nothing here is asked of an agent: a click runs git itself, never with --force.
import { execFile } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdir, readFile, realpath, rm, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import type { GitAction, GitCommit, GitFile, GitFileStatus, GitOperation, GitOutcome, GitRange, GitRepo } from '../shared/git.ts';
import { existsSync } from 'node:fs';
import { parseNumstat, PATCH_LIMIT, splitPatch, untracked } from './changes.ts';
import { parseRemote } from './forges.ts';
import { st } from './i18n/index.ts';

const READ_TIMEOUT_MS = 15_000;
/** a commit runs the repository's hooks (a lint, the tests) */
const HOOKS_TIMEOUT_MS = 10 * 60_000;
const NETWORK_TIMEOUT_MS = 2 * 60_000;
const FILE_LIMIT = 300;
const TOTAL_LIMIT = 900 * 1024;
const COMMIT_LIMIT = 50;
const OUTPUT_LINES = 40;
const REMEMBERED_MS = 30_000;
const UNDO_LIMIT = 30;
const UNDO_BYTES = 20 * 1024 * 1024;
const EMPTY_TREE = '4b825dc642cb6eb9a060e54bf8d69288fbee4904';
const SHA = /^[0-9a-f]{7,64}$/;

export interface GitResult { code: number; stdout: string; stderr: string }
interface RunOptions { input?: string; timeout?: number; writes?: boolean }

/** Runs git without a shell; never rejects, never prompts. A path is always taken as written, never as a pattern. */
export const runGit = (cwd: string, args: readonly string[], { input, timeout = READ_TIMEOUT_MS, writes = false }: RunOptions = {}): Promise<GitResult> => new Promise((resolve) => {
  const child = execFile('git', ['-c', 'core.quotepath=off', '-c', 'core.fsmonitor=false', ...args], {
    cwd, timeout, maxBuffer: 32 * 1024 * 1024,
    env: { ...process.env, LC_ALL: 'C', GIT_TERMINAL_PROMPT: '0', GIT_LITERAL_PATHSPECS: '1', GIT_EDITOR: 'true', ...(writes ? {} : { GIT_OPTIONAL_LOCKS: '0' }) },
  }, (error, stdout, stderr) => resolve({ code: !error ? 0 : typeof error.code === 'number' ? error.code : 1, stdout: String(stdout), stderr: String(stderr) }));
  if (input !== undefined) { child.stdin?.on('error', () => {}); child.stdin?.end(input); }
});

const read = async (cwd: string, args: readonly string[]) => { const result = await runGit(cwd, args); return result.code === 0 ? result.stdout : null; };
const count = (text: string | null) => Number.parseInt(text?.trim() ?? '', 10) || 0;
const lines = (text: string | null) => (text ?? '').split('\n').filter(Boolean);
const fields = (text: string | null) => (text ?? '').split('\0').filter(Boolean);

/** A read that hardly ever changes, kept for a short while: a panel asks it for every folder and every file. */
function remembered<T>(work: (key: string) => Promise<T>): (key: string) => Promise<T> {
  const kept = new Map<string, { at: number; answer: Promise<T> }>();
  return (key) => {
    const known = kept.get(key);
    if (known && Date.now() - known.at < REMEMBERED_MS) return known.answer;
    if (kept.size > 500) kept.clear();
    const answer = work(key);
    kept.set(key, { at: Date.now(), answer });
    return answer;
  };
}

/** What a refused command said, its last lines, without the colours of a hook. */
export function lastWords(result: GitResult): string {
  const colours = new RegExp(`${String.fromCharCode(27)}\\[[\\d;]*[A-Za-z]`, 'g');
  return `${result.stdout}\n${result.stderr}`.replace(colours, '').split('\n').map((line) => line.trimEnd()).filter(Boolean).slice(-OUTPUT_LINES).join('\n').slice(-4000);
}

/** The root of the repository holding a folder, null out of any. */
export const rootOf = remembered(async (folder: string): Promise<string | null> => {
  const root = (await read(folder, ['rev-parse', '--show-toplevel']))?.trim();
  // on Windows git writes C:/a/b, every other path here is C:\a\b
  return root ? path.normalize(root) : null;
});

/** The changed files of `git status --porcelain -z`: a rename counts as its new file, and its old one as deleted. */
export function parseStatus(text: string): { path: string; code: string }[] {
  const found: { path: string; code: string }[] = [];
  const parts = text.split('\0');
  for (let at = 0; at < parts.length; at++) {
    const entry = parts[at]!;
    if (entry.length < 4) continue;
    const code = entry.slice(0, 2);
    found.push({ code, path: entry.slice(3) });
    if (code.includes('R') || code.includes('C')) { const from = parts[++at]; if (from && code.includes('R')) found.push({ code: 'D ', path: from }); }
  }
  return found;
}

const UNMERGED = new Set(['DD', 'AU', 'UD', 'UA', 'DU', 'AA', 'UU']);
const statusOf = (code: string): GitFileStatus => (UNMERGED.has(code) ? 'conflict' : code === '??' || code.includes('A') ? 'added' : code.includes('D') ? 'deleted' : 'modified');

const cutPatch = (patch: string): Pick<GitFile, 'patch' | 'truncated'> => (patch.length > PATCH_LIMIT ? { patch: patch.slice(0, patch.lastIndexOf('\n', PATCH_LIMIT) + 1), truncated: true } : { patch });

/** Keeps a list's patches within what one message should carry. */
function capped(files: GitFile[]): GitFile[] {
  let budget = TOTAL_LIMIT;
  return files.map((file) => {
    if (file.patch.length <= budget) { budget -= file.patch.length; return file; }
    return { ...file, patch: '', truncated: true as const };
  });
}

async function diffs(root: string, revisions: readonly string[], paths?: readonly string[]) {
  const options = ['diff', ...revisions, '--no-color', '--no-ext-diff', '--no-renames'];
  const where = paths ? ['--', ...paths] : ['--'];
  const [numstat, patch, letters] = await Promise.all([read(root, [...options, '--numstat', ...where]), read(root, [...options, '-U3', ...where]), read(root, [...options, '--name-status', ...where])]);
  return { counts: parseNumstat(numstat ?? ''), patches: splitPatch(patch ?? ''), letters: new Map(lines(letters).map((line) => { const [letter, ...rest] = line.split('\t'); return [rest.join('\t'), letter ?? 'M'] as const; })) };
}

/** Which branch a repository's work goes back to: the one said, else the remote's own default, else main or master. */
export const baseOf = async (root: string, said?: string): Promise<string | null> => said ?? defaultBase(root);
const defaultBase = remembered(async (root) => {
  const head = (await read(root, ['symbolic-ref', '--short', '-q', 'refs/remotes/origin/HEAD']))?.trim();
  if (head) return head.replace(/^origin\//, '');
  for (const name of ['main', 'master', 'develop']) {
    if (await read(root, ['rev-parse', '--verify', '--quiet', `refs/remotes/origin/${name}`]) ?? await read(root, ['rev-parse', '--verify', '--quiet', `refs/heads/${name}`])) return name;
  }
  return null;
});

/** The ref a base is compared by: the remote's when there is one, since that is where a pull request goes. */
async function baseRef(root: string, base: string): Promise<string | null> {
  for (const ref of [`refs/remotes/origin/${base}`, `refs/heads/${base}`]) {
    if (await read(root, ['rev-parse', '--verify', '--quiet', ref])) return ref;
  }
  return null;
}

async function operationOf(root: string): Promise<GitOperation | undefined> {
  const folder = (await read(root, ['rev-parse', '--absolute-git-dir']))?.trim();
  if (!folder) return undefined;
  const has = (name: string) => existsSync(path.join(folder, name));
  if (has('rebase-merge') || has('rebase-apply')) return 'rebase';
  return has('MERGE_HEAD') ? 'merge' : has('CHERRY_PICK_HEAD') ? 'cherry-pick' : has('REVERT_HEAD') ? 'revert' : undefined;
}

export interface ReadOptions {
  /** the absolute paths the session wrote; null: all of the folder is its own (its worktree) */
  mine: ReadonlySet<string> | null;
  /** who wrote the others, by absolute path */
  others?: ReadonlyMap<string, string>;
  base?: string;
}

/** All that the panel says of one repository. */
export async function readRepo(root: string, { mine, others, base: said }: ReadOptions): Promise<GitRepo> {
  const [status, branchName, base, operation, origin, first] = await Promise.all([
    read(root, ['status', '--porcelain=v1', '-z', '--untracked-files=all', '--ignore-submodules=all']),
    read(root, ['symbolic-ref', '--short', '-q', 'HEAD']), baseOf(root, said), operationOf(root), read(root, ['remote', 'get-url', 'origin']), read(root, ['rev-parse', '--verify', '--quiet', 'HEAD']),
  ]);
  const branch = branchName?.trim() || null;
  const entries = parseStatus(status ?? '');
  const owns = (name: string) => !mine || mine.has(path.join(root, name));
  const listed = [...entries].sort((a, b) => Number(owns(b.path)) - Number(owns(a.path)) || a.path.localeCompare(b.path)).slice(0, FILE_LIMIT);
  const known = listed.filter((entry) => entry.code !== '??').map((entry) => entry.path);
  const head = first?.trim() ? 'HEAD' : EMPTY_TREE;
  const { counts, patches } = known.length ? await diffs(root, [head], known) : { counts: new Map(), patches: new Map() };
  const files = await Promise.all(listed.map(async ({ path: name, code }): Promise<GitFile> => {
    const owner = others?.get(path.join(root, name));
    const whose = { mine: owns(name), ...(!owns(name) && owner ? { by: owner } : {}) };
    if (code === '??') { const { status: found, ...rest } = await untracked(path.join(root, name)); return { path: name, ...rest, status: found === 'deleted' ? 'deleted' : 'added', ...whose }; }
    const counted = counts.get(name);
    return { path: name, status: statusOf(code), added: counted?.added ?? 0, removed: counted?.removed ?? 0, ...(counted?.binary ? { patch: '', binary: true as const } : cutPatch(patches.get(name) ?? '')), ...whose };
  }));
  const from = base ? await baseRef(root, base) : null;
  const upstream = branch ? await read(root, ['rev-parse', '--verify', '--quiet', `refs/remotes/origin/${branch}`]) : null;
  const onBase = !!branch && branch === base;
  const since = onBase ? (upstream ? `refs/remotes/origin/${branch}` : null) : from;
  const range = since ? `${since}..HEAD` : null;
  const [log, behind, unpushed] = first?.trim() ? await Promise.all([
    range ? read(root, ['log', '--no-color', `--max-count=${COMMIT_LIMIT}`, '--first-parent', '--format=%H%x1f%s%x1f%an%x1f%at', range]) : null,
    from && !onBase ? read(root, ['rev-list', '--count', `HEAD..${from}`]) : upstream && onBase ? read(root, ['rev-list', '--count', `HEAD..${since}`]) : null,
    upstream ? read(root, ['rev-list', `refs/remotes/origin/${branch}..HEAD`]) : range ? read(root, ['rev-list', range]) : null,
  ]) : [null, null, null];
  const local = new Set(lines(unpushed));
  const commits = lines(log).map((line): GitCommit => { const [sha = '', subject = '', author = '', at = ''] = line.split('\x1f'); return { sha, subject, author, at: Number(at) * 1000, pushed: !local.has(sha) }; });
  const remote = origin?.trim() ? parseRemote(origin) : null;
  return {
    root, name: path.basename(root), branch, base, onBase, behind: count(behind), unpushed: local.size, published: !!upstream,
    ...(remote ? { remote } : {}), ...(operation ? { operation } : {}), files: capped(files), more: entries.length - listed.length, commits,
  };
}

/** The files of a range other than what is not committed: the whole branch (its uncommitted work too, the session's only when `mine` is given), one commit, or since a commit. */
export async function rangeFiles(root: string, range: GitRange, base: string | undefined, mine: ReadonlySet<string> | null = null): Promise<GitFile[]> {
  let revisions: string[];
  let start = '';
  if (range.kind === 'commit') {
    if (!SHA.test(range.sha)) return [];
    const parent = (await read(root, ['rev-parse', '--verify', '--quiet', `${range.sha}^`]))?.trim() || EMPTY_TREE;
    revisions = [parent, range.sha];
  } else {
    if (range.kind === 'since') start = SHA.test(range.sha) ? range.sha : '';
    else {
      const name = await baseOf(root, base);
      const ref = name ? await baseRef(root, name) : null;
      start = ref ? (await read(root, ['merge-base', ref, 'HEAD']))?.trim() ?? '' : '';
    }
    if (!start) return [];
    revisions = [start];
  }
  const live = range.kind !== 'commit';
  const [{ counts, patches, letters }, kept, others] = await Promise.all([
    diffs(root, revisions), live && mine ? read(root, ['diff', '--name-only', '--no-renames', '-z', start, 'HEAD', '--']) : null, live ? read(root, ['ls-files', '-z', '--others', '--exclude-standard']) : null,
  ]);
  const files = [...counts].map(([name, counted]): GitFile => {
    const letter = letters.get(name);
    return { path: name, status: letter === 'A' ? 'added' : letter === 'D' ? 'deleted' : letter === 'U' ? 'conflict' : 'modified', added: counted.added, removed: counted.removed, mine: true, ...(counted.binary ? { patch: '', binary: true as const } : cutPatch(patches.get(name) ?? '')) };
  });
  if (live) {
    // what another session has not committed is not this one's work, whatever the range
    if (mine) {
      const committed = new Set(fields(kept));
      for (let at = files.length - 1; at >= 0; at--) if (!committed.has(files[at]!.path) && !mine.has(path.join(root, files[at]!.path))) files.splice(at, 1);
    }
    for (const name of fields(others).slice(0, FILE_LIMIT)) {
      if (mine && !mine.has(path.join(root, name))) continue;
      const { status: found, ...rest } = await untracked(path.join(root, name));
      if (found !== 'deleted') files.push({ path: name, status: 'added', mine: true, ...rest });
    }
  }
  return capped(files.sort((a, b) => a.path.localeCompare(b.path)).slice(0, FILE_LIMIT));
}

const failed = (why: string, more: Omit<Extract<GitOutcome, { ok: false }>, 'ok' | 'why'> = {}): GitOutcome => ({ ok: false, why, ...more });

/** A branch's name git takes. */
const validBranch = async (root: string, name: string) => !name.startsWith('-') && (await runGit(root, ['check-ref-format', '--branch', name])).code === 0;

/** One write at a time in a repository. */
const queues = new Map<string, Promise<unknown>>();
export function inTurn<T>(root: string, work: () => Promise<T>): Promise<T> {
  const next = (queues.get(root) ?? Promise.resolve()).catch(() => {}).then(work);
  queues.set(root, next);
  const forget = () => { if (queues.get(root) === next) queues.delete(root); };
  next.then(forget, forget);
  return next;
}

/** Commits the files given and nothing else, whatever else is staged; the hooks run, and a refusal keeps everything as it was. */
export async function commitFiles(root: string, message: string, files: readonly string[], branch?: string): Promise<GitOutcome> {
  if (!message.trim()) return failed(st.git.noMessage);
  const operation = await operationOf(root);
  if (!files.length && !operation) return failed(st.git.noFiles);
  if (operation) {
    const open = fields(await read(root, ['diff', '--name-only', '-z', '--diff-filter=U']));
    if (open.length) return failed(st.git.stillConflicts(open.length), { conflict: open });
  }
  if (branch) {
    if (!await validBranch(root, branch)) return failed(st.git.badBranch(branch));
    const made = await runGit(root, ['switch', '-c', branch], { writes: true });
    if (made.code !== 0) return failed(lastWords(made));
  }
  const input = files.map((file) => `${file}\0`).join('');
  const listed = ['--pathspec-from-file=-', '--pathspec-file-nul'];
  if (files.length) {
    const added = await runGit(root, ['add', '-A', ...listed], { input, writes: true });
    if (added.code !== 0) return failed(lastWords(added));
  }
  // a merge under way is committed whole: git refuses a part of one
  const done = await runGit(root, ['commit', '--quiet', '--file=-', ...(operation ? [] : ['--only', '--', ...files])], { input: `${message.trim()}\n`, writes: true, timeout: HOOKS_TIMEOUT_MS });
  if (done.code !== 0) return failed(lastWords(done) || st.git.failed, { refused: 'commit' });
  return { ok: true };
}

/** Pushes the branch to origin under its own name, or `to`; never forced: a branch that moved on the remote is said, not overwritten. */
export async function pushBranch(root: string, to?: string): Promise<GitOutcome> {
  const branch = (await read(root, ['symbolic-ref', '--short', '-q', 'HEAD']))?.trim();
  if (!branch) return failed(st.git.detached);
  const target = to ?? branch;
  if (!await validBranch(root, target)) return failed(st.git.badBranch(target));
  const pushed = await runGit(root, ['push', '--quiet', ...(target === branch ? ['--set-upstream'] : []), 'origin', `HEAD:refs/heads/${target}`], { writes: true, timeout: HOOKS_TIMEOUT_MS });
  if (pushed.code === 0) return { ok: true };
  const words = lastWords(pushed);
  return failed(/\[rejected\]|non-fast-forward|fetch first/.test(words) ? st.git.movedOnRemote(target) : words, { refused: 'push' });
}

export const fetchBranch = (root: string, branch: string) => runGit(root, ['fetch', '--quiet', '--no-tags', 'origin', `+refs/heads/${branch}:refs/remotes/origin/${branch}`], { writes: true, timeout: NETWORK_TIMEOUT_MS });

/** Takes the base's new commits in, by a merge; on a conflict the merge is called off and the files are given. */
export async function updateBranch(root: string, base: string): Promise<GitOutcome> {
  await fetchBranch(root, base);
  const from = await baseRef(root, base);
  if (!from) return failed(st.git.noBase(base));
  const merged = await runGit(root, ['merge', '--no-edit', '--quiet', from], { writes: true, timeout: HOOKS_TIMEOUT_MS });
  if (merged.code === 0) return { ok: true };
  const open = fields(await read(root, ['diff', '--name-only', '-z', '--diff-filter=U']));
  if (open.length) {
    await runGit(root, ['merge', '--abort'], { writes: true });
    return failed(st.git.conflicts(base, open.length), { conflict: open });
  }
  return failed(lastWords(merged) || st.git.failed);
}

/** What was put back to its last commit, kept in memory for a while so that a wrong click is undone. */
export class Undo {
  private readonly kept = new Map<string, { file: string; content: Buffer | null }>();

  /** A path inside the repository, itself never a link out of it. */
  private async inside(root: string, name: string): Promise<string | null> {
    const file = path.resolve(root, name);
    if (path.isAbsolute(name) || !file.startsWith(`${root}${path.sep}`) || file.startsWith(path.join(root, '.git') + path.sep)) return null;
    let folder = path.dirname(file);
    while (!existsSync(folder)) folder = path.dirname(folder);
    const [real, top] = await Promise.all([realpath(folder), realpath(root)]);
    return real === top || real.startsWith(`${top}${path.sep}`) ? file : null;
  }

  async discard(root: string, name: string): Promise<GitOutcome> {
    const file = await this.inside(root, name);
    if (!file) return failed(st.git.outside);
    const info = await stat(file).catch(() => null);
    if (info && (!info.isFile() || info.size > UNDO_BYTES)) return failed(st.git.tooBig);
    const content = info ? await readFile(file) : null;
    const known = (await runGit(root, ['cat-file', '-e', `HEAD:${name}`])).code === 0;
    const back = known ? await runGit(root, ['restore', '--source=HEAD', '--staged', '--worktree', '--', name], { writes: true })
      : await runGit(root, ['rm', '--cached', '--quiet', '--ignore-unmatch', '--', name], { writes: true });
    if (back.code !== 0) return failed(lastWords(back));
    if (!known) await rm(file, { force: true });
    const undo = randomUUID();
    this.kept.set(undo, { file, content });
    while (this.kept.size > UNDO_LIMIT) this.kept.delete(this.kept.keys().next().value!);
    return { ok: true, undo };
  }

  async restore(root: string, undo: string): Promise<GitOutcome> {
    const entry = this.kept.get(undo);
    if (!entry?.file.startsWith(`${root}${path.sep}`)) return failed(st.git.undoGone);
    if (entry.content) { await mkdir(path.dirname(entry.file), { recursive: true }); await writeFile(entry.file, entry.content); }
    else await rm(entry.file, { force: true });
    this.kept.delete(undo);
    return { ok: true };
  }
}

/**
 * Takes a fix's commits off the branch, back to where it started, keeping them under refs/atrium: `--keep` refuses
 * rather than lose a change not committed.
 */
export async function dropCommits(root: string, to: string): Promise<GitOutcome> {
  if (!SHA.test(to)) return failed(st.git.failed);
  if ((await runGit(root, ['merge-base', '--is-ancestor', to, 'HEAD'])).code !== 0) return failed(st.git.failed);
  await runGit(root, ['update-ref', `refs/atrium/undone/${Date.now()}`, 'HEAD'], { writes: true });
  const back = await runGit(root, ['reset', '--keep', '--quiet', to], { writes: true });
  return back.code === 0 ? { ok: true } : failed(lastWords(back));
}

export const headOf = async (root: string) => (await read(root, ['rev-parse', '--verify', '--quiet', 'HEAD']))?.trim() ?? '';
export const branchOf = async (root: string) => (await read(root, ['symbolic-ref', '--short', '-q', 'HEAD']))?.trim() ?? '';
export const commitsSince = async (root: string, sha: string) => (SHA.test(sha) ? lines(await read(root, ['log', '--no-color', '--first-parent', '--max-count=30', '--format=%s', `${sha}..HEAD`])).reverse() : []);

/** The files a message is written from, their diff cut to what a small model reads at once. */
export const diffText = (files: readonly GitFile[], limit = 14_000) => files.map((file) => `${file.status} ${file.path}\n${file.patch}`).join('\n').slice(0, limit);

export type { GitAction };
