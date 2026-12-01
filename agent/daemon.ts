// The daemon of a remote machine: it owns the `claude` processes of its sessions, journals what they write until the
// hub acknowledges it, and talks to one hub at a time over a local socket (the `attach` of an ssh connection pipes it).
// Open Space being off changes nothing for a session: it keeps working, or keeps waiting for an answer, and the hub
// reads everything back when it attaches again (resume). Nothing a hub or a session sends may bring it down: a frame or
// a line it cannot take is said (`problem`) and written to run/daemon.log.
import { type ChildProcessWithoutNullStreams, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { appendFileSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import type { Readable } from 'node:stream';
import { AGENT_PROTOCOL, type DaemonFrame, type HubFrame, isPartialMessage, MAX_FRAME_BYTES, type RpcMethod } from '../shared/agent-protocol.ts';
import { buildClaudeEnvironment } from '../server/environment.ts';
import { signalTree } from '../server/process-tree.ts';
import { Journal, SID, writeAtomic } from './journal.ts';
import { type Relay, startRelay } from './relay.ts';
import { type ClaudeCommand, callRpc, diskVersion, findClaude, machineFacts } from './rpc.ts';

export interface DaemonOptions {
  /** the agent's folder: run/, sessions/, relay-port */
  dir: string;
  /** how `claude` is started; found on the machine at each spawn when absent */
  claude?: ClaudeCommand;
}

export interface Daemon {
  socketPath: string;
  relayPort: number;
  /** settles once the daemon closed itself on an attach's `retireIfIdle` */
  retired: Promise<void>;
  /** stops listening and kills the sessions' processes; their journals stay, they are `lost` at the next start */
  close(): Promise<void>;
}

/**
 * Not hub frames: what `attach` sends first, before any hello, when the agent's files on disk are not the ones the
 * daemon runs. The daemon closes itself (`ok`) only with no session running and no hub attached, so the next one runs
 * the new files.
 */
export type RetireFrame = { t: 'retireIfIdle'; version: string };
export type RetireReply = { t: 'retire'; ok: boolean };

/** a session released at rest gets this long to end on its own after its stdin closes */
const RELEASE_GRACE_MS = 5000;
const KILL_AFTER_MS = 3000;
/** the end of stderr kept for the exit frame */
const STDERR_TAIL = 4000;
/** a process that exited while something it started still holds its stdout: its last lines get this long */
const EXIT_FLUSH_MS = 2000;
/** a `msg` frame around a line: t, a sid, the largest seq */
const MSG_ENVELOPE_BYTES = 128;
/** one argument or variable at most this (Linux's MAX_ARG_STRLEN), all of them at most SPAWN_BYTES */
const ARG_BYTES = 128 * 1024;
const SPAWN_BYTES = 1024 * 1024;
const ENV_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;
const LOG_BYTES = 1024 * 1024;
/** set in each session's environment: how a later daemon knows a leftover process is that session's */
const SID_VARIABLE = 'OPEN_SPACE_AGENT_SID';

/** Where the daemon listens: a unix socket in run/, a named pipe on Windows (where tests run). */
export function socketPath(dir: string): string {
  if (process.platform === 'win32') return `\\\\.\\pipe\\open-space-agent-${createHash('sha256').update(path.resolve(dir)).digest('hex').slice(0, 16)}`;
  return path.join(dir, 'run', 'daemon.sock');
}

/** Appends to run/daemon.log (started again past 1 MB): the detached daemon has no terminal. Never throws. */
export function daemonLog(dir: string, message: string) {
  const file = path.join(dir, 'run', 'daemon.log');
  const line = `${new Date().toISOString()} ${message}\n`;
  try {
    if ((statSync(file, { throwIfNoEntry: false })?.size ?? 0) > LOG_BYTES) writeFileSync(file, line, { mode: 0o600 });
    else appendFileSync(file, line, { mode: 0o600 });
  } catch { /* nowhere to say it */ }
}

/** Calls `onLine` for each newline-terminated line of `stream`; a line over `max` bytes is skipped and reported. */
function readLines(stream: Readable, max: number, onLine: (line: string) => void, onTooLong: () => void) {
  let parts: Buffer[] = [];
  let size = 0;
  let skipping = false;
  stream.on('data', (chunk: Buffer) => {
    let start = 0;
    for (let end = chunk.indexOf(10); end !== -1; end = chunk.indexOf(10, start)) {
      if (!skipping && size + end - start > max) onTooLong();
      else if (!skipping) {
        parts.push(chunk.subarray(start, end));
        const line = Buffer.concat(parts).toString('utf8').replace(/\r$/, '');
        if (line) onLine(line);
      }
      parts = [];
      size = 0;
      skipping = false;
      start = end + 1;
    }
    if (start >= chunk.length || skipping) return;
    size += chunk.length - start;
    if (size > max) { parts = []; size = 0; skipping = true; onTooLong(); return; }
    parts.push(chunk.subarray(start));
  });
}

/** The PATH of a session: where node, claude and claude's own installer live come first, whatever the hub sent. */
function sessionPath(current: string | undefined, claude: string): string {
  const entries = (current ?? '').split(path.delimiter).filter(Boolean);
  const first = [path.dirname(process.execPath), path.dirname(claude), path.join(os.homedir(), '.local', 'bin')];
  return [...new Set(first.filter((folder) => path.isAbsolute(folder) && !entries.includes(folder))), ...entries].join(path.delimiter);
}

/** Whether `pid` is still the process of session `sid` (Linux only: elsewhere a pid alone proves nothing). */
function stillSession(pid: number, sid: string): boolean {
  if (process.platform !== 'linux') return false;
  try {
    return readFileSync(`/proc/${pid}/environ`, 'utf8').split('\0').includes(`${SID_VARIABLE}=${sid}`) || readFileSync(`/proc/${pid}/cmdline`, 'utf8').includes(sid);
  } catch {
    return false;
  }
}

const isSpawnString = (value: unknown): value is string => typeof value === 'string' && !value.includes('\0') && Buffer.byteLength(value) <= ARG_BYTES;

/** What is wrong with a spawn frame's arguments, environment or folder, or null. */
function spawnProblem(frame: Extract<HubFrame, { t: 'spawn' }>): string | null {
  const { args, env, cwd } = frame;
  if (!Array.isArray(args) || !args.every(isSpawnString)) return 'bad args';
  if (!env || typeof env !== 'object' || !Object.entries(env).every(([name, value]) => ENV_NAME.test(name) && isSpawnString(value))) return 'bad env';
  const total = [...args, ...Object.entries(env).flat()].reduce((sum, text) => sum + Buffer.byteLength(text), 0);
  if (total > SPAWN_BYTES) return 'args and env too large';
  try {
    if (!isSpawnString(cwd) || !path.isAbsolute(cwd) || !statSync(cwd).isDirectory()) throw new Error();
  } catch {
    return `${String(cwd).slice(0, 200)} is not a folder`;
  }
  return null;
}

interface Session {
  sid: string;
  journal: Journal;
  child: ChildProcessWithoutNullStreams | null;
  /** control requests from claude still waiting for the hub's control_response, by request_id */
  open: Map<string, { seq: number; line: string }>;
  /** its turn is over and nothing waits for an answer */
  atRest: boolean;
  idleMs: number;
  idleTimer?: NodeJS.Timeout;
  stopTimers: NodeJS.Timeout[];
  releasing: boolean;
  stderr: string;
  /** the `n` of the last write its process took: a write sent again after a reconnection is not taken twice */
  written: number;
}

interface Hub {
  socket: net.Socket;
  state: 'new' | 'greeting' | 'ready';
  /** lines that came while the welcome was being made */
  backlog: string[];
  /** sessions whose live lines it gets: spawned in this connection, or resumed up to their last line */
  following: Set<string>;
  /** the resume running for a session; a newer one stops it */
  resumes: Map<string, number>;
}

const errorMessage = (error: unknown) => (error instanceof Error ? error.message : String(error));

function listenOn(server: net.Server, file: string): Promise<void> {
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(file, () => { server.off('error', reject); resolve(); });
  });
}

