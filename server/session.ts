// One session = one conversation with Claude Code in one folder. It owns the claude process (started when
// a message needs it, released when idle), the event log, the state machine and the requests waiting for
// the user; everything it does is published as events with a sequence number.
import { randomUUID } from 'node:crypto';
import { statSync } from 'node:fs';
import path from 'node:path';
import { cut, permissionDetail, tail } from '../shared/activity.ts';
import { addRequest } from '../shared/cache.ts';
import type { ClaudeSettings } from '../shared/claude-settings.ts';
import { cleanPending, MAX_DISMISSED } from '../shared/pending.ts';
import type { PostPage } from '../shared/teams.ts';
import type { AnswerVersion, ConversationPlace, LoggedEvent, AccountsBrowser, AttentionKind, ResultCheck, ResultInfo, GeneratedPicture, SentFile, QueuedMessage, BackgroundTask, ChromeView, GitPending, ImageUpload, Inspection, InspectView, McpAction, OfficeEvent, PermissionDecision, PermissionMode, PermissionPrompt, PullRequestLink, Quota, RemoteControl, ServerMessage, SessionCache, SessionInfo, SlashCommand, SessionState, TuneChange, UsageReport, WorkerCli, WorkerInfo, WorktreeInfo } from '../shared/protocol.ts';
import { effortOption, speedOption, switchOf } from '../shared/agent-options.ts';
import { isClaudeModel } from '../shared/usage.ts';
import { VIDEO_EXTENSIONS } from './attachments.ts';
import { CommandLog, type ResultItem, type ResultRequest } from './result-card.ts';
import { askedTools, chromeNote, placeNote, renameNote, secretsNote, sharedBrowserNote, workersNote, type ProcessFactory, type ProcessHandle } from './claude-process.ts';
import type { KeysCard } from '../shared/secrets.ts';
import { foldTag, renamedTags, renamedTagsByHand, tagsByHand } from '../shared/tags.ts';
import type { CodeRepo } from '../shared/tag-rules.ts';
import { agentLaunch } from './conversations.ts';
import { type CutReason, visibleEvents } from '../shared/cuts.ts';
import { handoffText, type Provider } from './handoff.ts';
import { agentLabel } from './workers/registry.ts';
import { st } from './i18n/index.ts';
import { wholeChange, type WholeRequest } from './diffs.ts';
import { asString, type Json } from './json.ts';
import { parseContextUsage, parseMcpServers, parseUsageReport, quotaFromUsage } from './inspect.ts';
import type { ShellRunner } from './shell.ts';
import { Normalizer, describeRequest, elicitationContent, newTally, type AskEvent, type ChromeSight, type ElicitationField, type ElicitationRequest, type InitInfo, type LimitHit, type ScheduleChange, type Tally, type ToolRequest, type TurnResult } from './normalizer.ts';
import { applySchedule, noSchedules, pendingSchedules, scheduledUntil, type Schedules } from './schedules.ts';
import type { SessionLog } from './session-log.ts';
import { initialContext, reduce, type MachineContext, type MachineInput } from './session-state.ts';
import { checkoutHome } from './worktrees.ts';
import { draftTitle } from './names.ts';
import type { Titler } from './auto-title.ts';

const MAX_LEFT = 100;

export interface SessionDeps {
  spawnProcess: ProcessFactory;
  log: SessionLog;
  broadcast: (message: ServerMessage) => void;
  /** save sessions.json soon */
  persist: () => void;
  onInitCommands: (names: string[]) => void;
  onCommandDetails: (commands: SlashCommand[]) => void;
  onQuota: (quota: Quota) => void;
  /** what an answer cost, and its model when it has no price (server/accounts.ts keeps the name) */
  onSpend?: (dollars: number, uncounted?: string) => void;
  /** the session's account says nothing of what an answer used until it is finished (see Normalizer) */
  settles?: () => boolean;
  /** the session runs on a model on this computer (an Ollama or LM Studio account): it costs nothing, whatever price its name matches */
  costless?: () => boolean;
  /** the real path of the working directory if it is still allowed, otherwise null */
  allowedDirectory: (cwd: string) => string | null;
  /** the session now waits for the user (a turn ended, a permission or a question, an error) */
  onAttention?: (kind: AttentionKind, session: SessionInfo) => void;
  /** a sub-agent is done, its task finished or stopped (`type`: its subagent_type) */
  onSubagentLeft?: (type: string) => void;
  /** files Claude sent the user (its SendUserFile), once stored */
  onFiles?: (caption: string, files: SentFile[], result?: ResultInfo, generated?: GeneratedPicture) => void;
  onPage?: (page: PostPage) => void;
  /** whether the session's process was launched with the shared browser (server/shared-browser.ts) */
  sharedBrowser?: () => boolean;
  /** whether the session's process was launched with the user's own Chrome (claude --chrome) */
  chrome?: () => boolean;
  /** the names of the keys the user gave it (server/secrets.ts); absent without os-secret */
  secretNames?: () => string[];
  /** titles a session on another agent from its first message (server/auto-title.ts); null without Claude Code */
  titler?: () => Titler | null | undefined;
  /** the Codex and Gemini workers it may delegate to with the open-space tools (server/workers); empty without them */
  workers?: () => WorkerCli[];
  imageWorkers?: () => WorkerCli[];
  /** stops the workers it delegated to: a run closed by its caps or once done leaves none behind (rest keeps them) */
  stopWorkers?: () => void;
  /** of those, the ones handed from the vault (server/vault.ts); absent without a vault */
  inheritedSecrets?: () => string[];
  /** stores a picture sent by the user and returns its name (see attachments.ts) */
  saveImage: (image: ImageUpload) => string;
  /** where a file the user uploaded is (see uploads.ts), or null */
  uploadPath?: (id: string) => string | null;
  /** keeps a copy of a file Claude sent; its stored name, or null (see attachments.ts) */
  copyFile?: (path: string) => Promise<string | null>;
  /** keeps a copy of the files a published page loads, by the path it names them with; the stored bundle's name, or null (see attachments.ts) */
  bundlePage?: (page: string, files: Readonly<Record<string, string>>) => Promise<string | null>;
  /** how many claude processes are alive across all sessions */
  liveCount: () => number;
  /** the project a folder belongs to when it is not its own (a mod's folder: the mods folder), else null */
  projectHome?: (cwd: string) => string | null;
  maxLive: () => number;
  /** at the limit: lets the process of a session waiting the longest go, to start this one */
  makeRoom?: () => boolean;
  idleMs: number;
  /** who the other sessions named in a message by "@" are, for Claude, woken up to be reached ('' : none named) */
  mentioned?: (text: string) => string;
  /** the user's first name and the note for every new agent (Preferences.agentNote), read when a conversation starts */
  identity?: () => { user: string; note: string };
  agentWays?: (id: string) => { prompt: string; skills: readonly string[] } | undefined;
  /** the Claude Code settings chosen for Open Space's sessions (Preferences.claude), read at each launch */
  claudeSettings?: () => ClaudeSettings;
  /** files the session may not read nor change: Open Space's keys (claude-process.ts hiddenRules) */
  hidden?: readonly string[];
  /** Claude Code predicts the next message after each turn (Preferences.promptSuggestions), read at each launch */
  promptSuggestions?: () => boolean;
  /** the name of the session a SendMessage call goes to (see Normalizer) */
  peerName?: (address: string) => string;
  nameTaken?: (name: string) => boolean;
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
  /** a turn was recorded as ended (`turn`: its number), queued messages or not: what its files are now is kept (server/checkpoints.ts) */
  onCheckpoint?: (turn: number) => void;
  /** every turn that ends on a session run on another agent than Claude Code, queued messages or not (the usage ledger) */
  onAgentTurn?: (tokens?: number) => void;
  /** a compaction asked by autoCompact ended without compacting (the session limit reached, most often) */
  onAutoCompactFailed?: () => void;
  /** /clear started a new conversation: its tags are gone, its first plain message may name new ones */
  onCleared?: () => void;
  /** when the five-hour window of the last usage known resets (epoch ms), if ahead: the pause of a limit that does not say it */
  knownReset?: () => number | null;
  /** a pause of the usage limit began, moved or was lifted: the timer that resumes the sessions is set again */
  onPauseChanged?: () => void;
  /** its account's sign-in was refused (`false`), or the model answered on it (`true`) */
  onSignIn?: (works: boolean) => void;
  /** its account runs on an API key: there is no sign-in to refuse */
  onKey?: () => boolean;
  /** the user turned this agent off (« Use X »): no session starts on it nor moves to it */
  agentOff?: (provider: WorkerCli) => boolean;
  codeRepo?: (file: string) => CodeRepo | null;
  codeRepoOfCommand?: (command: string) => CodeRepo | null;
  branchAt?: (root: string) => string | undefined;
  runPermissionMs?: () => number;
}

export type TurnEnd = 'done' | 'failed' | 'interrupted' | 'exited';

/** Why we asked the process to stop (null = nobody did: it ended or crashed on its own). */
/** `after`: what follows once the process is gone (a relaunch). */
type StopRequest = { reason: 'closed' | 'idle'; note: string; after?: () => void } | null;

/** A request waiting for the user: what to send back, and what to show. */
/** `given`: an `os-secret ask` (no tool call of Claude Code's), told the names given, or null when refused or cancelled */
/** `fields`: an MCP server's elicitation, answered with an action and these values, not with a tool permission */
interface PendingRequest { input: Record<string, unknown>; suggestions: Json[]; prompt: PermissionPrompt; given?: (names: string[] | null) => void; fields?: ElicitationField[] }

/** The tools whose request is a change of files: its whole text is the change (server/diffs.ts). */
const FILE_TOOLS: ReadonlySet<string> = new Set(['Write', 'Edit', 'MultiEdit', 'NotebookEdit']);

/** Session fields that are computed, not stored. */
export type StoredInfo = Omit<SessionInfo, 'permissions' | 'lastSeq' | 'remote' | 'secrets' | 'inheritedSecrets' | 'checkout' | 'suggestion'>;

