// One session = one conversation with Claude Code in one folder. It owns the claude process (started when
// a message needs it, released when idle), the event log, the state machine and the requests waiting for
// the user; everything it does is published as events with a sequence number.
import { randomUUID } from 'node:crypto';
import { statSync } from 'node:fs';
import path from 'node:path';
import { tail } from '../shared/activity.ts';
import type { ClaudeSettings } from '../shared/claude-settings.ts';
import { cleanPending, MAX_DISMISSED } from '../shared/pending.ts';
import type { AccountsBrowser, AttentionKind, BackgroundTask, ChromeView, GitPending, ImageUpload, Inspection, InspectView, LoggedEvent, McpAction, OfficeEvent, PermissionDecision, PermissionPrompt, Quota, RemoteControl, ServerMessage, SessionInfo, SlashCommand, SessionState, TuneChange, UsageReport, WorktreeInfo } from '../shared/protocol.ts';
import { VIDEO_EXTENSIONS } from './attachments.ts';
import { chromeNote, placeNote, renameNote, secretsNote, sharedBrowserNote, type ExitInfo, type LaunchOptions, type ProcessHandle, type ProcessHandlers } from './claude-process.ts';
import type { KeysCard } from '../shared/secrets.ts';
import { agentLaunch } from './conversations.ts';
import { st } from './i18n/index.ts';
import { asString, type Json } from './json.ts';
import { parseContextUsage, parseMcpServers, parseUsageReport, quotaFromUsage } from './inspect.ts';
import type { ShellRunner } from './shell.ts';
import { Normalizer, describeRequest, elicitationContent, type ChromeSight, type ElicitationField, type ElicitationRequest, type InitInfo, type LimitHit, type ScheduleChange, type ToolRequest, type TurnResult } from './normalizer.ts';
import { applySchedule, noSchedules, pendingSchedules, scheduledUntil, type Schedules } from './schedules.ts';
import type { SessionLog } from './session-log.ts';
import { initialContext, reduce, type MachineContext, type MachineInput } from './session-state.ts';
import { checkoutHome } from './worktrees.ts';

/**
 * A session's process: here, or on a remote machine, whose daemon numbers its lines (`lastSeq`, see
 * server/remote-process.ts) and may drop them once sessions.json keeps them (`saved`).
 */
export type SessionProcess = ProcessHandle & { readonly lastSeq?: number; saved?: (seq: number) => void };

export interface SessionDeps {
  spawnProcess: (launch: LaunchOptions, handlers: ProcessHandlers) => SessionProcess;
  log: SessionLog;
  broadcast: (message: ServerMessage) => void;
  /** save sessions.json soon */
  persist: () => void;
  onInitCommands: (names: string[]) => void;
  onCommandDetails: (commands: SlashCommand[]) => void;
  onQuota: (quota: Quota) => void;
  /** the real path of the working directory if it is still allowed, otherwise null */
  allowedDirectory: (cwd: string) => string | null;
  /** the session now waits for the user (a turn ended, a permission or a question, an error) */
  onAttention?: (kind: AttentionKind, session: SessionInfo) => void;
  /** a sub-agent is done, its task finished or stopped (`type`: its subagent_type) */
  onSubagentLeft?: (type: string) => void;
  /** whether the session's process was launched with the shared browser (server/shared-browser.ts) */
  sharedBrowser?: () => boolean;
  /** whether the session's process was launched with the user's own Chrome (claude --chrome) */
  chrome?: () => boolean;
  /** the names of the keys the user gave it (server/secrets.ts); absent without os-secret */
  secretNames?: () => string[];
  /** of those, the ones handed from the vault (server/vault.ts); absent without a vault */
  inheritedSecrets?: () => string[];
  /** stores a picture sent by the user and returns its name (see attachments.ts) */
  saveImage: (image: ImageUpload) => string;
  /** where a file the user uploaded is (see uploads.ts), or null */
  uploadPath?: (id: string) => string | null;
  /** keeps a copy of a file Claude sent; its stored name, or null (see attachments.ts); read through its machine for a remote session */
  copyFile?: (path: string) => string | null | Promise<string | null>;
  /** keeps a copy of the files a published page loads, by the path it names them with; the stored bundle's name, or null (see attachments.ts) */
  bundlePage?: (page: string, files: Readonly<Record<string, string>>) => string | null | Promise<string | null>;
  /** whether its remote machine is connected now; absent: it runs on this computer, always reachable */
  reachable?: () => boolean;
  /** its process was stopped for good (closed by the user, its caps, finish_run): its remote machine may forget it */
  onClosed?: () => void;
  /** how many claude processes are alive across all sessions */
  liveCount: () => number;
  /** the project a folder belongs to when it is not its own (a mod's folder: the mods folder), else null */
  projectHome?: (cwd: string) => string | null;
  maxLive: number;
  /** at the limit: lets the process of a session waiting the longest go, to start this one */
  makeRoom?: () => void;
  idleMs: number;
  /** who the other sessions named in a message by "@" are, for Claude, woken up to be reached ('' : none named) */
  mentioned?: (text: string) => string;
  /** the user's first name and the note for every new agent (Preferences.agentNote), read when a conversation starts */
  identity?: () => { user: string; note: string };
  /** the Claude Code settings chosen for Open Space's sessions (Preferences.claude), read at each launch */
  claudeSettings?: () => ClaudeSettings;
  /** files the session may not read nor change: Open Space's keys (claude-process.ts hiddenRules) */
  hidden?: readonly string[];
  /** Claude Code predicts the next message after each turn (Preferences.promptSuggestions), read at each launch */
  promptSuggestions?: () => boolean;
  /** the name of the session a SendMessage call goes to (see Normalizer) */
  peerName?: (address: string) => string;
  /** time source, replaceable in tests */
  now?: () => number;
  /** runs a command typed with "!" (see shell.ts) */
  runShell?: ShellRunner;
  /** how long an empty turn (see onResult) and an interrupt without answer (see sendNow) are given, in ms; shorter in tests */
  graceMs?: number;
  /**
   * the session is done for now: its turn ended and nothing is queued (`done`, or `failed` when Claude Code ended it
   * on an error), the user stopped it (`interrupted`), or its process went away on its own or was closed (`exited`);
   * what a merge under way waits for
   */
  onTurnEnd?: (session: SessionInfo, how: TurnEnd) => void;
  /** a compaction asked by autoCompact ended without compacting (the session limit reached, most often) */
  onAutoCompactFailed?: () => void;
  /** /clear started a new conversation: its tags are gone, its first plain message may name new ones */
  onCleared?: () => void;
  /** when the five-hour window of the last usage known resets (epoch ms), if ahead: the pause of a limit that does not say it */
  knownReset?: () => number | null;
  /** a pause of the usage limit began, moved or was lifted: the timer that resumes the sessions is set again */
  onPauseChanged?: () => void;
}

export type TurnEnd = 'done' | 'failed' | 'interrupted' | 'exited';

/** Why we asked the process to stop (null = nobody did: it ended or crashed on its own). */
/** `after`: what follows once the process is gone (a relaunch). */
type StopRequest = { reason: 'closed' | 'idle'; note: string; after?: () => void } | null;

/** A request waiting for the user: what to send back, and what to show. */
/** `given`: an `os-secret ask` (no tool call of Claude Code's), told the names given, or null when refused or cancelled */
/** `fields`: an MCP server's elicitation, answered with an action and these values, not with a tool permission */
interface PendingRequest { input: Record<string, unknown>; suggestions: Json[]; prompt: PermissionPrompt; given?: (names: string[] | null) => void; fields?: ElicitationField[] }

/** Session fields that are computed, not stored. */
export type StoredInfo = Omit<SessionInfo, 'permissions' | 'lastSeq' | 'remote' | 'secrets' | 'inheritedSecrets' | 'checkout' | 'suggestion'>;

/** How long a finished run stays after its last turn before closing (Session.finishAfterTurn), and one that never said so. */
const FINISH_DELAY_MS = 5000;
const RUN_LEFT_MS = 60 * 60_000;
const LAST_MESSAGE_LENGTH = 400;
const GRACE_MS = 3000;
/** The text being written is sent at most this often: one message per chunk would flood the clients. */
const PARTIAL_EVERY_MS = 80;
/** get_usage calls claude.ai: asked at most this often per session (see askUsage) */
const USAGE_EVERY_MS = 5 * 60_000;
/** How long a session stopped by a limit whose reset is unknown is paused at most. */
const UNKNOWN_RESET_PAUSE_MS = 5 * 60 * 60_000;
/** The pause when the reset given is already past while the limit still holds. */
const PAST_RESET_PAUSE_MS = 15 * 60_000;

