// The hub's link to one remote machine: `ssh <machine> info`, `install` when its agent differs from ours, then a lasting
// `attach` whose stdin/stdout carry the frames of shared/agent-protocol.ts to and from the machine's daemon.
//
// Security model (the only outbound connections Open Space makes besides Telegram's, and only to the user's machines):
// - the key is Open Space's own, one per machine (ed25519, OFFICE_DIR/machines/<id>/key), and the machine's setup lets it
//   in with `restrict,command=` on its gate only (agent/setup.ts): no shell, no forwarding of any kind. The sessions'
//   open-space MCP traffic does not need any: it comes back as relay frames, piped here to this bridge's own port;
// - the host key is pinned: the one the user confirmed by its fingerprint, in a known_hosts of that machine alone, looked
//   up under HostKeyAlias; ssh runs with -F none (no config of the user's) and BatchMode (never a prompt), see sshArgs;
// - the address is checked before each connection: a LAN address, or an online peer of the user's tailnet, never the
//   internet (resolveMachineAddress);
// - everything the machine sends is untrusted: each frame is bounded, parsed and checked field by field, and a frame
//   that does not match is dropped (and logged), never half-used.
import { spawn } from 'node:child_process';
import net from 'node:net';
import type { Readable, Writable } from 'node:stream';
import { AGENT_PROTOCOL, type DaemonFrame, type DaemonSession, type HubFrame, MAX_FRAME_BYTES, MAX_RELAY_STREAMS, MAX_REMOTE_FILE_BYTES, MAX_TRUST_FILE_BYTES, MIN_AGENT_NODE_MAJOR, type MachineFacts, type RpcCalls, type RpcMethod } from '../shared/agent-protocol.ts';
import type { Machine, MachineLinkState } from '../shared/machines.ts';
import { isAbsolutePath } from '../shared/paths.ts';
import type { AgentBundle } from './agent-bundle.ts';
import { CONVERSATION_ID } from './conversations.ts';
import { st } from './i18n/index.ts';
import { isJson } from './json.ts';
import { type AddressCheck, type MachineCommand, type MachinePaths, resolveMachineAddress, sshArgs, sshFailure } from './machines.ts';
import { type AccessPolicy, allowRelayHost, disallowRelayHost } from './security.ts';

/** One ssh command running: its pipes, a way to end it, and its end. */
export interface LinkChannel {
  stdin: Writable;
  stdout: Readable;
  stderr: Readable;
  kill: () => void;
  onExit: (listener: (code: number | null) => void) => void;
}

/** Runs one of the gate's commands at `ip` (ssh in Open Space, a scripted daemon in tests). */
export type LinkTransport = (command: MachineCommand, ip: string) => LinkChannel;

/** ssh, never through a shell, without the user's agent socket (the machine's key is the only one offered). */
export function sshTransport(ssh: string, machine: Machine, paths: MachinePaths): LinkTransport {
  return (command, ip) => {
    const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => name !== 'SSH_AUTH_SOCK'));
    const child = spawn(ssh, sshArgs(machine, ip, paths, command), { stdio: 'pipe', windowsHide: true, env });
    const listeners: ((code: number | null) => void)[] = [];
    let ended: { code: number | null } | null = null;
    const end = (code: number | null) => {
      if (ended) return;
      ended = { code };
      for (const listener of listeners.splice(0)) listener(code);
    };
    child.on('close', (code) => end(code));
    // could not start (ssh removed): an exit too
    child.on('error', () => end(null));
    child.stdin.on('error', () => { /* gone: "close" reports it */ });
    return {
      stdin: child.stdin, stdout: child.stdout, stderr: child.stderr,
      kill: () => { child.kill(); },
      onExit: (listener) => { if (ended) listener(ended.code); else listeners.push(listener); },
    };
  };
}

// ---------------------------------------------------------------------------------------------------------------------
// Framing and validation