/** How long a finished run stays after its last turn before closing (Session.finishAfterTurn), and one that never said so. */
const FINISH_DELAY_MS = 5000;
const RUN_LEFT_MS = 60 * 60_000;
const LAST_MESSAGE_LENGTH = 400;
const LAST_WORDS_LENGTH = 240;
export const MAX_FIRST_MESSAGE = 300;
const REASON_LENGTH = 600;
const GRACE_MS = 3000;
/** The text being written is sent at most this often: one message per chunk would flood the clients. */
const PARTIAL_EVERY_MS = 150;
const PARTIAL_LONG = 4000;
const PARTIAL_LONG_EVERY_MS = 500;
/** get_usage calls claude.ai: asked at most this often per session (see askUsage) */
const USAGE_EVERY_MS = 5 * 60_000;
/** How long a session stopped by a limit whose reset is unknown is paused at most. */
const UNKNOWN_RESET_PAUSE_MS = 5 * 60 * 60_000;
/** The pause when the reset given is already past while the limit still holds. */
const PAST_RESET_PAUSE_MS = 15 * 60_000;
/** An agent stopped by a rate limit that names no reset: tried again after this (times the tries so far), so many times, then paused this long. */
const AGENT_RETRY_MS = 30_000;
const AGENT_RETRIES = 3;
const AGENT_UNKNOWN_PAUSE_MS = 60 * 60_000;
/** The states a switch of provider waiting for its moment can happen in: between turns, the process gone or not. */
const SWITCHABLE: ReadonlySet<SessionState> = new Set(['wait', 'error', 'done']);

/** Who handed the thread over, and from which event: what a turn carries when it tells a provider what it missed. */
type Relay = { from: Provider; since: number | null };

