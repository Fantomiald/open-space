import { execFile } from 'node:child_process';
import { closeSync, existsSync, openSync, readFileSync, readSync } from 'node:fs';
import { lstat, open, readdir } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { promisify } from 'node:util';
import type { ToolCallUpdate, ToolKind } from '@agentclientprotocol/sdk';
import type { ImageFailure, WorkerCli, WorkerKind } from '../../shared/protocol.ts';
import { st } from '../i18n/index.ts';
import { AcpAgent, AcpSignedOut, type AcpTransport, callPaths, currentMode, insideFolder, offeredModes, pickMode, type SignIn, spawnTransport, WRITES } from './acp.ts';
import { type AgentLaunch, AGENTS, type AgentSpec, customLaunch, forbiddenMode, type LaunchTools } from './agents.ts';
import { isQuotaError, touchesKeyFile } from './acp-session.ts';
import { parseCustomCommand } from '../../shared/custom-command.ts';
import { AGENT_CATALOG } from '../../shared/agent-catalog-data.ts';
import { BUILT_IN_CLIS } from '../../shared/providers.ts';

export { type AgentLaunch, type AgentSpec, specOf } from './agents.ts';
import { isGitRef, PLAIN_DIFF, workerGit as git } from './git.ts';
import { agentLabel } from './registry.ts';
import { type PictureRef, resolvePictures, textPictures } from './pictures.ts';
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

const NODE_MIN = 18;
const NODE_NAME = process.platform === 'win32' ? 'node.exe' : 'node';

async function recentNode(file: string): Promise<boolean> {
  try {
    const { stdout } = await runFile(file, ['--version'], { timeout: VERSION_TIMEOUT_MS, windowsHide: true });
    return Number(/^v(\d+)\./.exec(stdout.trim())?.[1] ?? 0) >= NODE_MIN;
  } catch {
    return false;
  }
}

const versionFolders = (home: string): [folder: string, bin: string][] => [
  [path.join(home, '.nvm', 'versions', 'node'), 'bin'],
  [path.join(home, '.local', 'share', 'fnm', 'node-versions'), path.join('installation', 'bin')],
  [path.join(home, 'Library', 'Application Support', 'fnm', 'node-versions'), path.join('installation', 'bin')],
  [path.join(home, '.volta', 'tools', 'image', 'node'), 'bin'],
  [path.join(home, '.asdf', 'installs', 'nodejs'), 'bin'],
  [path.join(home, '.local', 'share', 'mise', 'installs', 'node'), 'bin'],
];

export async function findNode(env: NodeJS.ProcessEnv, home = os.homedir(), system: readonly string[] = ['/opt/homebrew/bin', '/usr/local/bin']): Promise<string | null> {
  const onPath = [...(env.PATH ?? env.Path ?? '').split(path.delimiter), ...system].filter((folder) => path.isAbsolute(folder)).map((folder) => path.join(folder, NODE_NAME));
  const installed = await Promise.all(versionFolders(home).map(async ([folder, bin]) => {
    const versions = await readdir(folder).catch((): string[] => []);
    return versions.filter((version) => /^v?\d+\.\d+\.\d+$/.test(version)).map((version) => ({ version: version.replace('v', ''), file: path.join(folder, version, bin, NODE_NAME) }));
  }));
  const newestFirst = installed.flat().sort((a, b) => b.version.localeCompare(a.version, 'en', { numeric: true })).map(({ file }) => file);
  for (const file of new Set([...onPath, ...newestFirst])) if (existsSync(file) && (await recentNode(file))) return file;
  return null;
}

export async function findCli(binary: AgentSpec['binary'], env: NodeJS.ProcessEnv = process.env, verify = true): Promise<string | null> {
  const names = process.platform === 'win32' ? binary.windows : [binary.name];
  const folders = [...(env.PATH ?? env.Path ?? '').split(path.delimiter), ...binary.homeFolders.map((folder) => path.join(os.homedir(), folder)), '/opt/homebrew/bin', '/usr/local/bin'];
  const candidates = folders.filter((folder) => path.isAbsolute(folder)).flatMap((folder) => names.map((file) => path.join(folder, file)));
  for (const candidate of new Set(candidates)) {
    if (existsSync(candidate) && (!verify || (await answersVersion(candidate)))) return candidate;
  }
  return null;
}

