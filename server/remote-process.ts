// A session's `claude` on a remote machine, behind the same ProcessHandle as a local one: it runs under the machine's
// daemon (agent/daemon.ts), which journals what it writes, numbered (seq), until the hub acknowledges it. So the hub
// keeps the highest seq it handled (`lastSeq`, persisted by the session), resumes from it after each welcome, drops what
// it already had, and acks what sessions.json keeps (`saved`). Its writes are numbered (`n`): those the daemon did not
// say it took go again after a welcome, a dead link may have lost them. The link going away does not end the process:
// only its exit frame does.
import type { ImageUpload } from '../shared/protocol.ts';
import { buildClaudeArgs, ControlReplies, type ElicitationAnswer, type LaunchOptions, launchVariables, type PermissionAnswer, type ProcessHandle, type ProcessHandlers, stdinPayloads } from './claude-process.ts';
import { st } from './i18n/index.ts';
import { isJson, type Json } from './json.ts';
import type { MachineLink, SessionFrame } from './machine-link.ts';

/** What a remote process needs of its machine's link. */
export type RemoteLink = Pick<MachineLink, 'listen' | 'onWelcome' | 'send' | 'known'>;

/**
 * writes kept until a welcome says the daemon took them (messages, answers, interrupts: a few), the oldest dropped past
 * either bound (a message with pictures can be large); the last one is always kept
 */
const MAX_UNCONFIRMED = 100;
const MAX_UNCONFIRMED_BYTES = 64 * 1024 * 1024;

export class RemoteProcess implements ProcessHandle {
  readonly sid: string;
  private link: RemoteLink;
  private handlers: ProcessHandlers;
  private handled: number;
  private acked: number;
  /** the highest seq sessions.json keeps: never acked beyond, or a crash would lose what the daemon then dropped */
  private kept: number;
  /** the `n` of the last write sent */
  private written: number;
  private unconfirmed: { n: number; line: string }[] = [];
  private exited = false;
  private exitWaiters: (() => void)[] = [];
  /** a stop asked while the link was down (its graceMs), sent after the next welcome */
  private pendingStop: number | null = null;
  private replies = new ControlReplies();
  // set once listening: what the link kept for the session comes at once, and may be its end
  private unlisten: () => void = () => {};
  private unwelcome: () => void = () => {};

  /** `after`: the last line already handled; `written`: the `n` of the last write the daemon took from this process. */
  constructor(link: RemoteLink, sid: string, after: number, written: number, handlers: ProcessHandlers) {
    this.link = link;
    this.sid = sid;
    this.handlers = handlers;
    this.handled = after;
    this.acked = after;
    this.kept = after;
    this.written = written;
    // after each welcome the daemon sends a session's lines only once asked: what came while the link was down, then live
    this.unwelcome = link.onWelcome((sessions) => {
      if (this.exited) return;
      const daemon = sessions.find((session) => session.sid === sid);
      // the daemon knows nothing of it any more (its folder was wiped): the process is gone with it
      if (!daemon) { this.exit({ code: null, signal: null, stderr: '', lost: true }); return; }
      this.resume();
      // what the link may have lost on its way down: the writes the daemon did not take, in order
      this.unconfirmed = this.unconfirmed.filter((each) => each.n > daemon.written);
      if (daemon.alive) for (const { n, line } of this.unconfirmed) this.link.send({ t: 'write', sid, line, n });
      if (this.pendingStop !== null && this.link.send({ t: 'stop', sid, graceMs: this.pendingStop })) this.pendingStop = null;
    });
    this.unlisten = link.listen(sid, (frame) => this.receive(frame));
    if (this.exited) this.unlisten();
  }

  get alive() { return !this.exited; }

  /** The highest journaled line handled: kept by the session, it is where the next attachRemote resumes from. */
  get lastSeq() { return this.handled; }

  /** Asks the daemon for the lines after lastSeq, then the control requests still waiting for an answer. */
  resume(): boolean { return this.link.send({ t: 'resume', sid: this.sid, after: this.handled }); }

  private receive(frame: SessionFrame) {
    if (this.exited) return;
    if (frame.t === 'exit') {
      // an earlier process's end, sent again (a resume the link kept while nobody listened)
      if (frame.seq <= this.handled) return;
      this.handled = frame.seq;
      this.exit({ code: frame.code, signal: frame.signal as NodeJS.Signals | null, stderr: frame.stderr, ...(frame.released ? { released: true } : {}), ...(frame.lost ? { lost: true } : {}) });
      return;
    }
    // seq 0: a live partial, never journaled; `again`: a control request still waiting, sent again at each resume
    if (frame.seq > 0 && !frame.again) {
      if (frame.seq <= this.handled) return;
      this.handled = frame.seq;
    }
    let message: unknown;
    try { message = JSON.parse(frame.line); } catch { return; }
    if (isJson(message) && !this.replies.settle(message)) this.handlers.onMessage(message);
  }