export class Session {
  private info: StoredInfo;
  private context: MachineContext;
  private deps: SessionDeps;
  private process: SessionProcess | null = null;
  /** the last remote process, kept past its end: the lines up to its exit are acked once sessions.json keeps them */
  private lastRemote: SessionProcess | null = null;
  private normalizer: Normalizer | null = null;
  /** the only record of the requests waiting for the user; emptied at the end of each turn and when the process goes */
  private requests = new Map<string, PendingRequest>();
  /**
   * the requests the thread shows as asked and not answered when the process of a remote machine is followed again
   * (adopt): its daemon asks them again (`again`), and they are waiting already, not asked twice
   */
  private askedBefore = new Set<string>();
  /** the real path the current process runs in, used to shorten paths in permission texts */
  private folder = '';
  /** first names of sub-agents already used in this session, kept across resumes */
  private subagentNames = new Set<string>();
  private idleTimer: NodeJS.Timeout | null = null;
  /** wake-ups and cron jobs the process holds (they die with it) */
  private schedules: Schedules = noSchedules();
  private stopRequest: StopRequest = null;
  private interrupted = false;
  /** the pictures of the queued messages, by queue id: kept in memory only (a restart keeps the texts, not them) */
  private finishing = false;
  /** finish_run said this turn has nothing for the user: the bots are not told it ended; the next message lifts it */
  private quietFinish = false;
  /** a trigger's caps (0: none), and what the run spent so far at list prices */
  private caps = { cost: 0, minutes: 0 };
  private spent = 0;
  private capped = false;
  /** the time cap's timer, while it runs: stopped during a pause of the usage limit */
  private capTimer: NodeJS.Timeout | null = null;
  /** when the time cap stops the run (epoch ms), while its timer runs */
  private capDeadline = 0;
  /** what is left of the time cap (ms), counted again when its timer starts */
  private capLeft = 0;
  private queuedImages = new Map<string, readonly ImageUpload[]>();
  /** the other files of the queued messages, by queue id, as their upload ids (same) */
  private queuedFiles = new Map<string, readonly string[]>();
  /** the text being written not sent yet, by who writes it */
  private partials = new Map<string, string>();
  private partialTimer: NodeJS.Timeout | null = null;
  /** when get_usage was last asked for the header's usage (see askUsage) */
  private usageAskedAt = Number.NEGATIVE_INFINITY;
  /** where other Claude Code sessions reach the current process (see InitInfo), '' before its init */
  private socket = '';
  /** the commands run with "!" since the last message, with what they wrote, in Claude Code's own format: they go with the next one */
  private shellNotes: string[] = [];
  /** the "!" commands still running, by their id, to stop them */
  /** the "!" commands still running: how to stop each, and its end */
  private shells = new Map<string, { stop: AbortController; done: Promise<unknown> }>();
  /** something happened in the turn under way (or since the last one ended): an empty result does not end a real turn */
  private turnOutput = false;
  /** /clear's turn, empty: it ends at once (see onResult) */
  private cleared = false;
  /** an empty result waiting to see whether the turn goes on (see onResult) */
  private emptyResult: NodeJS.Timeout | null = null;
  /** Remote Control, while it is on: it lasts as long as the process, which is then never released for being idle */
  private remote: RemoteControl | undefined;
  /** the page its agent last had in the user's own Chrome (see onChrome) */
  private chrome: ChromeView | undefined;
  /** the next message Claude Code predicts, offered in the field until a message is sent (see onSuggestion) */
  private suggestion: string | undefined;
  /** Open Space compacts the conversation on its own (see autoCompact): how the session was before, to go back to it */
  private autoCompaction: { resting: boolean; hadProcess: boolean; compacted: boolean } | null = null;
  /** its worktree is being made: messages wait in the queue, nothing starts until it is ready */
  private preparing = false;
  /** the main checkout's folder when its own is in a worktree made outside Open Space (SessionInfo.checkout) */
  private checkout: string | null;

  constructor(info: StoredInfo, deps: SessionDeps) {
    this.info = info;
    this.deps = deps;
    this.context = initialContext(info.state);
    this.checkout = info.machine ? null : checkoutHome(info.cwd) ?? deps.projectHome?.(info.cwd) ?? null;
  }

  get id() { return this.info.id; }
  /** what the vault needs to know of it, read without a snapshot (server/secrets.ts KeyPlace) */
  get keyPlace() { return { name: this.info.name, cwd: this.info.cwd, project: this.info.project, trigger: !!this.info.trigger, untrusted: !!this.info.untrusted, spawned: !!this.info.spawned }; }
  get alive() { return !!this.process?.alive; }
  /** its process is alive but asked to go, having waited long enough: it no longer counts against the limit */
  get leaving() { return !!this.process?.alive && this.stopRequest?.reason === 'idle'; }
  /** True when a SendMessage address ("uds:/tmp/…" or the path alone) is this session's live process. */
  answersAt(address: string) { return !!this.socket && this.alive && address.replace(/^uds:/, '') === this.socket; }
  snapshot(): SessionInfo {
    const secrets = this.deps.secretNames?.() ?? [];
    const inherited = this.deps.inheritedSecrets?.() ?? [];
    return { ...this.info, permissions: [...this.requests.values()].map((request) => request.prompt), lastSeq: this.deps.log.lastSeq, ...(this.checkout && !this.info.worktree ? { checkout: this.checkout } : {}), ...(this.remote ? { remote: this.remote } : {}), ...(this.chrome ? { chrome: this.chrome } : {}), ...(this.suggestion ? { suggestion: this.suggestion } : {}), ...(secrets.length ? { secrets } : {}), ...(inherited.length ? { inheritedSecrets: inherited } : {}) };
  }

  /**
   * What sessions.json is about to keep of its remote process (its remoteSeq), to be called once it is written: its
   * daemon may then drop the lines up to it.
   */
  remoteKept(): (() => void) | undefined {
    const handle = this.lastRemote;
    const seq = this.info.remoteSeq ?? 0;
    return handle?.saved ? () => handle.saved?.(seq) : undefined;
  }

  private now() { return (this.deps.now ?? Date.now)(); }

  private publish() {
    this.deps.broadcast({ t: 'session', session: this.snapshot() });
    this.deps.persist();
  }

  /** Puts the last exchanges of a resumed conversation in the thread, under a note, so the user sees where it was. */
  showHistory(title: string, exchanges: readonly { who: 'user' | 'assistant'; text: string }[]) {
    this.record({ k: 'note', text: exchanges.length ? st.sessions.resumedWithHistory(title) : st.sessions.resumed(title) });
    for (const { who, text } of exchanges) this.record(who === 'user' ? { k: 'start', text } : { k: 'say', who: 'chef', text });
    this.record({ k: 'note', text: st.sessions.nextMessageContinues });
  }

  /** Records an event in the log and sends it to the clients. */
  private record(ev: OfficeEvent) {
    const logged = this.deps.log.append(this.now(), ev);
    this.deps.broadcast({ t: 'ev', sessionId: this.info.id, seq: logged.seq, at: logged.at, ev });
  }

  private apply(input: MachineInput, reason?: string) {
    const next = reduce(this.context, input);
    const changed = next.state !== this.context.state;
    this.context = next;
    if (changed) {
      // since when it works: a permission or a question on the way does not start it again
      const busy = (state: SessionState) => state === 'starting' || state === 'work' || state === 'perm';
      if (!busy(next.state)) this.info.busySince = undefined;
      else if (!busy(this.info.state)) this.info.busySince = this.now();
      this.info.state = next.state;
      this.info.stateSince = this.now();
      this.record({ k: 'state', state: next.state, reason });
    }
    this.publish();
    if (changed && next.state === 'error') this.deps.onAttention?.('error', this.snapshot());
  }

  /** Called at startup for sessions found in a running state: their process died with the previous server. */
  markInterrupted() {
    if (this.info.state === 'starting' || this.info.state === 'work' || this.info.state === 'perm') {
      this.apply({ type: 'exit', reason: 'closed' }, st.sessions.stopped.serverStopped);
    }
  }

  /** True while a turn runs: a message sent now waits in the queue until the turn ends. */
  private get busy() {
    return !!this.process?.alive && (this.context.state === 'starting' || this.context.state === 'work' || this.context.state === 'perm');
  }

  /** False while the remote machine it runs on is not connected: nothing can be written to its process. */
  private get reachable() { return this.deps.reachable?.() ?? true; }

  /** Throws when its remote machine is not connected, saying so (`text`). */
  private checkReachable(text: string) {
    if (!this.reachable) throw new Error(text);
  }

  /**
   * A message from the user. During a turn it waits in the queue (the user sees it, can take it back, or interrupt the
   * turn to send it at once with sendNow); it leaves when the turn ends. Otherwise it leaves now, after anything still queued.
   */
  send(text: string, images: readonly ImageUpload[] = [], files: readonly string[] = []) {
    const clean = text.trim();
    if (!clean && !images.length && !files.length) return;
    if (this.stopRequest) throw new Error(st.sessions.closing);
    const id = randomUUID();
    if (images.length) this.queuedImages.set(id, images);
    if (files.length) this.queuedFiles.set(id, files);
    this.info.queued = [...(this.info.queued ?? []), { id, text: clean, ...(images.length ? { images: images.length } : {}), ...(files.length ? { files: files.length } : {}) }];
    if (this.busy || this.preparing || this.paused) { this.publish(); return; }
    // its machine is offline: the message waits in the queue, and leaves once the machine is back (reconnected)
    if (!this.reachable) { this.publish(); throw new Error(st.machines.queuedOffline); }
    this.sendQueued();
  }

  /** True while the usage limit pauses it: what is sent waits in the queue until resumeAfterLimit. */
  get paused() { return this.info.pausedUntil !== undefined; }

  /** When it resumes on its own (epoch ms), while the usage limit pauses it. */
  get pausedUntil() { return this.info.pausedUntil; }

  /**
   * The usage limit stopped its turn: paused until `until`. A limit hit again during the pause (a cron of its own)
   * moves the pause later, never earlier, and keeps the wake-ups counted the first time.
   */
  pause(until: number) {
    if (!this.paused) {
      this.info.pausedCrons = pendingSchedules(this.schedules, this.now()) || undefined;
      this.stopCapClock();
    }
    this.info.pausedUntil = Math.max(this.info.pausedUntil ?? 0, until);
    this.publish();
    this.deps.onPauseChanged?.();
  }

  /** The pause is over, resumed or not: a trigger's run takes up its time cap where it was. */
  private liftPause() {
    if (!this.paused) return;
    this.info.pausedUntil = undefined;
    this.info.pausedCrons = undefined;
    this.startCapClock();
    this.deps.onPauseChanged?.();
  }