/** Calls `onLine` with each line of `stream`; a line over MAX_FRAME_BYTES is skipped to its end, never kept whole. */
function readLines(stream: Readable, onLine: (line: string) => void, onOversize: () => void) {
  let parts: Buffer[] = [];
  let size = 0;
  let skipping = false;
  stream.on('data', (chunk: Buffer) => {
    let start = 0;
    while (start <= chunk.length) {
      const newline = chunk.indexOf(10, start);
      const end = newline < 0 ? chunk.length : newline;
      if (!skipping) {
        size += end - start;
        if (size > MAX_FRAME_BYTES) { skipping = true; parts = []; onOversize(); }
        else if (end > start) parts.push(chunk.subarray(start, end));
      }
      if (newline < 0) return;
      if (!skipping) onLine(Buffer.concat(parts).toString('utf8'));
      parts = [];
      size = 0;
      skipping = false;
      start = newline + 1;
    }
  });
}

/** What a command printed, kept up to `max` bytes. */
function collect(stream: Readable, max: number): () => string {
  let text = '';
  stream.on('data', (chunk: Buffer) => { if (text.length < max) text += chunk.toString('utf8').slice(0, max - text.length); });
  return () => text;
}

const RELAY_CHUNK_BYTES = 64 * 1024;
const BASE64 = /^[A-Za-z0-9+/]*={0,2}$/;
const base64Within = (value: unknown, bytes: number): value is string => typeof value === 'string' && value.length <= Math.ceil(bytes / 3) * 4 && BASE64.test(value);
const MAX_TEXT = 1000;
const MAX_STDERR = 4000;
const MAX_SESSIONS = 10_000;

const isSeq = (value: unknown): value is number => Number.isSafeInteger(value) && (value as number) >= 0;
const isSid = (value: unknown): value is string => typeof value === 'string' && CONVERSATION_ID.test(value);
const isText = (value: unknown, max = MAX_TEXT): value is string => typeof value === 'string' && value.length <= max;
/** the daemon's relay port, which becomes an accepted Host of this bridge: never a privileged one */
const isRelayPort = (value: unknown): value is number => Number.isInteger(value) && (value as number) >= 1024 && (value as number) <= 65535;
const isBoolean = (value: unknown): value is boolean => typeof value === 'boolean';

function validFacts(value: unknown): MachineFacts | null {
  if (!isJson(value)) return null;
  const { protocol, agentVersion, node, platform, arch, home, claude, relayPort } = value;
  if (!Number.isSafeInteger(protocol) || !isText(agentVersion, 64) || !isText(node, 32) || !isText(platform, 32) || !isText(arch, 32) || !isText(home) || !isRelayPort(relayPort)) return null;
  let binary: MachineFacts['claude'] = null;
  if (claude !== null) {
    if (!isJson(claude) || !isText(claude.path) || !isText(claude.version, 64)) return null;
    binary = { path: claude.path, version: claude.version };
  }
  return { protocol: protocol as number, agentVersion, node, platform, arch, home, claude: binary, relayPort };
}

function validSessions(value: unknown): DaemonSession[] | null {
  if (!Array.isArray(value) || value.length > MAX_SESSIONS) return null;
  const sessions: DaemonSession[] = [];
  for (const session of value) {
    if (!isJson(session) || !isSid(session.sid) || !isBoolean(session.alive) || !isSeq(session.lastSeq) || !isSeq(session.written)) return null;
    sessions.push({ sid: session.sid, alive: session.alive, lastSeq: session.lastSeq, written: session.written });
  }
  return sessions;
}

