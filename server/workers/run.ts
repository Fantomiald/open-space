// Starting a worker: one CLI process in its own process group, its stdout read line by line through the adapter's
// parser, and exactly one `end` for every run, whether the CLI reported, failed, was stopped or ran out of time.
import { execFile, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { lstat, open } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { promisify } from 'node:util';
import { st } from '../i18n/index.ts';
import { signalTree } from '../process-tree.ts';
import { AGY_DIFF_MAX, agyArgs, createAgyParser } from './agy.ts';
import { codexArgs, createCodexParser, isGitRef } from './codex.ts';
import { PLAIN_DIFF, workerGit as git } from './git.ts';
import type { WorkerDriver, WorkerEvent, WorkerRun, WorkerRunOptions, WorkerScope } from './types.ts';

/** A worker still running after this long is stopped. */
export const WORKER_TIMEOUT_MS = 30 * 60_000;

/** A CLI still running this long after its final message is stopped. */
export const WORKER_GRACE_MS = 10_000;

const KILL_DELAY_MS = 3000;
const STDERR_TAIL = 1000;
const VERSION_TIMEOUT_MS = 5000;

const runFile = promisify(execFile);

const failedEnd = (error: string): WorkerEvent => ({ t: 'end', ok: false, text: '', error, tokens: 0 });

/** Events pushed by the process and read once by the registry; nothing is kept after the `end`. */
export function createEventQueue() {
  const items: WorkerEvent[] = [];
  let wake: (() => void) | null = null;
  let ended = false;
  return {
    get ended() {
      return ended;
    },
    push(event: WorkerEvent) {
      if (ended) return;
      items.push(event);
      if (event.t === 'end') ended = true;
      wake?.();
      wake = null;
    },
    async *[Symbol.asyncIterator](): AsyncGenerator<WorkerEvent> {
      for (;;) {
        const event = items.shift();
        if (!event) {
          await new Promise<void>((resolve) => { wake = resolve; });
          continue;
        }
        yield event;
        if (event.t === 'end') return;
      }
    },
  };
}

export interface WorkerProcessOptions {
  file: string;
  args: string[];
  cwd: string;
  env: NodeJS.ProcessEnv;
  parse: (line: string) => WorkerEvent[];
  timeoutMs?: number;
  graceMs?: number;
}

/**
 * Runs a worker CLI. The parser's own `end` stands even when the CLI then exits with an error code; without one, the
 * run ends in failure with the tail of stderr, or the exit code. `stop()` ends it at once and kills its whole group;
 * a CLI still alive `graceMs` after its end is killed too, so none outlives its run.
 */
export function startWorkerProcess(options: WorkerProcessOptions): WorkerRun {
  const queue = createEventQueue();
  const timeoutMs = options.timeoutMs ?? WORKER_TIMEOUT_MS;
  let stderrTail = '';
  let killTimer: NodeJS.Timeout | undefined;
  let graceTimer: NodeJS.Timeout | undefined;
  let closed = false;
  const child = spawn(options.file, options.args, { cwd: options.cwd, env: options.env, detached: true, stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true });
  const kill = () => {
    if (closed || killTimer) return;
    signalTree(child.pid, 'SIGTERM');
    killTimer = setTimeout(() => signalTree(child.pid, 'SIGKILL'), KILL_DELAY_MS);
    killTimer.unref();
  };
  const emit = (event: WorkerEvent) => {
    const wasEnded = queue.ended;
    queue.push(event);
    if (wasEnded || !queue.ended) return;
    clearTimeout(timeLimit);
    graceTimer = setTimeout(kill, options.graceMs ?? WORKER_GRACE_MS);
    graceTimer.unref();
  };
  const stop = (reason: string) => {
    kill();
    emit(failedEnd(reason));
  };
  const timeLimit = setTimeout(() => stop(st.workers.timeout(Math.ceil(timeoutMs / 60_000))), timeoutMs);
  readline.createInterface({ input: child.stdout }).on('line', (line) => {
    for (const event of options.parse(line)) emit(event);
  });
  child.stderr.on('data', (chunk: Buffer) => {
    stderrTail = (stderrTail + chunk.toString('utf8')).slice(-STDERR_TAIL);
  });
  child.on('error', (error) => emit(failedEnd(error.message)));
  child.on('close', (code, signal) => {
    closed = true;
    clearTimeout(killTimer);
    clearTimeout(graceTimer);
    emit(failedEnd(stderrTail.trim() || st.workers.exited(String(code ?? signal))));
  });
  return { events: queue, stop: () => stop(st.workers.stopped) };
}

/** A run whose process starts once `prepare` resolves, unless it was stopped meanwhile. */
function startAfter(prepare: Promise<() => WorkerRun>): WorkerRun {
  let stopped = false;
  let current: WorkerRun | null = null;
  async function* events(): AsyncGenerator<WorkerEvent> {
    let start: () => WorkerRun;
    try {
      start = await prepare;
    } catch (error) {
      yield failedEnd(error instanceof Error ? error.message : String(error));
      return;
    }
    if (stopped) {
      yield failedEnd(st.workers.stopped);
      return;
    }
    current = start();
    yield* current.events;
  }
  return {
    events: events(),
    stop: () => {
      stopped = true;
      current?.stop();
    },
  };
}

async function answersVersion(file: string): Promise<boolean> {
  try {
    const { stdout } = await runFile(file, ['--version'], { timeout: VERSION_TIMEOUT_MS, windowsHide: true });
    return stdout.trim().length > 0;
  } catch {
    return false;
  }
}

/** The first `codex` or `agy` executable that answers `--version`: on PATH, then the usual install folders. */
export async function findCli(name: 'codex' | 'agy', env: NodeJS.ProcessEnv = process.env): Promise<string | null> {
  const names = process.platform === 'win32' ? [`${name}.exe`, `${name}.cmd`] : [name];
  const folders = [...(env.PATH ?? env.Path ?? '').split(path.delimiter), ...(name === 'agy' ? [path.join(os.homedir(), '.local', 'bin')] : []), '/opt/homebrew/bin', '/usr/local/bin'];
  const candidates = folders.filter((folder) => path.isAbsolute(folder)).flatMap((folder) => names.map((file) => path.join(folder, file)));
  for (const candidate of new Set(candidates)) {
    if (existsSync(candidate) && (await answersVersion(candidate))) return candidate;
  }
  return null;
}

export function createCodexDriver(file: string, env: NodeJS.ProcessEnv): WorkerDriver {
  return {
    cli: 'codex',
    run: (options) => startWorkerProcess({ file, args: codexArgs(options), cwd: options.cwd, env, parse: createCodexParser(options.cwd) }),
  };
}

/** Gemini's plan mode cannot run git, so a review computes its diff first and sends it in the prompt. */
export function createAgyDriver(file: string, env: NodeJS.ProcessEnv): WorkerDriver {
  const start = (options: WorkerRunOptions) => startWorkerProcess({ file, args: agyArgs(options), cwd: options.cwd, env, parse: createAgyParser(options.cwd) });
  return {
    cli: 'gemini',
    run: (options) => (options.kind === 'review' ? startAfter(scopeDiff(options.cwd, options.scope).then((diff) => () => start({ ...options, diff }))) : start(options)),
  };
}

async function readStart(file: string, size: number): Promise<Buffer> {
  const handle = await open(file, 'r');
  try {
    const buffer = Buffer.alloc(size);
    const { bytesRead } = await handle.read(buffer, 0, size, 0);
    return buffer.subarray(0, bytesRead);
  } finally {
    await handle.close();
  }
}

/** An untracked file as a "new file" diff block; links are left out, so nothing outside the folder is read. */
async function untrackedBlock(cwd: string, name: string, room: number): Promise<string | null> {
  const stats = await lstat(path.join(cwd, name));
  if (!stats.isFile()) return null;
  const header = `diff --git a/${name} b/${name}\nnew file mode 100644\n`;
  const content = await readStart(path.join(cwd, name), Math.min(stats.size, room));
  if (content.includes(0)) return `${header}Binary files /dev/null and b/${name} differ\n`;
  const lines = content.toString('utf8').split('\n');
  if (lines.at(-1) === '') lines.pop();
  return `${header}--- /dev/null\n+++ b/${name}\n@@ -0,0 +1,${lines.length} @@\n${lines.map((line) => `+${line}\n`).join('')}`;
}

async function uncommittedDiff(cwd: string): Promise<string> {
  const hasCommit = await git(cwd, ['rev-parse', '--verify', '--quiet', 'HEAD']).then(() => true, () => false);
  const tracked = hasCommit ? await git(cwd, ['diff', ...PLAIN_DIFF, 'HEAD']) : '';
  const untracked = (await git(cwd, ['ls-files', '--others', '--exclude-standard', '-z'])).split('\0').filter(Boolean);
  let diff = tracked;
  for (const name of untracked) {
    if (diff.length >= AGY_DIFF_MAX) break;
    diff += (await untrackedBlock(cwd, name, AGY_DIFF_MAX - diff.length + 1)) ?? '';
  }
  return diff;
}

/** What a review covers, as a diff: the uncommitted work with its untracked files, a branch against its base, or a commit. */
export async function scopeDiff(cwd: string, scope: WorkerScope): Promise<string> {
  if ('base' in scope) {
    if (!isGitRef(scope.base)) throw new Error(`invalid git ref: ${scope.base}`);
    return git(cwd, ['diff', ...PLAIN_DIFF, `${scope.base}...HEAD`]);
  }
  if ('commit' in scope) {
    if (!isGitRef(scope.commit)) throw new Error(`invalid git ref: ${scope.commit}`);
    return git(cwd, ['show', ...PLAIN_DIFF, scope.commit]);
  }
  return uncommittedDiff(cwd);
}