  /**
   * The limit has reset (or the user would not wait): Claude is told to go on, with the queue after it. A session
   * closed meanwhile is only unpaused.
   */
  resumeAfterLimit() {
    if (!this.paused) return;
    const crons = this.info.pausedCrons;
    // a process alive all along still has its wake-ups: only those of a process gone need making again
    const lost = this.process?.alive ? 0 : crons ?? 0;
    this.liftPause();
    if (this.context.state === 'closed') { this.publish(); return; }
    const resume = { id: randomUUID(), text: st.limit.resume(lost) };
    // a /clear sent meanwhile starts a new conversation: there is nothing to go on with
    if (!this.info.queued?.[0]?.text.startsWith('/clear')) this.info.queued = [resume, ...(this.info.queued ?? [])];
    if (this.busy || this.preparing) { this.publish(); return; }
    try {
      this.sendQueued();
    } catch (error) {
      // no process could start (too many alive): paused again, it tries once more a minute later
      this.info.queued = this.info.queued?.filter((message) => message.id !== resume.id);
      if (!this.info.queued?.length) this.info.queued = undefined;
      this.record({ k: 'note', text: error instanceof Error ? error.message : String(error) });
      this.pause(this.now());
      this.info.pausedCrons = crons;
    }
  }

  private onLimitHit(hit: LimitHit) {
    const until = hit.resetsAt ?? this.deps.knownReset?.() ?? this.now() + UNKNOWN_RESET_PAUSE_MS;
    this.pause(until > this.now() ? until : this.now() + PAST_RESET_PAUSE_MS);
  }

  /**
   * Its folder is being made (a worktree of its own): it shows as starting, with `note` in the thread, and what is
   * sent meanwhile waits in the queue.
   */
  startPreparing(note: string) {
    this.preparing = true;
    this.record({ k: 'note', text: note });
    this.apply({ type: 'prepare' });
  }

  /**
   * Its folder is being moved under it (its worktree going away, a merge being landed): like preparing, what is sent
   * waits in the queue and no process starts, but nothing shows. finishPreparing ends it.
   */
  hold() { this.preparing = true; }

  /** The folder is ready: the queue leaves (`send`), or stays for the user to send or take back (it could not be made). */
  finishPreparing(send: boolean) {
    this.preparing = false;
    this.apply({ type: 'prepared' });
    if (!send || this.context.state !== 'wait') return;
    try {
      this.sendQueued();
    } catch (error) {
      // refused (too many sessions alive): the queue stays, and the thread says why
      this.record({ k: 'note', text: error instanceof Error ? error.message : String(error) });
    }
  }

  /** From its next launch, without the folder's own settings (see trust.ts): its new folder runs code the user never accepted. */
  restrict() {
    this.info.untrusted = true;
    this.publish();
  }

  get isPreparing() { return this.preparing; }

  /** A note of Open Space in the thread, or the news of its branch. */
  announce(ev: Extract<OfficeEvent, { k: 'note' } | { k: 'branch' }>) { this.record(ev); }

  /**
   * Something Open Space asks of the session itself (merge its branch, open a pull request): `prompt` goes to Claude,
   * the thread shows `shown`, a short line in the user's name. Only between turns.
   */
  instruct(prompt: string, shown: string) {
    if (this.paused) throw new Error(st.limit.paused(this.info.name));
    if (this.busy || this.preparing || this.stopRequest || this.info.queued?.length) throw new Error(st.worktree.waitTurn(this.info.name));
    this.deliver(prompt, [], [], shown);
    this.publish();
  }

  /** Its worktree's state changed (what the branch holds, a merge under way), or it has none any more. */
  setWorktree(worktree: WorktreeInfo | undefined) {
    this.info.worktree = worktree;
    this.publish();
  }

  /**
   * Moves the session to another folder (into its worktree, or back to the main checkout), its process stopped first
   * (see stopForMove): its conversation goes on there, and is told where it now is with the next message (placeNote).
   */
  relocate(cwd: string, worktree: WorktreeInfo | undefined) {
    if (this.process?.alive) throw new Error(st.sessions.closing);
    // a conversation started before worktrees was never told where it works: from now on it is
    if (this.info.resumable || this.info.forkOf) this.info.toldPlace ??= this.info.cwd;
    this.info.cwd = cwd;
    this.info.worktree = worktree;
    this.checkout = checkoutHome(cwd) ?? this.deps.projectHome?.(cwd) ?? null;
    this.publish();
  }

  /** Stops the process (and Remote Control, the "!" commands) without closing the session: it waits, and its next message starts one again. */
  async stopForMove() {
    await Promise.all([this.setRemote(false), this.stopShells()]);
    this.clearIdleTimer();
    if (!this.process?.alive) return;
    this.stopRequest = { reason: 'idle', note: st.sessions.stopped.moved };
    await this.process.stop(2000);
  }

  /** Takes a message back from the queue. */
  unqueue(queueId: string) {
    this.queuedImages.delete(queueId);
    this.queuedFiles.delete(queueId);
    this.info.queued = this.info.queued?.filter((message) => message.id !== queueId);
    if (!this.info.queued?.length) this.info.queued = undefined;
    this.publish();
  }

  /** Sends the queue now: the running turn is interrupted, and the queue leaves when it ends. */
  sendNow() {
    // its folder is being made or moved: the queue leaves once it is done
    if (this.preparing) return;
    if (this.paused) { this.resumeAfterLimit(); return; }
    this.checkReachable(st.machines.queuedOffline);
    if (!this.busy) { this.sendQueued(); return; }
    this.interrupt();
    // an interrupt with no turn to stop (the session looked busy, Claude Code was waiting) never ends one: the queue
    // then leaves anyway, Claude Code takes it as soon as it can
    const timer = setTimeout(() => { if (this.busy && this.info.queued?.length && this.process?.alive) this.sendQueued(); }, this.deps.graceMs ?? GRACE_MS);
    timer.unref();
  }

  /** Sends the oldest queued messages as one: the plain ones together, a slash command alone (it must come first). */
  private sendQueued() {
    const queued = this.info.queued ?? [];
    if (!queued.length || this.paused || !this.reachable) return;
    const isCommand = (message: { text: string }) => message.text.startsWith('/');
    const firstCommand = queued.findIndex(isCommand);
    const count = firstCommand === 0 ? 1 : firstCommand === -1 ? queued.length : firstCommand;
    const batch = queued.slice(0, count);
    // the queue only shrinks once the message has left: a refusal (too many live sessions) keeps it
    this.deliver(batch.map((message) => message.text).filter(Boolean).join('\n\n'), batch.flatMap((message) => this.queuedImages.get(message.id) ?? []), batch.flatMap((message) => this.queuedFiles.get(message.id) ?? []));
    for (const message of batch) { this.queuedImages.delete(message.id); this.queuedFiles.delete(message.id); }
    this.info.queued = queued.length > count ? queued.slice(count) : undefined;
    this.publish();
  }

  /** `shown`: what the thread shows instead of the text. */
  private deliver(clean: string, images: readonly ImageUpload[], files: readonly string[] = [], shown?: string) {
    this.clearIdleTimer();
    this.suggestion = undefined;
    this.turnOutput = false;
    this.interrupted = false;
    // a new turn: what it ends with may be for the user again
    this.quietFinish = false;
    // a message calls a resting session back from the break room, and is news to read again
    this.info.resting = undefined;
    this.info.quietFrom = undefined;
    const command = /^\/(\S+)/.exec(clean)?.[1];
    if (command) this.info.command = command;
    if (command === 'compact') this.info.compacting = 'manual';
    const spawning = !this.process?.alive;
    if (spawning) {
      // a new conversation gets the name in its system prompt (see buildClaudeArgs), where it works, and the browsers its process was launched with
      const fresh = !this.info.resumable && !this.info.forkOf;
      if (fresh) {
        this.info.introducedAs = this.info.name;
        this.info.toldPlace = this.info.cwd;
        this.info.toldSecrets = this.deps.secretNames ? true : undefined;
      }
      this.startProcess();
      if (fresh) {
        this.info.toldSharedBrowser = this.deps.sharedBrowser?.() ? true : undefined;
        this.info.toldChrome = this.deps.chrome?.() ? true : undefined;
      }
      this.info.error = undefined;
    }
    let outgoing = clean;
    // a slash command must stay first in its message: the new name and the commands run with "!" then go with the next plain message
    if (this.info.introducedAs !== this.info.name && !command) {
      outgoing = renameNote(this.info.name) + clean;
      this.info.introducedAs = this.info.name;
    }
    // moved since it last worked (into its worktree, back to the main checkout): told where it now is
    if (this.info.toldPlace !== undefined && this.info.toldPlace !== this.info.cwd && !command) {
      outgoing = placeNote(this.info.cwd, this.info.worktree) + outgoing;
      this.info.toldPlace = this.info.cwd;
    }
    // the shared browser or the user's Chrome came after its conversation started, or replaced the other: told what it is for, once
    if (!this.info.toldSharedBrowser && !command && this.deps.sharedBrowser?.()) {
      outgoing = sharedBrowserNote(this.deps.identity?.().user) + outgoing;
      this.info.toldSharedBrowser = true;
      this.info.toldChrome = undefined;
    }
    if (!this.info.toldChrome && !command && this.deps.chrome?.()) {
      outgoing = chromeNote(this.deps.identity?.().user) + outgoing;
      this.info.toldChrome = true;
      this.info.toldSharedBrowser = undefined;
    }
    if (!this.info.toldSecrets && !command && this.deps.secretNames) {
      outgoing = secretsNote(this.deps.identity?.().user) + outgoing;
      this.info.toldSecrets = true;
    }
    if (this.shellNotes.length && !command) {
      outgoing = `${this.shellNotes.join('\n\n')}\n\n${outgoing}`;
      this.shellNotes = [];
    }
    const mentioned = command ? '' : this.deps.mentioned?.(clean);
    if (mentioned) outgoing = `${outgoing}\n\n${mentioned}`;
    const names = images.map((image) => this.deps.saveImage(image));
    // like a file dropped in the terminal: its path in the message, Claude opens it with its tools
    const uploaded = files.flatMap((id) => {
      const file = this.deps.uploadPath?.(id);
      return file ? [{ id, name: path.basename(file), size: statSync(file).size, file }] : [];
    });
    if (uploaded.length) outgoing = [outgoing, st.prompt.attached(uploaded.map((upload) => upload.file))].filter(Boolean).join('\n\n');
    this.record({ k: 'start', text: shown ?? clean, ...(names.length ? { images: names } : {}), ...(uploaded.length ? { files: uploaded.map(({ id, name, size }) => ({ id, name, size })) } : {}) });
    if (uploaded.length < files.length) this.record({ k: 'note', text: st.sessions.uploadsGone(files.length - uploaded.length) });
    this.apply({ type: spawning ? 'spawn' : 'send' });
    this.process?.send(outgoing, images);
  }