/** A daemon frame, rebuilt from its checked fields only; null when anything is off. */
function parseDaemonFrame(line: string): DaemonFrame | null {
  let value: unknown;
  try { value = JSON.parse(line); } catch { return null; }
  if (!isJson(value)) return null;
  switch (value.t) {
    case 'welcome': {
      const facts = validFacts(value.facts);
      const sessions = validSessions(value.sessions);
      return facts && sessions ? { t: 'welcome', facts, sessions } : null;
    }
    case 'msg':
      if (!isSid(value.sid) || !isSeq(value.seq) || typeof value.line !== 'string' || (value.again !== undefined && !isBoolean(value.again))) return null;
      return { t: 'msg', sid: value.sid, seq: value.seq, line: value.line, ...(value.again ? { again: true } : {}) };
    case 'exit': {
      const { sid, seq, code, signal, stderr, released, lost } = value;
      if (!isSid(sid) || !isSeq(seq) || !(code === null || Number.isSafeInteger(code)) || !(signal === null || (isText(signal, 16) && /^SIG[A-Z0-9]+$/.test(signal)))) return null;
      if (typeof stderr !== 'string' || (released !== undefined && !isBoolean(released)) || (lost !== undefined && !isBoolean(lost))) return null;
      return { t: 'exit', sid, seq, code: code as number | null, signal, stderr: stderr.slice(-MAX_STDERR), ...(released ? { released: true } : {}), ...(lost ? { lost: true } : {}) };
    }
    case 'rpcResult':
      if (!Number.isSafeInteger(value.id)) return null;
      if (value.ok === true) return { t: 'rpcResult', id: value.id as number, ok: true, value: value.value };
      if (value.ok === false && isText(value.error)) return { t: 'rpcResult', id: value.id as number, ok: false, error: value.error };
      return null;
    case 'relayOpen':
    case 'relayEnd':
      return isSeq(value.cid) ? { t: value.t, cid: value.cid } : null;
    case 'relayData':
      return isSeq(value.cid) && base64Within(value.data, RELAY_CHUNK_BYTES) ? { t: 'relayData', cid: value.cid, data: value.data } : null;
    case 'problem':
      return isText(value.message) ? { t: 'problem', message: value.message } : null;
    default:
      return null;
  }
}

const nullableTrustFile = (value: unknown) => value === null || isText(value, MAX_TRUST_FILE_BYTES);

/** What each call may answer: anything else is refused as a bad answer, never handed on. */
const RPC_RESULTS: { [M in RpcMethod]: (value: unknown) => boolean } = {
  resolveDir: (value) => value === null || (isText(value) && isAbsolutePath(value)),
  listDirs: (value) => Array.isArray(value) && value.length <= MAX_SESSIONS && value.every((name) => isText(name, 255) && !!name && !/[/\\\0]/.test(name)),
  trustFiles: (value) => isJson(value) && nullableTrustFile(value.settings) && nullableTrustFile(value.localSettings) && nullableTrustFile(value.mcp)
    && isBoolean(value.instructions) && isBoolean(value.trustedInClaudeCode),
  readFile: (value) => isJson(value) && base64Within(value.data, MAX_REMOTE_FILE_BYTES) && isSeq(value.size) && value.size <= MAX_REMOTE_FILE_BYTES,
  // parsed by the hub's parseAccount, which takes anything
  claudeAccount: () => true,
};

/** "24.1.0" or "v24.1.0" as numbers; null when it is not one. */
function versionNumbers(version: string): number[] | null {
  const match = /^v?(\d+)\.(\d+)\.(\d+)/.exec(version);
  return match ? match.slice(1).map(Number) : null;
}

/** Whether `version` is older than `than` (numbers compared, not text); false when either cannot be read. */
export function olderVersion(version: string, than: string): boolean {
  const a = versionNumbers(version);
  const b = versionNumbers(than);
  if (!a || !b) return false;
  for (let index = 0; index < 3; index++) if (a[index] !== b[index]) return a[index] < b[index];
  return false;
}

const nodeTooOld = (node: string) => (versionNumbers(node)?.[0] ?? 0) < MIN_AGENT_NODE_MAJOR;

// ---------------------------------------------------------------------------------------------------------------------
// The link

/** A session's own frames, handed to the one listening for it (server/remote-process.ts). */
export type SessionFrame = Extract<DaemonFrame, { t: 'msg' | 'exit' }>;

export interface MachineLinkOptions {
  machine: Machine;
  transport: LinkTransport;
  bundle: () => AgentBundle;
  /** this bridge's port, which relayed connections go to on 127.0.0.1 */
  hubPort: number;
  /** the bridge's access policy, which lets the relayed requests' Host in while the machine is connected */
  policy?: AccessPolicy | null;
  /** where to connect, checked before each connection (resolveMachineAddress by default) */
  resolve?: (machine: Machine) => Promise<AddressCheck>;
  log?: (message: string) => void;
  /** schedules the next connection after a failure, returns its cancel (a timer; by hand in tests) */
  schedule?: (run: () => void, ms: number) => () => void;
  welcomeTimeoutMs?: number;
  /** the Node this bridge runs, which a machine's should not be older than (security fixes) */
  nodeVersion?: string;
}

