// The MCP servers the user's Claude Code has (the Tools page, shared/tools.ts), through `claude mcp` alone: it adds and removes
// them, signs an account in to one, and says how each stands. Those Open Space signs in to itself, for every agent, are
// server/connections.ts's. A server is defined once, in the
// main account's .claude.json, which the others follow at every launch (server/accounts.ts); its sign-in is each account's.
// Only names leave this file: a definition may hold keys (address, headers, variables, arguments), and what `claude mcp get`
// prints of it is thrown away but for its Status line. Nothing polls: the states are read when the page asks and after each action.
import { execFile } from 'node:child_process';
import { mkdirSync, readFileSync } from 'node:fs';
import { redact } from '../shared/redact.ts';
import { knownLogo } from '../shared/tool-logos.ts';
import { isServerName, TOOLS, toolOfUrl, type ToolOnAccount, type ToolProblem, type ToolServer, type ToolsState, type ToolStatus } from '../shared/tools.ts';
import { isOwnServer } from '../shared/triggers.ts';
import { claudeCommand } from './claude-process.ts';
import { st } from './i18n/index.ts';
import { asJson, asString, isJson } from './json.ts';
import { signalTree } from './process-tree.ts';
import { loadNodePty, type Pty, releaseOutputThread } from './terminal.ts';

const STATUS_TIMEOUT_MS = 20_000;
const CHANGE_TIMEOUT_MS = 30_000;
/** a sign-in left open in the browser stops waiting after this */
const LOGIN_TIMEOUT_MS = 5 * 60_000;
/** a state read this recently is not read again when the page opens */
const FRESH_MS = 60_000;
/** `claude mcp get` running at once */
const CHECKS_AT_ONCE = 4;
const MAX_REASON = 200;
/** a sign-in told to stop that is still there is killed after this */
const STOP_GRACE_MS = 2000;

/** How `claude mcp get` says a server stands, from its Status line alone; null when it says nothing known. */
export function readStatus(output: string): ToolStatus | null {
  const line = /^\s*Status:[ \t]*(.+)$/m.exec(output)?.[1] ?? '';
  if (/needs auth/i.test(line)) return 'signedOut';
  if (/fail|error|not connected|disconnected/i.test(line)) return 'failed';
  return /\bconnected\b/i.test(line) ? 'connected' : null;
}

/** The user's servers as their .claude.json defines them, by name, but Open Space's own and the browsers'; empty when it cannot be read. */
export function readServers(file: string): Omit<ToolServer, 'accounts'>[] {
  let found: unknown;
  try { found = asJson(JSON.parse(readFileSync(file, 'utf8'))).mcpServers; } catch { return []; }
  return Object.entries(asJson(found)).flatMap(([name, raw]): Omit<ToolServer, 'accounts'>[] => {
    if (!isServerName(name) || isOwnServer(name) || !isJson(raw)) return [];
    const url = asString(raw.url);
    const tool = url ? toolOfUrl(url) : null, logo = tool ? null : knownLogo(name, url);
    const shown = { name, tool, ...(logo ? { logo } : {}) };
    if (!url) return [{ ...shown, kind: 'local' }];
    const keyed = Object.keys(asJson(raw.headers)).length > 0 || typeof raw.headersHelper === 'string';
    return [{ ...shown, kind: 'remote', ...(keyed ? { keyed: true } : {}) }];
  });
}

export interface ToolRun { code: number; stdout: string; stderr: string; ended?: 'timedOut' | 'aborted' | 'noTerminal' }
/** `terminal`: in a pseudo-terminal, whose output is not kept */
interface RunOptions { env: NodeJS.ProcessEnv; cwd: string; timeout: number; signal: AbortSignal; terminal?: boolean }
export type ToolRunner = (file: string, args: readonly string[], options: RunOptions) => Promise<ToolRun>;

const runClaude: ToolRunner = (file, args, options) => (options.terminal ? runInTerminal(file, args, options) : runQuietly(file, args, options));

/** `claude mcp login` refuses to run outside a terminal (checked with 2.1.354), though the browser does it all. */
async function runInTerminal(file: string, args: readonly string[], { env, cwd, timeout, signal }: RunOptions): Promise<ToolRun> {
  const module = await loadNodePty();
  const nothing = { stdout: '', stderr: '' };
  if (!module) return { code: -1, ...nothing, ended: 'noTerminal' };
  if (signal.aborted) return { code: -1, ...nothing, ended: 'aborted' };
  let pty: Pty;
  try { pty = module.spawn(...claudeCommand(file, [...args]), { name: 'xterm-256color', cols: 120, rows: 30, cwd, useConptyDll: true, env: { ...env, TERM: 'xterm-256color' } }); } catch { return { code: -1, ...nothing, ended: 'noTerminal' }; }
  return new Promise((resolve) => {
    let ended: ToolRun['ended'], left = false;
    const stop = (why: ToolRun['ended']) => {
      ended ??= why;
      try { pty.kill(); } catch { /* already gone */ }
      setTimeout(() => { if (!left) { signalTree(pty.pid, 'SIGKILL'); leave(-1); } }, STOP_GRACE_MS).unref();
    };
    const abort = () => stop('aborted');
    const late = setTimeout(() => stop('timedOut'), timeout);
    const leave = (code: number) => {
      if (left) return;
      left = true;
      clearTimeout(late);
      signal.removeEventListener('abort', abort);
      releaseOutputThread(pty);
      resolve({ code, ...nothing, ...(ended ? { ended } : {}) });
    };
    pty.onData(() => {});
    pty.onExit(({ exitCode }) => leave(exitCode));
    signal.addEventListener('abort', abort, { once: true });
  });
}