  private startProcess() {
    if (this.deps.liveCount() >= this.deps.maxLive) this.deps.makeRoom?.();
    if (this.deps.liveCount() >= this.deps.maxLive) throw new Error(st.sessions.tooMany(this.deps.maxLive));
    const cwd = this.deps.allowedDirectory(this.info.cwd);
    if (!cwd) throw new Error(st.sessions.folderGone);
    this.connect(cwd, (handlers) => this.deps.spawnProcess(
      { cwd, sessionId: this.conversationId, resume: this.info.resumable, model: this.info.model, ...(this.info.effort ? { effort: this.info.effort } : {}), ...(this.info.ultracode ? { ultracode: true } : {}), ...(this.info.fastMode ? { fastMode: true } : {}), permissionMode: this.info.permissionMode, name: this.info.name, ...this.deps.identity?.(), ...(this.info.untrusted ? { untrusted: true } : {}), ...(this.deps.claudeSettings ? { settings: this.deps.claudeSettings() } : {}), ...(this.deps.promptSuggestions?.() && !this.info.trigger ? { promptSuggestions: true } : {}), ...(this.info.forkOf ? { forkOf: this.info.forkOf } : {}), ...(this.info.worktree ? { worktree: this.info.worktree } : {}), ...(this.info.role ? { agent: this.info.role } : {}), ...(this.info.trigger ? { run: true } : {}), ...(this.info.allowedTools?.length ? { allowedTools: this.info.allowedTools } : {}), ...(this.info.restrict ? { restrict: this.info.restrict } : {}), ...(this.deps.hidden?.length ? { hidden: this.deps.hidden } : {}) },
      handlers,
    ));
  }

  /**
   * Follows again the process its remote machine kept running while Open Space was away (attachRemote, after the
   * machine's welcome): what it wrote meanwhile comes through the normalizer like anything else, and the requests still
   * waiting are asked again by its daemon (`again`), as the ones the thread already shows.
   */
  adopt(attach: (handlers: ProcessHandlers) => SessionProcess) {
    if (this.process?.alive) return;
    const { events } = this.deps.log.since(0);
    this.askedBefore = openAsks(events);
    this.connect(this.info.cwd, attach, openCalls(events));
    if (this.busy) this.publish();
    else this.apply({ type: 'attach' });
    if (this.context.state === 'wait') this.armIdleTimer();
  }

  /** Its remote machine is connected again: what waited in the queue meanwhile leaves, unless a turn runs. */
  reconnected() {
    if (this.busy || this.preparing || !this.info.queued?.length) return;
    try {
      this.sendQueued();
    } catch (error) {
      // refused (too many sessions alive, its folder out of the machine's roots): the queue stays, and the thread says why
      this.record({ k: 'note', text: error instanceof Error ? error.message : String(error) });
    }
  }

  /** Its remote machine has no process for it any more (it restarted while Open Space was away). */
  lost() {
    if (this.process?.alive || !RUNNING_STATES.has(this.context.state)) return;
    this.askedBefore = openAsks(this.deps.log.since(0).events);
    this.cancelRequests();
    this.endLost();
  }

  /** The process went with its machine's restart: the session waits, with an error in the thread; its conversation goes on with --resume. */
  private endLost() {
    this.record({ k: 'error', message: st.machines.lost });
    this.apply({ type: 'exit', reason: 'idle' }, st.machines.lost);
  }

  /**
   * Puts a process behind the session: its stream goes through a new normalizer, its end to onExit. `make` starts it, or
   * follows it (adopt), with the tool calls the thread shows as still running (`calls`), whose results are still to come.
   */
  private connect(cwd: string, make: (handlers: ProcessHandlers) => SessionProcess, calls: Iterable<OpenCall> = []) {
    // a remote machine's paths are POSIX, whatever this computer is
    const paths = this.info.machine ? path.posix : path;
    // set before `make`: the requests a remote process kept come at once, and are described in their folder
    this.folder = cwd;
    const normalizer = new Normalizer({
      emit: (ev) => this.onEvent(ev),
      onInit: (init) => this.onInit(init),
      onCommands: (commands) => this.deps.onCommandDetails(commands),
      onQuota: (quota) => { this.deps.onQuota(quota); this.askUsage(); },
      onSpend: (dollars) => this.onSpend(dollars),
      onCompacting: () => { this.info.compacting ??= 'auto'; this.publish(); },
      onResult: (result) => this.onResult(result),
      onFastMode: (blocked) => this.onFastMode(blocked),
      onRequest: (request) => this.onRequest(request),
      onElicitation: (request) => this.onElicitation(request),
      onCancel: (requestId) => this.settle(requestId, { k: 'ask_done', requestId, allow: false, cancelled: true }),
      onPartial: (who, text) => this.onPartial(who, text),
      onRemoteState: (state) => this.onRemoteState(state),
      onChrome: (sight) => this.onChrome(sight),
      onSuggestion: (suggestion) => this.onSuggestion(suggestion),
      onBackground: (tasks) => this.onBackground(tasks),
      onSchedule: (change) => this.onSchedule(change),
      onLimitHit: (hit) => this.onLimitHit(hit),
      onContext: ({ used, max }) => { this.info.context = { used: used ?? this.info.context?.used ?? 0, max: max ?? this.info.context?.max ?? 0 }; },
      onFiles: (who, caption, files, display) => this.keepFiles(files.map((file) => file.path), (copies) => this.onEvent({
        k: 'files', who, ...(caption.trim() ? { caption: caption.slice(0, 2000) } : {}),
        files: files.map((file, index) => {
          const stored = copies[index];
          const extension = stored?.split('.').pop();
          // a page is previewed unless Claude sent it as a mere attachment ('attach'); an SVG is a picture
          return {
            title: paths.basename(file.path), stored, image: file.image || extension === 'svg', size: file.size,
            ...(extension === 'html' && display !== 'attach' ? { page: true as const } : {}),
            ...(extension && VIDEO_EXTENSIONS.has(extension) && display !== 'attach' ? { video: true as const } : {}),
          };
        }),
      })),
      onArtifact: (who, artifact) => this.keepFiles([artifact.path], ([stored]) => {
        const shown = (bundle: string | null) => this.onEvent({ k: 'artifact', who, title: artifact.title || paths.basename(artifact.path), url: artifact.url, stored, ...(bundle ? { bundle } : {}) });
        const bundle = stored && Object.keys(artifact.files).length ? this.deps.bundlePage?.(stored, artifact.files) ?? null : null;
        if (bundle instanceof Promise) void bundle.then(shown);
        else shown(bundle);
      }),
      names: this.subagentNames,
      peerName: this.deps.peerName,
      // a sub-agent's launch is read in Claude Code's transcripts on this computer: a remote machine's are not here
      ...(this.info.machine ? {} : { agentLaunch: (agentId: string) => agentLaunch(cwd, this.conversationId, agentId) }),
      cwd,
      paths,
    });
    normalizer.knowCalls(calls);
    // undefined while `make` runs: what a remote process kept for the session may come at once, and is its own
    let handle: SessionProcess | undefined;
    // what is refused before `make` returned goes out once it has
    const refusedEarly: string[] = [];
    handle = make({
      onMessage: (message) => {
        if (handle !== undefined && this.process !== handle) return; // a previous process still talking
        const refused = normalizer.handle(message);
        if (refused && handle) handle.refuseControl(refused);
        else if (refused) refusedEarly.push(refused);
        // where its machine resumes it from after a restart, saved soon (the lines up to it are acked: never sent again)
        if (handle?.lastSeq !== undefined && handle.lastSeq !== this.info.remoteSeq) {
          this.info.remoteSeq = handle.lastSeq;
          this.deps.persist();
        }
      },
      onExit: (exit) => { if (handle) this.onExit(handle, exit); },
    });
    for (const refused of refusedEarly) handle.refuseControl(refused);
    // a remote process's own journal from now on (a new one after a /clear): where a restart resumes it from
    if (handle.lastSeq !== undefined && handle.lastSeq !== (this.info.remoteSeq ?? 0)) {
      this.info.remoteSeq = handle.lastSeq;
      this.deps.persist();
    }
    this.normalizer = normalizer;
    this.stopRequest = null;
    this.process = handle;
    if (handle.saved) this.lastRemote = handle;
  }

  /**
   * Copies of the files Claude sent (copyFile), then `then` with their stored names (null: not kept): at once for this
   * computer's, once read through its machine for a remote session's.
   */
  private keepFiles(paths: readonly string[], then: (stored: (string | null)[]) => void) {
    const copies = paths.map((file) => this.deps.copyFile?.(file) ?? null);
    if (copies.some((copy) => copy instanceof Promise)) void Promise.all(copies).then(then);
    else then(copies as (string | null)[]);
  }

  /** A context use found on disk, kept unless the session reported one meanwhile. */
  recallContext(context: { used: number; max: number }) {
    if (this.info.context) return;
    this.info.context = context;
    this.publish();
  }

  /** The Claude Code conversation the session goes on with (a new one after /clear). */
  get conversationId() { return this.info.conversationId ?? this.info.id; }

