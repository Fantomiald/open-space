import { execFile } from 'node:child_process';
import { existsSync } from 'node:fs';
import { lstat, open } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import type { ToolCallUpdate, ToolKind } from '@agentclientprotocol/sdk';
import type { WorkerCli, WorkerKind } from '../../shared/protocol.ts';
import { st } from '../i18n/index.ts';
import { AcpAgent, AcpSignedOut, type AcpTransport, callPaths, insideFolder, type SignIn, spawnTransport, WRITES } from './acp.ts';
import { isGitRef, PLAIN_DIFF, workerGit as git } from './git.ts';
import { CLI_LABEL } from './registry.ts';
import type { WorkerDriver, WorkerEvent, WorkerRun, WorkerRunOptions, WorkerScope } from './types.ts';

export const WORKER_TIMEOUT_MS = 30 * 60_000;
export const REVIEW_DIFF_MAX = 200_000;

const VERSION_TIMEOUT_MS = 5000;
const SIGN_IN_TIMEOUT_MS = 20_000;

const runFile = promisify(execFile);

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

async function answersVersion(file: string): Promise<boolean> {
  if (/\.cmd$/i.test(file)) return true;
  try {
    const { stdout } = await runFile(file, ['--version'], { timeout: VERSION_TIMEOUT_MS, windowsHide: true });
    return stdout.trim().length > 0;
  } catch {
    return false;
  }
}

const WINDOWS_NAMES: Record<'codex' | 'agy' | 'node', string[]> = { codex: ['codex.exe', 'codex.cmd'], agy: ['agy.exe'], node: ['node.exe'] };

export async function findCli(name: 'codex' | 'agy' | 'node', env: NodeJS.ProcessEnv = process.env): Promise<string | null> {
  const names = process.platform === 'win32' ? WINDOWS_NAMES[name] : [name];
  const folders = [...(env.PATH ?? env.Path ?? '').split(path.delimiter), ...(name === 'agy' ? [path.join(os.homedir(), '.local', 'bin')] : []), '/opt/homebrew/bin', '/usr/local/bin'];
  const candidates = folders.filter((folder) => path.isAbsolute(folder)).flatMap((folder) => names.map((file) => path.join(folder, file)));
  for (const candidate of new Set(candidates)) {
    if (existsSync(candidate) && (await answersVersion(candidate))) return candidate;
  }
  return null;
}

export interface AgentSpec { cli: WorkerCli; modes: Record<WorkerKind, string>; login: string }

export const AGENTS: Record<WorkerCli, AgentSpec> = {
  codex: { cli: 'codex', modes: { review: 'read-only', task: 'workspace-write' }, login: 'codex login' },
  gemini: { cli: 'gemini', modes: { review: 'plan', task: 'accept-edits' }, login: 'agy acp --login' },
};

export interface AgentLaunch { file: string; args: string[]; env: NodeJS.ProcessEnv }

export function codexAcpScript(root: string): string | null {
  const candidates = [path.join(root, 'codex-acp.mjs'), path.join(root, 'node_modules', '@agentclientprotocol', 'codex-acp', 'dist', 'index.js')];
  return candidates.map((file) => file.replace(/app\.asar([\\/])/, 'app.asar.unpacked$1')).find((file) => existsSync(file)) ?? null;
}

export const codexLaunch = (node: string, script: string, codex: string, env: NodeJS.ProcessEnv): AgentLaunch => ({ file: node, args: [script], env: { ...env, CODEX_PATH: codex } });

export const agyLaunch = (agy: string, env: NodeJS.ProcessEnv): AgentLaunch => ({ file: agy, args: ['acp'], env });

const READS: readonly ToolKind[] = ['read', 'search', 'think'];

export const allows = (kind: WorkerKind, cwd: string) => (call: ToolCallUpdate) => {
  if (call.kind && READS.includes(call.kind)) return true;
  if (kind === 'review' || !call.kind || !WRITES.includes(call.kind)) return false;
  const paths = callPaths(call);
  return paths.length > 0 && paths.every((file) => insideFolder(cwd, file));
};

const scopeLabel = (scope: WorkerScope) => {
  if ('base' in scope) return st.workers.scope.base(scope.base);
  if ('commit' in scope) return st.workers.scope.commit(scope.commit);
  return st.workers.scope.uncommitted;
};