export class Session {
  private info: StoredInfo;
  private context: MachineContext;
  private deps: SessionDeps;
  private process: ProcessHandle | null = null;
  private normalizer: Normalizer | null = null;
  /** the conversation's tokens so far, which a process's result goes on from */
  private tally: Tally | null = null;
  /** the only record of the requests waiting for the user; emptied at the end of each turn and when the process goes */
  private requests = new Map<string, PendingRequest>();
  /** the real path the current process runs in, used to shorten paths in permission texts */
  private folder = '';
  private idleTimer: NodeJS.Timeout | null = null;
  /** wake-ups and cron jobs the process holds (they die with it) */
  private schedules: Schedules = noSchedules();
  private stopRequest: StopRequest = null;
  /** the provider it ran on before switches that no message followed yet: the thread names who takes over once, when one goes */
  private switchedFrom: Provider | null = null;
  /** the handoff the turn under way carries: dropped once it succeeds, told again with the next message if it fails */
  private carried: Relay | null = null;
  /** the last event before the turn under way's message: an agent that lost its conversation is told the thread up to it */
  private askedAfter = 0;
  /** the message of the turn under way, sent again when a short rate limit of its agent stops it */
  private lastAsk: Omit<QueuedMessage, 'id' | 'images' | 'files'> & { images: readonly ImageUpload[]; files: readonly string[] } | null = null;
  /** short rate limits of its agent in a row; the turn under way stopped on one and is sent again shortly */
  private agentRetries = 0;
  private retryShortly = false;
  private retryTimer: NodeJS.Timeout | null = null;
  private interrupted = false;
  /** a mode its agent takes only when it starts was chosen during a turn: its process is released at the turn's end */
  private releaseAfterTurn = false;
  /** the pictures of the queued messages, by queue id: kept in memory only (a restart keeps the texts, not them) */
  private finishing = false;
  /** finish_run said this turn has nothing for the user: the bots are not told it ended; the next message lifts it */
  private quietFinish = false;
  /** a trigger's caps (0: none), and what the run spent so far at list prices */
  private caps = { cost: 0, minutes: 0 };
  private spent = 0;
  /** an answer came from a model that is not Claude (another provider behind ANTHROPIC_BASE_URL), which Claude Code prices as Claude */
  private otherProvider = false;
  private capped = false;
  /** the time cap's timer, while it runs: stopped during a pause of the usage limit */
  private capTimer: NodeJS.Timeout | null = null;
  /** when the time cap stops the run (epoch ms), while its timer runs */
  private capDeadline = 0;
  /** what is left of the time cap (ms), counted again when its timer starts */
  private capLeft = 0;
  private requestTimers = new Map<string, NodeJS.Timeout>();
  private queuedImages = new Map<string, readonly ImageUpload[]>();
  /** the other files of the queued messages, by queue id, as their upload ids (same) */
  private queuedFiles = new Map<string, readonly string[]>();
  /** the text being written not sent yet, by who writes it */
  private partials = new Map<string, string>();
  private partialTimer: NodeJS.Timeout | null = null;
  /** what an agent wrote last, and how many tools it called since: the reason of a permission it asks just after */
  private lastSay = new Map<string, { text: string; acts: number }>();
  private copies: Promise<void> = Promise.resolve();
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
    this.checkout = checkoutHome(info.cwd) ?? deps.projectHome?.(info.cwd) ?? null;
  }

  get id() { return this.info.id; }
  /** The id a page gave the request that made it (SessionOptions.ref), told back from now on. */
  askedBy(ref: string) {
    this.info.ref = ref;
    this.publish();
  }
  /** what the vault needs to know of it, read without a snapshot (server/secrets.ts KeyPlace) */
  get keyPlace() { return { name: this.info.name, cwd: this.info.cwd, project: this.info.project, trigger: !!this.info.trigger, untrusted: !!this.info.untrusted, spawned: !!this.info.spawned }; }
  get alive() { return !!this.process?.alive; }
  get state() { return this.info.state; }
  /** its process is alive but asked to go, having waited long enough: it no longer counts against the limit */
  get leaving() { return !!this.process?.alive && this.stopRequest?.reason === 'idle'; }
  /** True when a SendMessage address ("uds:/tmp/…" or the path alone) is this session's live process. */
  answersAt(address: string) { return !!this.socket && this.alive && address.replace(/^uds:/, '') === this.socket; }
  snapshot(): SessionInfo {
    const secrets = this.deps.secretNames?.() ?? [];
    const inherited = this.deps.inheritedSecrets?.() ?? [];
    return { ...this.info, permissions: [...this.requests.values()].map((request) => request.prompt), lastSeq: this.deps.log.lastSeq, ...(this.checkout && !this.info.worktree ? { checkout: this.checkout } : {}), ...(this.remote ? { remote: this.remote } : {}), ...(this.chrome ? { chrome: this.chrome } : {}), ...(this.suggestion ? { suggestion: this.suggestion } : {}), ...(secrets.length ? { secrets } : {}), ...(inherited.length ? { inheritedSecrets: inherited } : {}) };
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

  private readonly commandLog = new CommandLog();
  private shownResult: string | null = null;

  /** Records an event in the log and sends it to the clients. */
  private record(ev: OfficeEvent) {
    this.commandLog.note(ev);
    if (ev.k === 'start' || ev.k === 'end') this.shownResult = null;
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
      else if (!busy(this.info.state)) {
        this.info.busySince = this.now();
        if (!this.autoCompaction) this.info.runEnd = undefined;
      }
      this.info.state = next.state;
      this.info.stateSince = this.now();
      this.refreshBranch();
      this.record({ k: 'state', state: next.state, reason });
    }
    this.publish();
    if (changed && next.state === 'error') this.deps.onAttention?.('error', this.snapshot());
  }

  /** Called at startup for sessions found in a running state: their process died with the previous server. */
  markInterrupted() {
    if (this.info.state === 'starting' || this.info.state === 'work' || this.info.state === 'perm') {
      if (this.info.trigger) this.info.runEnd = 'unfinished';
      this.apply({ type: 'exit', reason: 'closed' }, st.sessions.stopped.serverStopped);
    }
  }

  /**
   * Called at startup: the pictures and files of the queued messages were kept in memory only. The messages go without
   * them, one left with nothing is dropped, and the thread says how many were lost.
   */
  dropLostAttachments() {
    const queued = this.info.queued ?? [];
    const lost = queued.reduce((sum, message) => sum + (message.images ?? 0) + (message.files ?? 0), 0);
    if (!lost) return;
    const kept = queued.flatMap(({ images: _images, files: _files, ...message }) => (message.text ? [message] : []));
    this.info.queued = kept.length ? kept : undefined;
    this.record({ k: 'note', text: st.sessions.queuedAttachmentsLost(lost) });
    this.publish();
  }

  /** True while a turn runs: a message sent now waits in the queue until the turn ends. */
  private get busy() {
    return !!this.process?.alive && (this.context.state === 'starting' || this.context.state === 'work' || this.context.state === 'perm');
  }

  /**
   * A message from the user. During a turn it waits in the queue (the user sees it, can take it back, or interrupt the
   * turn to send it at once with sendNow); it leaves when the turn ends. Otherwise it leaves now, after anything still queued.
   */
  send(text: string, images: readonly ImageUpload[] = [], files: readonly string[] = [], quiet = false) {
    const clean = text.trim();
    if (!clean && !images.length && !files.length) return;
    if (this.stopRequest) throw new Error(st.sessions.closing);
    if (!quiet && !this.info.firstMessage && clean && !clean.startsWith('/')) this.info.firstMessage = clean.slice(0, MAX_FIRST_MESSAGE);
    const id = randomUUID();
    if (images.length) this.queuedImages.set(id, images);
    if (files.length) this.queuedFiles.set(id, files);
    this.info.queued = [...(this.info.queued ?? []), { id, text: clean, ...(images.length ? { images: images.length } : {}), ...(files.length ? { files: files.length } : {}), ...(quiet ? { quiet: true as const } : {}) }];
    if (this.busy || this.preparing || this.paused) { this.publish(); return; }
    const pending = this.liveSwitch();
    if (pending) {
      if (!this.canHandOver()) { this.publish(); return; }
      const stopping = !!this.process?.alive;
      this.handOver(pending.to, pending.reason, stopping);
      if (stopping) return;
    }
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
    if (this.info.provider) this.info.agentLimits = { ...this.info.agentLimits, [this.info.provider]: this.info.pausedUntil };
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
   * closed meanwhile is only unpaused, and a switch the limit asked that still waits is called off: there is no limit
   * left to leave.
   */
  resumeAfterLimit() {
    if (!this.paused) return;
    if (this.info.pendingSwitch?.reason === 'limit') this.info.pendingSwitch = undefined;
    const crons = this.info.pausedCrons;
    // a process alive all along still has its wake-ups: only those of a process gone need making again
    const lost = this.process?.alive ? 0 : crons ?? 0;
    if (this.info.provider) this.info.agentLimits = { ...this.info.agentLimits, [this.info.provider]: undefined };
    this.liftPause();
    if (this.context.state === 'closed') { this.publish(); return; }
    const resume = { id: randomUUID(), text: st.limit.resume(lost) };
    // a /clear sent meanwhile starts a new conversation: there is nothing to go on with
    if (!this.info.queued?.[0]?.text.startsWith('/clear')) this.info.queued = [resume, ...(this.info.queued ?? [])];
    if (this.retrySwitch()) return;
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

  /**
   * The usage limit paused it and another account takes over (its account was changed first): its process stops, and it
   * goes on now on a new one, the conversation kept. false: it cannot stop now (sub-agents, work in the background).
   */
  resumeElsewhere(note: string): boolean {
    if (!this.paused || this.context.state === 'closed') return false;
    if (!this.process?.alive) {
      this.record({ k: 'note', text: note });
      this.resumeAfterLimit();
      return true;
    }
    if (this.context.state !== 'wait' || this.info.subagents.length > 0 || this.info.background) return false;
    this.clearIdleTimer();
    this.stopRequest = { reason: 'idle', note, after: () => this.resumeAfterLimit() };
    void this.process.stop(2000);
    return true;
  }

  /**
   * The session goes on with another provider (Claude or an agent), its thread kept: between two turns only, so a
   * switch asked during one waits for its end (SessionInfo.pendingSwitch). Asking for the provider it is on calls off a
   * switch still waiting. 'refused': untrusted folder, closed, or already on it with nothing waiting.
   */
  switchProvider(to: Provider, reason: 'limit' | 'user', byHand = false): 'now' | 'afterTurn' | 'refused' {
    if (byHand) this.info.strictModes = undefined;
    if (this.info.untrusted || this.context.state === 'closed') return 'refused';
    if (to === (this.info.provider ?? 'claude')) {
      if (!this.info.pendingSwitch) return 'refused';
      this.info.pendingSwitch = undefined;
      this.publish();
      return 'now';
    }
    if (this.busy || !this.canHandOver()) {
      this.info.pendingSwitch = { to, reason };
      this.publish();
      return 'afterTurn';
    }
    this.handOver(to, reason);
    return 'now';
  }

  /**
   * A switch that waited for a turn, sub-agents, background work or a process stopping: done once none is left. true:
   * it happened. `send` false: the queue stays (its folder could not be made).
   */
  private retrySwitch(send = true): boolean {
    const pending = this.liveSwitch();
    if (!pending || !SWITCHABLE.has(this.context.state) || this.busy || !this.canHandOver()) return false;
    this.handOver(pending.to, pending.reason, send);
    return true;
  }

  /** The switch still waiting, unless it goes to an agent the user turned off since: then it is called off, and the thread says why. */
  private liveSwitch(): SessionInfo['pendingSwitch'] {
    const pending = this.info.pendingSwitch;
    if (!pending || pending.to === 'claude' || !this.deps.agentOff?.(pending.to)) return pending;
    this.info.pendingSwitch = undefined;
    this.record({ k: 'note', text: st.sessions.providerOff(agentLabel(pending.to)) });
    this.publish();
    return undefined;
  }

  private canHandOver(): boolean {
    return !this.requests.size && !this.info.subagents.length && !this.info.background && !this.preparing && !this.stopRequest;
  }

  /**
   * `send` false: the queue does not leave with the switch. A handoff still queued for an earlier switch is dropped:
   * the one made now tells the new provider all it missed. A switch by hand, or back to Claude with nothing paused or
   * queued (its limit reset while the session rested), sends nothing: the thread goes with the next message.
   */
  private handOver(to: Provider, reason: 'limit' | 'user', send = true) {
    this.info.pendingSwitch = undefined;
    this.clearRetry();
    this.agentRetries = 0;
    const from = this.info.provider ?? 'claude';
    const paused = this.paused;
    const since = this.seenBy(to);
    const text = handoffText(visibleEvents(this.deps.log.inMemory), { since, from, to, lost: this.deps.log.droppedUpTo });
    this.switchedFrom ??= from;
    this.info.provider = to === 'claude' ? undefined : to;
    this.info.commands = undefined;
    this.info.agentOptions = undefined;
    if (reason === 'user' || to === this.info.limitOrigin?.agent) this.info.limitOrigin = undefined;
    else this.info.limitOrigin ??= { agent: from, ...(this.info.pausedUntil === undefined ? {} : { backAt: this.info.pausedUntil }) };
    const note = st.sessions.providerTakes(agentLabel(to));
    const before = this.info.pendingHandoff?.from;
    this.info.queued = this.info.queued?.filter((message) => !message.handoff);
    if (!this.info.queued?.length) this.info.queued = undefined;
    const idle = to === 'claude' && !paused && !this.info.queued;
    if (reason === 'user' || idle) this.info.pendingHandoff = text ? { from: before && before !== to ? before : from, since } : undefined;
    else {
      this.info.pendingHandoff = undefined;
      if (text) this.info.queued = [{ id: randomUUID(), text, handoff: to, relay: { from, since } }, ...(this.info.queued ?? [])];
      else if (paused && !this.info.queued?.[0]?.text.startsWith('/clear')) this.info.queued = [{ id: randomUUID(), text: st.limit.resume(this.info.pausedCrons ?? 0) }, ...(this.info.queued ?? [])];
    }
    const go = () => {
      this.liftPause();
      if (this.retrySwitch(send)) return;
      if (send && SWITCHABLE.has(this.context.state) && !this.busy) this.sendQueuedOrSay();
      this.publish();
    };
    if (this.process?.alive) {
      this.clearIdleTimer();
      this.stopRequest = { reason: 'idle', note, after: go };
      void this.process.stop(2000);
      return;
    }
    go();
  }

  /**
   * The last event of the thread a provider has seen, while it still holds its own conversation: an agent that lost
   * it (dropped after a key file, or not kept through a restart) starts a new one and is told the whole thread (null).
   */
  private seenBy(provider: Provider): number | null {
    const seen = this.info.providerSeen?.[provider];
    if (seen === undefined || (provider !== 'claude' && !this.info.providerConversations?.[provider])) return null;
    return seen;
  }

  /** The limit of the agent it left has reset: the time to offer going back is past (SessionManager.originIsBack). */
  originBack() {
    if (this.info.limitOrigin) this.info.limitOrigin = { agent: this.info.limitOrigin.agent };
    this.publish();
  }

  /** The user would rather stay where it is: no more offer to go back. */
  stayOnProvider() {
    this.info.limitOrigin = undefined;
    this.publish();
  }

  private onProviderConversation(provider: WorkerCli, id: string) {
    this.info.providerConversations = { ...this.info.providerConversations, [provider]: id };
    this.publish();
  }

  /**
   * The turn stopped on a usage limit. An agent's that names no reset may be a short rate limit (a 429): its message is
   * sent again shortly, a few times, before it is paused; and it never waits for Claude's own reset.
   */
  private onLimitHit(hit: LimitHit) {
    const agent = this.info.provider;
    if (agent && hit.resetsAt === null && this.lastAsk && this.agentRetries < AGENT_RETRIES) {
      this.agentRetries++;
      this.retryShortly = true;
      return;
    }
    const until = hit.resetsAt ?? (agent ? this.now() + AGENT_UNKNOWN_PAUSE_MS : this.deps.knownReset?.() ?? this.now() + UNKNOWN_RESET_PAUSE_MS);
    this.pause(until > this.now() ? until : this.now() + PAST_RESET_PAUSE_MS);
  }

  /** The message a short rate limit stopped goes first in the queue, and the queue leaves a little later (or with the next message). */
  private retrySoon(provider: WorkerCli) {
    if (!this.requeueLastAsk()) return;
    const delay = AGENT_RETRY_MS * this.agentRetries;
    this.record({ k: 'note', text: st.sessions.agentBusy(agentLabel(provider), Math.round(delay / 1000)) });
    this.clearRetry();
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      if (!SWITCHABLE.has(this.context.state) || this.busy || this.paused || this.preparing || this.stopRequest) return;
      this.sendQueuedOrSay();
    }, delay);
    this.retryTimer.unref();
  }

  /** The message of the turn that just failed goes first in the queue again. false: there is none. */
  private requeueLastAsk(): boolean {
    const ask = this.lastAsk;
    if (!ask) return false;
    const id = randomUUID();
    if (ask.images.length) this.queuedImages.set(id, ask.images);
    if (ask.files.length) this.queuedFiles.set(id, ask.files);
    const { images, files, ...message } = ask;
    this.info.queued = [{ id, ...message, ...(images.length ? { images: images.length } : {}), ...(files.length ? { files: files.length } : {}) }, ...(this.info.queued ?? [])];
    return true;
  }

  private clearRetry() {
    if (this.retryTimer) clearTimeout(this.retryTimer);
    this.retryTimer = null;
  }

  /** The queue leaves now; when no process can start (too many alive), it stays and the thread says why. */
  private sendQueuedOrSay() {
    try {
      this.sendQueued();
    } catch (error) {
      this.record({ k: 'note', text: error instanceof Error ? error.message : String(error) });
      this.publish();
    }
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
    if (this.retrySwitch(send) || !send || this.context.state !== 'wait') return;
    try {
      this.sendQueued();
    } catch (error) {
      // refused (too many sessions alive): the queue stays, and the thread says why
      this.record({ k: 'note', text: error instanceof Error ? error.message : String(error) });
    }
  }

  /**
   * From its next launch, without the folder's own settings (see trust.ts): its new folder runs code the user never
   * accepted. No agent runs there (it would load them): a session on one goes back to Claude as soon as it can.
   */
  restrict() {
    this.info.untrusted = true;
    const agent = this.info.provider;
    if (agent) {
      this.record({ k: 'note', text: st.sessions.agentUntrustedMoved(agentLabel(agent)) });
      this.info.pendingSwitch = { to: 'claude', reason: 'user' };
      if (this.retrySwitch()) return;
    }
    this.publish();
  }

  get isPreparing() { return this.preparing; }

  /**
   * Whether its files may be brought back to a checkpoint now: nothing runs (no turn, no sub-agent, no background task,
   * no compaction), nothing waits to leave, its folder is not being made or moved.
   */
  get restorable(): boolean {
    return !this.busy && !this.preparing && !this.stopRequest && !this.autoCompaction && !this.info.queued?.length && !this.info.subagents.length && !this.info.background && !this.requests.size;
  }

  /** A checkpoint of its files was kept (or its files were brought back to one): in the thread, and the oldest still kept. */
  recordCheckpoint(ev: Extract<OfficeEvent, { k: 'checkpoint' }>, oldest: number) {
    this.record(ev);
    this.info.checkpointFrom = oldest || undefined;
    this.publish();
  }

  get place(): ConversationPlace {
    const { conversationId, forkOf, forkAt, resumable } = this.info;
    return { conversationId, forkOf, forkAt, resumable };
  }

  private moveTo(place: ConversationPlace, filesFollow: boolean) {
    const left = this.info.resumable ? this.conversationId : undefined;
    if (left && !this.info.leftConversations?.includes(left)) this.info.leftConversations = [...(this.info.leftConversations ?? []), left].slice(-MAX_LEFT);
    Object.assign(this.info, { conversationId: undefined, forkOf: undefined, forkAt: undefined }, place);
    this.info.filesMovedOn = filesFollow ? undefined : true;
    this.info.context = undefined;
    this.info.cache = undefined;
    this.info.result = undefined;
    this.info.toldSharedBrowser = undefined;
    this.info.toldChrome = undefined;
    this.info.toldSecrets = undefined;
    this.info.toldWorkers = undefined;
    this.shellNotes = [];
    this.suggestion = undefined;
  }

  private hide(why: CutReason, from: number, more: { to?: number; exchanges?: number; files?: number } = {}): number {
    this.record({ k: 'cut', why, from, to: this.deps.log.lastSeq, ...more });
    return this.deps.log.lastSeq;
  }

  goBack(before: number, place: ConversationPlace, exchanges: number, restored?: { before: number; files: number }) {
    const was = this.place;
    const cut = this.hide('rewind', before, { exchanges, ...(restored ? { files: restored.files } : {}) });
    this.moveTo(place, !!restored);
    this.info.rewound = { cut, place: was, ...(restored ? { checkpoint: restored.before } : {}) };
    this.info.versions = undefined;
    this.publish();
  }

  undoBack() {
    const rewound = this.info.rewound;
    if (!rewound) return;
    this.record({ k: 'uncut', of: rewound.cut });
    this.moveTo(rewound.place, true);
    this.info.rewound = undefined;
    this.publish();
  }

  askAgain(ask: LoggedEvent & { ev: { k: 'start' } }, place: ConversationPlace, images: readonly ImageUpload[], restored?: { before: number }, model = this.info.model) {
    const { list, shown } = this.info.versions ?? { list: [{ from: ask.seq, to: 0, model: this.info.model, place: this.place }], shown: 0 };
    const left = { ...list[shown], to: list[shown].to || this.deps.log.lastSeq, place: this.place, ...(restored ? { checkpoint: restored.before } : {}) };
    left.cut = this.hide('retry', left.from, { to: left.to });
    const next: AnswerVersion = { from: this.deps.log.lastSeq + 1, to: 0, model, place };
    this.moveTo(place, !!restored);
    this.info.model = model;
    try {
      this.deliver(ask.ev.text, images, ask.ev.files?.map((file) => file.id) ?? []);
    } catch (error) {
      this.record({ k: 'uncut', of: left.cut });
      this.moveTo(left.place, false);
      this.info.model = left.model;
      this.publish();
      throw error;
    }
    this.info.versions = { list: [...list.map((version, at) => (at === shown ? left : version)), next], shown: list.length };
    this.publish();
  }

  showVersion(at: number, restored?: { before: number }) {
    const versions = this.info.versions;
    const target = versions?.list[at];
    if (!versions || !target) return;
    const current = versions.list[versions.shown];
    const left = { ...current, to: current.to || this.deps.log.lastSeq, model: this.info.model, place: this.place, ...(restored ? { checkpoint: restored.before } : {}) };
    left.cut = this.hide('version', left.from, { to: left.to });
    if (target.cut !== undefined) this.record({ k: 'uncut', of: target.cut });
    this.moveTo(target.place, !!restored);
    this.info.model = target.model;
    this.info.versions = { list: versions.list.map((version, index) => (index === versions.shown ? left : index === at ? { ...version, cut: undefined } : version)), shown: at };
    this.publish();
  }

  forkedFrom(from: string, name: string) { this.record({ k: 'forked', from, name }); }

  /** A note of Open Space in the thread, or the news of its branch. */
  announce(ev: Extract<OfficeEvent, { k: 'note' } | { k: 'branch' }>) { this.record(ev); }

  /** What a worker it delegated to does (server/workers/registry.ts): in the thread, but neither a sub-agent nor activity of its own. */
  recordWorker(ev: Extract<OfficeEvent, { k: 'hire' | 'act' | 'act_done' | 'say' | 'report' | 'leave' | 'files' }>) {
    this.tellShown(ev);
    this.record(ev);
  }

  private tellShown(ev: OfficeEvent) {
    if (ev.k === 'files') this.deps.onFiles?.(ev.caption ?? '', ev.files, ev.result, ev.generated);
    if (ev.k === 'artifact') this.deps.onPage?.({ title: ev.title, url: ev.url, stored: ev.stored, bundle: ev.bundle ?? null });
  }

  /** The workers at work for it now. */
  setWorkers(list: WorkerInfo[]) {
    this.info.workers = list.length ? list : undefined;
    this.publish();
  }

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

  get isolatedIn(): WorktreeInfo | undefined { return this.info.worktree; }

  /** Its worktree's state changed (what the branch holds, a merge under way), or it has none any more. */
  setWorktree(worktree: WorktreeInfo | undefined) {
    this.info.worktree = worktree;
    this.publish();
  }

  /**
   * Moves the session to another folder (into its worktree, or back to the main checkout), its process stopped first
   * (see stopForMove): its conversation goes on there, and is told where it now is with the next message (placeNote).
   * Its checkpoints are of the folder it leaves: none is offered any more.
   */
  relocate(cwd: string, worktree: WorktreeInfo | undefined) {
    if (this.process?.alive) throw new Error(st.sessions.closing);
    // a conversation started before worktrees was never told where it works: from now on it is
    if (this.info.resumable || this.info.forkOf) this.info.toldPlace ??= this.info.cwd;
    this.info.cwd = cwd;
    this.info.worktree = worktree;
    this.info.checkpointFrom = undefined;
    this.info.rewound = undefined;
    this.info.versions = undefined;
    this.checkout = checkoutHome(cwd) ?? this.deps.projectHome?.(cwd) ?? null;
    this.publish();
  }

  /** Stops the process (and Remote Control, the "!" commands) without closing the session: it waits, and its next message starts one again. */
  async stopForMove(note = st.sessions.stopped.moved) {
    await Promise.all([this.setRemote(false), this.stopShells()]);
    this.clearIdleTimer();
    if (!this.process?.alive) return;
    this.stopRequest = { reason: 'idle', note };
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
    if (!queued.length || this.paused) return;
    const isAlone = (message: { text: string; handoff?: unknown; quiet?: true }) => message.text.startsWith('/') || !!message.handoff || !!message.quiet;
    const firstAlone = queued.findIndex(isAlone);
    const count = firstAlone === 0 ? 1 : firstAlone === -1 ? queued.length : firstAlone;
    const batch = queued.slice(0, count);
    const handoff = batch[0].handoff;
    const relay = handoff ? batch[0].relay ?? { from: 'claude' as const, since: this.info.providerSeen?.[handoff] ?? null } : undefined;
    // the queue only shrinks once the message has left: a refusal (too many live sessions) keeps it
    this.deliver(batch.map((message) => message.text).filter(Boolean).join('\n\n'), batch.flatMap((message) => this.queuedImages.get(message.id) ?? []), batch.flatMap((message) => this.queuedFiles.get(message.id) ?? []), handoff ? st.handoff.shown(agentLabel(handoff)) : undefined, relay, !!batch[0].quiet);
    for (const message of batch) { this.queuedImages.delete(message.id); this.queuedFiles.delete(message.id); }
    this.info.queued = queued.length > count ? queued.slice(count) : undefined;
    this.publish();
  }

  /**
   * `shown`: what the thread shows instead of the text; `handoff`: the text is the thread handed over, from there;
   * `quiet`: an external agent's report the thread shows otherwise, not shown. The
   * sessions it names with "@" are woken once it is starting or at work, so the room one of them needs never takes its process.
   * Throws, the session left as it was, when no process can start (too many alive).
   */
  private deliver(clean: string, images: readonly ImageUpload[], files: readonly string[] = [], shown?: string, handoff?: Relay, quiet = false) {
    const spawning = !this.process?.alive;
    if (spawning) {
      // a new conversation gets the name in its system prompt (see buildClaudeArgs), where it works, and the browsers its process was launched with
      const fresh = !this.info.resumable && !this.info.forkOf;
      this.startProcess();
      if (fresh) {
        this.info.introducedAs = this.info.name;
        this.info.toldPlace = this.info.cwd;
        this.info.toldSecrets = this.deps.secretNames ? true : undefined;
        this.info.toldWorkers = this.deps.workers?.().length ? true : undefined;
        this.info.toldSharedBrowser = this.deps.sharedBrowser?.() ? true : undefined;
        this.info.toldChrome = this.deps.chrome?.() ? true : undefined;
      }
      this.info.error = undefined;
    }
    this.clearIdleTimer();
    this.clearRetry();
    this.suggestion = undefined;
    this.turnOutput = false;
    this.interrupted = false;
    // a new turn: what it ends with may be for the user again
    this.quietFinish = false;
    this.finishing = false;
    // a message calls a resting session back from the break room, and is news to read again
    this.info.resting = undefined;
    this.info.quietFrom = undefined;
    this.info.rewound = undefined;
    this.info.versions = undefined;
    this.info.unread = undefined;
    const command = /^\/(\S+)/.exec(clean)?.[1];
    if (command) this.info.command = command;
    if (command === 'compact') this.info.compacting = 'manual';
    if (!quiet && !this.info.title && !this.info.named && !command && clean.trim()) {
      this.info.title = draftTitle(clean) || undefined;
      this.info.titleDraft = this.info.title ? true : undefined;
      this.askTitle(clean);
    }
    let outgoing = clean;
    // a slash command must stay first in its message: the new name and the commands run with "!" then go with the next plain message
    if (this.info.introducedAs !== this.shownName && !command) {
      outgoing = renameNote(this.shownName) + clean;
      this.info.introducedAs = this.shownName;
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
    const workers = command ? [] : (this.deps.workers?.() ?? []);
    if (!this.info.toldWorkers && workers.length) {
      outgoing = workersNote(workers, this.deps.imageWorkers?.()) + outgoing;
      this.info.toldWorkers = true;
    }
    if (this.info.filesMovedOn && !command) {
      outgoing = st.prompt.filesMovedOn + outgoing;
      this.info.filesMovedOn = undefined;
    }
    if (this.shellNotes.length && !command) {
      outgoing = `${this.shellNotes.join('\n\n')}\n\n${outgoing}`;
      this.shellNotes = [];
    }
    const provider = this.info.provider ?? 'claude';
    const pending = command || handoff ? undefined : this.info.pendingHandoff ?? this.lostThread(provider);
    this.carried = handoff ?? pending ?? null;
    if (pending) {
      const thread = handoffText(visibleEvents(this.deps.log.inMemory), { since: pending.since, from: pending.from, to: provider, lost: this.deps.log.droppedUpTo });
      if (thread) outgoing = `${thread}\n\n${outgoing}`;
    }
    this.lastAsk = shown && !handoff ? null : { text: clean, images, files, ...(handoff ? { handoff: provider, relay: handoff } : {}), ...(quiet ? { quiet: true as const } : {}) };
    if (this.switchedFrom !== null) {
      if (this.switchedFrom !== provider) this.record({ k: 'note', text: st.sessions.providerTakes(agentLabel(provider)) });
      this.switchedFrom = null;
    }
    const names = images.map((image) => this.deps.saveImage(image));
    // like a file dropped in the terminal: its path in the message, Claude opens it with its tools
    const uploaded = files.flatMap((id) => {
      const file = this.deps.uploadPath?.(id);
      return file ? [{ id, name: path.basename(file), size: statSync(file).size, file }] : [];
    });
    const attached = uploaded.length ? st.prompt.attached(uploaded.map((upload) => upload.file)) : '';
    this.askedAfter = this.deps.log.lastSeq;
    this.record({ k: 'start', text: shown ?? clean, ...(handoff ? { handoff: true as const } : {}), ...(quiet ? { quiet: true as const } : {}), ...(names.length ? { images: names } : {}), ...(uploaded.length ? { files: uploaded.map(({ id, name, size }) => ({ id, name, size })) } : {}) });
    if (uploaded.length < files.length) this.record({ k: 'note', text: st.sessions.uploadsGone(files.length - uploaded.length) });
    if (!this.info.turns && !this.info.checkpointFrom) this.deps.onCheckpoint?.(0);
    this.apply({ type: spawning ? 'spawn' : 'send' });
    const mentioned = command ? '' : this.deps.mentioned?.(clean);
    this.normalizer?.prompted();
    this.process?.send([mentioned ? `${outgoing}\n\n${mentioned}` : outgoing, attached].filter(Boolean).join('\n\n'), images);
  }

  private startProcess() {
    // as many as it takes: the limit may have been lowered under the number of idle ones
    let freed = true;
    while (freed && this.deps.liveCount() >= this.deps.maxLive()) freed = this.deps.makeRoom?.() ?? false;
    if (this.deps.liveCount() >= this.deps.maxLive()) throw new Error(st.sessions.tooMany(this.deps.maxLive()));
    const cwd = this.deps.allowedDirectory(this.info.cwd);
    if (!cwd) throw new Error(st.sessions.folderGone);
    this.tally ??= newTally(!!(this.info.resumable || this.info.forkOf));
    const normalizer = new Normalizer({
      tally: this.tally,
      settles: () => !!this.deps.settles?.(),
      emit: (ev) => this.onEvent(ev),
      onFile: (file) => this.learnRepo(() => this.deps.codeRepo?.(file)),
      onCommand: (command) => this.learnRepo(() => this.deps.codeRepoOfCommand?.(command)),
      onInit: (init) => this.onInit(init),
      // an agent's commands are its session's own: Claude Code's are the folder's
      onOptions: (options) => { if (this.info.provider) { this.info.agentOptions = options.length ? options : undefined; this.publish(); } },
      onCommands: (commands) => { if (this.info.provider) { this.info.commands = commands; this.publish(); } else this.deps.onCommandDetails(commands); },
      onQuota: (quota) => { this.deps.onQuota(quota); this.askUsage(); },
      onSpend: (dollars, model, uncounted) => this.onSpend(dollars, model, uncounted),
      onTurnTokens: (tokens) => { this.agentTokens += tokens; },
      // kept whether the cache timer is shown or not: turned on, it has the session's last answers at once
      onAnswer: (request, reset) => { this.info.cache = addRequest(this.info.cache, request, reset); this.publish(); },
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
      saveImage: (image) => this.deps.saveImage(image),
      onContext: ({ used, max }) => { this.info.context = { used: used ?? this.info.context?.used ?? 0, max: max ?? this.info.context?.max ?? 0 }; },
      onFiles: (who, caption, files, display, generated) => this.afterCopies(async () => {
        const sent = await this.keepFiles(files, display);
        this.onEvent({ k: 'files', who, ...(caption.trim() ? { caption } : {}), ...(generated ? { generated } : {}), files: sent });
      }),
      onArtifact: (who, artifact) => this.afterCopies(async () => {
        const stored = artifact.path ? await this.deps.copyFile?.(artifact.path) ?? null : null;
        const bundle = stored && Object.keys(artifact.files).length ? await this.deps.bundlePage?.(stored, artifact.files).catch(() => null) : null;
        this.onEvent({ k: 'artifact', who, title: artifact.title || path.basename(artifact.path), url: artifact.url, stored, ...(bundle ? { bundle } : {}) });
      }),
      peerName: this.deps.peerName,
      agentLaunch: (agentId) => agentLaunch(cwd, this.conversationId, agentId),
      cwd,
      now: () => this.now(),
    });
    this.launchedName = this.launchName;
    const provider = this.info.provider;
    const acp = provider ? { acp: { provider, ...(this.info.providerConversations?.[provider] ? { conversation: this.info.providerConversations[provider] } : {}), onConversation: (id: string) => this.onProviderConversation(provider, id), history: () => this.lostHistory(provider) } } : {};
    const handle: ProcessHandle = this.deps.spawnProcess(
      { ...acp, cwd, sessionId: this.conversationId, resume: this.info.resumable, model: this.info.model, ...(this.info.effort ? { effort: this.info.effort } : {}), ...(this.info.ultracode ? { ultracode: true } : {}), ...(this.info.fastMode ? { fastMode: true } : {}), permissionMode: this.info.permissionMode, ...(this.pushesHeld ? { holdPushes: true } : {}), name: this.launchedName, ...this.deps.identity?.(), ...(this.info.agent && this.deps.agentWays?.(this.info.agent) ? { ways: this.deps.agentWays(this.info.agent) } : {}), ...(this.info.untrusted ? { untrusted: true } : {}), ...(this.deps.claudeSettings ? { settings: this.deps.claudeSettings() } : {}), ...(this.deps.promptSuggestions?.() && !this.info.trigger ? { promptSuggestions: true } : {}), ...(this.info.forkOf ? { forkOf: this.info.forkOf, ...(this.info.forkAt ? { forkAt: this.info.forkAt } : {}) } : {}), ...(this.info.worktree ? { worktree: this.info.worktree } : {}), ...(this.info.role ? { agent: this.info.role } : {}), ...(this.info.trigger ? { run: true, runOf: this.info.trigger.name } : {}), ...(this.info.allowedTools?.length ? { allowedTools: this.info.allowedTools } : {}), ...(this.info.restrict ? { restrict: this.info.restrict } : {}), ...(this.deps.hidden?.length ? { hidden: this.deps.hidden } : {}) },
      {
        onMessage: (message) => {
          if (this.process !== handle) return; // a previous process still talking
          const refused = normalizer.handle(message);
          if (refused) handle.refuseControl(refused);
        },
        onExit: (exit) => this.onExit(handle, exit.code, exit.signal, exit.stderr),
      },
    );
    this.normalizer = normalizer;
    this.folder = cwd;
    this.stopRequest = null;
    this.process = handle;
  }

  /**
   * The whole thread, for an agent that has seen it but holds no conversation of its own any more (seenBy): its next
   * message carries it, as a handoff would.
   */
  private lostThread(provider: Provider): Relay | undefined {
    if (provider === 'claude' || this.info.providerSeen?.[provider] === undefined || this.seenBy(provider) !== null) return undefined;
    return { from: provider, since: null };
  }

  /**
   * The thread an agent that lost its own conversation is told before its first message: up to that message, and only
   * up to what the handoff that message carries does not tell already.
   */
  private lostHistory(provider: WorkerCli): string {
    const until = this.carried ? this.carried.since : this.askedAfter;
    return until === null ? '' : handoffText(visibleEvents(this.deps.log.inMemory), { since: null, from: provider, to: provider, until, lost: this.deps.log.droppedUpTo });
  }

  /** A context use found on disk, kept unless the session reported one meanwhile. */
  recallContext(context: { used: number; max: number }) {
    if (this.info.context) return;
    this.info.context = context;
    this.publish();
  }

  /** The prompt cache found at the end of its conversation on disk, kept unless the session reported an answer meanwhile. */
  recallCache(cache: SessionCache) {
    if (this.info.cache) return;
    this.info.cache = cache;
    this.publish();
  }

  /** The Claude Code conversation the session goes on with (a new one after /clear). */
  get conversationId() { return this.info.conversationId ?? this.info.id; }

  private onInit(init: InitInfo) {
    // /clear: Claude Code goes on in a new conversation, the one a release must resume afterwards
    if (init.conversationId && init.conversationId !== this.conversationId) {
      this.info.conversationId = init.conversationId === this.info.id ? undefined : init.conversationId;
      this.info.context = undefined;
      this.info.cache = undefined;
      // the rules of the shared browser went with the old conversation when they were told in a message: told again
      this.info.toldSharedBrowser = undefined;
      this.info.toldChrome = undefined;
      this.info.toldSecrets = undefined;
      this.info.toldWorkers = undefined;
      this.info.tags = undefined;
      this.info.autoTag = undefined;
      this.info.suggestedTag = undefined;
      this.info.pending = undefined;
      this.info.dismissedPending = undefined;
      this.info.providerSeen = undefined;
      this.info.providerConversations = undefined;
      this.info.pendingHandoff = undefined;
      this.info.result = undefined;
      this.deps.onCleared?.();
      this.record({ k: 'cleared' });
      this.cleared = true;
    }
    this.socket = init.socket;
    this.info.activeModel = init.model;
    this.info.claudeVersion = init.version || undefined;
    this.info.forkOf = undefined;
    this.info.forkAt = undefined;
    if (!this.info.provider) this.info.resumable = true;
    if (!this.info.provider) this.deps.onInitCommands(init.commands);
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

  /**
   * Named by another session's message: its process starts, if it can, so that a message from that one reaches it.
   * false: it could not (closing, or too many sessions alive), and nothing sent to it now would reach it.
   */
  wake(): boolean {
    try {
      this.liveProcess();
      return true;
    } catch {
      return false;
    }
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
        // Claude Code's total_cost_usd prices every answer as a Claude model: another provider's is Open Space's own sum
        return { view, report: this.otherProvider ? { ...report, session: { ...report.session, costUsd: this.spent } } : report };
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
    if (!tasks.length) this.retrySwitch();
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

  private async keepFiles(files: readonly { path: string; size: number; image: boolean }[], display: string): Promise<SentFile[]> {
    const stored = await Promise.all(files.map((file) => this.deps.copyFile?.(file.path) ?? null));
    return files.map((file, index) => {
      const extension = stored[index]?.split('.').pop();
      // a page is previewed unless Claude sent it as a mere attachment ('attach'); an SVG is a picture
      return {
        title: path.basename(file.path), stored: stored[index], image: file.image || extension === 'svg', size: file.size,
        ...(extension === 'html' && display !== 'attach' ? { page: true as const } : {}),
        ...(extension && VIDEO_EXTENSIONS.has(extension) && display !== 'attach' ? { video: true as const } : {}),
      };
    });
  }

  /** Shows a result card in the thread, one subject a turn: the same title again replaces the card. */
  async showResult(request: ResultRequest, files: readonly (ResultItem & { size: number; image: boolean })[]): Promise<ResultCheck[] | 'oneCard' | 'noProof' | 'sameImage'> {
    const subject = request.title.toLowerCase();
    if (this.shownResult !== null && this.shownResult !== subject) return 'oneCard';
    const checks = request.checks.map(({ command, label }) => ({ ...this.commandLog.check(command), ...(label ? { label } : {}) }));
    if (!files.length && checks.every((check) => check.status === 'unseen')) return 'noProof';
    const sent = await this.keepFiles(files, 'render');
    const kept = sent.flatMap((file) => file.stored ?? []);
    if (new Set(kept).size < kept.length) return 'sameImage';
    this.shownResult = subject;
    this.onEvent({ k: 'files', who: 'chef', caption: request.title, files: sent, result: { title: request.title, labels: files.map((file) => file.label), checks } });
    return checks;
  }

  private afterCopies(task: () => Promise<void>) {
    this.copies = this.copies.then(task).catch(() => undefined);
  }

  private onPartial(who: string, text: string) {
    if (this.autoCompaction) return;
    this.partials.set(who, text);
    this.partialTimer ??= setTimeout(() => {
      this.partialTimer = null;
      for (const [writer, written] of this.partials) this.deps.broadcast({ t: 'partial', sessionId: this.info.id, who: writer, text: written });
      this.partials.clear();
    }, text.length > PARTIAL_LONG ? PARTIAL_LONG_EVERY_MS : PARTIAL_EVERY_MS);
  }

  private onEvent(event: OfficeEvent) {
    // what Claude says while Open Space compacts on its own (an error, the session limit) is not shown
    if (event.k === 'say' && this.autoCompaction) return;
    const signed: OfficeEvent = (event.k === 'say' || event.k === 'report') && event.who === 'chef' && this.info.provider ? { ...event, provider: this.info.provider } : event;
    const ev: OfficeEvent = signed.k === 'compact' && this.autoCompaction ? { ...signed, idle: true } : signed;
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
    if (ev.k === 'say' && ev.who === 'chef') { this.info.lastMessage = cut(ev.text, LAST_MESSAGE_LENGTH); this.info.lastWords = tail(ev.text, LAST_WORDS_LENGTH); }
    if (ev.k === 'say') this.lastSay.set(ev.who, { text: ev.text, acts: 0 });
    if (ev.k === 'act') { const said = this.lastSay.get(ev.who); if (said) said.acts++; }
    if (ev.k === 'start') this.lastSay.clear();
    if (ev.k === 'hire') this.info.subagents = [...this.info.subagents, { id: ev.id, name: ev.name, type: ev.type, task: ev.task }];
    if (ev.k === 'leave') {
      const gone = this.info.subagents.find((subagent) => subagent.id === ev.who);
      if (gone) this.deps.onSubagentLeft?.(gone.type);
      this.info.subagents = this.info.subagents.filter((subagent) => subagent.id !== ev.who);
      // the last sub-agent working in the background is done: the idle process may now be released
      if (!this.info.subagents.length && this.context.state === 'wait') this.armIdleTimer();
    }
    this.tellShown(ev);
    this.record(ev);
    if (ev.k === 'hire' || ev.k === 'leave' || ev.k === 'say') this.publish();
    if (ev.k === 'leave') this.retrySwitch();
  }

  private onRequest(request: ToolRequest) {
    const said = this.lastSay.get(request.who);
    const reason = said && said.acts <= 1 ? cut(said.text.trim(), REASON_LENGTH) : '';
    const described = describeRequest(request, this.folder);
    const ask: AskEvent = { ...described, ...(described.reason || reason ? { reason: described.reason || reason } : {}) };
    const prompt: PermissionPrompt = { requestId: ask.requestId, who: ask.who, tool: ask.tool, detail: ask.detail, canAlways: ask.canAlways, ...(ask.always ? { always: ask.always } : {}), ...(ask.questions ? { questions: ask.questions } : {}), ...(ask.diff ? { diff: ask.diff } : {}), ...(ask.reason ? { reason: ask.reason } : {}), ...(ask.cause ? { cause: ask.cause } : {}) };
    this.requests.set(request.requestId, { input: request.input, suggestions: request.suggestions, prompt });
    this.expireUnanswered(request.requestId);
    this.record(ask);
    this.apply({ type: 'permission_requested' });
    this.deps.onAttention?.(ask.questions ? 'question' : 'permission', this.snapshot());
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
    this.requests.set(request.requestId, { input: {}, suggestions: [], prompt, fields: request.fields });
    this.expireUnanswered(request.requestId);
    this.record({ k: 'ask', ...prompt });
    this.apply({ type: 'permission_requested' });
    this.deps.onAttention?.(questions.length ? 'question' : 'permission', this.snapshot());
  }

  private expireUnanswered(requestId: string) {
    const ms = this.info.trigger ? this.deps.runPermissionMs?.() ?? 0 : 0;
    if (ms <= 0) return;
    const timer = setTimeout(() => this.refuseUnanswered(requestId, ms), ms);
    timer.unref();
    this.requestTimers.set(requestId, timer);
  }

  private clearRequestTimer(requestId: string) {
    const timer = this.requestTimers.get(requestId);
    if (timer) clearTimeout(timer);
    this.requestTimers.delete(requestId);
  }

  private refuseUnanswered(requestId: string, ms: number) {
    this.requestTimers.delete(requestId);
    const request = this.requests.get(requestId);
    if (!request || !this.process?.alive) return;
    this.record({ k: 'note', text: st.sessions.refusedUnanswered(Math.round(ms / 60_000)) });
    if (request.fields) this.process.answerElicitation(requestId, { action: 'decline' });
    else if (request.given) request.given(null);
    else this.process.answerPermission(requestId, { allow: false });
    this.settle(requestId, { k: 'ask_done', requestId, allow: false });
  }

  /** Removes one request (answered or withdrawn) and records how it ended. */
  private settle(requestId: string, done: Extract<OfficeEvent, { k: 'ask_done' }>) {
    this.clearRequestTimer(requestId);
    if (!this.requests.delete(requestId)) return;
    this.record(done);
    this.apply({ type: 'permission_resolved', remaining: this.requests.size });
  }

  /** Requests nobody can answer any more (the turn ended, or the process is gone). The caller applies the next state. */
  private cancelRequests() {
    for (const timer of this.requestTimers.values()) clearTimeout(timer);
    this.requestTimers.clear();
    for (const [requestId, request] of this.requests) {
      this.record({ k: 'ask_done', requestId, allow: false, cancelled: true });
      request.given?.(null);
    }
    this.requests.clear();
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
      this.expireUnanswered(requestId);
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
    this.deps.onCheckpoint?.(this.info.turns);
    this.info.turnFailed = !result.ok && !stopped ? true : undefined;
    this.interrupted = false;
    const signIn = this.info.provider || this.deps.onKey?.() ? undefined : result.signedOut ? false : result.ok && result.answered ? true : undefined;
    if (signIn !== undefined) this.info.signedOut = signIn ? undefined : true;
    this.endTurn(!stopped, stopped ? 'interrupted' : result.ok ? 'done' : 'failed');
    if (signIn !== undefined) this.deps.onSignIn?.(signIn);
  }

  /**
   * Compacts the conversation of a session left alone (Preferences.idleCompact), at its desk or in the break room,
   * without telling the user anything new: no message of theirs in the thread, no "read what X did", no sound. A
   * resting one goes back to rest after. false: it is not idle; throws when no process can start (too many alive).
   */
  autoCompact(command: string): boolean {
    const idle = this.context.state === 'wait' || (this.info.resting === true && (this.context.state === 'closed' || this.context.state === 'done'));
    if (!idle || this.info.provider || this.busy || this.preparing || this.stopRequest || this.autoCompaction || !this.info.resumable || this.info.queued?.length || this.info.subagents.length || this.info.background) return false;
    const hadProcess = !!this.process?.alive;
    if (!hadProcess) this.startProcess();
    this.autoCompaction = { resting: this.info.resting === true, hadProcess, compacted: false };
    this.info.quietFrom ??= this.deps.log.lastSeq;
    this.info.compacting = 'auto';
    this.clearIdleTimer();
    this.apply({ type: hadProcess ? 'send' : 'spawn' });
    this.normalizer?.prompted();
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

  /** What the session spent so far at list prices, since its process started in this Atrium (a pipeline run's cost cap). */
  get spentSoFar() { return this.spent; }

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

  /** what the agent said its running turn used (input plus output), for the usage ledger */
  private agentTokens = 0;

  private onSpend(dollars: number, model: string, uncounted?: true) {
    const free = !!this.deps.costless?.();
    if (free) dollars = 0;
    this.spent += dollars;
    if (this.info.provider && dollars > 0) this.info.agentCostUsd = (this.info.agentCostUsd ?? 0) + dollars;
    this.deps.onSpend?.(dollars, uncounted && !free ? model : undefined);
    if (free || (model && model !== '<synthetic>' && !isClaudeModel(model))) this.otherProvider = true;
    if (this.caps.cost && this.spent >= this.caps.cost) this.stopCapped(st.sessions.capped.cost(this.caps.cost));
  }

  private stopCapped(note: string) {
    if (this.capped || this.context.state === 'closed') return;
    this.capped = true;
    this.info.runEnd = 'capped';
    this.deps.stopWorkers?.();
    void this.close(note);
  }

  /**
   * A trigger's run left alone since `turns` closes, with its workers; one that waits for a command, a sub-agent or a
   * pull request it watches (link_pull_request) is not left alone, and is looked at again an hour later (its caps still hold).
   */
  private closeLeftRun(turns: number) {
    if (this.info.turns !== turns || this.context.state !== 'wait' || this.info.queued?.length) return;
    const watching = this.info.pullRequests?.some((link) => link.watched) ?? false;
    if (!this.finishing && (this.info.subagents.length > 0 || this.info.background || watching)) { this.closeLeftRunIn(RUN_LEFT_MS); return; }
    this.deps.stopWorkers?.();
    void this.close();
  }

  private closeLeftRunIn(delayMs: number) {
    const turns = this.info.turns;
    setTimeout(() => this.closeLeftRun(turns), delayMs).unref();
  }

  private endTurn(tell: boolean, how: TurnEnd = 'done') {
    this.turnOutput = false;
    const carried = this.carried;
    this.carried = null;
    const retry = this.retryShortly;
    this.retryShortly = false;
    if (this.info.trigger) this.info.runEnd = this.paused ? 'limited' : how === 'failed' ? 'errored' : how === 'done' && this.finishing ? 'succeeded' : 'unfinished';
    // a /compact that ended without compacting (nothing to compact, refused): it is not under way any more
    this.info.compacting = undefined;
    this.apply({ type: 'turn_result' });
    this.settleRelay(how === 'done', carried, retry);
    if (this.info.provider) this.deps.onAgentTurn?.(this.agentTokens || undefined);
    this.agentTokens = 0;
    if (this.context.state !== 'wait') return;
    if (retry && this.info.pendingSwitch && !this.lastAsk?.handoff) this.requeueLastAsk();
    if (this.retrySwitch()) {
      this.deps.onTurnEnd?.(this.snapshot(), how);
      return;
    }
    if (retry && this.info.provider) {
      this.retrySoon(this.info.provider);
      this.armIdleTimer();
      this.publish();
      this.deps.onTurnEnd?.(this.snapshot(), how);
      return;
    }
    // a turn that went through during the pause (a wake-up of its own): the limit has reset already
    if (how === 'done' && this.paused) {
      this.deps.onTurnEnd?.(this.snapshot(), how);
      this.resumeAfterLimit();
      return;
    }
    const queued = !!this.info.queued?.length && !this.paused && !this.info.signedOut;
    // a mode the agent takes only at start, asked during the turn: released first, so the queue leaves in that mode
    if (this.releaseAfterTurn && this.release(st.sessions.stopped.agentMode, queued ? () => this.sendQueued() : undefined)) {
      this.releaseAfterTurn = false;
      if (queued) return;
    }
    // queued messages leave at once: the session works again, nothing to tell the user
    if (queued) { this.sendQueued(); return; }
    this.armIdleTimer();
    // a turn the user stopped themselves needs no telling either, nor one the usage limit paused
    if (tell && !this.paused) this.deps.onAttention?.('finished', this.snapshot());
    // told even when paused: a merge asked of this turn has failed, a browser switch waits no longer
    this.deps.onTurnEnd?.(this.snapshot(), how);
    if (this.paused) return;
    // a trigger's run leaves the room: soon once it said it is done (a moment for the messengers, looking every 2 s,
    // to tell it finished), else after an hour left alone; a turn since keeps it
    const closeIn = this.finishing ? FINISH_DELAY_MS : this.info.trigger ? RUN_LEFT_MS : null;
    if (closeIn !== null) this.closeLeftRunIn(closeIn);
  }

  /**
   * A turn is over. The handoff it carried is dropped once it succeeded; a failed one leaves it for the next message,
   * unless that very message is sent again (`resent`). What the provider has seen moves on only when no handoff is left
   * for it: it got the thread, and answered (a turn that failed after it got its message has seen that message).
   */
  private settleRelay(succeeded: boolean, carried: Relay | null, resent: boolean) {
    const again = resent && !!this.lastAsk?.relay;
    if (succeeded) {
      this.agentRetries = 0;
      if (carried) this.info.pendingHandoff = undefined;
    } else if (carried && !again) this.info.pendingHandoff ??= carried;
    if (!this.info.pendingHandoff && !again) this.info.providerSeen = { ...this.info.providerSeen, [this.info.provider ?? 'claude']: this.deps.log.lastSeq };
  }

  /**
   * All that a permission still waiting asks for, where the prompt cuts it or names only a file. Null for a question, keys
   * or an elicitation: their prompt is never cut.
   */
  wholeRequest(requestId: string): WholeRequest | null {
    const request = this.requests.get(requestId);
    if (!request || request.prompt.questions || request.given || request.fields) return null;
    const { input, prompt: { tool } } = request;
    return FILE_TOOLS.has(tool) ? wholeChange(tool, input, this.folder) : { text: permissionDetail(tool, input, this.folder, true), whole: true };
  }

  private pending(requestId: string): PendingRequest {
    const request = this.requests.get(requestId);
    if (!this.process?.alive || !request) throw new Error(st.sessions.requestGone);
    return request;
  }

  answer(requestId: string, decision: PermissionDecision) {
    const request = this.pending(requestId);
    if (request.fields) {
      if (decision !== 'deny' && request.prompt.questions) throw new Error(st.sessions.questionNotYesNo);
      this.process!.answerElicitation(requestId, decision === 'deny' ? { action: 'decline' } : { action: 'accept', content: {} });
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
    if (decision === 'deny') this.process!.answerPermission(requestId, { allow: false });
    else {
      // "always" sends back the rules Claude Code suggested, scoped to this session only (nothing is written to settings files)
      const updates = decision === 'always' ? request.suggestions.map((suggestion) => ({ ...suggestion, destination: 'session' })) : [];
      this.process!.answerPermission(requestId, { allow: true, input: request.input, updates });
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
      this.process!.answerElicitation(requestId, { action: 'accept', content });
      this.settle(requestId, { k: 'ask_done', requestId, allow: true });
      return;
    }
    this.process!.answerPermission(requestId, { allow: true, input: { ...request.input, answers: kept }, updates: [] });
    this.settle(requestId, { k: 'ask_done', requestId, allow: true });
  }

  interrupt() {
    if (!this.process?.alive || (this.context.state !== 'work' && this.context.state !== 'perm')) return;
    this.interrupted = true;
    this.process.interrupt();
  }

  /**
   * Another model, effort ('' : the default), ultracode, fast mode or permission mode. A running process takes it at once, as the
   * Agent SDK does it (checked with 2.1.303 through get_settings); the next launches pass it as --model, --effort,
   * --settings and --permission-mode.
   */
  async tune(change: TuneChange) {
    const process = this.process?.alive ? this.process : null;
    const provider = this.info.provider;
    const model = change.model !== undefined && change.model !== (provider ? this.info.providerModels?.[provider] ?? '' : this.info.model) ? change.model : null;
    if (provider) change = this.agentChange(provider, change);
    const effort = change.effort !== undefined && change.effort !== (this.info.effort ?? '') ? change.effort : null;
    const ultracode = change.ultracode !== undefined && change.ultracode !== !!this.info.ultracode ? change.ultracode : null;
    const fastMode = change.fastMode !== undefined && change.fastMode !== !!this.info.fastMode ? change.fastMode : null;
    const permissionMode = change.permissionMode !== undefined && change.permissionMode !== this.info.permissionMode ? change.permissionMode : null;
    if (change.options && !provider) throw new Error(st.sessions.agentOnly);
    const options = change.options && provider ? change.options : null;
    if (options && provider) {
      const kept = { ...this.info.providerOptions?.[provider], ...options };
      for (const id of Object.keys(kept)) if (!kept[id]) delete kept[id];
      this.info.providerOptions = { ...this.info.providerOptions, [provider]: Object.keys(kept).length ? kept : undefined };
      // shown at once: the agent says what it is really on when it answers
      if (this.info.agentOptions) this.info.agentOptions = this.info.agentOptions.map((option) => (options[option.id] && option.values.some((value) => value.id === options[option.id]) ? { ...option, current: options[option.id] } : option));
    }
    // on another agent, the model is that agent's (providerModels), and only the model and the mode apply at once
    if (model !== null && provider) {
      this.info.providerModels = { ...this.info.providerModels, [provider]: model || undefined };
      this.info.activeModel = '';
    } else if (model !== null) {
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
    if (provider) { await this.tuneAgent(process, model, permissionMode, options); return; }
    if (model !== null) await process?.control({ subtype: 'set_model', model: model || 'default' });
    if (effort !== null) await process?.control({ subtype: 'apply_flag_settings', settings: { effortLevel: effort || null } });
    // Claude Code takes "manual" as its "default" mode
    if (permissionMode !== null) await process?.control({ subtype: 'set_permission_mode', mode: permissionMode });
    if (fastMode !== null) await this.applyOrUndo(process, { fastMode }, () => { this.info.fastMode = !fastMode || undefined; });
    // refused when dynamic workflows are off in Claude Code's /config
    if (ultracode !== null) await this.applyOrUndo(process, { ultracode }, () => { this.info.ultracode = !ultracode || undefined; });
  }

  /**
   * On an agent, an effort and fast mode are its own options of those kinds (shared/agent-options.ts), when it said it
   * has them and takes that value; ultracode, and what it does not offer, stay Claude Code's.
   */
  private agentChange(provider: WorkerCli, change: TuneChange): TuneChange {
    const { effort, fastMode, ultracode, ...rest } = change;
    if (effort === undefined && fastMode === undefined && ultracode === undefined) return change;
    const offered = this.info.agentOptions ?? [];
    const level = effortOption(offered), speed = speedOption(offered);
    const fast = speed ? switchOf(speed) : null;
    const mapped: Record<string, string> = {};
    if (effort && level?.values.some((value) => value.id === effort)) mapped[level.id] = effort;
    else if (effort !== undefined) throw new Error(st.sessions.claudeOnly(agentLabel(provider)));
    if (fastMode !== undefined && speed && fast) mapped[speed.id] = fastMode ? fast.on : fast.off;
    else if (fastMode !== undefined) throw new Error(st.sessions.claudeOnly(agentLabel(provider)));
    if (ultracode !== undefined) throw new Error(st.sessions.claudeOnly(agentLabel(provider)));
    return { ...rest, options: { ...mapped, ...rest.options } };
  }

  /**
   * A session on another agent takes a model and a mode at once (server/workers/acp-session.ts); a mode it can only take
   * when it starts (its variables change) releases the process, now or at the end of its turn, so the next message starts
   * it in that mode.
   */
  private async tuneAgent(process: ProcessHandle | null, model: string | null, permissionMode: PermissionMode | null, options: Record<string, string> | null) {
    if (model !== null && process) {
      const answer = await process.control({ subtype: 'set_model', model: model || 'default' });
      this.info.activeModel = asString(answer.model);
      this.publish();
    }
    if (options && process) await process.control({ subtype: 'set_options', options });
    if (permissionMode === null || !process) return;
    try {
      await process.control({ subtype: 'set_permission_mode', mode: permissionMode });
    } catch {
      if (!this.release(st.sessions.stopped.agentMode)) this.releaseAfterTurn = true;
    }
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

  private pushesHeld = false;
  /** While on, a push from the session's shell asks the user, whatever its mode (checked with 2.1.354: flag settings reach the running process). */
  holdPushes(on: boolean) {
    if (this.pushesHeld === on) return;
    this.pushesHeld = on;
    if (this.info.provider || !this.process?.alive) return;
    this.process.control({ subtype: 'apply_flag_settings', settings: { permissions: { ask: askedTools(on) } } }).catch(() => { this.releaseAfterTurn = true; });
  }
  get isBusy(): boolean { return this.busy || this.preparing; }

  private titling = false;
  private launchedName = '';

  get shownName() { return (!this.info.titleDraft && this.info.title) || this.info.name; }
  get titleShown() { return this.info.title || this.info.name; }
  private get launchName() { return this.deps.nameTaken?.(this.shownName) ? this.info.name : this.shownName; }
  get liveName() { return this.process?.alive ? this.launchedName : undefined; }
  get addressName() { return this.liveName ?? this.launchName; }
  /** addressName when it is not the session's name; never in snapshot(), which addressName reads the other sessions by (nameTaken) */
  get otherAddress() { return this.addressName === this.info.name ? undefined : this.addressName; }

  private followName() {
    const process = this.process;
    const name = this.launchName;
    if (!process?.alive || name === this.launchedName) return;
    process.control({ subtype: 'rename_session', title: name })
      .then(() => { if (this.process === process) this.launchedName = name; })
      .catch(() => {});
  }

  private titleOf(text: string): Promise<string | null> | null {
    if (this.info.provider) return this.deps.titler?.()?.(text) ?? null;
    const process = this.process;
    if (!process?.alive) return null;
    const request = { subtype: 'generate_session_title', description: text.slice(0, 4000) };
    return process.control({ ...request, persist: false }).then((answer) => asString(answer.title));
  }

  private askTitle(text: string) {
    const asked = this.titling ? null : this.titleOf(text);
    if (!asked) return;
    this.titling = true;
    asked
      .then((answer) => {
        const title = (answer ?? '').trim().slice(0, 120);
        if (!title || this.info.named || (this.info.title && !this.info.titleDraft)) return;
        this.info.title = title;
        this.info.titleDraft = undefined;
        this.publish();
        this.followName();
      })
      .catch(() => {})
      .finally(() => { this.titling = false; });
  }

  rename(name: string) {
    this.info.name = name;
    this.info.title = undefined;
    this.info.titleDraft = undefined;
    this.info.named = true;
    this.publish();
    this.followName();
  }

  /** The user follows it now: shown in the list again, and it no longer rests on its own after a turn. */
  takeOver() {
    if (!this.info.restWhenDone && !this.info.hidden) return;
    this.info.restWhenDone = undefined;
    this.info.hidden = undefined;
    this.publish();
  }

  /** Off to the break room: the process is released (the conversation can be resumed), and a message calls it back. */
  async rest() {
    this.info.resting = true;
    if (this.process?.alive) await this.close();
    this.publish();
  }

  /** Out of the break room, its process kept: a compaction of its own under way leaves it awake once done. */
  callBack() {
    this.liveProcess();
    this.info.resting = undefined;
    if (this.autoCompaction) this.autoCompaction = { ...this.autoCompaction, resting: false, hadProcess: true };
    this.publish();
  }

  /** release() would let its process go. */
  releasable(): boolean {
    return !!this.process?.alive && !this.stopRequest && this.context.state === 'wait' && !this.keepsProcess() && !scheduledUntil(this.schedules, this.now());
  }

  /**
   * Lets the process go while the session waits, so that its next message starts the Claude Code installed since.
   * false: it is at work, keeps its process for its background work or Remote Control, or is already stopping (what
   * follows that stop, a relaunch or a switch of provider, is kept). `after`: once it is gone.
   */
  release(note = st.sessions.stopped.updated, after?: () => void): boolean {
    if (!this.releasable()) return false;
    this.clearIdleTimer();
    this.stopRequest = { reason: 'idle', note, ...(after ? { after } : {}) };
    void this.process!.stop(2000);
    return true;
  }

  /**
   * Restarts its process right away with `text` as its next message (the conversation goes on with --resume), and
   * Remote Control again if it was on. false: it is at work, busy in the background, or already stopping.
   */
  relaunch(text: string, note: string): boolean {
    if (!this.process?.alive || this.stopRequest || this.context.state !== 'wait' || this.info.subagents.length > 0 || this.info.background) return false;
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

  /** Its account is signed in again: Claude is told to go on on a new process, with the queue after it, unless it left the room meanwhile. */
  signedInAgain() {
    if (!this.info.signedOut) return;
    this.info.signedOut = undefined;
    if (this.info.provider || this.info.resting || this.busy || this.paused || this.preparing || this.stopRequest || !SWITCHABLE.has(this.context.state)) { this.publish(); return; }
    if (!this.info.queued?.[0]?.text.startsWith('/clear')) this.info.queued = [{ id: randomUUID(), text: st.limit.signedIn }, ...(this.info.queued ?? [])];
    if (!this.release(st.sessions.stopped.signedIn, () => this.sendQueuedOrSay())) this.sendQueuedOrSay();
  }

  /** The Claude account it runs on from its next launch; undefined: the main one. `chosen`: the user picked it by hand. */
  setAccount(account: string | undefined, chosen = false) {
    if (account !== this.info.account) this.info.signedOut = undefined;
    this.info.account = account;
    this.info.accountChosen = chosen || undefined;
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

  /**
   * The pull requests linked to it (server/forges.ts), none: undefined. Published when something else than when they were
   * last read changed; a read that found nothing new is kept without a word, and goes with the next publish.
   */
  setPullRequests(links: readonly PullRequestLink[]) {
    const shown = (list: readonly PullRequestLink[] | undefined) => JSON.stringify((list ?? []).map(({ checkedAt: _checkedAt, ...link }) => link));
    const changed = shown(links) !== shown(this.info.pullRequests);
    this.info.pullRequests = links.length ? [...links] : undefined;
    if (changed) this.publish();
  }

  /** Puts these labels on the session (shared/tags.ts), or takes them all off (none). */
  setTags(tags: readonly string[], byHand = false) {
    const before = this.info.tags ?? [];
    const auto = this.info.autoTag;
    const kept = auto ? tags.find((tag) => foldTag(tag) === foldTag(auto)) : undefined;
    if (!kept) this.info.autoTag = undefined;
    const ordered = kept ? [...tags.filter((tag) => tag !== kept), kept] : tags;
    this.info.tags = ordered.length ? [...ordered] : undefined;
    this.info.suggestedTag = undefined;
    if (byHand) this.info.manual = { tags: true, ...(this.info.manual?.section ? { section: true } : {}), ...tagsByHand(this.info.manual, before, ordered) };
    this.publish();
  }

  sectionByHand() {
    if (this.info.manual?.section) return;
    this.info.manual = { ...this.info.manual, section: true };
    this.publish();
  }

  private learnRepo(find: () => CodeRepo | null | undefined) {
    if (this.info.repo) return;
    const repo = find();
    if (!repo) return;
    this.info.repo = repo;
    this.publish();
  }

  private refreshBranch() {
    const repo = this.info.repo;
    if (!repo || !this.deps.branchAt) return;
    const branch = this.deps.branchAt(repo.root);
    if (branch && branch !== repo.branch) this.info.repo = { ...repo, branch };
  }

  renameTag(from: string, to: string) {
    const tags = renamedTags(this.info.tags ?? [], from, to);
    const suggested = this.info.suggestedTag && foldTag(this.info.suggestedTag) === foldTag(from);
    const held = this.info.manual && renamedTagsByHand(this.info.manual, from, to);
    if (!tags && !suggested && !held) return;
    if (held) this.info.manual = { ...this.info.manual, ...held };
    if (tags) this.info.tags = tags;
    if (suggested) this.info.suggestedTag = to;
    if (this.info.autoTag && foldTag(this.info.autoTag) === foldTag(from)) this.info.autoTag = to;
    this.publish();
  }

  addAutoTag(tag: string) {
    this.info.autoTag = tag;
    this.setTags([...(this.info.tags ?? []).filter((each) => foldTag(each) !== foldTag(tag)), tag]);
  }

  setResult(text: string, turn: number) {
    this.info.result = { text, turn };
    this.publish();
  }

  suggestTag(tag: string | undefined) {
    this.info.suggestedTag = tag;
    this.publish();
  }

  /** The user saw it up to `seq` on one of their screens: never back (another screen saw further), never past the last event. */
  markSeen(seq: number) {
    const seen = Math.min(seq, this.deps.log.lastSeq);
    if (seen <= (this.info.seenSeq ?? 0) && !this.info.unread) return;
    this.info.seenSeq = Math.max(seen, this.info.seenSeq ?? 0);
    this.info.unread = undefined;
    this.publish();
  }

  markUnread() {
    if (this.info.unread) return;
    this.info.unread = true;
    this.publish();
  }

  /** Stops the process now (and Remote Control for good). A session without a process is simply marked closed. */
  async close(note = st.sessions.stopped.byUser) {
    // closed by the user (or its caps): it waits for the reset no more, what it queued goes with the next message
    this.liftPause();
    this.clearRetry();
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
    this.clearRetry();
    await this.stopShells();
    if (!this.process?.alive) return;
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

  private onExit(handle: ProcessHandle, code: number | null, signal: NodeJS.Signals | null, stderr: string) {
    if (this.process !== handle) return;
    const wasBusy = this.context.state === 'starting' || this.context.state === 'work' || this.context.state === 'perm';
    this.clearIdleTimer();
    if (this.emptyResult) clearTimeout(this.emptyResult);
    this.emptyResult = null;
    const normalizer = this.normalizer;
    if (this.partialTimer) clearTimeout(this.partialTimer);
    this.partialTimer = null;
    this.partials.clear();
    this.process = null;
    this.normalizer = null;
    this.releaseAfterTurn = false;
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
    if (this.carried) this.info.pendingHandoff ??= this.carried;
    this.carried = null;
    this.retryShortly = false;
    if (requested) {
      if (this.info.trigger && requested.reason === 'closed' && (wasBusy || !this.info.runEnd)) this.info.runEnd = this.capped ? 'capped' : 'unfinished';
      this.apply({ type: 'exit', reason: requested.reason }, requested.note);
      if (requested.reason === 'closed') this.deps.onTurnEnd?.(this.snapshot(), 'exited');
      requested.after?.();
      this.retrySwitch();
      return;
    }
    if (code === 0 && signal === null) this.apply({ type: 'exit', reason: 'clean' }, st.sessions.stopped.ended);
    else {
      const message = stderr.split('\n').map((line) => line.trim()).filter(Boolean).slice(-3).join(' ')
        || (signal ? st.sessions.killed(signal) : st.sessions.exited(code));
      this.info.error = message;
      if (this.info.trigger) this.info.runEnd = 'errored';
      this.record({ k: 'error', message });
      this.apply({ type: 'exit', reason: 'failed' }, message);
    }
    this.retrySwitch();
    this.deps.onTurnEnd?.(this.snapshot(), 'exited');
  }
}

export function newSessionInfo(fields: Pick<SessionInfo, 'id' | 'name' | 'cwd' | 'model' | 'permissionMode'>, now: number): StoredInfo {
  return { ...fields, activeModel: '', state: 'wait', stateSince: now, createdAt: now, turns: 0, subagents: [], command: '', lastMessage: '', resumable: false };
}