/** the target of an npm or pnpm shim (cmd-shim): `"%dp0%\<target>" %*`, the last one of the file */
const SHIM_TARGET = /"%~?dp0%?\\([^"%]+)"\s+%\*/gi;

/**
 * What a Windows `.cmd` shim runs, for a launch without a shell (Node refuses to spawn a `.cmd` since 18.20.2 and
 * 20.12.2, EINVAL): its target, through the shim's `node.exe` or the one on the PATH when the target is a script, as
 * claudeCommand does for Claude. Anything else, or a shim it cannot read, is launched as it is.
 */
export function unshimmed(launch: AgentLaunch, platform: NodeJS.Platform = process.platform): AgentLaunch {
  if (platform !== 'win32' || !/\.cmd$/i.test(launch.file)) return launch;
  let text = '';
  try { text = readFileSync(launch.file, 'utf8'); } catch { return launch; }
  const relative = [...text.matchAll(SHIM_TARGET)].at(-1)?.[1];
  if (!relative) return launch;
  const folder = path.dirname(launch.file);
  const target = path.join(folder, ...relative.split(/[\\/]/).filter(Boolean));
  if (/\.exe$/i.test(target)) return { ...launch, file: target };
  const node = path.join(folder, 'node.exe');
  return { ...launch, file: existsSync(node) ? node : 'node.exe', args: [target, ...launch.args] };
}

/** Where each agent found on this computer is launched from, by the registry (agents.ts). */
export async function findAgents(tools: LaunchTools, env: NodeJS.ProcessEnv): Promise<Partial<Record<WorkerCli, AgentLaunch>>> {
  const found = await Promise.all(BUILT_IN_CLIS.map(async (cli) => {
    const file = await findCli(AGENTS[cli].binary, env);
    const launch = file ? AGENTS[cli].launch(file, tools, env) : null;
    return launch ? [[cli, unshimmed(launch)] as const] : [];
  }));
  return Object.fromEntries(found.flat());
}

/**
 * An added agent's launch from its command line: the program on the cleaned PATH (or an absolute path), found without
 * running it, under Windows its `.exe` then its `.cmd` (unshimmed) before the bare name. Null when the line is refused
 * (parseCustomCommand) or the program is not there.
 */
export async function findAddedAgent(line: string, env: NodeJS.ProcessEnv, node: string | null = null): Promise<AgentLaunch | null> {
  const parsed = parseCustomCommand(line);
  if (!parsed.ok) return null;
  const file = await findProgram(parsed.command.program, env);
  return file ? onNode(unshimmed(customLaunch(file, parsed.command, env)), node) : null;
}

/** Where the installers of the catalog's agents put their program when the PATH does not hold it. */
const INSTALL_FOLDERS = ['.local/bin', '.bun/bin', '.cargo/bin', '.npm-global/bin'];

async function findProgram(program: string, env: NodeJS.ProcessEnv): Promise<string | null> {
  if (path.isAbsolute(program)) return existsSync(program) ? program : null;
  if (/[\\/]/.test(program)) return null;
  return findCli({ name: program, windows: [`${program}.exe`, `${program}.cmd`, program], homeFolders: INSTALL_FOLDERS }, env, false);
}

/** An agent written for Node runs on the recent one found for the others, not on whatever version the PATH holds. */
function onNode(launch: AgentLaunch, node: string | null): AgentLaunch {
  if (!node || process.platform === 'win32') return launch;
  const start = Buffer.alloc(64);
  try {
    const opened = openSync(launch.file, 'r');
    try { readSync(opened, start); } finally { closeSync(opened); }
  } catch { return launch; }
  return /^#!\S*(?:\/env )?\s*(?:\S*\/)?node\s*\n/.test(start.toString('latin1')) ? { ...launch, file: node, args: [launch.file, ...launch.args] } : launch;
}