const FIRST_RETRY_MS = 2000;
const LAST_RETRY_MS = 60_000;
const WELCOME_TIMEOUT_MS = 15_000;
const INFO_TIMEOUT_MS = 30_000;
const INSTALL_TIMEOUT_MS = 120_000;
const MAX_COMMAND_OUTPUT = 64 * 1024;
/** frames of sessions nobody listens to yet, kept until one does or the next welcome (a resume sends them again) */
const MAX_BUFFERED_FRAMES = 1000;
const MAX_BUFFERED_BYTES = 4 * 1024 * 1024;

const timer = (run: () => void, ms: number) => {
  const handle = setTimeout(run, ms);
  return () => clearTimeout(handle);
};

interface PendingRpc { method: RpcMethod; resolve: (value: unknown) => void; reject: (error: Error) => void; cancel: () => void }

/**
 * One machine's link: `start()` connects (and reconnects after any failure, 2 s then doubling up to 60 s), `stop()`
 * ends it; the machine's sessions go on under its daemon either way. Frames go out with `send` and `rpc`; a session's
 * frames come to its listener (`listen`).
 */
export class MachineLink {
  readonly machine: Machine;
  private transport: LinkTransport;
  private bundle: () => AgentBundle;
  private hubPort: number;
  private policy: AccessPolicy | null;
  private resolveAddress: (machine: Machine) => Promise<AddressCheck>;
  private log: (message: string) => void;
  private schedule: (run: () => void, ms: number) => () => void;
  private welcomeTimeoutMs: number;
  private nodeVersion: string;

  private linkState: MachineLinkState;
  private running = false;
  /** bumped at each attempt and teardown: callbacks of an older attempt see it changed and do nothing */
  private attempt = 0;
  private retryMs = FIRST_RETRY_MS;
  private cancelRetry: (() => void) | null = null;
  private channel: LinkChannel | null = null;
  /** the attached channel once the daemon said welcome */
  private online: LinkChannel | null = null;
  private facts: MachineFacts | null = null;
  private rpcs = new Map<number, PendingRpc>();
  private rpcIds = 0;
  private relays = new Map<number, net.Socket>();
  private relayPort: number | null = null;
  private listeners = new Map<string, (frame: SessionFrame) => void>();
  private buffered: { frame: SessionFrame; bytes: number }[] = [];
  private bufferedBytes = 0;
  private stateListeners = new Set<(state: MachineLinkState) => void>();
  private welcomeListeners = new Set<(sessions: DaemonSession[], facts: MachineFacts) => void>();
  /** the daemon's sessions as the last welcome listed them, each lastSeq raised by the frames come since */
  private daemonSessions = new Map<string, DaemonSession>();

  constructor(options: MachineLinkOptions) {
    this.machine = options.machine;
    this.transport = options.transport;
    this.bundle = options.bundle;
    this.hubPort = options.hubPort;
    this.policy = options.policy ?? null;
    this.resolveAddress = options.resolve ?? ((machine) => resolveMachineAddress(machine));
    this.log = options.log ?? ((message) => console.error(`  !  ${message}`));
    this.schedule = options.schedule ?? timer;
    this.welcomeTimeoutMs = options.welcomeTimeoutMs ?? WELCOME_TIMEOUT_MS;
    this.nodeVersion = options.nodeVersion ?? process.versions.node;
    this.linkState = this.machine.hostKey ? { state: 'offline', reason: st.machines.stopped } : { state: 'unpaired' };
  }

  get state(): MachineLinkState { return this.linkState; }

  /** What the machine said in its last welcome, while it is connected. */
  get machineFacts(): MachineFacts | null { return this.online ? this.facts : null; }

  onState(listener: (state: MachineLinkState) => void): () => void {
    this.stateListeners.add(listener);
    return () => this.stateListeners.delete(listener);
  }

  /** Each welcome, with the daemon's sessions: their listeners resume them from what they have (RemoteProcess). */
  onWelcome(listener: (sessions: DaemonSession[], facts: MachineFacts) => void): () => void {
    this.welcomeListeners.add(listener);
    return () => this.welcomeListeners.delete(listener);
  }

  /**
   * What the daemon has of session `sid`, as far as this link knows: its last welcome, and the highest seq come since.
   * A new process of it numbers its lines after that lastSeq, and its writes from 1 again.
   */
  known(sid: string): DaemonSession | undefined { return this.daemonSessions.get(sid); }