/** Whether a daemon answers on `file`: connecting without a hello leaves its hub attached. */
export function daemonAnswers(file: string): Promise<boolean> {
  return new Promise((resolve) => {
    const socket = net.connect(file);
    socket.once('connect', () => { socket.destroy(); resolve(true); });
    socket.once('error', () => resolve(false));
  });
}

export async function startDaemon(options: DaemonOptions): Promise<Daemon> {
  const { dir } = options;
  const sessionsDir = path.join(dir, 'sessions');
  for (const folder of [dir, path.join(dir, 'run'), sessionsDir]) mkdirSync(folder, { recursive: true, mode: 0o700 });
  const version = diskVersion();
  const claude = () => options.claude ?? findClaude();
  const sessions = new Map<string, Session>();
  let hub: Hub | null = null;
  let closed = false;
  let retiring = false;
  let relay: Relay;
  let ready!: () => void;
  const started = new Promise<void>((resolve) => { ready = resolve; });
  let retiredNow!: () => void;
  const retired = new Promise<void>((resolve) => { retiredNow = resolve; });

  const newSession = (journal: Journal): Session => ({ sid: journal.sid, journal, child: null, open: new Map(), atRest: true, idleMs: 0, stopTimers: [], releasing: false, stderr: '', written: 0 });
  const alive = () => [...sessions.values()].filter((session) => session.child).length;

  const writeStatus = () => {
    if (closed) return;
    try {
      writeAtomic(path.join(dir, 'run', 'daemon.json'), JSON.stringify({ pid: process.pid, version, alive: alive() }));
    } catch (error) {
      daemonLog(dir, `daemon.json: ${errorMessage(error)}`);
    }
  };

  /** One line to a hub; a frame over MAX_FRAME_BYTES is replaced by what says so. */
  const write = (target: Hub, frame: DaemonFrame | RetireReply) => {
    let line = JSON.stringify(frame);
    if (Buffer.byteLength(line) > MAX_FRAME_BYTES) {
      line = JSON.stringify(frame.t === 'rpcResult' ? { t: 'rpcResult', id: frame.id, ok: false, error: 'the answer is too large' } : { t: 'problem', message: `a ${frame.t} frame too large was left out` });
    }
    target.socket.write(`${line}\n`);
  };
  const attached = () => hub?.state === 'ready';
  const send = (frame: DaemonFrame) => { if (hub && attached()) write(hub, frame); };
  const problem = (target: Hub | null, message: string) => { if (target && !target.socket.destroyed) write(target, { t: 'problem', message }); };
  /** what went wrong: in the log, and to the hub when there is one */
  const report = (target: Hub | null, message: string) => {
    daemonLog(dir, message);
    problem(target ?? (attached() ? hub : null), message);
  };

  const scheduleIdle = (session: Session) => {
    clearTimeout(session.idleTimer);
    session.idleTimer = undefined;
    if (attached() || !session.child || !session.atRest || session.idleMs <= 0 || session.releasing) return;
    session.idleTimer = setTimeout(() => {
      session.releasing = true;
      stop(session, RELEASE_GRACE_MS);
    }, session.idleMs);
  };

  const stop = (session: Session, graceMs: number) => {
    const child = session.child;
    if (!child) return;
    child.stdin.end();
    session.stopTimers.push(
      setTimeout(() => signalTree(child.pid, 'SIGTERM'), graceMs),
      setTimeout(() => signalTree(child.pid, 'SIGKILL'), graceMs + KILL_AFTER_MS),
    );
  };

  const following = (session: Session) => hub && attached() && hub.following.has(session.sid) ? hub : null;
  const forward = (session: Session, line: string) => { following(session)?.socket.write(`${line}\n`); };
  /** the child still is this session's, and the session still is the daemon's (not forgotten, not closed) */
  const owns = (session: Session, child: ChildProcessWithoutNullStreams) => !closed && session.child === child && sessions.get(session.sid) === session;

  const onOutput = (session: Session, text: string) => {
    let message: { type?: unknown; request_id?: unknown };
    try { message = JSON.parse(text); } catch { return; }
    if (!message || typeof message !== 'object') return;
    if (Buffer.byteLength(JSON.stringify(text)) + MSG_ENVELOPE_BYTES > MAX_FRAME_BYTES) {
      report(null, `${session.sid}: a line of claude was too long, left out`);
      return;
    }
    if (isPartialMessage(message)) {
      const target = following(session);
      if (target) write(target, { t: 'msg', sid: session.sid, seq: 0, line: text });
      return;
    }
    let line: string;
    try {
      line = session.journal.append((seq) => ({ t: 'msg', sid: session.sid, seq, line: text }));
    } catch (error) {
      report(null, `${session.sid}: a line of claude could not be kept: ${errorMessage(error)}`);
      return;
    }
    const requestId = typeof message.request_id === 'string' ? message.request_id : null;
    if (message.type === 'control_request' && requestId) session.open.set(requestId, { seq: session.journal.meta.lastSeq, line: text });
    if (message.type === 'control_cancel_request' && requestId) session.open.delete(requestId);
    // a suggestion after the result, or claude answering a control request of the hub's, is no new work
    if (message.type === 'result') session.atRest = session.open.size === 0;
    else if (message.type !== 'prompt_suggestion' && message.type !== 'control_response') session.atRest = false;
    forward(session, line);
    scheduleIdle(session);
  };

  /** Journals the end of a session's process (or of its start) and tells the hub. */
  const ended = (session: Session, frame: Omit<Extract<DaemonFrame, { t: 'exit' }>, 't' | 'sid' | 'seq'>) => {
    try {
      const line = session.journal.append((seq) => ({ t: 'exit', sid: session.sid, seq, ...frame }));
      session.journal.setAlive(false, null);
      forward(session, line);
    } catch (error) {
      report(null, `${session.sid}: its end could not be kept: ${errorMessage(error)}`);
    }
    writeStatus();
  };

  const finish = (session: Session, child: ChildProcessWithoutNullStreams, code: number | null, signal: string | null) => {
    if (!owns(session, child)) return;
    session.child = null;
    clearTimeout(session.idleTimer);
    for (const timer of session.stopTimers) clearTimeout(timer);
    session.stopTimers = [];
    session.open.clear();
    // what its commands left running goes with it (on Windows the tree cannot be found once its root is gone)
    if (process.platform !== 'win32') signalTree(child.pid, 'SIGKILL');
    ended(session, { code, signal, stderr: session.stderr, ...(session.releasing ? { released: true } : {}) });
  };

  const launch = (target: Hub, frame: Extract<HubFrame, { t: 'spawn' }>) => {
    const { sid, idleMs } = frame;
    if (typeof sid !== 'string' || !SID.test(sid)) return problem(target, 'spawn: sid is not a UUID');
    const wrong = spawnProblem(frame);
    if (wrong) return problem(target, `spawn ${sid}: ${wrong}`);
    const existing = sessions.get(sid);
    if (existing?.child) return problem(target, `spawn ${sid}: it is running`);
    const session = existing ?? newSession(Journal.open(sessionsDir, sid));
    sessions.set(sid, session);
    // a new process: the hub counts its writes from 1 again
    Object.assign(session, { open: new Map(), atRest: true, idleMs: Number(idleMs) > 0 ? Number(idleMs) : 0, releasing: false, stderr: '', written: 0 });
    target.following.add(sid);
    const command = claude();
    if (!command) return ended(session, { code: null, signal: null, stderr: 'claude was not found on this machine' });
    const env: NodeJS.ProcessEnv = { ...buildClaudeEnvironment(process.env), ...frame.env, [SID_VARIABLE]: sid };
    env.PATH = sessionPath(env.PATH, command.command);
    let child: ChildProcessWithoutNullStreams;
    try {
      child = spawn(command.command, [...command.args, ...frame.args], { cwd: frame.cwd, env, stdio: ['pipe', 'pipe', 'pipe'], detached: process.platform !== 'win32', windowsHide: true });
    } catch (error) {
      return ended(session, { code: null, signal: null, stderr: `claude could not start: ${errorMessage(error)}` });
    }
    session.child = child;
    session.journal.setAlive(true, child.pid ?? null);
    writeStatus();
    readLines(child.stdout, MAX_FRAME_BYTES, (text) => {
      if (!owns(session, child)) return;
      try { onOutput(session, text); } catch (error) { report(null, `${sid}: ${errorMessage(error)}`); }
    }, () => { if (owns(session, child)) report(null, `${sid}: a line of claude was too long, left out`); });
    child.stderr.on('data', (chunk: Buffer) => { session.stderr = (session.stderr + chunk.toString()).slice(-STDERR_TAIL); });
    child.stdin.on('error', () => {});
    let flush: NodeJS.Timeout | undefined;
    child.on('exit', (code, signal) => { flush = setTimeout(() => finish(session, child, code, signal), EXIT_FLUSH_MS); });
    child.on('close', (code, signal) => { clearTimeout(flush); finish(session, child, code, signal); });
    child.on('error', (error) => {
      if (!owns(session, child)) return;
      session.stderr += `claude could not start: ${errorMessage(error)}`;
      finish(session, child, null, null);
    });
  };

  const drain = (socket: net.Socket) => new Promise<void>((resolve) => {
    const done = () => { socket.off('drain', done); socket.off('close', done); resolve(); };
    socket.on('drain', done);
    socket.on('close', done);
  });

  const resume = async (target: Hub, session: Session, after: number) => {
    const run = (target.resumes.get(session.sid) ?? 0) + 1;
    target.resumes.set(session.sid, run);
    target.following.delete(session.sid);
    if (after < session.journal.meta.acked) problem(target, `${session.sid}: the lines up to ${session.journal.meta.acked} are gone`);
    let cursor = after;
    for (;;) {
      if (hub !== target || target.resumes.get(session.sid) !== run || sessions.get(session.sid) !== session) return;
      const next = session.journal.next(cursor);
      if (!next) break;
      cursor = next.seq;
      if (!target.socket.write(`${next.line}\n`)) await drain(target.socket);
    }
    target.following.add(session.sid);
    for (const request of session.open.values()) {
      if (request.seq <= after) write(target, { t: 'msg', sid: session.sid, seq: request.seq, line: request.line, again: true });
    }
  };

  const forget = (session: Session) => {
    sessions.delete(session.sid);
    const child = session.child;
    session.child = null;
    clearTimeout(session.idleTimer);
    for (const timer of session.stopTimers) clearTimeout(timer);
    if (child) { child.stdin.end(); signalTree(child.pid, 'SIGKILL'); }
    writeStatus();
    session.journal.remove();
  };

  const detach = (target: Hub) => {
    if (hub !== target) return;
    hub = null;
    relay.dropAll();
    for (const session of sessions.values()) scheduleIdle(session);
  };

  const welcome = async (target: Hub) => {
    const facts = await machineFacts(claude(), version, relay.port);
    if (hub !== target) return;
    const list = [...sessions.values()].map((session) => ({ sid: session.sid, alive: !!session.child, lastSeq: session.journal.meta.lastSeq, written: session.written }));
    write(target, { t: 'welcome', facts, sessions: list });
    target.state = 'ready';
    for (const session of sessions.values()) scheduleIdle(session);
    for (const line of target.backlog.splice(0)) onFrame(target, line);
  };

  const sessionOf = (target: Hub, sid: unknown, what: string) => {
    const session = typeof sid === 'string' ? sessions.get(sid) : undefined;
    if (!session) problem(target, `${what}: no session ${String(sid)}`);
    return session;
  };

  /** Before any hello: an attach asking the daemon to make way for newer files. */
  const retire = (target: Hub, frame: RetireFrame) => {
    const ok = !retiring && !hub && alive() === 0 && typeof frame.version === 'string' && frame.version !== version;
    if (ok) retiring = true;
    target.socket.end(`${JSON.stringify({ t: 'retire', ok } satisfies RetireReply)}\n`, () => {
      if (ok) daemon.close().then(retiredNow, retiredNow);
    });
  };

  const handle = (target: Hub, line: string) => {
    if (target.state === 'greeting') { target.backlog.push(line); return; }
    let frame: HubFrame | RetireFrame;
    try {
      frame = JSON.parse(line);
      if (!frame || typeof frame !== 'object' || typeof frame.t !== 'string') throw new Error();
    } catch {
      problem(target, 'not a frame');
      return;
    }
    if (target.state === 'new') {
      if (frame.t === 'retireIfIdle') { retire(target, frame); return; }
      if (frame.t !== 'hello' || frame.protocol !== AGENT_PROTOCOL || retiring) {
        problem(target, frame.t !== 'hello' ? 'hello first' : retiring ? 'this daemon is making way for a newer one' : `this agent speaks protocol ${AGENT_PROTOCOL}, not ${String(frame.protocol)}`);
        target.socket.end();
        return;
      }
      // the new hub replaces the old one (an ssh connection left behind)
      if (hub) { const old = hub; detach(old); old.socket.destroy(); }
      hub = target;
      target.state = 'greeting';
      for (const session of sessions.values()) clearTimeout(session.idleTimer);
      welcome(target).catch((error: unknown) => { report(target, errorMessage(error)); target.socket.end(); });
      return;
    }
    switch (frame.t) {
      case 'hello': problem(target, 'hello twice'); return;
      case 'spawn': launch(target, frame); return;
      case 'write': {
        const session = sessionOf(target, frame.sid, 'write');
        if (!session) return;
        if (!session.child || typeof frame.line !== 'string') { problem(target, `write: ${session.sid} is not running`); return; }
        const n = Number(frame.n);
        if (!Number.isSafeInteger(n) || n < 1) { problem(target, `write: ${session.sid}: no write number`); return; }
        // sent again after a reconnection, it reached claude already
        if (n <= session.written) return;
        session.written = n;
        try {
          const message = JSON.parse(frame.line) as { type?: unknown; response?: { request_id?: unknown } };
          // claude gets one answer per request: a second one (another screen of the hub's, a retry) never reaches it
          if (message.type === 'control_response' && typeof message.response?.request_id === 'string' && !session.open.delete(message.response.request_id)) {
            problem(target, `write: ${session.sid}: request ${message.response.request_id} is already answered or withdrawn`);
            return;
          }
          if (message.type === 'user') session.atRest = false;
        } catch { /* claude says what it makes of it */ }
        session.child.stdin.write(`${frame.line}\n`);
        return;
      }
      case 'stop': {
        const session = sessionOf(target, frame.sid, 'stop');
        if (session) stop(session, Number(frame.graceMs) >= 0 ? Number(frame.graceMs) : 0);
        return;
      }
      case 'resume': {
        const session = sessionOf(target, frame.sid, 'resume');
        if (session) resume(target, session, Number(frame.after) || 0).catch((error: unknown) => report(target, errorMessage(error)));
        return;
      }
      case 'ack': {
        const session = sessionOf(target, frame.sid, 'ack');
        if (session) session.journal.ack(Number(frame.seq) || 0);
        return;
      }
      case 'forget': {
        const session = sessionOf(target, frame.sid, 'forget');
        if (session) forget(session);
        return;
      }
      case 'rpc': {
        const { id, method, params } = frame;
        callRpc(method as RpcMethod, params, claude).then(
          (value) => { if (hub === target) write(target, { t: 'rpcResult', id, ok: true, value }); },
          (error: unknown) => { if (hub === target) write(target, { t: 'rpcResult', id, ok: false, error: errorMessage(error) }); },
        );
        return;
      }
      case 'relayData': relay.data(frame.cid, String(frame.data)); return;
      case 'relayEnd': relay.end(frame.cid); return;
      default: problem(target, `unknown frame ${String((frame as { t: unknown }).t)}`);
    }
  };

  const onFrame = (target: Hub, line: string) => {
    try { handle(target, line); } catch (error) { report(target, `a frame failed: ${errorMessage(error)}`); }
  };

  const connections = new Set<net.Socket>();
  const server = net.createServer((socket) => {
    connections.add(socket);
    const target: Hub = { socket, state: 'new', backlog: [], following: new Set(), resumes: new Map() };
    socket.on('error', () => {});
    socket.on('close', () => { connections.delete(socket); detach(target); });
    // its lines wait (paused) until the daemon is up
    started.then(() => readLines(socket, MAX_FRAME_BYTES, (line) => onFrame(target, line), () => problem(target, 'frame too long')));
  });

  // the socket first: a daemon that finds another one running leaves without writing anything
  const file = socketPath(dir);
  try {
    await listenOn(server, file);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== 'EADDRINUSE' || process.platform === 'win32' || (await daemonAnswers(file))) throw error;
    // a socket file a dead daemon left
    rmSync(file, { force: true });
    await listenOn(server, file);
  }

  try {
    // the processes of a previous daemon are not ours anymore (the machine restarted, or the daemon was killed)
    for (const sid of Journal.list(sessionsDir)) {
      const journal = Journal.open(sessionsDir, sid);
      if (journal.meta.alive) {
        // one still running can only be killed when it surely is that session's; elsewhere it ends at its stdin's end
        if (journal.meta.pid && stillSession(journal.meta.pid, sid)) signalTree(journal.meta.pid, 'SIGKILL');
        journal.append((seq) => ({ t: 'exit', sid, seq, code: null, signal: null, stderr: '', lost: true }));
        journal.setAlive(false, null);
      }
      sessions.set(sid, newSession(journal));
    }
    relay = await startRelay(dir, { attached, send });
  } catch (error) {
    for (const session of sessions.values()) session.journal.close();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    throw error;
  }
  writeStatus();
  ready();

  const daemon: Daemon = {
    socketPath: file,
    relayPort: relay.port,
    retired,
    async close() {
      if (closed) return;
      closed = true;
      for (const session of sessions.values()) {
        clearTimeout(session.idleTimer);
        for (const timer of session.stopTimers) clearTimeout(timer);
        if (session.child) { session.child.stdin.end(); signalTree(session.child.pid, 'SIGKILL'); }
        session.journal.close();
      }
      for (const socket of connections) socket.destroy();
      await relay.close();
      await new Promise<void>((resolve) => server.close(() => resolve()));
    },
  };
  return daemon;
}