const runQuietly: ToolRunner = (file, args, { env, cwd, timeout, signal }) => new Promise((resolve) => {
  execFile(...claudeCommand(file, [...args]), { env, cwd, timeout, signal, windowsHide: true, maxBuffer: 1024 * 1024 }, (error, stdout, stderr) => {
    const code = !error ? 0 : typeof error.code === 'number' ? error.code : -1;
    resolve({ code, stdout: String(stdout), stderr: String(stderr), ...(signal.aborted ? { ended: 'aborted' as const } : error?.killed ? { ended: 'timedOut' as const } : {}) });
  });
});

/** The last line a failed `claude mcp` printed, without the addresses nor the keys it may name. */
function reasonOf({ stdout, stderr, ended }: ToolRun): string {
  if (ended === 'timedOut') return st.process.timedOut;
  const lines = `${stdout}\n${stderr}`.split('\n').map((line) => line.trim()).filter(Boolean);
  return redact((lines.at(-1) ?? st.tools.failed).replace(/https?:\/\/\S+/g, '…')).slice(0, MAX_REASON);
}

/** What of the page's tools is Claude Code's. */
export type ClaudeServers = Omit<ToolsState, 'connected'>;

export interface ToolsDeps {
  /** Claude Code's executable; undefined when there is none */
  claude: () => string | undefined;
  /** what a process on this account gets (CLAUDE_CONFIG_DIR made ready with the main one's servers) */
  env: (account: string) => NodeJS.ProcessEnv;
  accounts: () => readonly string[];
  /** the main account's .claude.json */
  file: string;
  /** an empty folder of Open Space's: no project's servers, no trust to give */
  folder: string;
  changed: (state: ClaudeServers) => void;
  /** a server is gone from the user's configuration */
  removed: (name: string) => void;
  run?: ToolRunner;
  now?: () => number;
}

interface Known extends ToolOnAccount { at: number }

export class Tools {
  private readonly deps: ToolsDeps;
  private readonly run: ToolRunner;
  private readonly now: () => number;
  /** what was last read, by server then account */
  private readonly known = new Map<string, Map<string, Known>>();
  private readonly signing = new Map<string, AbortController>();
  private readonly stopping = new AbortController();
  private readonly working = new Set<string>();
  /** the changes to the configuration, one after the other */
  private changes: Promise<unknown> = Promise.resolve();
  private readonly waiting: (() => void)[] = [];
  private checking = 0;

  constructor(deps: ToolsDeps) {
    this.deps = deps;
    this.run = deps.run ?? runClaude;
    this.now = deps.now ?? Date.now;
  }

  state(): ClaudeServers {
    const accounts = this.deps.accounts();
    const servers = readServers(this.deps.file).map((server): ToolServer => ({
      ...server,
      accounts: Object.fromEntries(accounts.map((id) => {
        if (server.kind === 'local') return [id, { status: null }];
        const { at: _at, ...known } = this.known.get(server.name)?.get(id) ?? { at: 0, status: 'checking' as const };
        return [id, known];
      })),
    }));
    return { servers, working: [...this.working] };
  }

  /** Reads the servers, and how each stands on each account when that was not read just before (or `again`). */
  async refresh(again = false) {
    const accounts = this.deps.accounts();
    const servers = readServers(this.deps.file);
    for (const name of this.known.keys()) if (!servers.some((server) => server.name === name)) this.known.delete(name);
    const due = servers.filter((server) => server.kind === 'remote').flatMap((server) => accounts.flatMap((account) => {
      const known = this.known.get(server.name)?.get(account);
      return known?.busy || (known && !again && this.now() - known.at < FRESH_MS) ? [] : [{ name: server.name, account }];
    }));
    this.tell();
    await Promise.all(due.map(({ name, account }) => this.check(name, account)));
  }

  /** Adds a server at its address (checked by messages.ts): the catalogue's under its own name, or the next one free. Throws why not. */
  async add(asked: { tool: string } | { name: string; url: string }): Promise<string> {
    const tool = 'tool' in asked ? TOOLS.find((each) => each.id === asked.tool) : undefined;
    const given = 'tool' in asked ? (tool?.url ? { name: tool.id, url: tool.url } : null) : asked;
    if (!given) throw new Error(st.tools.unknown);
    return this.change(tool?.id ?? given.name, async () => {
      const servers = readServers(this.deps.file);
      const there = tool && servers.find((server) => server.tool === tool.id);
      if (there) return there.name;
      const taken = (name: string) => isOwnServer(name) || this.names().includes(name);
      let name = given.name;
      for (let copy = 2; tool && taken(name); copy++) name = `${given.name}-${copy}`;
      if (taken(name)) throw new Error(st.tools.taken(name));
      await this.must(['add', '--transport', 'http', '--scope', 'user', '--', name, given.url]);
      void this.refresh();
      return name;
    });
  }