  private onInit(init: InitInfo) {
    // /clear: Claude Code goes on in a new conversation, the one a release must resume afterwards
    if (init.conversationId && init.conversationId !== this.conversationId) {
      this.info.conversationId = init.conversationId === this.info.id ? undefined : init.conversationId;
      this.info.context = undefined;
      // the rules of the shared browser went with the old conversation when they were told in a message: told again
      this.info.toldSharedBrowser = undefined;
      this.info.toldChrome = undefined;
      this.info.toldSecrets = undefined;
      this.info.tags = undefined;
      this.info.pending = undefined;
      this.info.dismissedPending = undefined;
      this.deps.onCleared?.();
      this.record({ k: 'cleared' });
      this.cleared = true;
    }
    this.socket = init.socket;
    this.info.activeModel = init.model;
    this.info.claudeVersion = init.version || undefined;
    this.info.forkOf = undefined;
    this.info.resumable = true;
    this.deps.onInitCommands(init.commands);
    this.apply({ type: 'init' });
  }

  /**
   * Turns Remote Control on (the process starts without a message when there is none, and stays) or off (the process
   * may then be released as usual). Its session on claude.ai outlives the process (keep_session_on_exit): after a
   * restart of the server, the session reattaches to it, the same conversation on the phone (checked with 2.1.302).
   */
  async setRemote(enabled: boolean) {
    if (!enabled) {
      const wasOn = !!this.remote || !!this.info.remoteSession;
      this.info.remoteSession = undefined;
      if (!wasOn) return;
      this.remote = undefined;
      this.publish();
      // not waited for long: closing must not hang on a Claude Code that does not answer
      if (this.process?.alive) await Promise.race([this.process.control({ subtype: 'remote_control', enabled: false }).catch(() => {}), new Promise((resolve) => setTimeout(resolve, 5000).unref())]);
      if (this.context.state === 'wait') this.armIdleTimer();
      return;
    }
    if (this.remote) return;
    // reachable from elsewhere: out of the break room
    this.info.resting = undefined;
    const process = this.liveProcess();
    this.clearIdleTimer();
    this.remote = { url: '', state: 'connecting' };
    this.publish();
    try {
      // Remote Control works in -p as this control request, not as the /remote-control command nor the
      // --remote-control flag (both do nothing there). Checked with 2.1.302: the answer carries session_url, then
      // system/bridge_state messages follow ("ready", "connected").
      // its title on claude.ai and in the app (`name`, kept apart from --name, which other sessions write to): what it is about, then who
      const title = `${this.info.tags?.join(', ') || path.basename(this.info.cwd)} - ${this.info.name}`;
      const ask = (reattach?: string) => process.control({ subtype: 'remote_control', enabled: true, name: title, keep_session_on_exit: true, ...(reattach ? { reattach_session_id: reattach } : {}) });
      // a session ended on claude.ai meanwhile cannot be reattached to: a new one then
      const answer = await ask(this.info.remoteSession).catch((error: unknown) => (this.info.remoteSession ? ask() : Promise.reject(error)));
      this.info.remoteSession = asString(answer.bridge_session_id) || undefined;
      if (this.remote && this.process === process) this.remote = { ...this.remote, url: asString(answer.session_url) };
    } catch (error) {
      this.remote = undefined;
      this.info.remoteSession = undefined;
      if (this.context.state === 'wait') this.armIdleTimer();
      throw new Error(st.sessions.remoteFailed(error instanceof Error ? error.message : String(error)));
    } finally {
      this.publish();
    }
  }

  /** Named by another session's message: its process starts, if it can, so that a message from that one reaches it. */
  wake() {
    try { this.liveProcess(); } catch { /* closing, or too many sessions alive: it is told of the message when it wakes */ }
  }

  /**
   * The session's process, started without a message when it has none (it then waits, and is released when idle like
   * any other): what Claude Code is asked about directly (Remote Control, the views of the panel) needs one.
   */
  private liveProcess(): ProcessHandle {
    if (this.process?.alive) return this.process;
    if (this.stopRequest) throw new Error(st.sessions.closing);
    if (this.preparing) throw new Error(st.worktree.preparingRetry);
    this.info.error = undefined;
    this.startProcess();
    this.apply({ type: 'attach' });
    this.armIdleTimer();
    return this.process!;
  }

  /**
   * Runs a command typed with "!" in the session's folder, without Claude, and shows it with its output. Like Claude
   * Code's bash mode, Claude sees it with the user's next message, as the terminal writes it in the conversation
   * (`<bash-input>`, then `<bash-stdout>` and `<bash-stderr>`, checked in transcripts of 2.1.302).
   */
  async shell(command: string) {
    if (this.preparing) throw new Error(st.worktree.preparingRetry);
    const cwd = this.deps.allowedDirectory(this.info.cwd);
    if (!cwd) throw new Error(st.sessions.folderGone);
    if (!this.deps.runShell) throw new Error(st.sessions.claudeMissing);
    const id = randomUUID();
    const stop = new AbortController();
    this.record({ k: 'shell', id, command });
    const run = this.deps.runShell(command, cwd, stop.signal);
    this.shells.set(id, { stop, done: run });
    const result = await run.finally(() => this.shells.delete(id));
    const output = [result.stdout, result.stderr].filter(Boolean).join('\n');
    this.record({ k: 'shell_done', id, code: result.stopped ? null : result.code, output: output.slice(-20_000), ms: result.ms, ...(result.stopped && !result.timedOut ? { byUser: true } : {}) });
    const stdout = result.stdout || (result.stderr ? '' : '(Bash completed with no output)');
    this.shellNotes.push(`<bash-input>${command}</bash-input>\n<bash-stdout>${stdout}</bash-stdout><bash-stderr>${result.stderr}</bash-stderr>`);
  }

  /** Stops a "!" command still running (its whole process group); what it wrote so far is kept. */
  stopShell(shellId: string) { this.shells.get(shellId)?.stop.abort(); }

  /** Stops one of the tasks Claude Code told of (stop_task), while its process lives: the tasks die with it. */
  async stopTask(taskId: string) {
    if (!this.process?.alive || !this.info.background?.some((task) => task.id === taskId)) return;
    await this.process.control({ subtype: 'stop_task', task_id: taskId });
  }

  /** Stops every "!" command still running, once they have ended and been written down: none outlives the session. */
  async stopShells() {
    const running = [...this.shells.values()];
    for (const { stop } of running) stop.abort();
    await Promise.all(running.map(({ done }) => done.catch(() => {})));
    // their end is recorded once the runner's promise settles, a tick later
    await new Promise((resolve) => setImmediate(resolve));
  }

  /** What one of the panel's own views shows, asked to Claude Code (see inspect.ts). */
  async inspect(view: InspectView): Promise<Inspection> {
    const process = this.liveProcess();
    switch (view) {
      case 'mcp': return { view, servers: parseMcpServers(await process.control({ subtype: 'mcp_status' })) };
      // 'summary': from the last answer's usage and estimates, without a token-count call per category
      case 'context': return { view, usage: parseContextUsage(await process.control({ subtype: 'get_context_usage', detail: 'summary' })) };
      case 'usage': {
        const report = parseUsageReport(await process.control({ subtype: 'get_usage' }));
        this.reportUsage(report);
        return { view, report };
      }
    }
  }

  /**
   * rate_limit_event only carries the five-hour and weekly windows; a model's own weekly limit (Fable) is only in the
   * get_usage answer, so it is asked when the usage moves, at most every USAGE_EVERY_MS.
   */
  private askUsage() {
    if (this.now() - this.usageAskedAt < USAGE_EVERY_MS) return;
    this.usageAskedAt = this.now();
    // ponytail: best effort, the header keeps the windows it has; the Usage panel shows the error when asked
    this.process?.control({ subtype: 'get_usage' }).then((response) => this.reportUsage(parseUsageReport(response)), () => {});
  }

  private reportUsage(report: UsageReport) {
    const quota = quotaFromUsage(report);
    if (quota) this.deps.onQuota(quota);
  }

  /**
   * Acts on one of the session's MCP servers. Turning one on or off is kept for the session's folder, like /mcp in the
   * terminal. Signing in answers the page to open: Claude Code waits for the sign-in's return on localhost, then
   * reconnects the server (checked with 2.1.302).
   */
  async mcpAction(server: string, action: McpAction): Promise<string | null> {
    const process = this.liveProcess();
    if (action === 'reconnect') await process.control({ subtype: 'mcp_reconnect', serverName: server });
    else if (action === 'enable' || action === 'disable') await process.control({ subtype: 'mcp_toggle', serverName: server, enabled: action === 'enable' });
    else return asString((await process.control({ subtype: 'mcp_authenticate', serverName: server })).authUrl) || null;
    return null;
  }

  /** A claude-in-chrome call worked on a page of the user's Chrome: the session's Browser view shows it, with the last screenshot. */
  private onChrome(sight: ChromeSight) {
    const at = this.now();
    const picture = sight.picture ? { name: this.deps.saveImage(sight.picture), url: sight.url, at } : this.chrome?.picture;
    this.chrome = { url: sight.url, title: sight.title, at, ...(picture ? { picture } : {}) };
    this.publish();
  }

  /** Claude Code predicted the next message: offered in the field, unless the user has already written again. */
  private onSuggestion(suggestion: string) {
    if (this.busy || this.info.queued?.length || this.autoCompaction) return;
    this.suggestion = suggestion;
    this.publish();
  }

  private onRemoteState(state: string) {
    if (!this.remote) return;
    this.remote = { ...this.remote, state: state === 'connected' ? 'connected' : state === 'failed' || state.endsWith('disabled') ? 'failed' : 'connecting' };
    this.publish();
  }

  private onBackground(tasks: BackgroundTask[]) {
    this.info.background = tasks.length ? tasks : undefined;
    // the last one is done: the idle process may now be released
    if (!tasks.length && this.context.state === 'wait') this.armIdleTimer();
    this.publish();
  }