  /** The frames of session `sid` from now on, after those kept for it meanwhile. One listener per session. */
  listen(sid: string, listener: (frame: SessionFrame) => void): () => void {
    this.listeners.set(sid, listener);
    const kept = this.buffered.filter((entry) => entry.frame.sid === sid);
    if (kept.length) {
      this.buffered = this.buffered.filter((entry) => entry.frame.sid !== sid);
      this.bufferedBytes = this.buffered.reduce((total, entry) => total + entry.bytes, 0);
      for (const { frame } of kept) listener(frame);
    }
    return () => { if (this.listeners.get(sid) === listener) this.listeners.delete(sid); };
  }

  start() {
    if (this.running) return;
    if (!this.machine.hostKey) { this.setState({ state: 'unpaired' }); return; }
    this.running = true;
    void this.connect();
  }

  /** Ends the link (and any wait before the next try); the machine's sessions keep running under its daemon. */
  stop() {
    this.running = false;
    this.attempt++;
    this.cancelRetry?.();
    this.cancelRetry = null;
    this.teardown(st.machines.stopped);
    this.setState(this.machine.hostKey ? { state: 'offline', reason: st.machines.stopped } : { state: 'unpaired' });
  }

  /** Writes a frame to the daemon; false when the machine is not connected (or the frame is too long to send). */
  send(frame: HubFrame): boolean {
    const channel = this.online;
    if (!channel) return false;
    const line = JSON.stringify(frame);
    if (Buffer.byteLength(line) > MAX_FRAME_BYTES) { this.log(`${this.machine.name}: frame too long, not sent (${frame.t})`); return false; }
    channel.stdin.write(`${line}\n`);
    // its journal goes: a new process of it numbers its lines from 1 again
    if (frame.t === 'forget') this.daemonSessions.delete(frame.sid);
    return true;
  }

  /** Calls the daemon; rejects when the machine is not connected, goes away first, takes longer than `timeoutMs` or answers oddly. */
  rpc<M extends RpcMethod>(method: M, params: RpcCalls[M]['params'], timeoutMs = 30_000): Promise<RpcCalls[M]['result']> {
    return new Promise((resolve, reject) => {
      const id = ++this.rpcIds;
      const cancel = timer(() => {
        if (this.rpcs.delete(id)) reject(new Error(st.machines.timedOut));
      }, timeoutMs);
      this.rpcs.set(id, { method, resolve: resolve as (value: unknown) => void, reject, cancel });
      if (!this.send({ t: 'rpc', id, method, params })) {
        this.rpcs.delete(id);
        cancel();
        reject(new Error(st.machines.offline));
      }
    });
  }

  private setState(state: MachineLinkState) {
    this.linkState = state;
    for (const listener of this.stateListeners) listener(state);
  }

  private current(attempt: number) { return this.running && attempt === this.attempt; }

  /** This attempt failed: everything of it goes, and the next one is scheduled. */
  private fail(attempt: number, reason: string) {
    if (!this.current(attempt)) return;
    this.attempt++;
    this.teardown(reason);
    this.setState({ state: 'offline', reason });
    const delay = this.retryMs;
    this.retryMs = Math.min(this.retryMs * 2, LAST_RETRY_MS);
    this.cancelRetry = this.schedule(() => {
      this.cancelRetry = null;
      if (this.running) void this.connect();
    }, delay);
  }

  private teardown(reason: string) {
    const channel = this.channel;
    this.channel = null;
    channel?.kill();
    if (!this.online) return;
    this.online = null;
    if (this.policy && this.relayPort !== null) disallowRelayHost(this.policy, this.relayPort);
    this.relayPort = null;
    for (const socket of this.relays.values()) socket.destroy();
    this.relays.clear();
    for (const pending of this.rpcs.values()) { pending.cancel(); pending.reject(new Error(reason)); }
    this.rpcs.clear();
  }