  /** sessions.json keeps `seq` as the session's remoteSeq: the daemon may drop the lines up to it. */
  saved(seq: number) {
    this.kept = Math.max(this.kept, seq);
    this.ack();
  }

  private ack() {
    const seq = Math.min(this.handled, this.kept);
    if (seq > this.acked && this.link.send({ t: 'ack', sid: this.sid, seq })) this.acked = seq;
  }

  private exit(info: Parameters<ProcessHandlers['onExit']>[0]) {
    if (this.exited) return;
    this.exited = true;
    this.ack();
    this.unlisten();
    this.unwelcome();
    this.replies.rejectAll();
    this.handlers.onExit(info);
    for (const resolve of this.exitWaiters.splice(0)) resolve();
  }

  private write(payload: Json): boolean {
    if (this.exited) return false;
    const line = JSON.stringify(payload);
    const n = this.written + 1;
    if (!this.link.send({ t: 'write', sid: this.sid, line, n })) return false;
    this.written = n;
    this.unconfirmed.push({ n, line });
    let bytes = this.unconfirmed.reduce((total, each) => total + each.line.length, 0);
    while (this.unconfirmed.length > 1 && (this.unconfirmed.length > MAX_UNCONFIRMED || bytes > MAX_UNCONFIRMED_BYTES)) bytes -= this.unconfirmed.shift()?.line.length ?? 0;
    return true;
  }

  send(text: string, images: readonly ImageUpload[] = []) { return this.write(stdinPayloads.user(text, images)); }
  answerPermission(requestId: string, answer: PermissionAnswer) { return this.write(stdinPayloads.permission(requestId, answer)); }
  answerElicitation(requestId: string, answer: ElicitationAnswer) { return this.write(stdinPayloads.elicitation(requestId, answer)); }
  refuseControl(requestId: string) { return this.write(stdinPayloads.refusal(requestId)); }
  interrupt() { return this.write(stdinPayloads.interrupt()); }
  /** Rejects at once while the link is down; one sent before it went settles when its answer is replayed by the resume. */
  control(request: Json): Promise<Json> { return this.replies.ask(request, (payload) => this.write(payload)); }

  /**
   * Asks the daemon to stop it (stdin ended, SIGTERM after graceMs, SIGKILL 3 s later) and resolves on its exit frame.
   * While the link is down the stop is kept and asked right after the next welcome (after the resume).
   */
  stop(graceMs: number): Promise<void> {
    if (this.exited) return Promise.resolve();
    return new Promise((resolve) => {
      this.exitWaiters.push(resolve);
      this.ack();
      if (!this.link.send({ t: 'stop', sid: this.sid, graceMs })) this.pendingStop = graceMs;
    });
  }

  /** Called by spawnRemote when the spawn could not be sent: an exit, as for a local process that cannot start. */
  failToStart() {
    queueMicrotask(() => this.exit({ code: 1, signal: null, stderr: st.machines.offline }));
  }
}

/** Starts a session's `claude` under the machine's daemon, with the same arguments and variables as a local one. */
export function spawnRemote(link: RemoteLink, launch: LaunchOptions, handlers: ProcessHandlers, idleMs: number): RemoteProcess {
  // the daemon goes on with the session's journal, if it has one: what the link still has of an earlier process is not
  // this one's. The writes of a new process count from 1
  const remote = new RemoteProcess(link, launch.sessionId, link.known(launch.sessionId)?.lastSeq ?? 0, 0, handlers);
  const sent = link.send({ t: 'spawn', sid: launch.sessionId, args: buildClaudeArgs(launch), cwd: launch.cwd, env: { ...launch.env, ...launchVariables(launch) }, idleMs });
  if (!sent) remote.failToStart();
  return remote;
}

/** Follows a session the daemon still runs, from the lines after `after` (the session's lastSeq). */
export function attachRemote(link: RemoteLink, sid: string, after: number, handlers: ProcessHandlers): RemoteProcess {
  const remote = new RemoteProcess(link, sid, after, link.known(sid)?.written ?? 0, handlers);
  remote.resume();
  return remote;
}