  private onSchedule(change: ScheduleChange) {
    this.schedules = applySchedule(this.schedules, change, this.now());
    this.info.scheduled = pendingSchedules(this.schedules, this.now()) || undefined;
    this.publish();
  }

  /** Sub-agents and commands still at work in the background would die with the process, and Remote Control with it. */
  private keepsProcess() {
    return this.info.subagents.length > 0 || !!this.info.background || !!this.remote;
  }

  private onPartial(who: string, text: string) {
    if (this.autoCompaction) return;
    this.partials.set(who, text);
    this.partialTimer ??= setTimeout(() => {
      this.partialTimer = null;
      for (const [writer, written] of this.partials) this.deps.broadcast({ t: 'partial', sessionId: this.info.id, who: writer, text: written });
      this.partials.clear();
    }, PARTIAL_EVERY_MS);
  }

  private onEvent(event: OfficeEvent) {
    // what Claude says while Open Space compacts on its own (an error, the session limit) is not shown
    if (event.k === 'say' && this.autoCompaction) return;
    const ev: OfficeEvent = event.k === 'compact' && this.autoCompaction ? { ...event, idle: true } : event;
    if (ev.k === 'compact') { this.info.compacting = undefined; if (this.autoCompaction) this.autoCompaction.compacted = true; this.publish(); }
    // the whole message is here: what was left of it to send is not needed any more
    if (ev.k === 'say') this.partials.delete(ev.who);
    // Claude Code's init (it opens every turn) is not something happening in it
    if (ev.k !== 'init') {
      this.turnOutput = true;
      if (this.emptyResult) { clearTimeout(this.emptyResult); this.emptyResult = null; }
    }
    // the session's own agent at work while waiting: a queued message or a background task started a new turn (a
    // sub-agent still at work in the background does not, nor a workflow starting its next agents: the session itself
    // waits for the user)
    const own = (ev.k === 'say' || ev.k === 'act' || ev.k === 'think') ? ev.who === 'chef' : ev.k === 'hire' && ev.workflow === undefined;
    if (this.context.state === 'wait' && own) this.apply({ type: 'activity' });
    if (ev.k === 'say' && ev.who === 'chef') this.info.lastMessage = tail(ev.text, LAST_MESSAGE_LENGTH);
    if (ev.k === 'hire') this.info.subagents = [...this.info.subagents, { id: ev.id, name: ev.name, type: ev.type }];
    if (ev.k === 'leave') {
      const gone = this.info.subagents.find((subagent) => subagent.id === ev.who);
      if (gone) this.deps.onSubagentLeft?.(gone.type);
      this.info.subagents = this.info.subagents.filter((subagent) => subagent.id !== ev.who);
      // the last sub-agent working in the background is done: the idle process may now be released
      if (!this.info.subagents.length && this.context.state === 'wait') this.armIdleTimer();
    }
    this.record(ev);
    if (ev.k === 'hire' || ev.k === 'leave' || ev.k === 'say') this.publish();
  }

  private onRequest(request: ToolRequest) {
    // asked again by a remote machine's daemon (`again`, after the link came back): it is waiting already
    if (this.requests.has(request.requestId)) return;
    const ask = describeRequest(request, this.folder);
    const prompt: PermissionPrompt = { requestId: ask.requestId, who: ask.who, tool: ask.tool, detail: ask.detail, canAlways: ask.canAlways, ...(ask.always ? { always: ask.always } : {}), ...(ask.questions ? { questions: ask.questions } : {}) };
    this.requests.set(request.requestId, { input: request.input, suggestions: request.suggestions, prompt });
    this.raise(ask, ask.questions ? 'question' : 'permission');
  }

  /** A request now waiting: in the thread and told to the user, unless the thread shows it already (askedBefore). */
  private raise(ask: Extract<OfficeEvent, { k: 'ask' }>, kind: AttentionKind) {
    const known = this.askedBefore.delete(ask.requestId);
    if (!known) this.record(ask);
    this.apply({ type: 'permission_requested' });
    if (!known) this.deps.onAttention?.(kind, this.snapshot());
  }

  /**
   * An MCP server asks the user something: a yes or no when it wants no value (a confirmation, a page to open), else a
   * question per value, which the user may also refuse.
   */
  private onElicitation(request: ElicitationRequest) {
    const detail = [request.title, request.message, request.url].filter(Boolean).join('\n');
    const questions = request.fields.map((field) => ({
      question: field.label,
      header: field.label,
      ...(field.description ? { hint: field.description } : {}),
      options: field.options.map((label) => ({ label, description: '' })),
      multiSelect: false,
    }));
    const prompt: PermissionPrompt = { requestId: request.requestId, who: 'chef', tool: request.server, detail, canAlways: false, ...(questions.length ? { questions, declinable: true } : {}) };
    if (this.requests.has(request.requestId)) return;
    this.requests.set(request.requestId, { input: {}, suggestions: [], prompt, fields: request.fields });
    this.raise({ k: 'ask', ...prompt }, questions.length ? 'question' : 'permission');
  }

  /** Removes one request (answered or withdrawn) and records how it ended. */
  private settle(requestId: string, done: Extract<OfficeEvent, { k: 'ask_done' }>) {
    if (!this.requests.delete(requestId)) return;
    this.record(done);
    this.apply({ type: 'permission_resolved', remaining: this.requests.size });
  }

  /** Requests nobody can answer any more (the turn ended, or the process is gone). The caller applies the next state. */
  private cancelRequests() {
    for (const [requestId, request] of this.requests) {
      this.record({ k: 'ask_done', requestId, allow: false, cancelled: true });
      request.given?.(null);
    }
    this.requests.clear();
    // shown before a restart, never asked again by the machine: gone too
    for (const requestId of this.askedBefore) this.record({ k: 'ask_done', requestId, allow: false, cancelled: true });
    this.askedBefore.clear();
  }

  /**
   * `os-secret ask`, run by the agent's Bash during its turn: a box asks the user for the keys `names` (`why`: what they
   * are for) and for those of the vault in `keys`, as a permission would. Resolves with the names given, or null when the user refuses or the turn ends.
   */
  askSecrets(names: string[], why: string, keys?: KeysCard): Promise<string[] | null> {
    if (!this.process?.alive || (this.context.state !== 'work' && this.context.state !== 'perm')) return Promise.reject(new Error(st.sessions.secretsOutsideTurn));
    const requestId = `secrets-${randomUUID()}`;
    const prompt: PermissionPrompt = { requestId, who: 'chef', tool: 'os-secret', detail: why, canAlways: false, secrets: names, ...(keys ? { keys } : {}) };
    return new Promise((resolve) => {
      this.requests.set(requestId, { input: {}, suggestions: [], prompt, given: resolve });
      this.record({ k: 'ask', ...prompt });
      this.apply({ type: 'permission_requested' });
      this.deps.onAttention?.('question', this.snapshot());
    });
  }

  /** The user gave keys in the box of an `os-secret ask` (already kept by the caller): the agent's command goes on. */
  secretsGiven(requestId: string) {
    const request = this.requests.get(requestId);
    if (!request?.given) throw new Error(st.sessions.requestGone);
    request.given(this.deps.secretNames?.() ?? []);
    this.settle(requestId, { k: 'ask_done', requestId, allow: true });
  }

  /** The names of the keys changed (given, forgotten, expired): the page shows them. */
  secretsChanged() { this.deps.broadcast({ t: 'session', session: this.snapshot() }); }

  private onResult(result: TurnResult) {
    if (this.autoCompaction) {
      if (this.emptyResult) { clearTimeout(this.emptyResult); this.emptyResult = null; }
      // a process woken up for it closes an empty turn first: the compaction's own turn comes after
      if (!this.autoCompaction.compacted && result.ok && !result.text.trim()) {
        this.emptyResult = setTimeout(() => { this.emptyResult = null; this.endAutoCompaction(); }, this.deps.graceMs ?? GRACE_MS);
        this.emptyResult.unref();
      } else this.endAutoCompaction();
      return;
    }
    // Claude Code sometimes closes an empty turn of a few ms before the real one (waking a session up, after a
    // background sub-agent's hand-back): nothing happened, so nothing is told. If nothing follows, the session waits.
    if (this.cleared && !result.text.trim()) { this.cleared = false; this.endTurn(false); return; }
    this.cleared = false;
    if (result.ok && !this.turnOutput && !result.text.trim() && !this.interrupted && !this.requests.size) {
      if (this.emptyResult) clearTimeout(this.emptyResult);
      this.emptyResult = setTimeout(() => { this.emptyResult = null; this.endTurn(false); }, this.deps.graceMs ?? GRACE_MS);
      this.emptyResult.unref();
      return;
    }
    this.info.turns++;
    this.cancelRequests();
    const stopped = this.interrupted;
    this.record({ k: 'end', ok: result.ok, text: result.text.slice(0, 20000), ms: result.ms, stopped: stopped || undefined });
    this.interrupted = false;
    this.endTurn(!stopped, stopped ? 'interrupted' : result.ok ? 'done' : 'failed');
  }

  /**
   * Compacts the conversation of a session left alone (Preferences.idleCompact), at its desk or in the break room,
   * without telling the user anything new: no message of theirs in the thread, no "read what X did", no sound. A
   * resting one goes back to rest after. false: it is not idle; throws when no process can start (too many alive).
   */
  autoCompact(command: string): boolean {
    const idle = this.context.state === 'wait' || (this.info.resting === true && (this.context.state === 'closed' || this.context.state === 'done'));
    if (!idle || this.busy || this.preparing || this.stopRequest || this.autoCompaction || !this.info.resumable || this.info.queued?.length || this.info.subagents.length || this.info.background || !this.reachable) return false;
    const hadProcess = !!this.process?.alive;
    if (!hadProcess) this.startProcess();
    this.autoCompaction = { resting: this.info.resting === true, hadProcess, compacted: false };
    this.info.quietFrom ??= this.deps.log.lastSeq;
    this.info.compacting = 'auto';
    this.clearIdleTimer();
    this.apply({ type: hadProcess ? 'send' : 'spawn' });
    this.process?.send(command, []);
    return true;
  }