  private async connect() {
    const attempt = ++this.attempt;
    this.setState({ state: 'connecting' });
    try {
      const address = await this.resolveAddress(this.machine);
      if (!this.current(attempt)) return;
      if (!address.ok) { this.fail(attempt, address.reason); return; }
      const bundle = this.bundle();
      const info = parseInfo(await this.runCommand(attempt, 'info', address.ip, null, INFO_TIMEOUT_MS));
      if (!this.current(attempt)) return;
      if (!info) { this.fail(attempt, st.machines.badInfo); return; }
      if (info.node && nodeTooOld(info.node)) { this.fail(attempt, st.machines.oldNode(info.node, MIN_AGENT_NODE_MAJOR)); return; }
      if (!info.installed || info.agentVersion !== bundle.version) {
        const output = await this.runCommand(attempt, 'install', address.ip, JSON.stringify(bundle), INSTALL_TIMEOUT_MS);
        if (!this.current(attempt)) return;
        if (output.trim().split(/\r?\n/).at(-1)?.trim() !== 'ok') { this.fail(attempt, st.machines.installFailed(st.machines.badInfo)); return; }
      }
      this.attach(attempt, address.ip, bundle);
    } catch (error) {
      this.fail(attempt, error instanceof Error ? error.message : String(error));
    }
  }

  /** Runs a short command; resolves with what it printed once it exited with 0, rejects with what ssh said otherwise. */
  private runCommand(attempt: number, command: MachineCommand, ip: string, input: string | null, timeoutMs: number): Promise<string> {
    return new Promise((resolve, reject) => {
      const channel = this.transport(command, ip);
      this.channel = channel;
      const stdout = collect(channel.stdout, MAX_COMMAND_OUTPUT);
      const stderr = collect(channel.stderr, MAX_COMMAND_OUTPUT);
      let timedOut = false;
      const cancel = timer(() => { timedOut = true; channel.kill(); }, timeoutMs);
      channel.stdin.on('error', () => { /* gone: onExit reports it */ });
      channel.onExit((code) => {
        cancel();
        if (this.channel === channel) this.channel = null;
        if (!this.current(attempt)) { resolve(''); return; }
        if (timedOut) reject(new Error(st.machines.timedOut));
        else if (code === 0) resolve(stdout());
        else reject(new Error(command === 'install' ? st.machines.installFailed(sshFailure(stderr())) : st.machines.sshFailed(sshFailure(stderr()) || String(code))));
      });
      if (input !== null) channel.stdin.write(input);
      channel.stdin.end();
    });
  }

  private attach(attempt: number, ip: string, bundle: AgentBundle) {
    const channel = this.transport('attach', ip);
    this.channel = channel;
    const stderr = collect(channel.stderr, MAX_COMMAND_OUTPUT);
    let welcomed = false;
    const cancelWelcome = timer(() => { if (!welcomed) this.fail(attempt, st.machines.noWelcome); }, this.welcomeTimeoutMs);
    channel.stdin.on('error', () => { /* gone: onExit reports it */ });
    readLines(channel.stdout, (line) => {
      if (!this.current(attempt) || !line.trim()) return;
      const frame = parseDaemonFrame(line);
      if (!frame) { this.log(`${this.machine.name}: malformed frame dropped`); return; }
      if (welcomed) { this.handle(frame); return; }
      if (frame.t !== 'welcome') { this.log(`${this.machine.name}: ${frame.t} before welcome, dropped`); return; }
      welcomed = true;
      cancelWelcome();
      this.welcome(attempt, channel, frame.facts, frame.sessions, bundle);
    }, () => this.log(`${this.machine.name}: frame over ${MAX_FRAME_BYTES} bytes dropped`));
    channel.onExit((code) => {
      cancelWelcome();
      if (this.channel === channel) this.channel = null;
      this.fail(attempt, welcomed ? st.machines.closed : st.machines.sshFailed(sshFailure(stderr()) || String(code)));
    });
    channel.stdin.write(`${JSON.stringify({ t: 'hello', protocol: AGENT_PROTOCOL } satisfies HubFrame)}\n`);
  }