export function reviewPrompt(task: string, scope: WorkerScope, diff: string): string {
  const shown = diff.length > REVIEW_DIFF_MAX ? `${diff.slice(0, REVIEW_DIFF_MAX)}\n${st.workers.diffCut(REVIEW_DIFF_MAX, diff.length)}` : diff;
  return st.workers.reviewPrompt(task, scopeLabel(scope), shown);
}

export interface AcpDriverOptions {
  spec: AgentSpec;
  launch: AgentLaunch;
  client: { name: string; version: string };
  onSignIn?: (state: SignIn) => void;
  transport?: (cwd: string) => AcpTransport;
  timeoutMs?: number;
}

const transportOf = (options: Pick<AcpDriverOptions, 'launch' | 'transport'>) => options.transport ?? ((cwd: string) => spawnTransport(options.launch.file, options.launch.args, cwd, options.launch.env));

export function createAcpDriver(options: AcpDriverOptions): WorkerDriver {
  return { cli: options.spec.cli, run: (run) => startAcpRun(options, run) };
}

function startAcpRun(driver: AcpDriverOptions, options: WorkerRunOptions): WorkerRun {
  const queue = createEventQueue();
  const label = CLI_LABEL[driver.spec.cli];
  const timeoutMs = driver.timeoutMs ?? WORKER_TIMEOUT_MS;
  let agent: AcpAgent | null = null;
  let finished = false;
  let prompting = false;
  const end = (ok: boolean, error?: string) => {
    if (finished) return;
    finished = true;
    clearTimeout(timer);
    const cost = agent?.cost;
    queue.push({ t: 'end', ok, text: agent?.report ?? '', ...(error ? { error } : {}), files: agent ? [...agent.files] : [], denied: agent?.denied ?? 0, ...(cost ? { cost: { amount: cost.amount, currency: cost.currency } } : {}) });
    if (prompting) agent?.cancel();
    agent?.close();
  };
  const timer = setTimeout(() => end(false, st.workers.timeout(Math.ceil(timeoutMs / 60_000))), timeoutMs);
  const drive = async () => {
    const prompt = options.kind === 'review' ? reviewPrompt(options.task, options.scope, await scopeDiff(options.cwd, options.scope)) : options.task;
    if (finished) return;
    const current = new AcpAgent(transportOf(driver)(options.cwd), {
      cwd: options.cwd,
      client: driver.client,
      allow: allows(options.kind, options.cwd),
      onActivity: (event) => { if (!finished) queue.push(event); },
    });
    agent = current;
    const session = await current.open();
    driver.onSignIn?.('ready');
    if (finished) return;
    const mode = driver.spec.modes[options.kind];
    if (!(await current.setMode(session, mode)) && options.kind === 'review') return end(false, st.workers.noReadOnly(label, mode));
    if (options.model && !(await current.setModel(session, options.model))) return end(false, st.workers.noModelChoice(label));
    if (finished) return;
    prompting = true;
    const reason = await current.prompt(prompt);
    prompting = false;
    end(reason === 'end_turn', reason === 'end_turn' ? undefined : st.workers.stopReason(reason));
  };
  drive().catch((error: unknown) => {
    if (error instanceof AcpSignedOut) {
      driver.onSignIn?.('signedOut');
      end(false, st.workers.signedOut(label, driver.spec.login));
    } else end(false, error instanceof Error ? error.message : String(error));
  });
  return { events: queue, stop: () => end(false, st.workers.stopped) };
}

export async function signInState(options: Pick<AcpDriverOptions, 'launch' | 'transport' | 'client'>): Promise<SignIn | null> {
  const cwd = os.homedir();
  const agent = new AcpAgent(transportOf(options)(cwd), { cwd, client: options.client, allow: () => false, onActivity: () => {} });
  let timer: NodeJS.Timeout | undefined;
  try {
    return await Promise.race([agent.signedIn(), new Promise<null>((resolve) => { timer = setTimeout(() => resolve(null), SIGN_IN_TIMEOUT_MS); })]);
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
    agent.close();
  }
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
    if (diff.length >= REVIEW_DIFF_MAX) break;
    diff += (await untrackedBlock(cwd, name, REVIEW_DIFF_MAX - diff.length + 1)) ?? '';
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