  get autoCompacting() { return this.autoCompaction !== null; }

  /** The compaction Open Space asked for is over: the session goes back to how it was, or takes what was sent meanwhile. */
  private endAutoCompaction() {
    const before = this.autoCompaction;
    this.autoCompaction = null;
    this.info.compacting = undefined;
    this.turnOutput = false;
    if (before && !before.compacted) this.deps.onAutoCompactFailed?.();
    this.apply({ type: 'turn_result' });
    if (this.context.state !== 'wait' || !before) return;
    if (this.info.queued?.length && !this.paused) { this.sendQueued(); return; }
    if (before.resting && this.process?.alive) {
      this.info.resting = true;
      this.stopRequest = { reason: 'closed', note: st.sessions.stopped.compacted };
      void this.process.stop(2000);
    } else if (!before.hadProcess && this.process?.alive) {
      this.stopRequest = { reason: 'idle', note: st.sessions.stopped.compacted };
      void this.process.stop(2000);
    } else {
      this.armIdleTimer();
    }
    this.publish();
  }

  /** The turn is over: the queue leaves, or the session waits (`tell`: and the user hears it finished; `how`: how it ended). */
  /** A trigger's run that said it is done (finish_run): it closes once its turn ends; `quiet`: and nothing in it is for the user. */
  finishAfterTurn(quiet = false) {
    this.finishing = true;
    this.quietFinish = quiet;
  }

  /** Whether the turn that ends, or just ended, is one finish_run said had nothing for the user (Messengers keep its end quiet). */
  get finishesQuietly() { return this.quietFinish; }

  /** A trigger's run caps: past either, it is stopped and closed (its conversation stays in Resume). */
  limit(caps: { cost: number; minutes: number }) {
    this.caps = caps;
    this.capLeft = caps.minutes * 60_000;
    if (!this.paused) this.startCapClock();
  }

  /** A pause of the usage limit is not time worked: the time cap stops with it and goes on after. */
  private startCapClock() {
    if (!this.caps.minutes || this.capTimer) return;
    this.capDeadline = this.now() + this.capLeft;
    this.capTimer = setTimeout(() => this.stopCapped(st.sessions.capped.time(this.caps.minutes)), this.capLeft);
    this.capTimer.unref();
  }

  private stopCapClock() {
    if (!this.capTimer) return;
    clearTimeout(this.capTimer);
    this.capTimer = null;
    this.capLeft = Math.max(0, this.capDeadline - this.now());
  }

  private onSpend(dollars: number) {
    this.spent += dollars;
    if (this.caps.cost && this.spent >= this.caps.cost) this.stopCapped(st.sessions.capped.cost(this.caps.cost));
  }

  private stopCapped(note: string) {
    if (this.capped || this.context.state === 'closed') return;
    this.capped = true;
    void this.close(note);
  }

  private endTurn(tell: boolean, how: TurnEnd = 'done') {
    this.turnOutput = false;
    // a /compact that ended without compacting (nothing to compact, refused): it is not under way any more
    this.info.compacting = undefined;
    this.apply({ type: 'turn_result' });
    if (this.context.state !== 'wait') return;
    // a turn that went through during the pause (a wake-up of its own): the limit has reset already
    if (how === 'done' && this.paused) {
      this.deps.onTurnEnd?.(this.snapshot(), how);
      this.resumeAfterLimit();
      return;
    }
    // queued messages leave at once: the session works again, nothing to tell the user
    if (this.info.queued?.length && !this.paused) { this.sendQueued(); return; }
    this.armIdleTimer();
    // a turn the user stopped themselves needs no telling either, nor one the usage limit paused
    if (tell && !this.paused) this.deps.onAttention?.('finished', this.snapshot());
    // told even when paused: a merge asked of this turn has failed, a browser switch waits no longer
    this.deps.onTurnEnd?.(this.snapshot(), how);
    if (this.paused) return;
    // a trigger's run leaves the room: soon once it said it is done (a moment for the messengers, looking every 2 s,
    // to tell it finished), else after an hour left alone; a turn since keeps it
    const closeIn = this.finishing ? FINISH_DELAY_MS : this.info.trigger ? RUN_LEFT_MS : null;
    if (closeIn !== null) {
      const turns = this.info.turns;
      const later = setTimeout(() => { if (this.info.turns === turns && this.context.state === 'wait' && !this.info.queued?.length) void this.close(); }, closeIn);
      later.unref();
    }
  }

  private pending(requestId: string): PendingRequest {
    // nothing is written while its machine is offline: the request stays open, to answer once it is back (and before
    // the machine's welcome after a restart, when the session has no process yet, it is not gone either)
    this.checkReachable(st.machines.answerOffline);
    const request = this.requests.get(requestId);
    if (!this.process?.alive || !request) throw new Error(st.sessions.requestGone);
    return request;
  }

  /** A reply the process could not take (its machine went offline meanwhile): told, and the request stays open. */
  private written(done: boolean, why: string = st.machines.answerOffline) {
    if (!done) throw new Error(why);
  }

  answer(requestId: string, decision: PermissionDecision) {
    const request = this.pending(requestId);
    if (request.fields) {
      if (decision !== 'deny' && request.prompt.questions) throw new Error(st.sessions.questionNotYesNo);
      this.written(this.process!.answerElicitation(requestId, decision === 'deny' ? { action: 'decline' } : { action: 'accept', content: {} }));
      this.settle(requestId, { k: 'ask_done', requestId, allow: decision !== 'deny' });
      return;
    }
    if (request.prompt.questions) throw new Error(st.sessions.questionNotYesNo);
    // a box for keys is only refused this way: they are given with secretsGiven
    if (request.given) {
      request.given(null);
      this.settle(requestId, { k: 'ask_done', requestId, allow: false });
      return;
    }
    if (decision === 'deny') this.written(this.process!.answerPermission(requestId, { allow: false }));
    else {
      // "always" sends back the rules Claude Code suggested, scoped to this session only (nothing is written to settings files)
      const updates = decision === 'always' ? request.suggestions.map((suggestion) => ({ ...suggestion, destination: 'session' })) : [];
      this.written(this.process!.answerPermission(requestId, { allow: true, input: request.input, updates }));
    }
    this.settle(requestId, { k: 'ask_done', requestId, allow: decision !== 'deny' });
  }

  /** Answers an AskUserQuestion call: the original input plus `answers` (question text -> chosen labels or own text). */
  reply(requestId: string, answers: Record<string, string>) {
    const request = this.pending(requestId);
    if (!request.prompt.questions) throw new Error(st.sessions.requestYesNo);
    const kept = Object.fromEntries(request.prompt.questions.flatMap(({ question }) => (answers[question]?.trim() ? [[question, answers[question].trim()]] : [])));
    if (Object.keys(kept).length === 0) throw new Error(st.sessions.chooseAnswer);
    if (request.fields) {
      const content = elicitationContent(request.fields, request.prompt.questions, kept);
      this.written(this.process!.answerElicitation(requestId, { action: 'accept', content }));
      this.settle(requestId, { k: 'ask_done', requestId, allow: true });
      return;
    }
    this.written(this.process!.answerPermission(requestId, { allow: true, input: { ...request.input, answers: kept }, updates: [] }));
    this.settle(requestId, { k: 'ask_done', requestId, allow: true });
  }

  interrupt() {
    if (!this.process?.alive || (this.context.state !== 'work' && this.context.state !== 'perm')) return;
    this.checkReachable(st.machines.actionOffline);
    this.written(this.process.interrupt(), st.machines.actionOffline);
    this.interrupted = true;
  }

  /**
   * Another model, effort ('' : the default), ultracode, fast mode or permission mode. A running process takes it at once, as the
   * Agent SDK does it (checked with 2.1.303 through get_settings); the next launches pass it as --model, --effort,
   * --settings and --permission-mode.
   */
  async tune(change: TuneChange) {
    const process = this.process?.alive ? this.process : null;
    const model = change.model !== undefined && change.model !== this.info.model ? change.model : null;
    const effort = change.effort !== undefined && change.effort !== (this.info.effort ?? '') ? change.effort : null;
    const ultracode = change.ultracode !== undefined && change.ultracode !== !!this.info.ultracode ? change.ultracode : null;
    const fastMode = change.fastMode !== undefined && change.fastMode !== !!this.info.fastMode ? change.fastMode : null;
    const permissionMode = change.permissionMode !== undefined && change.permissionMode !== this.info.permissionMode ? change.permissionMode : null;
    if (model !== null) {
      this.info.model = model;
      // the model in use is known again at the next init; until then the session shows the one asked for
      this.info.activeModel = '';
    }
    if (effort !== null) this.info.effort = effort || undefined;
    if (ultracode !== null) this.info.ultracode = ultracode || undefined;
    // why Claude Code does not serve it is known again at the next init or turn's end
    if (fastMode !== null) Object.assign(this.info, { fastMode: fastMode || undefined, fastModeBlocked: undefined });
    if (permissionMode !== null) this.info.permissionMode = permissionMode;
    this.publish();
    if (model !== null) await process?.control({ subtype: 'set_model', model: model || 'default' });
    if (effort !== null) await process?.control({ subtype: 'apply_flag_settings', settings: { effortLevel: effort || null } });
    // Claude Code takes "manual" as its "default" mode
    if (permissionMode !== null) await process?.control({ subtype: 'set_permission_mode', mode: permissionMode });
    if (fastMode !== null) await this.applyOrUndo(process, { fastMode }, () => { this.info.fastMode = !fastMode || undefined; });
    // refused when dynamic workflows are off in Claude Code's /config
    if (ultracode !== null) await this.applyOrUndo(process, { ultracode }, () => { this.info.ultracode = !ultracode || undefined; });
  }