  /** Signs every account out of it, then removes it. */
  async remove(name: string) {
    const server = this.find(name);
    if (!server) return;
    for (const account of this.deps.accounts()) this.cancel(name, account);
    await this.change(name, async () => {
      if (server.kind === 'remote' && !server.keyed) await Promise.all(this.deps.accounts().map((account) => this.claude(['logout', '--', name], account, CHANGE_TIMEOUT_MS)));
      await this.must(['remove', '--scope', 'user', '--', name]);
      this.known.delete(name);
      this.deps.removed(name);
    });
  }

  /** Opens the browser for `account` to sign in to the server, and waits for it to come back. */
  async login(name: string, account: string) {
    if (!this.signable(name, account)) return;
    const signing = new AbortController();
    this.signing.set(keyOf(name, account), signing);
    this.set(name, account, { status: 'signedOut', busy: 'login' });
    const done = await this.claude(['login', '--', name], account, LOGIN_TIMEOUT_MS, { signal: signing.signal, terminal: true });
    this.signing.delete(keyOf(name, account));
    const status = await this.read(name, account);
    const problem: ToolProblem | undefined = status === 'connected' || done.ended === 'aborted' ? undefined : done.ended ?? 'refused';
    this.set(name, account, { status, ...(problem ? { problem } : {}) });
  }

  /** Stops waiting for a sign-in the browser never finished. */
  cancel(name: string, account: string) {
    this.signing.get(keyOf(name, account))?.abort();
  }

  async logout(name: string, account: string) {
    if (!this.signable(name, account)) return;
    this.set(name, account, { status: 'connected', busy: 'logout' });
    await this.claude(['logout', '--', name], account, CHANGE_TIMEOUT_MS);
    const status = await this.read(name, account);
    this.set(name, account, { status, ...(status === 'connected' ? { problem: 'noSignIn' as const } : {}) });
  }

  stop() {
    this.stopping.abort();
    for (const signing of this.signing.values()) signing.abort();
  }

  private names(): string[] {
    try { return Object.keys(asJson(asJson(JSON.parse(readFileSync(this.deps.file, 'utf8'))).mcpServers)); } catch { return []; }
  }

  private find(name: string) { return readServers(this.deps.file).find((server) => server.name === name); }

  private signable(name: string, account: string): boolean {
    const server = this.find(name);
    return server?.kind === 'remote' && !server.keyed && this.deps.accounts().includes(account) && !this.known.get(name)?.get(account)?.busy;
  }

  private change<T>(label: string, act: () => Promise<T>): Promise<T> {
    this.working.add(label);
    this.tell();
    const acted = this.changes.then(act).finally(() => { this.working.delete(label); this.tell(); });
    this.changes = acted.catch(() => undefined);
    return acted;
  }

  private async must(args: readonly string[]) {
    const done = await this.claude(args, '', CHANGE_TIMEOUT_MS);
    if (done.code !== 0) throw new Error(reasonOf(done));
  }

  private claude(args: readonly string[], account: string, timeout: number, { signal, terminal }: { signal?: AbortSignal; terminal?: boolean } = {}): Promise<ToolRun> {
    const file = this.deps.claude();
    if (!file) return Promise.resolve({ code: -1, stdout: '', stderr: st.sessions.claudeMissing });
    mkdirSync(this.deps.folder, { recursive: true, mode: 0o700 });
    return this.run(file, ['mcp', ...args], { env: this.deps.env(account), cwd: this.deps.folder, timeout, signal: signal ? AbortSignal.any([signal, this.stopping.signal]) : this.stopping.signal, ...(terminal ? { terminal } : {}) });
  }

  private async read(name: string, account: string): Promise<ToolStatus> {
    return readStatus((await this.claude(['get', '--', name], account, STATUS_TIMEOUT_MS)).stdout) ?? 'failed';
  }

  private async check(name: string, account: string) {
    if (this.checking >= CHECKS_AT_ONCE) await new Promise<void>((go) => this.waiting.push(go));
    this.checking++;
    try {
      const status = await this.read(name, account);
      if (!this.known.get(name)?.get(account)?.busy) this.set(name, account, { status });
    } finally {
      this.checking--;
      this.waiting.shift()?.();
    }
  }

  private set(name: string, account: string, state: ToolOnAccount) {
    const accounts = this.known.get(name) ?? new Map<string, Known>();
    this.known.set(name, accounts.set(account, { ...state, at: this.now() }));
    this.tell();
  }

  /** Tells the page which servers there are and what is known of each, reading none again. */
  tell() { this.deps.changed(this.state()); }
}

const keyOf = (name: string, account: string) => `${name}\n${account}`;