  private welcome(attempt: number, channel: LinkChannel, facts: MachineFacts, sessions: DaemonSession[], bundle: AgentBundle) {
    if (facts.protocol !== AGENT_PROTOCOL) { this.fail(attempt, st.machines.protocol(facts.protocol, AGENT_PROTOCOL)); return; }
    if (nodeTooOld(facts.node)) { this.fail(attempt, st.machines.oldNode(facts.node, MIN_AGENT_NODE_MAJOR)); return; }
    this.online = channel;
    this.facts = facts;
    this.retryMs = FIRST_RETRY_MS;
    this.relayPort = facts.relayPort;
    if (this.policy) allowRelayHost(this.policy, facts.relayPort);
    // what nobody listened to is sent again by the resumes this welcome brings
    this.buffered = [];
    this.bufferedBytes = 0;
    this.daemonSessions = new Map(sessions.map((session) => [session.sid, { ...session }]));
    this.setState({
      state: 'online', node: facts.node, claude: facts.claude?.version ?? null,
      nodeOutdated: olderVersion(facts.node, this.nodeVersion),
      // the daemon still runs older files: it moves to ours once its sessions are done
      ...(facts.agentVersion !== bundle.version ? { agentPending: true } : {}),
    });
    // a copy: a listener may add one (a session adopted with attachRemote), which this welcome must not resume twice
    for (const listener of [...this.welcomeListeners]) listener(sessions, facts);
  }

  private handle(frame: DaemonFrame) {
    switch (frame.t) {
      case 'msg':
      case 'exit': {
        const known = this.daemonSessions.get(frame.sid);
        if (!known) this.daemonSessions.set(frame.sid, { sid: frame.sid, alive: frame.t === 'msg', lastSeq: frame.seq, written: 0 });
        else known.lastSeq = Math.max(known.lastSeq, frame.seq);
        const listener = this.listeners.get(frame.sid);
        if (listener) listener(frame);
        else this.keep(frame);
        return;
      }
      case 'rpcResult': {
        const pending = this.rpcs.get(frame.id);
        if (!pending) return;
        this.rpcs.delete(frame.id);
        pending.cancel();
        if (!frame.ok) pending.reject(new Error(frame.error));
        else if (RPC_RESULTS[pending.method](frame.value)) pending.resolve(frame.value);
        else pending.reject(new Error(st.machines.badInfo));
        return;
      }
      case 'relayOpen': this.openRelay(frame.cid); return;
      case 'relayData': this.relays.get(frame.cid)?.write(Buffer.from(frame.data, 'base64')); return;
      case 'relayEnd': this.relays.get(frame.cid)?.end(); return;
      case 'problem': this.log(`${this.machine.name}: ${frame.message.replace(/\p{Cc}/gu, ' ')}`); return;
      case 'welcome': this.log(`${this.machine.name}: second welcome dropped`); return;
    }
  }

  private keep(frame: SessionFrame) {
    const bytes = frame.t === 'msg' ? frame.line.length : frame.stderr.length;
    this.buffered.push({ frame, bytes });
    this.bufferedBytes += bytes;
    while (this.buffered.length > MAX_BUFFERED_FRAMES || (this.bufferedBytes > MAX_BUFFERED_BYTES && this.buffered.length > 1)) {
      this.bufferedBytes -= this.buffered.shift()?.bytes ?? 0;
    }
  }

  /** A connection to the daemon's relay port: piped to this bridge's own port, both ways. */
  private openRelay(cid: number) {
    if (this.relays.has(cid) || this.relays.size >= MAX_RELAY_STREAMS) { this.send({ t: 'relayEnd', cid }); return; }
    const socket = net.connect(this.hubPort, '127.0.0.1');
    this.relays.set(cid, socket);
    socket.on('data', (chunk: Buffer) => {
      for (let start = 0; start < chunk.length; start += RELAY_CHUNK_BYTES) {
        this.send({ t: 'relayData', cid, data: chunk.subarray(start, start + RELAY_CHUNK_BYTES).toString('base64') });
      }
    });
    socket.on('error', () => socket.destroy());
    socket.on('close', () => {
      if (this.relays.get(cid) !== socket) return;
      this.relays.delete(cid);
      this.send({ t: 'relayEnd', cid });
    });
  }
}

interface MachineInfo { installed: boolean; agentVersion: string; node: string }

/** The gate's `info` line: `{installed: false, node}` before the first install, else the agent's facts with `installed: true`. */
function parseInfo(output: string): MachineInfo | null {
  const line = output.split(/\r?\n/).find((each) => each.trim());
  let value: unknown;
  try { value = JSON.parse(line ?? ''); } catch { return null; }
  if (!isJson(value) || !isBoolean(value.installed)) return null;
  return { installed: value.installed, agentVersion: isText(value.agentVersion, 64) ? value.agentVersion : '', node: isText(value.node, 32) ? value.node : '' };
}