  /** Flag settings for the running process: refused, the session stays as it was (`undo`). */
  private async applyOrUndo(process: ProcessHandle | null, settings: Record<string, unknown>, undo: () => void) {
    try {
      await process?.control({ subtype: 'apply_flag_settings', settings });
    } catch (error) {
      undo();
      this.publish();
      throw error;
    }
  }

  /** Why Claude Code does not serve fast mode (undefined: it does), shown only while the session asks for it. */
  private onFastMode(blocked: string | undefined) {
    const shown = this.info.fastMode ? blocked : undefined;
    if (shown === this.info.fastModeBlocked) return;
    this.info.fastModeBlocked = shown;
    this.publish();
  }

  /** Claude Code settings changed in Open Space (null : back to Claude Code's own): a running process takes them at once. */
  async applySettings(changes: Record<string, unknown>) {
    if (this.process?.alive) await this.process.control({ subtype: 'apply_flag_settings', settings: changes });
  }

  rename(name: string) {
    this.info.name = name;
    this.publish();
  }

  /** Off to the break room: the process is released (the conversation can be resumed), and a message calls it back. */
  async rest() {
    this.info.resting = true;
    if (this.process?.alive) await this.close();
    this.publish();
  }

  /**
   * Lets the process go while the session waits, so that its next message starts the Claude Code installed since.
   * false: it is at work, or keeps its process for its background work or Remote Control.
   */
  release(note = st.sessions.stopped.updated): boolean {
    if (!this.process?.alive || this.context.state !== 'wait' || this.keepsProcess() || scheduledUntil(this.schedules, this.now())) return false;
    this.clearIdleTimer();
    this.stopRequest = { reason: 'idle', note };
    void this.process.stop(2000);
    return true;
  }

  /**
   * Restarts its process right away with `text` as its next message (the conversation goes on with --resume), and
   * Remote Control again if it was on. false: it is at work, or busy in the background.
   */
  relaunch(text: string, note: string): boolean {
    if (!this.process?.alive || this.context.state !== 'wait' || this.info.subagents.length > 0 || this.info.background) return false;
    const remote = !!this.remote;
    this.clearIdleTimer();
    this.stopRequest = {
      reason: 'idle', note,
      after: () => {
        this.send(text);
        if (remote) this.setRemote(true).catch((error: unknown) => this.record({ k: 'error', message: error instanceof Error ? error.message : String(error) }));
      },
    };
    void this.process.stop(2000);
    return true;
  }

  /** The browser of the user's accounts it uses, whatever the setting; undefined: the setting's (see SessionManager.switchBrowsers). */
  setAccountsBrowser(browser: AccountsBrowser | undefined) {
    this.info.accountsBrowser = browser;
    this.publish();
  }

  /**
   * Replaces what the session leaves pending with these lines (shared/pending.ts); a line said again keeps its age.
   * Returns the lines left out because the user removed them before.
   */
  setPending(items: readonly unknown[]): string[] {
    const dismissed = new Set(this.info.dismissedPending);
    const lines = cleanPending(items, this.now(), this.info.pending);
    const kept = lines.filter((item) => !dismissed.has(item.text));
    this.info.pending = kept.length ? kept : undefined;
    this.publish();
    return lines.filter((item) => dismissed.has(item.text)).map((item) => item.text);
  }

  /** The user removes a pending line: it goes, and does not come back when the agent sets it again. */
  dismissPending(id: string) {
    const line = this.info.pending?.find((item) => item.id === id);
    if (!line) return;
    const kept = this.info.pending?.filter((item) => item !== line) ?? [];
    this.info.pending = kept.length ? kept : undefined;
    this.info.dismissedPending = [...(this.info.dismissedPending ?? []).filter((text) => text !== line.text), line.text].slice(-MAX_DISMISSED);
    this.publish();
  }

  /** What git says its folder holds (server/pending-git.ts), null: nothing; published only when it changes. */
  setGit(git: GitPending | null) {
    const next = git ?? undefined;
    if (JSON.stringify(next) === JSON.stringify(this.info.git)) return;
    this.info.git = next;
    this.publish();
  }

  /** Puts these labels on the session (shared/tags.ts), or takes them all off (none). */
  setTags(tags: readonly string[]) {
    this.info.tags = tags.length ? [...tags] : undefined;
    this.publish();
  }

  /** Stops the process now (and Remote Control for good). A session without a process is simply marked closed. */
  async close(note = st.sessions.stopped.byUser) {
    // closed by the user (or its caps): it waits for the reset no more, what it queued goes with the next message
    this.liftPause();
    await Promise.all([this.setRemote(false), this.stopShells()]);
    this.clearIdleTimer();
    if (this.process?.alive) {
      this.stopRequest = { reason: 'closed', note };
      await this.process.stop(0);
    } else if (this.context.state !== 'closed') {
      this.apply({ type: 'exit', reason: 'closed' }, note);
    }
  }

  /** The server is stopping: release the process. A waiting session stays waiting, a working one is marked closed (it can be resumed). */
  async shutdown() {
    this.clearIdleTimer();
    await this.stopShells();
    if (!this.process?.alive) return;
    // on a remote machine it goes on under the daemon: Open Space only lets go of it (remoteSeq is saved with it)
    if (this.info.machine) return;
    const waiting = this.context.state === 'wait';
    this.stopRequest = waiting ? { reason: 'idle', note: st.sessions.stopped.released } : { reason: 'closed', note: st.sessions.stopped.serverStopped };
    await this.process.stop(waiting ? 500 : 0);
  }

  private armIdleTimer() {
    this.clearIdleTimer();
    if (!this.process?.alive || this.keepsProcess()) return;
    // a planned wake-up only comes while the process lives: it is kept until a while after the last one
    const planned = scheduledUntil(this.schedules, this.now());
    this.idleTimer = setTimeout(() => {
      if (this.context.state !== 'wait' || !this.process?.alive || this.keepsProcess()) return;
      this.stopRequest = { reason: 'idle', note: st.sessions.stopped.idle };
      void this.process.stop(2000);
    }, Math.max(this.deps.idleMs, planned - this.now() + this.deps.idleMs));
    this.idleTimer.unref();
  }

  private clearIdleTimer() {
    if (this.idleTimer) clearTimeout(this.idleTimer);
    this.idleTimer = null;
  }

  private onExit(handle: SessionProcess, exit: ExitInfo) {
    if (this.process !== handle) return;
    const { code, signal, stderr } = exit;
    if (handle.lastSeq !== undefined) this.info.remoteSeq = handle.lastSeq;
    this.clearIdleTimer();
    if (this.emptyResult) clearTimeout(this.emptyResult);
    this.emptyResult = null;
    const normalizer = this.normalizer;
    if (this.partialTimer) clearTimeout(this.partialTimer);
    this.partialTimer = null;
    this.partials.clear();
    this.process = null;
    this.normalizer = null;
    this.remote = undefined;
    this.info.claudeVersion = undefined;
    this.info.compacting = undefined;
    this.autoCompaction = null;
    this.cancelRequests();
    // sub-agents that will not report
    for (const id of normalizer?.present ?? []) this.onEvent({ k: 'leave', who: id, ok: false, tokens: 0, tools: 0, ms: 0 });
    this.info.subagents = [];
    this.info.background = undefined;
    this.schedules = noSchedules();
    this.info.scheduled = undefined;
    const requested = this.stopRequest;
    this.stopRequest = null;
    if (requested) {
      this.apply({ type: 'exit', reason: requested.reason }, requested.note);
      if (requested.reason === 'closed') {
        this.deps.onClosed?.();
        this.deps.onTurnEnd?.(this.snapshot(), 'exited');
      }
      requested.after?.();
      return;
    }
    // its machine's daemon let it go at rest while Open Space was away: as its own idle release
    if (exit.released) { this.apply({ type: 'exit', reason: 'idle' }, st.sessions.stopped.idle); return; }
    if (exit.lost) this.endLost();
    else if (code === 0 && signal === null) this.apply({ type: 'exit', reason: 'clean' }, st.sessions.stopped.ended);
    else {
      const message = stderr.split('\n').map((line) => line.trim()).filter(Boolean).slice(-3).join(' ')
        || (signal ? st.sessions.killed(signal) : st.sessions.exited(code));
      this.info.error = message;
      this.record({ k: 'error', message });
      this.apply({ type: 'exit', reason: 'failed' }, message);
    }
    this.deps.onTurnEnd?.(this.snapshot(), 'exited');
  }
}

const RUNNING_STATES: ReadonlySet<SessionState> = new Set(['starting', 'work', 'perm']);

/** The requests a thread shows as asked and not answered (nor withdrawn). */
function openAsks(events: readonly LoggedEvent[]): Set<string> {
  const open = new Set<string>();
  for (const { ev } of events) {
    if (ev.k === 'ask') open.add(ev.requestId);
    else if (ev.k === 'ask_done') open.delete(ev.requestId);
  }
  return open;
}

type OpenCall = { who: string; id: string; tool: string };

/** The tool calls a thread shows as started and not ended. */
function openCalls(events: readonly LoggedEvent[]): OpenCall[] {
  const open = new Map<string, OpenCall>();
  for (const { ev } of events) {
    if (ev.k === 'act') open.set(ev.id, { who: ev.who, id: ev.id, tool: ev.tool });
    else if (ev.k === 'act_done') open.delete(ev.id);
  }
  return [...open.values()];
}

export function newSessionInfo(fields: Pick<SessionInfo, 'id' | 'name' | 'cwd' | 'model' | 'permissionMode'>, now: number): StoredInfo {
  return { ...fields, activeModel: '', state: 'wait', stateSince: now, createdAt: now, turns: 0, subagents: [], command: '', lastMessage: '', resumable: false };
}