/** The catalog's agents whose program is on this computer, by id: looked for, never run. */
export async function findCatalog(env: NodeJS.ProcessEnv): Promise<string[]> {
  const found = await Promise.all(AGENT_CATALOG.map(async ({ id, command }) => {
    const parsed = parseCustomCommand(command);
    return parsed.ok && (await findProgram(parsed.command.program, env)) ? [id] : [];
  }));
  return found.flat();
}

export function codexAcpScript(root: string): string | null {
  const candidates = [path.join(root, 'codex-acp.mjs'), path.join(root, 'node_modules', '@agentclientprotocol', 'codex-acp', 'dist', 'index.js')];
  return candidates.map((file) => file.replace(/app\.asar([\\/])/, 'app.asar.unpacked$1')).find((file) => existsSync(file)) ?? null;
}

const READS: readonly ToolKind[] = ['read', 'search', 'think'];

export const allows = (kind: WorkerKind, cwd: string) => (call: ToolCallUpdate) => {
  if (call.kind && READS.includes(call.kind)) return true;
  if (kind !== 'task' || !call.kind || !WRITES.includes(call.kind)) return false;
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

/** Whether what an agent says it spent passes a cap in dollars (a cost in another currency is not compared). */
export const overCap = (cost: { amount: number; currency: string } | null | undefined, maxUsd: number | undefined) => maxUsd !== undefined && !!cost && cost.currency.toUpperCase() === 'USD' && cost.amount >= maxUsd;

export interface AcpDriverOptions {
  spec: AgentSpec;
  launch: AgentLaunch;
  client: { name: string; version: string };
  onSignIn?: (state: SignIn) => void;
  transport?: (cwd: string) => AcpTransport;
  timeoutMs?: number;
  /** Atrium's key files: a call that names one ends the run, nothing of it reported */
  hidden?: readonly string[];
}

const transportOf = (options: Pick<AcpDriverOptions, 'launch' | 'transport'>, env: NodeJS.ProcessEnv = {}) => options.transport ?? ((cwd: string) => spawnTransport(options.launch.file, options.launch.args, cwd, { ...options.launch.env, ...env }, options.launch.masked));

/** A delegated review or image runs as a plan session would (nothing written), a task as a manual one (every write asked, then judged by `allows`). */
const modeEnvOf = (spec: AgentSpec, kind: WorkerKind) => (kind === 'image' && spec.images?.env ? spec.images.env({}) : spec.modeEnv?.(kind === 'task' ? 'manual' : 'plan') ?? {});

/** The agent's modes a run asks for: an image the review's, as it writes nothing. */
const modesOf = (spec: AgentSpec, kind: WorkerKind) => spec.modes[kind === 'image' ? 'review' : kind];

async function promptOf(options: WorkerRunOptions): Promise<string> {
  if (options.prompt !== undefined) return options.prompt;
  if (options.kind === 'review') return reviewPrompt(options.task, options.scope, await scopeDiff(options.cwd, options.scope));
  return options.kind === 'image' ? st.workers.imagePrompt(options.task) : options.task;
}

export function createAcpDriver(options: AcpDriverOptions): WorkerDriver {
  return { cli: options.spec.cli, run: (run) => startAcpRun(options, run) };
}

function startAcpRun(driver: AcpDriverOptions, options: WorkerRunOptions): WorkerRun {
  const queue = createEventQueue();
  const label = agentLabel(driver.spec.cli);
  const timeoutMs = driver.timeoutMs ?? WORKER_TIMEOUT_MS;
  let agent: AcpAgent | null = null;
  let finished = false;
  let prompting = false;
  let concluding = false;
  let late = false;
  const pictures: PictureRef[] = [];
  const folders = driver.spec.images?.folders(driver.launch.env) ?? [];
  const end = (ok: boolean, error?: string, cause?: ImageFailure['cause'], capped = false) => {
    if (finished) return;
    finished = true;
    clearTimeout(timer);
    const cost = agent?.cost;
    queue.push({ t: 'end', ok, text: agent?.report ?? '', ...(error ? { error } : {}), ...(cause ? { cause } : {}), files: agent ? [...agent.files] : [], denied: agent?.denied ?? 0, ...(cost ? { cost: { amount: cost.amount, currency: cost.currency } } : {}), ...(capped ? { capped: true as const } : {}) });
    if (prompting) agent?.cancel();
    agent?.close();
  };
  /** The pictures the run made so far, read and told; how many. `waits`: a file still being saved is waited for. */
  const showPictures = async (waits: boolean) => {
    let shown = 0;
    for (const picture of await resolvePictures(pictures, folders, { stopped: () => finished || late || !waits })) {
      if (finished) return shown;
      queue.push({ t: 'picture', picture });
      shown++;
    }
    return shown;
  };
  /** Ends the run on its own outcome, not the user's stop nor a key file reached: an image run that made a picture succeeded, however its turn ended. */
  const conclude = async (ok: boolean, error?: string, cause?: ImageFailure['cause']) => {
    if (concluding) return;
    concluding = true;
    const drawn = options.kind === 'image' && (await showPictures(ok)) > 0;
    end(ok || drawn, drawn ? undefined : error, drawn ? undefined : cause);
  };
  const timer = setTimeout(() => {
    late = true;
    void conclude(false, st.workers.timeout(Math.ceil(timeoutMs / 60_000)));
  }, timeoutMs);
  const reachesKey = (call: Parameters<typeof touchesKeyFile>[0]) => touchesKeyFile(call, driver.hidden ?? [], options.cwd);
  const drive = async () => {
    const prompt = await promptOf(options);
    if (finished) return;
    const current = new AcpAgent(transportOf(driver, modeEnvOf(driver.spec, options.kind))(options.cwd), {
      cwd: options.cwd,
      client: driver.client,
      allow: (call) => !reachesKey(call) && allows(options.kind, options.cwd)(call),
      onActivity: (event) => {
        if (finished) return;
        if (options.kind === 'image') pictures.push(...(event.t === 'act_done' ? event.pictures ?? [] : event.t === 'say' ? textPictures(event.text, folders) : []));
        queue.push(event);
      },
      onCall: (id, call) => {
        if (finished) return;
        if (reachesKey(call)) end(false, st.workers.keyFile);
        else if (options.kind === 'image') agent?.announce(id);
      },
      picturesOf: driver.spec.images?.ofCall,
      onUpdate: () => { if (!finished && overCap(current.cost, options.maxCostUsd)) end(false, st.workers.capped(options.maxCostUsd ?? 0), undefined, true); },
    });
    agent = current;
    const session = await current.open();
    driver.onSignIn?.('ready');
    if (finished) return;
    const offered = offeredModes(session);
    const asks = (id: string) => !forbiddenMode(driver.spec, offered.find((each) => each.id === id) ?? { id });
    const known = modesOf(driver.spec, options.kind);
    const wanted = known.filter(asks);
    const picked = pickMode(session, wanted);
    // an agent Open Space knows nothing about keeps its own default for a task; any other run that cannot take its mode does not run
    if (!picked && driver.spec.lenientModes && options.kind === 'task') {
      const own = currentMode(session);
      if (own && !asks(own)) return end(false, st.sessions.agentForbiddenMode(own));
    } else {
      const mode = picked ?? wanted[0];
      if (!mode) return end(false, st.sessions.agentForbiddenMode(known[0] ?? options.kind));
      if (!(await current.setMode(session, mode))) return end(false, options.kind === 'review' ? st.workers.noReadOnly(label, mode) : st.workers.noTaskMode(label, mode));
    }
    if (options.model && !(await current.setModel(session, options.model))) return end(false, st.workers.noModelChoice(label));
    if (finished) return;
    prompting = true;
    const reason = await current.prompt(prompt);
    prompting = false;
    await conclude(reason === 'end_turn', reason === 'end_turn' ? undefined : st.workers.stopReason(reason));
  };
  drive().catch((error: unknown) => {
    if (error instanceof AcpSignedOut) {
      driver.onSignIn?.('signedOut');
      end(false, driver.spec.login ? st.workers.signedOut(label, driver.spec.login) : st.workers.signedOutOwn(label), 'signedOut');
    } else void conclude(false, error instanceof Error ? error.message : String(error), isQuotaError(error) ? 'limit' : undefined);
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
