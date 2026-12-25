// The collection of sessions: creation (with the folder and option checks), persistence across restarts,
// the slash command cache, and a clean shutdown of every process.
//
// On disk (OFFICE_DIR):  sessions.json  (the list, rewritten atomically)   logs/<session id>.jsonl  (one event per line)
import { type AppPreferences, DEFAULT_APP_PREFERENCES, type ProjectScripts } from '../shared/app-preferences.ts';
import { isInside } from '../shared/worktrees.ts';
import { randomUUID } from 'node:crypto';
import { existsSync } from 'node:fs';
import { mkdir, readdir, readFile, rename, rm, stat, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { ACCOUNT_ID, DEFAULT_PERMISSION_MODE, EFFORTS, MAIN_ACCOUNT, isPermissionMode, isWorkerCli, providerCan, type Conversation, type ImageUpload, type LoggedEvent, type PermissionDecision, type SearchHit, type Quota, type ServerMessage, type SessionInfo, type SessionOptions, type SlashCommand, type Effort, type ModelChoice, type ProviderCapability, type TuneChange } from '../shared/protocol.ts';
import { sharedPlaces } from '../shared/places.ts';
import { LEAD, MEMBER_ID, TEAM_ID, type PostPage, type TeamTag } from '../shared/teams.ts';
import { AGENT_ID } from '../shared/agents.ts';
import { accountRelay, agentsAtLimit, isProvider, type Relay, relayAccount, relayList, relayOrder, savedRelays, signInCommand } from '../shared/providers.ts';
import { isRestricted, parseAllowRules, parseRestrict, ROLE_NAME, RUN_ENDS, TRIGGER_ID, type SpawnedPolicy, type TriggerRestrict, type TriggerTag } from '../shared/triggers.ts';
import { roleText } from './agent-roles.ts';
import { ATTACHMENT_PATTERN, attachmentsFolder, bundlePage, copyAttachment, namedInLogs, keptImage, saveAttachment, sweepAttachments } from './attachments.ts';
import { sweepUploads, UPLOAD_PATTERN, uploadPath, uploadsFolder } from './uploads.ts';
import { modsFolder } from './mods.ts';
import { ConversationTags } from './conversation-tags.ts';
import { TrustedFolders, folderCode, runsCode, trustedInClaudeCode } from './trust.ts';
import { hasSharedBrowser } from './browser.ts';
import { COMPUTER_TOOLS, hasComputerServer, withComputerServer } from './computer-mcp.ts';
import type { KeyConsent, SecretStore } from './secrets.ts';
import type { KeysCard, SecretEntry } from '../shared/secrets.ts';
import type { ShellRunner } from './shell.ts';
import { agentRunner, type NamedTool, type ToolRunner, toolsNotSessions } from '../shared/tools.ts';
import { findMentions, isNamedBy, mentionNames } from '../shared/mentions.ts';
import { displayName, isNumberedName } from '../shared/session-names.ts';
import type { AgentTurn } from '../shared/agent-usage.ts';
import { isAsk, visibleEvents } from '../shared/cuts.ts';
import type { OfficeEvent, AnswerVersions, ConversationPlace, Rewound, LimitChoice, LimitQuestion, QueuedMessage, AccountsBrowser, Aside, ResultInfo, GeneratedPicture, SentFile, BranchRow, CleanedBranch, FolderCode, FolderRepo, GitPending, InspectView, McpAction, MergeProblem, PendingItem, PullRequestLink, SessionChanges, WorkerCli, WorkerInfo, WorktreeInfo } from '../shared/protocol.ts';
import type { AsideRunner } from './aside.ts';
import type { Tagger } from './auto-tag.ts';
import { awaitsResult, RESULT_TRIES, type ResultWriter } from './turn-result.ts';
import type { Language } from '../shared/i18n.ts';
import { acpIdentityPrompt, type CatalogProbe, type LaunchOptions, type ProcessFactory, type ProcessHandle, type ProcessHandlers } from './claude-process.ts';
import type { Provider } from './handoff.ts';
import { choiceAccount, type LimitDetails, limitQuestionText, LimitQuestions } from './limit-question.ts';
import type { AcpLaunch } from './workers/acp-session.ts';
import { desktopArchived, desktopSourceBranch } from './claude-desktop.ts';
import type { Config } from './config.ts';
import { importConversation, lastExchanges, messageBefore, lastUse, lastName, listConversations, searchConversations, worktreeTranscript } from './conversations.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson } from './json.ts';
import { mayRestWhenDone } from './spawned.ts';
import { MAX_NAME } from './messages.ts';
import { isSavedTag, parseTagsByHand, storedTags, type SavedTag, type TagFallback } from '../shared/tags.ts';
import { cleanPending, MAX_DISMISSED } from '../shared/pending.ts';
import { storedChoices, storedOptions } from '../shared/agent-options.ts';
import { parseCache } from '../shared/cache.ts';
import { readGitPending } from './pending-git.ts';
import { parsePullRequestLinks } from './forges.ts';
import { draftTitle, pickSessionName } from './names.ts';
import type { Titler } from './auto-title.ts';
import { loggedFiles, sessionChanges, shellRuns, writtenFiles } from './changes.ts';
import type { ShellRun } from './shell-runs.ts';
import { CHECKPOINT_LIMIT, type CheckpointGuard, CheckpointTooBig, dropCheckpoints, inTurn, previewCheckpoint, repositoryOf, restoreCheckpoint, RestoreBlocked, RestoreInterrupted, type Restored, takeCheckpoint, TRACKED_TOTAL_LIMIT } from './checkpoints.ts';
import { listProjectDirectories, resolveAllowedDirectory } from './paths.ts';
import { lastConversationTimes, mostRecentFirst } from './recent-folders.ts';
import { MAX_FIRST_MESSAGE, Session, newSessionInfo, type SessionDeps, type StoredInfo, type TurnEnd } from './session.ts';
import { branchAt, codeRepoOf, codeRepoOfCommand } from './code-repo.ts';
import type { CodeRepo } from '../shared/tag-rules.ts';
import { SessionLog, switchedOffFolder } from './session-log.ts';
import { searchSessions } from './search.ts';
import {
  borrowedPlace, branchStatus, canOpenPullRequest, checkOnBranch, commitWork, copyIncluded, createWorktree, deleteBranch, dropBranch, folderRepo, keptBranchOf, landBranch,
  isAbsorbed, listBranches, moveConversation, projectOf, recreateWorktree, worktreeMadeAt, removeWorktree, setBranchNote,
} from './worktrees.ts';
import { agentLabel, isModelName, orphanWorkerIds, type WorkerHost, type Workers } from './workers/registry.ts';

const codeOf = (folder: string) => { const { hooks, mcpServers, settings } = folderCode(folder); return JSON.stringify({ hooks, mcpServers, settings }); };

const STATES: ReadonlySet<string> = new Set(['starting', 'work', 'perm', 'wait', 'done', 'closed', 'error']);
const SAVE_DELAY_MS = 5_000;
const GIT_READS_AT_ONCE = 2;
const LOG_RELEASE_EVERY_MS = 60_000;
const LOG_IDLE_MS = 10 * 60_000;
/** A session paused by the usage limit resumes this long after the reset, for claude.ai to have reset it too. */
const LIMIT_RESUME_DELAY_MS = 60_000;
/** How long a session launched by an automaton or a pipeline waits after a turn done before resting (the bots look every 2 s). */
const REST_WHEN_DONE_MS = 5_000;
/** The longest delay setTimeout keeps (2^31 - 1 ms): a later reset is looked at again after it. */
const MAX_TIMER_MS = 2_147_483_647;
/** A session in Remote Control keeps its process: those on by default leave this many live slots for the others to work in. */
const REMOTE_FREE_SLOTS = 2;
const MAX_COMMAND_DESCRIPTION = 200;
/** a shorter conversation is not worth compacting while idle (Preferences.idleCompact): Claude Code alone starts near 45k */
const IDLE_COMPACT_MIN_TOKENS = 100_000;
/** how long the thread of a switched off session is kept to come back with it (see forget) */
const SWITCHED_OFF_KEPT_MS = 30 * 24 * 60 * 60 * 1000;

/** The browser options of a session's launch (SessionManagerDeps.browserMcp). */
type BrowserLaunch = Pick<LaunchOptions, 'mcpConfig' | 'agents' | 'chrome'>;

/** Installing a project's dependencies may take a while; putting one away should not. */
const SCRIPT_LIMITS_MS: Readonly<Record<keyof ProjectScripts, number>> = { setup: 15 * 60_000, archive: 2 * 60_000 };

export interface SessionManagerDeps {
  config: Config;
  /** null when Claude Code is not installed: sessions can be listed but not started */
  spawnProcess: ProcessFactory | null;
  teamNames?: (runId: string) => string[];
  pipelines?: () => readonly { id: string; name: string; tags: readonly string[]; leadSessionId: string }[];
  broadcast: (message: ServerMessage) => void;
  log: (message: string, error?: unknown) => void;
  now?: () => number;
  /** see SessionDeps.graceMs */
  graceMs?: number;
  runPermissionMs?: () => number;
  /** where Claude Code keeps its conversations (~/.claude); tests point it elsewhere */
  home?: string;
  /** a session now waits for the user (see Session's deps) */
  onAttention?: SessionDeps['onAttention'];
  onFiles?: (sessionId: string, caption: string, files: SentFile[], result?: ResultInfo, generated?: GeneratedPicture) => void;
  onPage?: (sessionId: string, page: PostPage) => void;
  onSubagentLeft?: (sessionId: string, type: string) => void;
  /** a turn ended (after the manager's own work on it) */
  onTurnEnd?: (sessionId: string, how: TurnEnd) => void;
  /** whether a checkpoint is kept at the end of each turn (Preferences.keepCheckpoints); absent: yes */
  keepCheckpoints?: () => boolean;
  /** a turn ended on a session run on another agent than Claude Code, with what the agent reported for it (the usage report's second block) */
  agentTurn?: (turn: AgentTurn) => void;
  /** a session launched by an automaton or a pipeline rested on its own once done (its browser goes with it) */
  onRestedAlone?: (sessionId: string) => void;
  /** what the user chose for the worktrees; absent: the defaults */
  worktrees?: () => Pick<AppPreferences, 'branchPrefix' | 'worktreesFolder' | 'cleanWorktreesDays' | 'projectScripts'>;
  /** the session's worktree is about to be removed, its safety checks passed: whatever runs in it (a terminal) must go first */
  beforeWorktreeRemoval?: (sessionId: string) => void;
  /** the user's first name and their note for every agent */
  identity?: SessionDeps['identity'];
  agentWays?: SessionDeps['agentWays'];
  claudeSettings?: SessionDeps['claudeSettings'];
  hidden?: SessionDeps['hidden'];
  /** Preferences.promptSuggestions */
  promptSuggestions?: SessionDeps['promptSuggestions'];
  /** asks a side question (/btw); null when Claude Code is not installed */
  askAside?: AsideRunner | null;
  /** names a new session's subject from its first message (Preferences.autoTag); null when Claude Code is not installed */
  tagger?: Tagger | null;
  resultWriter?: ResultWriter | null;
  /** titles the sessions on another agent than Claude (server/auto-title.ts); null when Claude Code is not installed */
  titler?: Titler | null;
  autoTag?: () => boolean;
  /** Preferences.autoTagRule */
  tagRule?: () => string;
  tagChoices?: () => SavedTag[];
  tagFallback?: () => 'set' | TagFallback;
  /** Preferences.remoteByDefault */
  remoteByDefault?: () => boolean;
  /** runs a command typed with "!" (see shell.ts) */
  runShell?: ShellRunner;
  /** asks Claude Code for a folder's commands and the models (see createCatalogProbe); without it, the commands come from the sessions' init */
  probeCatalog?: CatalogProbe | null;
  /**
   * the --mcp-config and --agents that give a session and its testers the browsers Open Space shows (see server/browser.ts),
   * and --chrome when the user's own Chrome is the browser of their accounts (Preferences.accountsBrowser)
   */
  browserMcp?: (sessionId: string, untrusted: boolean, accounts: AccountsBrowser) => BrowserLaunch;
  /** the --mcp-config of the computer server (server/computer-mcp.ts) while the session has the Mac apps on */
  computerMcp?: (sessionId: string) => string | undefined;
  /** opens the user's Chrome when a session starts with it and it is closed (browser.ts openUserChrome) */
  openUserChrome?: () => void;
  /** Preferences.accountsBrowser: the browser of the user's accounts of the sessions without a choice of their own */
  accountsBrowser?: () => AccountsBrowser;
  /** the Claude accounts (server/accounts.ts): the variables of the one a session runs on, and its name */
  accounts?: {
    env: (id: string | undefined) => Record<string, string>; has: (id: string) => boolean; nameOf: (id: string) => string; ids: () => string[]; signedIn: (id: string) => boolean;
    onKey?: (id: string) => boolean; runsClaude?: (id: string) => boolean; overBudget?: (id: string) => boolean; free?: (id: string) => boolean; moved?: (id: string) => { was: string; now: string } | undefined; spend?: (id: string, dollars: number, uncounted?: string) => void;
    /** its answers say what they used only once finished (server/normalizer.ts) */
    settles?: (id: string) => boolean;
  };
  /** Preferences.accountFallback */
  accountFallback?: () => boolean;
  /** Preferences.defaultAccount: the account new sessions run on */
  defaultAccount?: () => string;
  /** an account's sign-in was refused, or works again (signedOutAccounts) */
  onSignInChanged?: () => void;
  /** an account's usage changed */
  onAccountQuota?: () => void;
  /** the --mcp-config of the open-space MCP server for a session (server/mcp.ts); nothing for one whose folder was not trusted */
  openSpaceMcp?: (sessionId: string, untrusted: boolean) => string | undefined;
  /** the process of a session that runs on Codex or Gemini (server/workers/acp-session.ts); none: no session may switch */
  spawnAcpProcess?: (launch: AcpLaunch, handlers: ProcessHandlers) => ProcessHandle;
  /** Preferences.codexModel / geminiModel: the model of an agent when the session chose none ('' : the agent's own) */
  providerModel?: (provider: WorkerCli) => string;
  /** Preferences.providerFallback: at a usage limit, go on with another agent and back without asking */
  providerFallback?: () => boolean;
  /** Preferences.providerFallbackOrder */
  providerFallbackOrder?: () => Relay[];
  relaysOff?: () => Relay[];
  /** Preferences.defaultProvider: the first to take over at a usage limit */
  defaultProvider?: () => Provider;
  /** the agents found and signed in, that a session may go on with */
  agentsReady?: () => WorkerCli[];
  /** the agents found, signed in or not: a run named on one of the others is not installed */
  agentsFound?: () => WorkerCli[];
  /** an agent the user turned off in Settings > Accounts (its switch): never started nor switched to */
  agentOff?: (cli: WorkerCli) => boolean;
  /** the tools Open Space hands a session of this account or agent (server/tool-relay.ts), their addresses by name */
  toolServers?: (sessionId: string, runner: ToolRunner) => Record<string, string>;
  /** the MCP servers of Claude Code a session on this account starts without (shared/tools.ts deniedServers) */
  hiddenServers?: (account: string) => readonly string[];
  /** the tools "@" can name in a session of this account or agent (shared/tools.ts) */
  tools?: (runner: ToolRunner, claude: boolean) => readonly NamedTool[];
  /** a limit question was just asked (its first session joined it): the phones are told once */
  onLimitQuestion?: (question: LimitQuestion, words: { title: string; body: string }) => void;
  /** the keys the user gives the sessions, and the variables that let a session's os-secret reach them (server/secrets.ts) */
  secrets?: { store: SecretStore; env: (sessionId: string) => Record<string, string> };
  /** what git says a folder holds that is not committed or not pushed (server/pending-git.ts) */
  readGit?: (cwd: string) => Promise<GitPending | null>;
}

/** The answer of a side question is sent at most this often while it is written. */
const ASIDE_EVERY_MS = 80;


/** "Overage included": a weekly bucket Claude Code reports beside the model's own, with the same figures and no clear meaning to the user. */
const HIDDEN_WINDOW = 'seven_day_overage_included';
const FIVE_HOUR = 'five_hour';
/** an account's usage from which it is taken as at its limit (Preferences.accountFallback) */
const FULL_ACCOUNT = 0.9;
/** An agent's own conversation id as stored: whatever it chose, one printable word. */
const AGENT_CONVERSATION = /^[\x21-\x7e]{1,200}$/;
export class SessionManager {
  private sessions = new Map<string, Session>();
  private logs = new Map<string, SessionLog>();
  /** the latest read of git for each session: an older read that ends after it is dropped (refreshGit) */
  private gitReads = new Map<string, number>();
  private commandNames: string[] = [];
  private commandDetails = new Map<string, SlashCommand>();
  /** the commands of each session folder, as probed (see probeFolder) */
  private folderCommands = new Map<string, SlashCommand[]>();
  private models: ModelChoice[] = [];
  /** probes under way, by folder: one at a time per folder */
  private probes = new Map<string, Promise<void>>();
  private commands: SlashCommand[] = [];
  private quota: Quota | null = null;
  /** the last usage of each added account (`quota` is the main one's) */
  private quotas = new Map<string, Quota>();
  private readonly refusedAccounts = new Set<string>();
  /** the account each running process was started on (MAIN_ACCOUNT: the main one) */
  private launchedAccounts = new Map<string, string>();
  /** an idle compaction failed (the session limit, most often): none is tried again until a turn ends well */
  private idleCompactPaused = false;
  private saveTimer: NodeJS.Timeout | null = null;
  private sweeping = false;
  private releaseTimer: NodeJS.Timeout | null = null;
  private sweepAgain = false;
  /** the sessions told that their last turns had no checkpoint, their modified files being too big: said once, until one is kept again */
  private readonly toldTooBig = new Set<string>();
  /** wakes the sessions the usage limit paused, a minute after the nearest reset */
  private limitTimer: NodeJS.Timeout | null = null;
  /** what the usage limit asks the user: go on with Codex or Gemini, then back to Claude (server/limit-question.ts) */
  private limitQuestions = new LimitQuestions();
  /** set by shutdown(): no new process may start after it */
  private stopping = false;
  private deps: SessionManagerDeps;
  private stateFile: string;
  private logsDir: string;
  private trusted: TrustedFolders;
  private conversationTags: ConversationTags;
  /** the side question of each session that has one, and how to withdraw it while it is asked */
  private asides = new Map<string, { aside: Aside; stop: () => void }>();
  /** new conversations started here that have not sent a message with words yet: that message gives their tag */
  private awaitingTag = new Set<string>();
  private writingResults = false;
  private resultTries = new WeakMap<Session, { turn: number; count: number }>();
  /** the dollars an agent reported for the turn under way, per session, until the turn ends */
  private agentSpent = new Map<string, number>();
  /** the browsers each session's last process was launched with: what its conversation is told about is what it has */
  private launchedBrowsers = new Map<string, BrowserLaunch>();
  /** sessions whose process waits for the end of a turn to be released for other browsers (switchBrowsers) */
  private switchingBrowsers = new Set<string>();
  /** the sessions switch_browser switches: they go on by themselves once relaunched (see switchBrowserOnRequest) */
  /** what each is told once relaunched; `always`: relaunched even with the browsers it has, for what else it gets at launch */
  private relaunchRequests = new Map<string, { note: string; always?: true }>();
  /** the Codex and Gemini workers the sessions delegated to (attachWorkers): stopped with their session */
  private workers: Pick<Workers, 'stopSession' | 'stopAll' | 'available' | 'imageWorkers'> | null = null;

  constructor(deps: SessionManagerDeps) {
    this.deps = deps;
    this.stateFile = path.join(deps.config.dataDir, 'sessions.json');
    this.logsDir = path.join(deps.config.dataDir, 'logs');
    this.trusted = new TrustedFolders(path.join(deps.config.dataDir, 'trusted-folders.json'));
    this.conversationTags = new ConversationTags(path.join(deps.config.dataDir, 'conversation-tags.json'));
  }

  private now() { return (this.deps.now ?? Date.now)(); }

  async init() {
    await mkdir(this.logsDir, { recursive: true, mode: 0o700 });
    // --add-dir needs it to exist
    await mkdir(uploadsFolder(this.deps.config.dataDir), { recursive: true, mode: 0o700 });
    await mkdir(modsFolder(this.deps.config.dataDir), { recursive: true, mode: 0o700 });
    await this.trusted.load();
    await this.conversationTags.load();
    const stored = await this.readStoredState();
    this.commands = stored.commands;
    this.quota = stored.quota;
    this.quotas = stored.quotas;
    this.limitQuestions = LimitQuestions.from(stored.limitQuestions);
    for (const info of stored.sessions) {
      // saved before the vault: its project is read once, then kept (see create)
      info.project ??= projectOf(info.worktree?.home ?? info.cwd);
      const log = await this.openLog(info.id);
      const session = this.createSession(info, log);
      session.markInterrupted();
      session.dropLostAttachments();
      if (session.snapshot().state === 'closed') log.release();
      this.logs.set(info.id, log);
      this.sessions.set(info.id, session);
      if (info.signedOut) this.refusedAccounts.add(this.accountOf(info.id));
    }
    this.releaseTimer = setInterval(() => this.releaseIdleLogs(), LOG_RELEASE_EVERY_MS);
    this.releaseTimer.unref();
    this.save();
    this.sweep();
    await this.checkWorktrees();
    void this.refreshOpenGit();
    void this.fillContexts();
    void this.probeAll();
    // Remote Control was on when the server stopped: back on, on the same session of claude.ai
    for (const session of this.sessions.values()) {
      if (session.snapshot().remoteSession) session.setRemote(true).catch((error) => this.deps.log(`cannot turn Remote Control back on for ${session.snapshot().name}`, error));
    }
    this.resumeDue();
  }

  /**
   * The sessions the usage limit paused whose reset is a minute past resume, and those another account can take since its
   * own reset go on there; the timer is set for the next one.
   */
  private resumeDue() {
    this.limitTimer = null;
    const now = this.now();
    for (const session of this.sessions.values()) {
      const until = session.pausedUntil;
      if (until !== undefined && until + LIMIT_RESUME_DELAY_MS <= now) {
        session.resumeAfterLimit();
        this.leaveLimitQuestion(session.snapshot().id);
      } else if (until !== undefined && this.automaticRelays(session.snapshot()).length) this.fallBack(session.snapshot().id);
      const origin = session.snapshot().limitOrigin;
      if (origin?.backAt !== undefined && origin.backAt + LIMIT_RESUME_DELAY_MS <= now) this.originIsBack(session.snapshot().id, origin.agent);
    }
    this.armLimitTimer();
  }

  /**
   * The limit of the agent a session left has reset: back to it at once (Preferences.providerFallback), or the user is
   * asked, once for every session that left it. An agent not signed in (or not found yet, as the server starts) is
   * tried again later (armLimitTimer).
   */
  private originIsBack(id: string, agent: Provider) {
    if (agent !== 'claude' && !(this.deps.agentsReady?.() ?? []).includes(agent)) return;
    const session = this.session(id);
    session.originBack();
    const account = agent === 'claude' ? this.accountOf(id) : `agent:${agent}`;
    this.limitQuestions.forget(account, 'away');
    const answered = this.limitQuestions.answered(account, 'back', this.now());
    if (this.deps.providerFallback?.() || answered?.answer === agent) {
      if (this.switchProvider(id, agent, 'limit')) this.leaveLimitQuestion(id);
    } else if (answered?.answer === 'stay') session.stayOnProvider();
    else this.askLimit(account, 'back', id, null, agent === 'claude' ? undefined : agent);
    this.limitQuestionsChanged();
  }

  private savedOrder(): Relay[] { return this.deps.providerFallbackOrder?.() ?? savedRelays({}); }

  private providersInOrder(): Provider[] { return relayOrder(this.savedOrder().filter(isProvider), this.deps.defaultProvider?.()); }

  private takesOver(relay: Relay): boolean { return !this.deps.relaysOff?.().includes(relay); }

  private relaysInOrder(): Relay[] {
    const { accounts, defaultAccount, defaultProvider } = this.deps;
    const agent = defaultProvider?.() ?? 'claude';
    return relayList(this.savedOrder(), (accounts?.ids() ?? []).map((id) => ({ id, paid: !!accounts?.onKey?.(id) })), agent === 'claude' ? accountRelay(defaultAccount?.() ?? MAIN_ACCOUNT) : agent);
  }

  /** Who a stopped session goes on with without asking, first one first (Preferences.accountFallback, providerFallback). */
  private automaticRelays(info: SessionInfo): Relay[] {
    const unattended = !!(info.trigger || info.team);
    const toAgents = !!this.deps.providerFallback?.() && !unattended;
    const agents = toAgents ? this.relaysFor(info) : [];
    const toAccounts = (info.provider ? toAgents && !!this.deps.spawnProcess : !!this.deps.accountFallback?.()) && !info.accountChosen;
    const current = this.accountOf(info.id);
    const list = this.relaysInOrder();
    if (info.provider && !list.includes(accountRelay(current))) list.push(accountRelay(current));
    return list.filter((each) => {
      const account = relayAccount(each);
      if (account === null) return agents.includes(each as Provider);
      if (account === current) return agents.includes('claude');
      if (!toAccounts || !this.takesOver(each) || !this.deps.accounts?.signedIn(account)) return false;
      return this.deps.accounts.onKey?.(account) ? !unattended && !info.fromRun && !this.deps.accounts.overBudget?.(account) : !this.full(account);
    });
  }

  /** Who could take a stopped session over now, first one first: never the agent it is on, nor one at its own limit. */
  private relaysFor(info: SessionInfo): Provider[] {
    const now = this.now();
    const limited = agentsAtLimit(this.list(), now);
    const ready = (info.untrusted || !this.deps.spawnAcpProcess ? [] : this.deps.agentsReady?.() ?? []).filter((cli) => cli !== info.provider && !limited.includes(cli) && this.takesOver(cli));
    const claude = !!info.provider && this.takesOver(accountRelay(this.accountOf(info.id))) && this.claudeCanResume(info);
    return this.providersInOrder().filter((each) => (each === 'claude' ? claude : ready.includes(each)));
  }

  /**
   * A usage limit stopped a session and nobody took it over on their own (automaticRelays): it follows what the user answered for this limit, or joins the question. With
   * nobody to take over, nothing is asked: it waits.
   */
  private offerAgents(id: string) {
    const info = this.session(id).snapshot();
    const limited = info.provider;
    if (info.trigger || info.team) return;
    const relays = this.relaysFor(info);
    if (!relays.length && (limited || !this.keyAccounts().some((key) => this.takesOver(accountRelay(key))))) return;
    const account = limited ? `agent:${limited}` : this.accountOf(id);
    if (this.deps.providerFallback?.() && relays[0]) return;
    this.limitQuestions.forget(account, 'back');
    const answered = this.limitQuestions.answered(account, 'away', this.now());
    if (answered) {
      const relay = relays.find((each) => each === answered.answer);
      if (relay) this.switchProvider(id, relay, 'limit');
      const onKey = choiceAccount(answered.answer);
      if (onKey !== null && this.otherAccounts().includes(onKey)) this.goOnAccount(id, onKey);
      return;
    }
    this.askLimit(account, 'away', id, info.pausedUntil ?? null, limited);
    this.limitQuestionsChanged();
  }

  /**
   * Whether a session of a limit question is still where the question found it: paused on the provider at its limit
   * ('away'), or away from the agent whose limit it left ('back'). One that moved or resumed since is left alone.
   */
  private stillAsked(question: LimitQuestion, info: SessionInfo): boolean {
    const origin = question.agent ?? 'claude';
    if (question.direction === 'back') return info.limitOrigin?.agent === origin && (info.provider ?? 'claude') !== origin;
    return info.pausedUntil !== undefined && info.provider === question.agent;
  }

  /** Whether Claude is at its own limit for this session: it left Claude for it and the limit has not reset yet. */
  private claudeLimited(info: SessionInfo): boolean {
    return info.limitOrigin?.agent === 'claude' && (info.limitOrigin.backAt ?? 0) > this.now();
  }

  /** Whether Claude could take this session back now: Claude Code is there, past the limit the session left it for, and its account not at its limit. */
  private claudeCanResume(info: SessionInfo): boolean {
    return !!this.deps.spawnProcess && !this.claudeLimited(info) && !this.full(this.accountOf(info.id), 1);
  }

  /** Whether Claude may take over one of a question's sessions now (claudeCanResume). */
  private claudeFor(question: LimitQuestion): boolean {
    return question.sessions.some((id) => {
      const info = this.sessions.get(id)?.snapshot();
      return !!info && this.claudeCanResume(info);
    });
  }

  /**
   * The user answered a limit question: every session of it goes on with that choice, or only `chosen`, the others
   * waiting. false: no such open question, none of its sessions chosen, or a choice that cannot be taken now (an agent
   * not ready, Claude unable to resume, an account gone).
   */
  limitAnswer(questionId: string, choice: LimitChoice, chosen?: readonly string[]): boolean {
    const onKey = choiceAccount(choice);
    if (onKey !== null && !this.otherAccounts().includes(onKey)) return false;
    if (isWorkerCli(choice) && !(this.deps.agentsReady?.() ?? []).includes(choice)) return false;
    const open = this.limitQuestions.open().find((each) => each.id === questionId);
    if (!open) return false;
    if (choice === 'claude' && !this.claudeFor(open)) return false;
    if (open.direction === 'away' && isWorkerCli(choice) && agentsAtLimit(this.list(), this.now()).includes(choice)) return false;
    if (open.direction === 'back' && choice !== 'stay' && choice !== (open.agent ?? 'claude')) return false;
    const going = open.sessions.filter((id) => this.sessions.has(id) && (!chosen || chosen.includes(id)) && this.stillAsked(open, this.session(id).snapshot()));
    if (chosen && !going.length) return false;
    this.limitQuestions.answer(questionId, choice);
    if (going.length < open.sessions.length) this.limitQuestions.forget(open.account, open.direction);
    for (const id of going) {
      if (choice === 'stay') { if (open.direction === 'back') this.session(id).stayOnProvider(); }
      else if (onKey !== null) { if (open.direction === 'away') this.goOnAccount(id, onKey); }
      else if (isWorkerCli(choice) || (choice === 'claude' && this.claudeCanResume(this.session(id).snapshot()))) this.switchProvider(id, choice, 'limit');
    }
    this.limitQuestionsChanged();
    return true;
  }

  /** The session joins the limit's question; the first one to join asks it, and the phones are told. */
  private askLimit(account: string, direction: LimitQuestion['direction'], id: string, resetsAt: number | null, agent?: WorkerCli) {
    const asked = this.limitQuestions.open().some((question) => question.account === account && question.direction === direction);
    const question = this.limitQuestions.add(account, direction, id, resetsAt, agent);
    if (!asked) this.deps.onLimitQuestion?.({ ...question, sessions: [...question.sessions] }, this.limitWords(question));
  }

  /** What a limit question says outside the page (limitQuestionText), as things are now. */
  limitWords(question: LimitQuestion): { title: string; body: string } {
    const sessions = question.sessions.flatMap((id) => this.sessions.get(id)?.snapshot() ?? []);
    const details: LimitDetails = {
      relays: this.relaysOf(question).map((each) => agentLabel(each)), running: [...new Set(sessions.map((info) => agentLabel(info.provider ?? 'claude')))],
      ...(sessions.length === 1 ? { name: displayName(sessions[0]!) } : {}),
    };
    return limitQuestionText(question, details);
  }

  /** Who may take over a question's sessions now: whoever could take one of them. */
  private relaysOf(question: LimitQuestion): Provider[] {
    const able = question.sessions.flatMap((id) => { const info = this.sessions.get(id)?.snapshot(); return info ? this.relaysFor(info) : []; });
    return this.providersInOrder().filter((each) => able.includes(each));
  }

  /** The signed-in accounts on an API key (OpenRouter, DeepSeek…): offered at the limit, paid per use. */
  private keyAccounts(): string[] {
    return (this.deps.accounts?.ids() ?? []).filter((id) => this.deps.accounts?.onKey?.(id) && this.deps.accounts.signedIn(id));
  }

  /** The accounts a limit question can offer: those on a key, and the subscriptions with room left. */
  private otherAccounts(): string[] {
    const keys = this.keyAccounts();
    const subscriptions = [MAIN_ACCOUNT, ...(this.deps.accounts?.ids() ?? [])].filter((id) => !this.deps.accounts?.onKey?.(id) && this.deps.accounts?.signedIn(id) && !this.full(id, 1));
    return [...subscriptions, ...keys].filter((id) => this.takesOver(accountRelay(id)));
  }

  /** A paused session goes on now on this account, its conversation kept; one on an agent comes back to Claude on it. false: it cannot now. */
  private goOnAccount(id: string, account: string): boolean {
    const session = this.session(id);
    const current = this.accountOf(id);
    const moves = account !== current;
    if (moves) session.setAccount(account || undefined);
    if (session.snapshot().provider ? this.switchProvider(id, 'claude', 'limit') : session.resumeElsewhere(st.sessions.stopped.fallback(this.deps.accounts?.nameOf(account) ?? ''))) return true;
    if (moves) session.setAccount(current || undefined);
    return false;
  }

  /** What a limit question offers now, for the messengers: who can take over and the API-key accounts, or back and stay. */
  limitOptions(question: LimitQuestion, withAccounts: boolean): { text: string; choice: LimitChoice }[] {
    const words = st.messengers;
    if (question.direction === 'back') return [{ text: words.limitBackYes(agentLabel(question.agent ?? 'claude')), choice: question.agent ?? 'claude' }, { text: words.limitStay, choice: 'stay' }];
    return [
      ...this.relaysOf(question).map((each) => ({ text: agentLabel(each), choice: each })),
      ...(withAccounts && !question.agent ? this.otherAccounts().filter((id) => id !== question.account) : []).map((id) => ({ text: this.deps.accounts?.nameOf(id) ?? id, choice: `account:${id}` as const })),
      { text: words.limitWait, choice: 'wait' as const },
    ];
  }

  /** The questions the usage limit asks now (hello, limitQuestions). */
  openLimitQuestions(): LimitQuestion[] { return this.limitQuestions.open(); }

  private limitQuestionsChanged() {
    this.deps.broadcast({ t: 'limitQuestions', questions: this.limitQuestions.open() });
    this.save();
  }

  private armLimitTimer() {
    if (this.limitTimer) clearTimeout(this.limitTimer);
    this.limitTimer = null;
    const pauses = [...this.sessions.values()].flatMap((session) => [session.pausedUntil ?? [], session.snapshot().limitOrigin?.backAt ?? []].flat());
    if (!pauses.length || this.stopping) return;
    if ([...this.sessions.values()].some((session) => session.paused)) pauses.push(...this.accountResets());
    // already due: an agent to go back to that is not signed in, looked at again in a minute
    const next = Math.min(...pauses) + LIMIT_RESUME_DELAY_MS - this.now();
    this.limitTimer = setTimeout(() => this.resumeDue(), Math.min(MAX_TIMER_MS, next > 0 ? next : LIMIT_RESUME_DELAY_MS));
    this.limitTimer.unref();
  }

  /** The user would not wait for the usage limit to reset: the session resumes now. */
  resumeNow(id: string) {
    this.session(id).resumeAfterLimit();
    this.leaveLimitQuestion(id);
  }

  /** A session no longer stopped by the limit (resumed, or moved by hand) is no longer one the limit's question moves. */
  private leaveLimitQuestion(id: string) {
    if (!this.limitQuestions.open().some((question) => question.sessions.includes(id))) return;
    this.limitQuestions.drop(id);
    this.limitQuestionsChanged();
  }

  /** When the five-hour window of an account's last usage known resets, in epoch ms, if it is still ahead. */
  private knownReset(account = MAIN_ACCOUNT): number | null {
    const resetsAt = this.quotaOf(account)?.resetsAt ?? null;
    const resetsAtMs = resetsAt === null ? null : resetsAt < 1e12 ? resetsAt * 1000 : resetsAt;
    return resetsAtMs !== null && resetsAtMs > this.now() ? resetsAtMs : null;
  }

  /**
   * How full the context of the sessions saved without it is (they have not answered since it was recorded), and their
   * prompt cache when they were saved without one (before the cache timer), from their conversation on disk. The
   * window's size is not there: it is taken from a session with the same model.
   */
  private async fillContexts() {
    const windows = new Map(this.list().flatMap((info) => (info.context?.max && info.activeModel ? [[info.activeModel, info.context.max] as const] : [])));
    for (const session of this.sessions.values()) {
      const info = session.snapshot();
      if ((info.context && info.cache) || !info.resumable) continue;
      const last = await lastUse(info.cwd, session.conversationId, this.deps.home);
      const max = last.context && windows.get(last.context.model || info.activeModel);
      if (last.context && max) session.recallContext({ used: last.context.used, max });
      if (last.cache) session.recallCache(last.cache);
    }
  }

  /**
   * A session whose worktree was removed while Open Space was not running (by hand, by another tool) goes back to the
   * main checkout, with its conversation, and says so.
   */
  private async checkWorktrees() {
    for (const session of this.sessions.values()) await this.rehome(session);
  }

  /** An isolated session whose worktree's folder is gone goes back to the main checkout (true when it did). */
  private async rehome(session: Session): Promise<boolean> {
    const info = session.snapshot();
    if (!info.worktree || existsSync(info.worktree.root) || session.alive || session.isPreparing) return false;
    await moveConversation(info.cwd, info.worktree.home, this.conversationIds(info), this.deps.home).catch((error) => this.deps.log(`cannot move the conversation of ${info.name}`, error));
    session.relocate(info.worktree.home, undefined);
    session.announce({ k: 'note', text: st.worktree.folderGone(info.worktree.branch, path.basename(info.worktree.home)) });
    return true;
  }

  /** The Claude Code conversations a session has written: its own id, and the one it goes on with after a /clear. */
  private conversationIds(info: SessionInfo) { return [info.id, info.conversationId ?? info.id]; }

  private switchedOffLog(conversationId: string) { return path.join(switchedOffFolder(this.logsDir), `${conversationId}.jsonl`); }

  /**
   * The browsers a session's process gets when it starts now: the browser of the accounts it uses, its own choice or the
   * setting's. With them, the Mac apps when the session has them on (Claude Code only: never another agent).
   */
  private browserLaunch(id: string): BrowserLaunch {
    const info = this.sessions.get(id)?.snapshot();
    if (!info) return {};
    const browsers = this.deps.browserMcp?.(id, !!info.untrusted, info.accountsBrowser ?? this.deps.accountsBrowser?.() ?? 'shared') ?? {};
    const computer = info.provider ? undefined : this.deps.computerMcp?.(id);
    return computer ? { ...browsers, mcpConfig: withComputerServer(browsers.mcpConfig, computer) } : browsers;
  }

  /** The Mac apps of a session were turned on or off: its process gets them, or loses them, as for its browsers. */
  computerChanged(id: string) { this.switchBrowsers(id); }

  private computerSwitched(id: string): boolean {
    const launched = this.launchedBrowsers.get(id);
    return !!launched && hasComputerServer(launched.mcpConfig) !== hasComputerServer(this.browserLaunch(id).mcpConfig);
  }

  /** Whether the process a session runs was launched with other browsers than it would get now. */
  private browsersChanged(id: string): boolean {
    const launched = this.launchedBrowsers.get(id);
    if (!launched) return false;
    const wanted = this.browserLaunch(id);
    return !!launched.chrome !== !!wanted.chrome || hasSharedBrowser(launched.mcpConfig) !== hasSharedBrowser(wanted.mcpConfig) || this.computerSwitched(id);
  }

  /**
   * A session's process runs with other browsers than it now gets: released while it waits, so that its next message
   * starts with them (--resume, the conversation goes on); at work, or keeping its process (Remote Control, background
   * work), once a turn of it is over.
   */
  private switchBrowsers(id: string) {
    const session = this.sessions.get(id);
    const account = this.accountChanged(id);
    const asked = this.relaunchRequests.get(id);
    if (!session?.alive || !(account || asked?.always || this.browsersChanged(id))) { this.switchingBrowsers.delete(id); this.relaunchRequests.delete(id); return; }
    const switched = asked ? session.relaunch(asked.note, st.sessions.stopped.relaunched)
      : session.release(this.releaseNote(id, account));
    if (switched) { this.switchingBrowsers.delete(id); this.relaunchRequests.delete(id); }
    else this.switchingBrowsers.add(id);
  }

  private releaseNote(id: string, account: boolean): string {
    if (account) return st.sessions.stopped.account(this.deps.accounts?.nameOf(this.accountOf(id)) ?? '');
    return this.computerSwitched(id) ? st.sessions.stopped.computer : st.sessions.stopped.browser;
  }

  /** The browser of the user's accounts this session uses; the setting's own: it follows the setting again. */
  setAccountsBrowser(id: string, browser: AccountsBrowser) {
    const session = this.session(id);
    session.setAccountsBrowser(browser === (this.deps.accountsBrowser?.() ?? 'shared') ? undefined : browser);
    this.switchBrowsers(id);
  }

  /**
   * switch_browser, once the user said yes to it: the session goes on with that browser right after its turn, without
   * waiting for a message (an automaton's run has nobody to send one), Remote Control included. 'same' when it already
   * has it.
   */
  switchBrowserOnRequest(id: string, browser: AccountsBrowser): 'switching' | 'same' {
    // called during the session's turn: setAccountsBrowser leaves the switch for its end
    this.setAccountsBrowser(id, browser);
    return this.relaunchWithBrowsers(id, st.prompt.browserSwitched(browser));
  }

  /** use_mac_apps, once the Mac's apps are on for the session: it goes on with them right after its turn. */
  macAppsOnRequest(id: string): 'switching' | 'same' { return this.relaunchWithBrowsers(id, st.prompt.macAppsOn); }

  private relaunchWithBrowsers(id: string, note: string): 'switching' | 'same' {
    if (!this.browsersChanged(id)) return 'same';
    this.relaunchRequests.set(id, { note });
    this.switchingBrowsers.add(id);
    return 'switching';
  }

  /** The session goes on with `note` on a new process, which gets the tools connected meanwhile: now, or once its turn is over. */
  goOnRelaunched(id: string, note: string) {
    const session = this.sessions.get(id);
    if (!session) return;
    if (!session.alive) { session.send(note); return; }
    this.relaunchRequests.set(id, { note, always: true });
    this.switchBrowsers(id);
  }

  /**
   * A session's process on Codex or Gemini: the environment of the workers plus its os-secret variables, the open-space
   * MCP server over HTTP, an identity that names its provider, and the model chosen for it.
   */
  private spawnOnAgent(id: string, launch: LaunchOptions, acp: NonNullable<LaunchOptions['acp']>, handlers: ProcessHandlers): ProcessHandle {
    if (!this.deps.spawnAcpProcess) throw new Error(st.sessions.providerMissing(agentLabel(acp.provider)));
    if (this.deps.agentOff?.(acp.provider)) throw new Error(st.sessions.providerOff(agentLabel(acp.provider)));
    const info = this.sessions.get(id)?.snapshot();
    const mcp = this.deps.openSpaceMcp?.(id, !!info?.untrusted);
    const openSpaceMcpUrl = mcp ? asString(asJson(asJson(asJson(JSON.parse(mcp)).mcpServers)['open-space']).url) || undefined : undefined;
    const model = info?.providerModels?.[acp.provider] ?? this.deps.providerModel?.(acp.provider) ?? '';
    const chosen = info?.providerOptions?.[acp.provider];
    const env = this.deps.secrets?.env(id) ?? {};
    // a role (a run's, a pipeline agent's) is read as text: the agent has no --agent
    const role = launch.agent ? roleText(launch.cwd, launch.agent, this.deps.home) : '';
    // its Playwright servers, for a trusted folder as under Claude: its own browser and the shared one, never the user's
    // Chrome nor the testers (Claude Code's); kept as launched, so the shared browser lets it in
    const mcpConfig = info && !info.untrusted ? this.browserLaunch(id).mcpConfig : undefined;
    this.launchedBrowsers.set(id, mcpConfig ? { mcpConfig } : {});
    const toolsMcp = this.toolsMcp(id, agentRunner(acp.provider), launch.restrict?.mcpServers);
    const extras = {
      ...(role ? { role } : {}), ...(launch.worktree ? { worktree: launch.worktree } : {}), ...(launch.run ? { run: true } : {}),
      ...(mcpConfig ? { browser: true, shared: hasSharedBrowser(mcpConfig) } : {}),
    };
    return this.deps.spawnAcpProcess({
      ...launch, ...acp, model, ...(chosen ? { options: chosen } : {}), ...(info?.strictModes ? { strictModes: true as const } : {}), ...(Object.keys(env).length ? { env } : {}), ...(openSpaceMcpUrl ? { openSpaceMcpUrl } : {}), ...(mcpConfig ? { mcpConfig } : {}), ...(toolsMcp ? { toolsMcp } : {}),
      systemPrompt: acpIdentityPrompt(launch.runOf ?? launch.name, acp.provider, launch.user, launch.note, !!openSpaceMcpUrl, launch.ways, extras),
    }, handlers);
  }

  /**
   * The user moved a session from its pause banner or its own bar: only to an agent signed in now, and it leaves the
   * limit's question, whose later answer must not move it again. The agent it is on calls off a switch still waiting,
   * or the offer to go back to the one a limit made it leave.
   */
  switchByHand(id: string, to: Provider): boolean {
    const { provider, pendingSwitch, limitOrigin } = this.session(id).snapshot();
    if (to === (provider ?? 'claude') && !pendingSwitch && limitOrigin) {
      this.session(id).stayOnProvider();
      this.leaveLimitQuestion(id);
      this.save();
      return true;
    }
    if (to !== 'claude' && to !== this.session(id).snapshot().provider && !(this.deps.agentsReady?.() ?? []).includes(to)) return false;
    const moved = this.switchProvider(id, to, this.session(id).paused ? 'limit' : 'user', true);
    if (moved) this.leaveLimitQuestion(id);
    return moved;
  }

  /** Why a session cannot start on this agent now (not installed, signed out), or null when it can. */
  agentRefused(provider: WorkerCli): string | null {
    if (this.deps.spawnAcpProcess && (this.deps.agentsReady?.() ?? []).includes(provider)) return null;
    if (this.deps.agentOff?.(provider)) return st.sessions.providerOff(agentLabel(provider));
    const found = this.deps.spawnAcpProcess && (this.deps.agentsFound?.() ?? []).includes(provider);
    return found ? st.sessions.providerSignedOut(agentLabel(provider), signInCommand(provider)) : st.sessions.providerMissing(agentLabel(provider));
  }

  /** The agents found at start (server/index.ts): from now on a session may run on them. */
  attachAgents(spawnAcpProcess: NonNullable<SessionManagerDeps['spawnAcpProcess']>, providerModel: NonNullable<SessionManagerDeps['providerModel']>) {
    this.deps = { ...this.deps, spawnAcpProcess, providerModel };
  }

  /** The session goes on with another provider, its thread kept (Session.switchProvider). false: it cannot. */
  switchProvider(id: string, to: Provider, reason: 'limit' | 'user', byHand = false): boolean {
    if (to !== 'claude' && !this.deps.spawnAcpProcess) return false;
    const answer = this.session(id).switchProvider(to, reason, byHand);
    if (answer !== 'refused') this.save();
    return answer !== 'refused';
  }

  /** The account a session runs on: its own while that account is still there, else the main one. */
  private accountOf(id: string, stored?: StoredInfo): string {
    const account = this.sessions.get(id)?.snapshot().account ?? stored?.account;
    return account && this.deps.accounts?.has(account) ? account : MAIN_ACCOUNT;
  }

  /** When each subscription at its limit takes sessions again (epoch ms): once the last of its full windows has reset. */
  private accountResets(): number[] {
    if (!this.deps.accountFallback?.()) return [];
    return [MAIN_ACCOUNT, ...(this.deps.accounts?.ids() ?? [])].flatMap((account) => {
      const quota = this.quotaOf(account);
      if (!quota || this.deps.accounts?.onKey?.(account)) return [];
      const full = [{ utilization: quota.fiveHour ?? 0, resetsAt: quota.resetsAt }, ...quota.windows].filter((window) => window.utilization >= FULL_ACCOUNT);
      const last = Math.max(...full.map(({ resetsAt }) => (resetsAt === null ? Infinity : resetsAt < 1e12 ? resetsAt * 1000 : resetsAt)));
      // one that has just reset still counts: the sessions go on a minute later
      return Number.isFinite(last) && last + LIMIT_RESUME_DELAY_MS > this.now() ? [last] : [];
    });
  }

  /** Whether an account's last usage says it is at its limit (or close): a window at `threshold` (90 %) or more that has not reset. */
  private full(account: string, threshold = FULL_ACCOUNT): boolean {
    const quota = this.quotaOf(account);
    if (!quota) return false;
    const now = this.now();
    const ahead = (resetsAt: number | null) => resetsAt === null || (resetsAt < 1e12 ? resetsAt * 1000 : resetsAt) > now;
    return (quota.fiveHour !== null && quota.fiveHour >= threshold && ahead(quota.resetsAt)) || quota.windows.some((window) => window.utilization >= threshold && ahead(window.resetsAt));
  }

  /** The first signed-in subscription of the order other than `besides` and not at its limit, or null. */
  private spareAccount(besides: string): string | null {
    const ids = this.relaysInOrder().map(relayAccount).filter((id) => id !== null);
    return ids.find((id) => id !== besides && this.takesOver(accountRelay(id)) && this.deps.accounts?.signedIn(id) && !this.deps.accounts.onKey?.(id) && !this.full(id)) ?? null;
  }

  /**
   * The usage limit paused a session: it goes on now with the first account or agent of the order that can take it,
   * its conversation kept, else the user is asked. An account the user chose by hand is never left for another account.
   */
  private fallBack(id: string) {
    const session = this.sessions.get(id);
    if (!session?.paused) return;
    const taken = this.automaticRelays(session.snapshot()).some((relay) => {
      const account = relayAccount(relay);
      return account === null ? this.switchProvider(id, relay as WorkerCli, 'limit') : this.goOnAccount(id, account);
    });
    if (!taken) this.offerAgents(id);
  }

  private canMove(id: string, account: string): boolean {
    const from = this.accountOf(id);
    if (from === account || !this.sessions.get(id)?.snapshot().resumable) return true;
    const claude = (each: string) => this.deps.accounts?.runsClaude?.(each) ?? true;
    return claude(from) && claude(account);
  }

  /** Whether a session's process was started on another account than the one it now runs on. */
  private accountChanged(id: string): boolean {
    const launched = this.launchedAccounts.get(id);
    return launched !== undefined && launched !== this.accountOf(id);
  }

  /** The session goes on on another account: its process is released, the next message starts on it (--resume). */
  setAccount(id: string, account: string, forced = false): boolean {
    if (account && !this.deps.accounts?.has(account)) return false;
    const { provider, pendingSwitch } = this.session(id).snapshot();
    if (!providerCan(provider, 'account') && pendingSwitch?.to !== 'claude') return false;
    if (!forced && !this.canMove(id, account)) return false;
    this.session(id).setAccount(account || undefined, !forced);
    this.switchBrowsers(id);
    return true;
  }

  /** The accounts whose sign-in Claude refused: `claude auth status` still says signed in, only a session's turn tells. */
  signedOutAccounts(): ReadonlySet<string> { return this.refusedAccounts; }

  private signInRefused(account: string) {
    if (this.refusedAccounts.has(account)) return;
    this.refusedAccounts.add(account);
    this.deps.onSignInChanged?.();
  }

  /** An account's sign-in works (signed in again, or an answer came on it): the sessions it had stopped go on. */
  accountSignedIn(account: string) {
    if (!this.refusedAccounts.delete(account)) return;
    const stopped = [...this.sessions].filter(([id, session]) => session.snapshot().signedOut && this.accountOf(id) === account);
    for (const [, session] of stopped) session.signedInAgain();
    this.deps.onSignInChanged?.();
  }

  /** An account was removed: its sessions go on on the main one. */
  accountRemoved(account: string) {
    for (const [id, session] of this.sessions) if (session.snapshot().account === account) this.setAccount(id, MAIN_ACCOUNT, true);
    this.quotas.delete(account);
    this.refusedAccounts.delete(account);
    this.save();
  }

  /** Preferences.accountsBrowser changed: the sessions without a choice of their own switch. */
  accountsBrowserChanged() {
    for (const [id, session] of this.sessions) if (!session.snapshot().accountsBrowser) this.switchBrowsers(id);
  }

  /** The last screenshots the sessions took in the user's Chrome: shown in their Browser view, named by no log. */
  private chromePictures(): Set<string> {
    return new Set([...this.sessions.values()].flatMap((session) => session.snapshot().chrome?.picture?.name ?? []));
  }

  /** Removes in the background the threads of sessions switched off too long ago, then the stored pictures and files no thread names any more (see sweepAttachments). */
  private sweep() {
    if (this.sweeping) { this.sweepAgain = true; return; }
    this.sweeping = true;
    this.sweepOnce()
      .catch((error) => this.deps.log('cannot sweep the attachments', error))
      .finally(() => {
        this.sweeping = false;
        if (!this.sweepAgain) return;
        this.sweepAgain = false;
        this.sweep();
      });
  }

  private async sweepOnce() {
    await this.dropOldThreads().catch((error) => this.deps.log('cannot drop the old threads', error));
    const [pictures, uploads] = await namedInLogs(this.logsDir, [ATTACHMENT_PATTERN, UPLOAD_PATTERN], [path.join(this.deps.config.dataDir, 'teams.json')]);
    await sweepAttachments(attachmentsFolder(this.deps.config.dataDir), pictures, this.now(), this.chromePictures())
      .catch((error) => this.deps.log('cannot sweep the attachments', error));
    await sweepUploads(uploadsFolder(this.deps.config.dataDir), uploads, this.now())
      .catch((error) => this.deps.log('cannot sweep the uploads', error));
  }

  private async dropOldThreads() {
    const folder = switchedOffFolder(this.logsDir);
    for (const name of await readdir(folder).catch(() => [] as string[])) {
      const file = path.join(folder, name);
      if (this.now() - (await stat(file)).mtimeMs > SWITCHED_OFF_KEPT_MS) await rm(file, { force: true });
    }
  }

  private async readStoredState(): Promise<{ sessions: StoredInfo[]; commands: SlashCommand[]; quota: Quota | null; quotas: Map<string, Quota>; limitQuestions?: unknown }> {
    let raw: string;
    try {
      raw = await readFile(this.stateFile, 'utf8');
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'ENOENT') this.deps.log('cannot read sessions.json', error);
      return { sessions: [], commands: [], quota: null, quotas: new Map() };
    }
    try {
      const parsed = asJson(JSON.parse(raw));
      return {
        limitQuestions: parsed.limitQuestions,
        sessions: asArray(parsed.sessions).map(parseStoredSession).filter((info): info is StoredInfo => info !== null),
        commands: storedCommands(parsed.commands),
        quota: this.storedQuota(parsed.quota),
        quotas: new Map(Object.entries(asJson(parsed.quotas)).flatMap(([id, raw]) => {
          const quota = id && ACCOUNT_ID.test(id) ? this.storedQuota(raw) : null;
          return quota ? [[id, quota] as const] : [];
        })),
      };
    } catch (error) {
      // keep the unreadable file for inspection rather than overwriting it with an empty list
      const backup = `${this.stateFile}.corrupt-${this.now()}`;
      await rename(this.stateFile, backup).catch(() => {});
      this.deps.log(`sessions.json is unreadable, moved to ${backup}`, error);
      return { sessions: [], commands: [], quota: null, quotas: new Map() };
    }
  }

  private async openLog(id: string): Promise<SessionLog> {
    const log = new SessionLog(path.join(this.logsDir, `${id}.jsonl`), (error) => {
      this.deps.log(`log write failed for session ${id}`, error);
      const name = this.sessions.get(id)?.snapshot().name ?? id.slice(0, 8);
      this.deps.broadcast({ t: 'toast', kind: 'error', text: st.sessions.logFailed(name, error.message) });
    });
    await log.load();
    for (const who of orphanWorkerIds(log.inMemory.map((logged) => logged.ev))) log.append(this.now(), { k: 'leave', who, ok: false, tokens: 0, tools: 0, ms: 0 });
    return log;
  }

  /** The tools a message names with "@" ("@Linear"), each with how the session reaches it. */
  private introduceTools(tools: readonly NamedTool[], text: string, claude: boolean): string[] {
    const written = new Set(findMentions(text, tools.map((tool) => tool.name)).map((mention) => mention.name));
    return tools.filter((tool) => written.has(tool.name)).map((tool) => (tool.server ? st.prompt.mentionTool(tool.name, tool.server, claude) : st.prompt.mentionGithub(tool.name)));
  }

  /** The tools "@" can name in this session. */
  private toolsOf(sessionId: string, text: string, others: readonly { name: string; title?: string }[]): NamedTool[] {
    if (!this.deps.tools || !text.includes('@')) return [];
    const provider = this.sessions.get(sessionId)?.snapshot().provider;
    return toolsNotSessions(this.deps.tools(provider ? agentRunner(provider) : this.accountOf(sessionId), !provider), others);
  }

  /**
   * The --mcp-config of the tools Open Space is signed in to, for a session of `runner`: like the open-space server, not
   * for a folder that was not trusted; without those its trigger or its role turns off.
   */
  private toolsMcp(id: string, runner: ToolRunner, off: readonly string[] = []): string | undefined {
    if (this.sessions.get(id)?.snapshot().untrusted) return undefined;
    const servers = Object.entries(this.deps.toolServers?.(id, runner) ?? {}).filter(([name]) => !off.includes(name));
    return servers.length ? JSON.stringify({ mcpServers: Object.fromEntries(servers.map(([name, url]) => [name, { type: 'http', url }])) }) : undefined;
  }

  /**
   * The other sessions a message of `sessionId` names with "@", by name or tag: each woken up (a released process cannot be reached)
   * and introduced to Claude, with how to write to it, or as asleep when it cannot be woken ('' : none named).
   */
  private introduceMentioned(sessionId: string, text: string): string {
    const others = [...this.sessions.values()].map((session) => ({ session, info: session.snapshot() })).filter(({ info }) => info.id !== sessionId);
    const runId = this.sessions.get(sessionId)?.snapshot().team?.runId;
    const tools = this.toolsOf(sessionId, text, [...others.map(({ info }) => info), ...(this.deps.pipelines?.() ?? [])]);
    const toolNames = new Set(tools.map((tool) => tool.name.toLowerCase()));
    const mates = new Set((runId ? this.deps.teamNames?.(runId) ?? [] : []).map((name) => name.toLowerCase()));
    const runs = (this.deps.pipelines?.() ?? []).filter((run) => run.id !== runId);
    const mentions = findMentions(text, mentionNames([...others.map(({ info }) => info), ...runs])).filter((each) => !mates.has(each.name.toLowerCase()) && !toolNames.has(each.name.toLowerCase()));
    const pipelines = runs.flatMap((run) => {
      const mention = mentions.find((each) => isNamedBy(each.name, run));
      const lead = this.sessions.get(run.leadSessionId);
      return mention && lead ? [{ run, lead, mention: mention.name }] : [];
    });
    const found = others.flatMap(({ session, info }) => {
      const mention = mentions.find((each) => isNamedBy(each.name, info) && !pipelines.some((named) => named.run.id === info.team?.runId && named.mention === each.name));
      return mention ? [{ session, info, mention: mention.name }] : [];
    });
    const onAgent = !!this.sessions.get(sessionId)?.snapshot().provider;
    // SendMessage only joins two sessions of Claude Code
    const throughAtrium = (to: Session) => onAgent || !!to.snapshot().provider;
    const writeTo = (to: Session) => (throughAtrium(to) ? `send_message (open-space), sessionId: "${to.id}"` : `SendMessage, to: "${to.addressName}"`);
    return [
      ...this.introduceTools(tools, text, !onAgent),
      ...pipelines.map(({ run, lead, mention }) => (lead.wake() ? st.prompt.mentionPipeline(mention, run.name, lead.shownName, writeTo(lead)) : st.prompt.mentionAsleep(mention, lead.shownName))),
      ...found.map(({ session, info, mention }) => (session.wake() ? st.prompt.mention(mention, session.titleShown, info.cwd.replace(os.homedir(), '~'), writeTo(session), throughAtrium(session) ? session.titleShown : session.addressName, !isNamedBy(mention, { name: info.name, title: info.title })) : st.prompt.mentionAsleep(mention, session.titleShown))),
    ].join('\n');
  }

  private createSession(info: StoredInfo, log: SessionLog): Session {
    return new Session(info, {
      spawnProcess: (launch, handlers) => {
        if (this.stopping) throw new Error(st.sessions.stoppingNoStart);
        if (launch.acp) return this.spawnOnAgent(info.id, launch, launch.acp, handlers);
        if (!this.deps.spawnProcess) throw new Error(st.sessions.claudeMissing);
        const account = this.accountOf(info.id, info);
        if (this.deps.accounts?.overBudget?.(account)) throw new Error(st.sessions.overBudget(this.deps.accounts.nameOf(account)));
        const moved = this.deps.accounts?.moved?.(account);
        if (moved) throw new Error(st.sessions.accountMoved(this.deps.accounts?.nameOf(account) ?? '', moved.was, moved.now));
        const env ={ ...this.deps.accounts?.env(account), ...this.deps.secrets?.env(info.id) };
        this.launchedAccounts.set(info.id, account);
        const browsers = this.browserLaunch(info.id);
        this.launchedBrowsers.set(info.id, browsers);
        if (browsers.chrome) this.deps.openUserChrome?.();
        const openSpaceMcp = this.deps.openSpaceMcp?.(info.id, !!this.sessions.get(info.id)?.snapshot().untrusted);
        const workers = this.workersOf(info.id);
        // Atrium checks each action on the Mac itself: Claude Code is not to ask again for each one
        const allowed = hasComputerServer(browsers.mcpConfig) ? { allowedTools: [...(launch.allowedTools ?? []), COMPUTER_TOOLS] } : {};
        const hiddenServers = this.deps.hiddenServers?.(account) ?? [];
        const toolsMcp = this.toolsMcp(info.id, account, launch.restrict?.mcpServers);
        return this.deps.spawnProcess({ ...launch, ...allowed, addDirs: [uploadsFolder(this.deps.config.dataDir), modsFolder(this.deps.config.dataDir)], ...browsers, ...(openSpaceMcp ? { openSpaceMcp } : {}), ...(toolsMcp ? { toolsMcp } : {}), ...(hiddenServers.length ? { hiddenServers } : {}), ...(workers.length ? { workers, imageWorkers: this.imageWorkersOf(info.id) } : {}), ...(Object.keys(env).length ? { env } : {}) }, handlers);
      },
      log,
      broadcast: this.deps.broadcast,
      persist: () => this.save(),
      // every mod's session counts in one project, the mods folder (Open Space's own roots)
      projectHome: (cwd) => this.deps.config.ownRoots?.find((root) => path.dirname(cwd) === root) ?? null,
      mentioned: (text) => this.introduceMentioned(info.id, text),
      // a process started: the folder's commands may have changed since they were probed (a skill added)
      onInitCommands: (names) => (this.deps.probeCatalog ? void this.probeFolder(info.cwd, !!info.untrusted) : this.setCommandNames(names)),
      onCommandDetails: (details) => { if (!this.deps.probeCatalog) this.setCommandDetails(details); },
      onQuota: (quota) => this.setQuota(quota, this.accountOf(info.id)),
      // what an agent spends is its own account's, never a Claude account's budget
      costless: () => !this.sessions.get(info.id)?.snapshot().provider && !!this.deps.accounts?.free?.(this.accountOf(info.id)),
      settles: () => !this.sessions.get(info.id)?.snapshot().provider && !!this.deps.accounts?.settles?.(this.accountOf(info.id)),
      onSpend: (dollars, uncounted) => {
        if (!this.sessions.get(info.id)?.snapshot().provider) this.deps.accounts?.spend?.(this.accountOf(info.id), dollars, uncounted);
        else if (dollars > 0) this.agentSpent.set(info.id, (this.agentSpent.get(info.id) ?? 0) + dollars);
      },
      knownReset: () => this.knownReset(this.accountOf(info.id)),
      onKey: () => !!this.deps.accounts?.onKey?.(this.accountOf(info.id)),
      onSignIn: (works) => {
        const account = this.accountOf(info.id);
        if (works) this.accountSignedIn(account);
        else this.signInRefused(account);
      },
      onPauseChanged: () => { this.armLimitTimer(); this.fallBack(info.id); },
      agentOff: (provider) => !!this.deps.agentOff?.(provider),
      onCleared: () => this.awaitingTag.add(info.id),
      titler: () => this.deps.titler,
      codeRepo: codeRepoOf,
      codeRepoOfCommand,
      branchAt,
      onAgentTurn: (tokens) => this.recordAgentTurn(info.id, tokens),
      allowedDirectory: (cwd) => resolveAllowedDirectory(cwd, this.roots()),
      saveImage: (image) => saveAttachment(attachmentsFolder(this.deps.config.dataDir), image),
      uploadPath: (id) => uploadPath(uploadsFolder(this.deps.config.dataDir), id),
      copyFile: (file) => copyAttachment(attachmentsFolder(this.deps.config.dataDir), file),
      bundlePage: (page, files) => bundlePage(attachmentsFolder(this.deps.config.dataDir), page, files),
      onAttention: (kind, session) => this.deps.onAttention?.(kind, session),
      onSubagentLeft: (type) => this.deps.onSubagentLeft?.(info.id, type),
      onFiles: (caption, files, result, generated) => this.deps.onFiles?.(info.id, caption, files, result, generated),
      onPage: (page) => this.deps.onPage?.(info.id, page),
      sharedBrowser: () => this.hasSharedBrowser(info.id),
      chrome: () => !!this.launchedBrowsers.get(info.id)?.chrome,
      ...(this.deps.secrets ? { secretNames: () => this.deps.secrets?.store.names(info.id) ?? [] } : {}),
      workers: () => this.workersOf(info.id),
      imageWorkers: () => this.imageWorkersOf(info.id),
      stopWorkers: () => this.workers?.stopSession(info.id),
      ...(this.deps.secrets?.store.lasting ? { inheritedSecrets: () => this.deps.secrets?.store.inherited(info.id) ?? [] } : {}),
      identity: this.deps.identity,
      agentWays: this.deps.agentWays,
      claudeSettings: this.deps.claudeSettings,
      hidden: this.deps.hidden,
      promptSuggestions: this.deps.promptSuggestions,
      peerName: (address) => this.peerName(address),
      nameTaken: (name) => this.takenNames(info.id).has(name.toLowerCase()),
      liveCount: () => this.liveCount(),
      makeRoom: () => this.makeRoom(info.id),
      maxLive: () => this.deps.config.maxLive,
      idleMs: this.deps.config.idleMs,
      now: this.deps.now,
      graceMs: this.deps.graceMs,
      runShell: this.deps.runShell,
      onTurnEnd: (session, how) => this.onTurnEnd(session.id, how),
      onCheckpoint: (turn) => { void this.checkpoint(info.id, turn); },
      onAutoCompactFailed: () => { this.idleCompactPaused = true; },
      runPermissionMs: this.deps.runPermissionMs,
    });
  }

  /** What the other sessions go by, in lower case: their names, their titles and the names their processes run under. */
  private takenNames(except: string): Set<string> {
    return new Set([...this.sessions.values()].flatMap((session) => {
      const other = session.snapshot();
      return other.id === except ? [] : [other.name, session.shownName, session.liveName].flatMap((name) => (name ? [name.toLowerCase()] : []));
    }));
  }

  /** `wanted`, or numbered ("Margot 2") when another session than `except` goes by it, in any case. */
  freeName(wanted: string, except = ''): string {
    const taken = this.takenNames(except);
    for (let count = 1; ; count++) {
      const name = count === 1 ? wanted : `${wanted.slice(0, MAX_NAME - ` ${count}`.length)} ${count}`;
      if (!taken.has(name.toLowerCase())) return name;
    }
  }

  /**
   * Who a SendMessage call writes to, for the thread: a session named by Claude Code ("Margot", "app-d6") as is,
   * one of ours answered at its socket by its name, any other socket as "another session" (st.normalizer.recipientUnknown).
   */
  private peerName(address: string): string {
    const sessions = [...this.sessions.values()];
    if (!address.startsWith('uds:') && !address.startsWith('/')) return sessions.find((session) => session.addressName === address)?.shownName ?? address;
    return sessions.find((session) => session.answersAt(address))?.shownName ?? st.normalizer.recipientUnknown;
  }

  // ── read side ──
  /**
   * Compacts, one at a time, the long conversations left alone for Preferences.idleCompact minutes (asked by
   * `idleCompact`, 0 : never), at their desk or resting. Run every minute.
   */
  compactIdle(minutes: number) {
    const sessions = [...this.sessions.values()];
    if (!minutes || this.stopping || this.idleCompactPaused || sessions.some((session) => session.autoCompacting)) return;
    const now = this.now();
    const due = sessions
      .filter((session) => {
        const info = session.snapshot();
        return providerCan(info.provider, 'compact') && (info.context?.used ?? 0) >= IDLE_COMPACT_MIN_TOKENS && now - info.stateSince >= minutes * 60_000 && !info.compacting;
      })
      .sort((a, b) => a.snapshot().stateSince - b.snapshot().stateSince);
    for (const session of due) {
      try {
        if (session.autoCompact(st.prompt.idleCompact)) return;
      } catch (error) {
        // too many live sessions: the next minute tries again
        this.deps.log(`cannot compact ${session.snapshot().name}`, error);
        return;
      }
    }
  }

  /** Releases the waiting sessions whose process runs another Claude Code than `version`; how many were. */
  releaseOutdated(version: string): number {
    return [...this.sessions.values()].filter((session) => {
      const running = session.snapshot().claudeVersion;
      return running !== undefined && running !== version && session.release();
    }).length;
  }

  /** Tells the running sessions about Claude Code settings changed in Open Space; one that refuses keeps its own. */
  async applySettings(changes: Record<string, unknown>) {
    if (!Object.keys(changes).length) return;
    await Promise.all([...this.sessions.values()].map((session) => session.applySettings(changes).catch((error: unknown) => this.deps.log(`cannot apply the Claude Code settings to ${session.snapshot().name}`, error))));
  }

  list(): SessionInfo[] { return [...this.sessions.values()].map((session) => session.snapshot()); }

  /** What a session spent so far at list prices, 0 for one that is gone. */
  spent(id: string): number { return this.sessions.get(id)?.spentSoFar ?? 0; }

  /** the session has a Claude Code process running */

  /** Whether the session's process was given the shared browser (server/shared-browser.ts). */
  hasSharedBrowser(sessionId: string): boolean { return hasSharedBrowser(this.launchedBrowsers.get(sessionId)?.mcpConfig); }
  getCommands(): SlashCommand[] { return this.commands; }
  getFolderCommands(): Record<string, SlashCommand[]> { return Object.fromEntries(this.folderCommands); }
  getModels(): ModelChoice[] { return this.models; }
  /** The usage the header shows: the default account's. */
  getQuota(): Quota | null { return this.quotaOf(this.deps.defaultAccount?.() ?? MAIN_ACCOUNT); }
  quotaOf(account: string): Quota | null { return account ? this.quotas.get(account) ?? null : this.quota; }

  /**
   * A report replaces the windows it carries and keeps the others until they reset: rate_limit_event has no model's
   * own weekly limit (Fable), only get_usage answers have it. A report without five hours is a plan without them (Max
   * Ultra): the five hours of the plan before go.
   */
  private setQuota(quota: Quota, account = MAIN_ACCOUNT) {
    const now = this.now();
    const windows = quota.windows.filter((window) => window.name !== HIDDEN_WINDOW);
    const kept = (this.quotaOf(account)?.windows ?? []).filter((window) => window.name !== HIDDEN_WINDOW && !windows.some((fresh) => fresh.name === window.name)
      && (quota.fiveHour !== null || window.name !== FIVE_HOUR)
      && (window.resetsAt === null || (window.resetsAt < 1e12 ? window.resetsAt * 1000 : window.resetsAt) > now));
    const merged = { ...quota, windows: [...windows, ...kept], seenAt: now };
    if (account) this.quotas.set(account, merged);
    else this.quota = merged;
    if (account === (this.deps.defaultAccount?.() ?? MAIN_ACCOUNT)) this.deps.broadcast({ t: 'quota', quota: merged });
    this.deps.onAccountQuota?.();
    this.save();
  }

  /**
   * The last usage Claude Code reported, kept across restarts (it is only sent while a session works), unless its
   * five-hour window has reset since, or, on a plan without one, all its windows. resetsAt may be in seconds or milliseconds.
   */
  private storedQuota(raw: unknown): Quota | null {
    if (!isJson(raw) || (typeof raw.fiveHour !== 'number' && raw.fiveHour !== null)) return null;
    const passed = (at: number | null) => at !== null && (at < 1e12 ? at * 1000 : at) <= this.now();
    const resetsAt = typeof raw.resetsAt === 'number' ? raw.resetsAt : null;
    const windows = asArray(raw.windows).flatMap((entry) => (isJson(entry) && typeof entry.name === 'string' && typeof entry.utilization === 'number'
      ? [{ name: entry.name, utilization: entry.utilization, resetsAt: typeof entry.resetsAt === 'number' ? entry.resetsAt : null }] : []));
    if (raw.fiveHour === null ? windows.every((window) => passed(window.resetsAt)) : passed(resetsAt)) return null;
    return { fiveHour: raw.fiveHour, resetsAt, windows, ...(typeof raw.seenAt === 'number' ? { seenAt: raw.seenAt } : {}) };
  }
  /** The folder a session works in, or null when there is no such session. */
  folderOf(id: string): string | null { return this.sessions.get(id)?.snapshot().cwd ?? null; }
  async directories(): Promise<string[]> {
    const directories = listProjectDirectories(this.deps.config.roots);
    const times = await lastConversationTimes(directories, this.deps.home);
    return mostRecentFirst(directories, (directory) => times.get(directory));
  }

  /** What a session changed in its files (see changes.ts). */
  async changes(id: string): Promise<SessionChanges> {
    const { cwd, conversationId, worktree, provider, providerConversations } = this.session(id).snapshot();
    // a session that ran on an agent has its edits in Open Space's log only
    const logged = provider || providerConversations ? loggedFiles((await this.readLog(id, 0)).events, cwd) : [];
    return sessionChanges(cwd, conversationId ?? id, (directory) => resolveAllowedDirectory(directory, this.roots()) !== null, this.deps.home, worktree?.base, logged);
  }

  /** The files a session wrote with its editing tools, for the Git panel (server/git-panel.ts). */
  async written(id: string): Promise<string[]> {
    const { cwd, conversationId, provider, providerConversations } = this.session(id).snapshot();
    return writtenFiles(cwd, conversationId ?? id, this.deps.home, provider || providerConversations ? loggedFiles((await this.readLog(id, 0)).events, cwd) : []);
  }
  /** The commands it ran, which may have changed files too (server/shell-writes.ts). */
  async shellRuns(id: string): Promise<ShellRun[]> {
    const { cwd, conversationId } = this.session(id).snapshot();
    return shellRuns(cwd, conversationId ?? id, this.deps.home);
  }
  allows(directory: string): boolean { return resolveAllowedDirectory(directory, this.roots()) !== null; }
  /** Starts a turn on a prompt of Atrium's own, shown in the thread as `shown`; throws when the session cannot take one now. */
  ask(id: string, prompt: string, shown: string) { this.session(id).instruct(prompt, shown); }
  busyNow(id: string): boolean { return this.sessions.get(id)?.isBusy ?? false; }
  /** Whether the pushes of the session's own shell ask the user first (server/pilot.ts). */
  holdPushes(id: string, on: boolean) { this.sessions.get(id)?.holdPushes(on); }

  /**
   * Keeps what a session's repository holds at the end of turn `turn` (server/checkpoints.ts), and says so in its
   * thread; nothing for a folder outside git, nor for a session whose folder is not trusted or that runs restricted
   * (git would read a repository config that may run code), nor when the settings turn them off. One left out because
   * the modified files are too big is said in the thread; one that fails is only logged: the turn is not the worse for it.
   */
  async checkpoint(id: string, turn: number): Promise<void> {
    const session = this.sessions.get(id);
    if (!session) return;
    const info = session.snapshot();
    if (this.deps.keepCheckpoints?.() === false || !this.checkpointsAllowed(info)) return;
    const cwd = info.cwd;
    const here = () => this.sessions.get(id) === session && session.snapshot().cwd === cwd;
    try {
      const taken = await inTurn(id, () => takeCheckpoint(cwd, id, CHECKPOINT_LIMIT, this.checkpointGuard(), () => this.lastCheckpoint(id)));
      this.toldTooBig.delete(id);
      if (taken && here()) session.recordCheckpoint({ k: 'checkpoint', n: taken.number, turn, files: taken.files }, taken.oldest);
    } catch (error) {
      if (error instanceof CheckpointTooBig) {
        if (here() && !this.toldTooBig.has(id)) session.announce({ k: 'note', text: st.checkpoints.tooBigToKeep(TRACKED_TOTAL_LIMIT / 1024 / 1024) });
        this.toldTooBig.add(id);
        return;
      }
      this.deps.log(`cannot keep a checkpoint of ${session.snapshot().name}`, error);
    }
  }

  /**
   * Brings a session's files back to its checkpoint `checkpoint` (the state just before is kept as a new one, to come
   * back to it, even when the return fails halfway). Throws with the reason for the user.
   */
  private async restoreFiles(id: string, checkpoint: number): Promise<{ before: number; files: number }> {
    const session = this.session(id);
    const info = session.snapshot();
    const { turn } = await this.filesFrom(id, checkpoint);
    const say = ({ before, files }: Restored) => session.recordCheckpoint({ k: 'checkpoint', n: before.number, turn: info.turns, files, undo: turn }, before.oldest);
    try {
      const restored = await inTurn(id, () => restoreCheckpoint(info.cwd, id, checkpoint, CHECKPOINT_LIMIT, this.checkpointGuard()));
      say(restored);
      return { before: restored.before.number, files: restored.files };
    } catch (error) {
      if (!(error instanceof RestoreInterrupted)) throw this.whyNotRestored(error);
      say(error.restored);
      const back = await inTurn(id, () => restoreCheckpoint(info.cwd, id, error.restored.before.number, CHECKPOINT_LIMIT, this.checkpointGuard())).catch(() => null);
      if (!back) throw this.whyNotRestored(error);
      say(back);
      throw new Error(st.checkpoints.undone(error.message), { cause: error });
    }
  }

  /** A checkpoint the files may come back to now; throws with the reason when they may not. */
  private async filesFrom(id: string, checkpoint: number): Promise<{ turn: number }> {
    const info = this.session(id).snapshot();
    if (!this.checkpointsAllowed(info)) throw new Error(st.checkpoints.off);
    const { events } = await this.readLog(id, 0);
    const kept = events.findLast(({ ev }) => ev.k === 'checkpoint' && ev.n === checkpoint);
    if (kept?.ev.k !== 'checkpoint') throw new Error(st.checkpoints.gone);
    const sharing = await this.workedInRepository(id, info.cwd, kept.at);
    if (sharing.length) throw new Error(st.checkpoints.shared(sharing));
    return { turn: kept.ev.turn };
  }

  private whyNotRestored(error: unknown): Error {
    if (error instanceof RestoreInterrupted) return new Error(st.checkpoints.interrupted(error.message));
    if (error instanceof CheckpointTooBig) return new Error(st.checkpoints.tooBig(TRACKED_TOTAL_LIMIT / 1024 / 1024));
    if (error instanceof RestoreBlocked) return new Error(st.checkpoints.notKept(error.paths.slice(0, 3), error.paths.length));
    const reason = error instanceof Error ? error.message : String(error);
    const known: Record<string, string> = { 'checkpoint gone': st.checkpoints.gone, 'checkpoint elsewhere': st.checkpoints.elsewhere, 'not a git repository': st.checkpoints.notRepo, 'checkpoints off': st.checkpoints.off };
    return new Error(known[reason] ?? st.checkpoints.failed(reason));
  }

  private async pointBefore(id: string, before: number): Promise<{ place: ConversationPlace; ask: LoggedEvent; exchanges: number; checkpoint?: number; earlier: LoggedEvent[] }> {
    const info = this.session(id).snapshot();
    const { events } = await this.readLog(id, 0);
    const visible = visibleEvents(events);
    const at = visible.findIndex((logged) => logged.seq === before && isAsk(logged));
    if (at === -1) throw new Error(st.rewind.gone);
    const restarts = ({ ev }: LoggedEvent) => ev.k === 'cleared' || ev.k === 'compact';
    if (visible.slice(at).some(restarts)) throw new Error(st.rewind.compacted);
    const asks = visible.slice(visible.slice(0, at).findLastIndex(restarts) + 1).filter(isAsk);
    const source = info.forkOf ?? info.conversationId ?? info.id;
    const message = await messageBefore(info.cwd, source, asks.map(({ ev }) => (ev.k === 'start' ? ev.text : '')), asks.findIndex(({ seq }) => seq === before), info.forkAt, this.deps.home);
    if (message === undefined) throw new Error(st.rewind.notFound);
    const earlier = visible.slice(0, at);
    const lastEnd = earlier.findLastIndex(({ ev }) => ev.k === 'end');
    const first = lastEnd === -1 || earlier.slice(lastEnd).some(({ ev }) => ev.k === 'forked');
    const kept = first
      ? visible.find(({ ev }) => ev.k === 'checkpoint' && ev.turn === 0 && ev.undo === undefined)
      : earlier.slice(lastEnd).find(({ ev }) => ev.k === 'checkpoint' && ev.undo === undefined);
    return {
      place: { conversationId: randomUUID(), resumable: false, ...(message === null ? {} : { forkOf: source, forkAt: message }) },
      ask: visible[at], exchanges: visible.slice(at).filter(isAsk).length, earlier,
      ...(kept?.ev.k === 'checkpoint' ? { checkpoint: kept.ev.n } : {}),
    };
  }

  private async whileStill<T>(id: string, work: (session: Session) => Promise<T>): Promise<T> {
    const session = this.session(id);
    const info = session.snapshot();
    this.requireCan(id, 'duplicate');
    if (info.team) throw new Error(st.rewind.team);
    if (!session.restorable) throw new Error(st.checkpoints.working(info.name));
    session.hold();
    try {
      return await work(session);
    } finally {
      session.finishPreparing(true);
      this.save();
    }
  }

  async previewRewind(id: string, before: number): Promise<{ exchanges: number; files: string[] | null; why?: string }> {
    const { exchanges, checkpoint } = await this.pointBefore(id, before);
    if (checkpoint === undefined) return { exchanges, files: null, why: st.rewind.noFiles };
    try {
      await this.filesFrom(id, checkpoint);
    } catch (error) {
      return { exchanges, files: null, why: error instanceof Error ? error.message : String(error) };
    }
    const { cwd } = this.session(id).snapshot();
    return inTurn(id, () => previewCheckpoint(cwd, id, checkpoint, this.checkpointGuard()))
      .then((files) => ({ exchanges, files }), (error: unknown) => ({ exchanges, files: null, why: this.whyNotRestored(error).message }));
  }

  /** Back before the message `before`, in a conversation of its own: the one it leaves stays whole, for undoRewind. */
  rewind(id: string, before: number, files: boolean): Promise<void> {
    return this.whileStill(id, async (session) => {
      const { place, exchanges, checkpoint } = await this.pointBefore(id, before);
      if (files && checkpoint === undefined) throw new Error(st.rewind.noFiles);
      const restored = files && checkpoint !== undefined ? await this.restoreFiles(id, checkpoint) : undefined;
      await session.stopForMove(st.sessions.stopped.rewound);
      session.goBack(before, place, exchanges, restored);
    });
  }

  undoRewind(id: string): Promise<void> {
    return this.whileStill(id, async (session) => {
      const rewound = session.snapshot().rewound;
      if (!rewound) throw new Error(st.rewind.gone);
      if (rewound.checkpoint !== undefined) await this.restoreFiles(id, rewound.checkpoint);
      await session.stopForMove(st.sessions.stopped.rewound);
      session.undoBack();
    });
  }

  private async filesIfPossible(session: Session, checkpoint: number | undefined): Promise<{ before: number; files: number } | undefined> {
    if (checkpoint === undefined) return undefined;
    return this.restoreFiles(session.id, checkpoint).catch((error: unknown) => {
      session.announce({ k: 'note', text: st.rewind.filesStay(error instanceof Error ? error.message : String(error)) });
      return undefined;
    });
  }

  /** What the user asked in the conversation as it stands, each with the `seq` a fork or a rewind names it by. */
  async messagesOf(id: string): Promise<{ seq: number; at: number; text: string }[]> {
    const { events } = await this.readLog(id, 0);
    return visibleEvents(events).filter(isAsk).map(({ seq, at, ev }) => ({ seq, at, text: ev.k === 'start' ? ev.text : '' }));
  }

  retry(id: string, model?: string): Promise<void> {
    return this.whileStill(id, async (session) => {
      const { events } = await this.readLog(id, 0);
      const last = visibleEvents(events).findLast(isAsk);
      if (!last) throw new Error(st.rewind.gone);
      const { place, checkpoint } = await this.pointBefore(id, last.seq);
      const restored = await this.filesIfPossible(session, checkpoint);
      await session.stopForMove(st.sessions.stopped.rewound);
      const ask = last as LoggedEvent & { ev: { k: 'start' } };
      const images = (ask.ev.images ?? []).flatMap((name) => keptImage(attachmentsFolder(this.deps.config.dataDir), name) ?? []);
      session.askAgain(ask, place, images, restored, model);
    });
  }

  showVersion(id: string, version: number): Promise<void> {
    return this.whileStill(id, async (session) => {
      const versions = session.snapshot().versions;
      const target = versions?.list[version];
      if (!target || version === versions.shown) return;
      const restored = await this.filesIfPossible(session, target.checkpoint);
      await session.stopForMove(st.sessions.stopped.rewound);
      session.showVersion(version, restored);
    });
  }

  /** Whether git may run for a session's checkpoints: its folder trusted, and no restriction of a trigger on it. */
  private checkpointsAllowed(info: SessionInfo): boolean {
    return !info.untrusted && this.sessionTrusted(info) && !info.restrict;
  }

  /** Where checkpoints are never kept: a repository that is the home folder, or that holds Atrium's data folder. */
  private checkpointGuard(): CheckpointGuard {
    return { home: this.deps.home ?? os.homedir(), dataDir: this.deps.config.dataDir };
  }

  /** The names of the other sessions at work in the same repository as `cwd`, or that worked in it since `since`. */
  private async workedInRepository(id: string, cwd: string, since: number): Promise<string[]> {
    const top = await repositoryOf(cwd);
    if (!top) return [];
    const names: string[] = [];
    for (const session of this.sessions.values()) {
      const other = session.snapshot();
      if (other.id === id || (other.cwd !== top && !other.cwd.startsWith(top + path.sep))) continue;
      const worked = session.isBusy || (this.logs.get(other.id)?.inMemory.some(({ at, ev }) => at > since && (ev.k === 'start' || ev.k === 'end')) ?? false);
      if (worked && await repositoryOf(other.cwd) === top) names.push(other.name);
    }
    return names;
  }

  /** The highest checkpoint number a session's thread names: one switched off then resumed goes on past its old ones. */
  private async lastCheckpoint(id: string): Promise<number> {
    const { events } = await this.readLog(id, 0);
    return events.reduce((highest, { ev }) => (ev.k === 'checkpoint' ? Math.max(highest, ev.n) : highest), 0);
  }

  /** The Claude Code conversations of an allowed folder that are not open here yet; with `query`, those that contain its words. */
  async conversations(directory: string, query?: string, signal?: AbortSignal): Promise<Conversation[]> {
    const cwd = resolveAllowedDirectory(directory, this.roots());
    if (!cwd) throw new Error(st.sessions.outsideRoots);
    const open = new Set([...this.sessions.values()].flatMap((session) => [session.conversationId, ...(session.snapshot().leftConversations ?? [])]));
    const [found, archived] = await Promise.all([
      query ? searchConversations(cwd, query, open, this.deps.home, this.conversationTags.all(), { signal }) : listConversations(cwd, open, this.deps.home),
      desktopArchived(this.deps.home).catch(() => new Set<string>()),
    ]);
    return found.map((conversation) => {
      const tags = this.conversationTags.get(conversation.id);
      const title = this.conversationTags.title(conversation.id);
      return { ...conversation, ...(title ? { title, name: undefined } : {}), ...(tags ? { tags } : {}), ...(archived.has(conversation.id) ? { archived: true } : {}) };
    });
  }

  private session(id: string): Session {
    const session = this.sessions.get(id);
    if (!session) throw new Error(st.sessions.notFound);
    return session;
  }

  // ── side questions (/btw) ──
  /**
   * Asks a side question about a session's conversation; one at a time per session, a new one replaces the last. A reply
   * (`follow`) to the one answered is asked with the exchange so far: each side question is a fork that remembers none.
   */
  aside(id: string, question: string, follow = false) {
    this.requireCan(id, 'aside');
    const info = this.session(id).snapshot();
    if (!this.deps.askAside) throw new Error(st.sessions.claudeMissing);
    const cwd = resolveAllowedDirectory(info.cwd, this.roots());
    if (!cwd) throw new Error(st.sessions.folderGone);
    const last = this.asides.get(id);
    last?.stop();
    const earlier = follow && last && last.aside.state === 'answered' ? [...(last.aside.earlier ?? []), { question: last.aside.question, answer: last.aside.answer }] : [];
    const entry = { aside: { question, answer: '', state: 'asking', ...(earlier.length ? { earlier } : {}) } as Aside, stop: () => {} };
    this.asides.set(id, entry);
    const publish = () => { if (this.asides.get(id) === entry) this.deps.broadcast({ t: 'aside', sessionId: id, aside: entry.aside }); };
    let timer: NodeJS.Timeout | null = null;
    const running = this.deps.askAside({ cwd, sessionId: info.conversationId ?? id, resume: info.resumable, model: info.model, untrusted: info.untrusted, question: earlier.length ? st.prompt.asideReply(earlier, question) : question }, {
      onText: (text) => { entry.aside = { ...entry.aside, answer: text }; timer ??= setTimeout(() => { timer = null; publish(); }, ASIDE_EVERY_MS); },
      onEnd: ({ ok, text }) => {
        if (timer) clearTimeout(timer);
        entry.aside = { ...entry.aside, answer: text, state: ok ? 'answered' : 'failed' };
        entry.stop = () => {};
        publish();
      },
    });
    if (entry.aside.state === 'asking') entry.stop = running.stop;
    publish();
  }

  /** Puts a side question away, withdrawing it if it is still asked. */
  closeAside(id: string) {
    const entry = this.asides.get(id);
    if (!entry) return;
    this.asides.delete(id);
    entry.stop();
    this.deps.broadcast({ t: 'aside', sessionId: id, aside: null });
  }

  /** What a client missed: the events after `after`. */
  logSince(id: string, after: number): { events: LoggedEvent[]; truncated: boolean } {
    return this.logs.get(id)?.since(after) ?? { events: [], truncated: false };
  }

  async readLog(id: string, after: number): Promise<{ events: LoggedEvent[]; truncated: boolean }> {
    return await this.logs.get(id)?.read(after, this.now()) ?? { events: [], truncated: false };
  }

  /** The name other Claude Code sessions reach a session by (SendMessage "to"), when it is not its `name`: its title, or the name its live process was launched under. */
  address(id: string): string | undefined { return this.sessions.get(id)?.otherAddress; }

  lastSaid(id: string): string {
    const said = this.logs.get(id)?.inMemory;
    const last = said && visibleEvents(said).findLast(({ ev }) => ev.k === 'say' && ev.who === 'chef');
    return last?.ev.k === 'say' ? last.ev.text : '';
  }

  private releaseIdleLogs() {
    const now = this.now();
    for (const [id, log] of this.logs) {
      if (this.sessions.get(id)?.snapshot().state === 'closed' && now - log.usedAt > LOG_IDLE_MS) log.release();
    }
  }

  /** The threads of every session (what is in memory) searched for `query`. */
  search(query: string): SearchHit[] {
    return searchSessions([...this.logs].map(([id, log]): [string, readonly LoggedEvent[]] => [id, visibleEvents(log.inMemory)]), query);
  }

  // ── commands ──
  private setCommandNames(names: string[]) {
    if (!names.length) return;
    this.commandNames = names;
    this.refreshCommands();
  }

  private setCommandDetails(details: SlashCommand[]) {
    this.commandDetails = new Map(details.map((command) => [command.name, { ...command, description: command.description?.slice(0, MAX_COMMAND_DESCRIPTION) }]));
    this.refreshCommands();
  }

  /** The init message is the authority on which commands exist; commands_changed only adds descriptions. */
  private refreshCommands() {
    const next = this.commandNames.length
      ? this.commandNames.map((name) => this.commandDetails.get(name) ?? { name })
      : [...this.commandDetails.values()];
    if (JSON.stringify(next) === JSON.stringify(this.commands)) return;
    this.commands = next;
    this.deps.broadcast({ t: 'commands', commands: next });
    this.save();
  }

  /**
   * The commands of no folder in particular (from the home folder, with the user's settings only), then those of each
   * session folder, one after the other: a probe is a short claude process.
   */
  private async probeAll() {
    if (!this.deps.probeCatalog) return;
    await this.probeFolder(os.homedir(), true, true);
    const folders = new Map([...this.sessions.values()].map((session) => [session.snapshot().cwd, !!session.snapshot().untrusted]));
    for (const [cwd, untrusted] of folders) await this.probeFolder(cwd, untrusted);
  }

  /** Probes a folder unless it is being probed already; `global`: its commands become the commands of no folder. */
  private probeFolder(cwd: string, untrusted: boolean, global = false): Promise<void> {
    const probe = this.deps.probeCatalog;
    const running = this.probes.get(cwd);
    if (!probe || running) return running ?? Promise.resolve();
    const done = probe(cwd, untrusted).then(({ commands, models }) => {
      if (models.length && JSON.stringify(models) !== JSON.stringify(this.models)) {
        this.models = models;
        this.deps.broadcast({ t: 'models', models });
      }
      if (global) {
        this.commands = commands;
        this.deps.broadcast({ t: 'commands', commands });
        this.save();
      } else if (JSON.stringify(commands) !== JSON.stringify(this.folderCommands.get(cwd))) {
        this.folderCommands.set(cwd, commands);
        this.deps.broadcast({ t: 'folderCommands', cwd, commands });
      }
    }).catch((error) => this.deps.log(`cannot probe the commands of ${cwd}`, error)).finally(() => this.probes.delete(cwd));
    this.probes.set(cwd, done);
    return done;
  }

  /** The agent a new session runs on instead of Claude: one asked for that is ready, in a trusted folder, for a conversation of its own that no run or pipeline starts. */
  private startProvider(options: SessionOptions, started: { trigger?: TriggerTag; team?: TeamTag }, untrusted: boolean): WorkerCli | undefined {
    const { provider } = options;
    if (!provider || provider === 'claude' || untrusted || options.resumeId || started.trigger || started.team || !this.deps.spawnAcpProcess) return undefined;
    return (this.deps.agentsReady?.() ?? []).includes(provider) ? provider : undefined;
  }

  /** Whether a folder may run with its own settings: it runs no code, or the user trusted it (here or in Claude Code). */
  private folderTrusted(cwd: string, code = folderCode(cwd)): boolean {
    return !runsCode(code) || trustedInClaudeCode(cwd, this.deps.home) || this.trusted.has(cwd);
  }

  /** The folder of a session whose code may be run for it: one still trusted now, not only when it started. */
  codeFolder(id: string): string | null {
    const info = this.sessions.get(id)?.snapshot();
    return info && !info.untrusted && this.sessionTrusted(info) ? info.cwd : null;
  }

  private sessionTrusted(info: Pick<SessionInfo, 'cwd' | 'worktree'>): boolean {
    if (this.folderTrusted(info.cwd)) return true;
    const home = info.worktree?.home;
    return !!home && this.folderTrusted(home) && codeOf(info.cwd) === codeOf(home);
  }

  /** The folders a session may run in: the user's, and Open Space's own. */
  private roots(): string[] {
    const allowed = [...this.deps.config.roots, ...(this.deps.config.ownRoots ?? [])];
    // a worktree made while the user kept them in another folder: its session goes on there
    const elsewhere = [...this.sessions.values()].flatMap((session) => {
      const worktree = session.isolatedIn;
      return worktree && !allowed.some((root) => isInside(worktree.root, root)) && allowed.some((root) => isInside(worktree.mainRoot, root)) ? [worktree.root] : [];
    });
    return [...allowed, ...elsewhere];
  }

  // ── commands from clients ──
  /**
   * A new session. `started`: what only the server sets, for a session a trigger starts (server/triggers.ts): the
   * trigger it comes from, the role it runs as, and Remote Control turned on whatever the settings say.
   */
  async create(options: SessionOptions, started: { trigger?: TriggerTag; team?: TeamTag; role?: string; allowedTools?: string[]; restrict?: TriggerRestrict; remote?: boolean; caps?: { cost: number; minutes: number }; accountsBrowser?: AccountsBrowser; spawned?: boolean; spawnedBy?: string; afterwards?: SpawnedPolicy; provider?: WorkerCli; fromRun?: boolean } = {}): Promise<SessionInfo> {
    if (this.stopping) throw new Error(st.sessions.stoppingNoCreate);
    const cwd = resolveAllowedDirectory(options.cwd, this.roots());
    if (!cwd) throw new Error(st.sessions.outsideRoots);
    // a folder running code of its own (hooks, MCP servers, settings) needs the user's word once (see trust.ts)
    const code = folderCode(cwd);
    const trusted = this.folderTrusted(cwd, code);
    if (!trusted && !options.trust) throw new TrustNeeded(cwd, code);
    if (!trusted && options.trust === 'folder') await this.trusted.add(cwd);
    const provider = this.startProvider(options, started, !trusted && options.trust === 'restricted');
    // without Claude Code only an agent can run a session
    if (!this.deps.spawnProcess && !provider && !started.provider) throw new Error(st.sessions.claudeMissing);
    if (options.resumeId && this.sessions.has(options.resumeId)) throw new Error(st.sessions.alreadyOpen);
    const taken = new Set([...this.sessions.values()].map((session) => session.snapshot().name));
    // one of Claude Desktop's, kept under the key of a worktree of the folder: its custom title is not a name
    const resumeId = options.resumeId;
    const borrowedFrom = resumeId && !options.isolate ? await worktreeTranscript(cwd, resumeId, this.deps.home) : null;
    // a resumed conversation keeps the name its session had, unless someone else was asked for or took it since
    const former = resumeId && !borrowedFrom && !options.name?.trim() ? await lastName(cwd, resumeId, this.deps.home) : null;
    const formerName = former && !this.takenNames('').has(former.toLowerCase()) ? former.slice(0, MAX_NAME) : null;
    const asked = options.name?.trim().slice(0, MAX_NAME);
    const name = (asked && this.freeName(asked)) || formerName || pickSessionName(taken);
    // a resumed conversation keeps its id: the session goes on with it through --resume
    const info = newSessionInfo({ id: options.resumeId ?? randomUUID(), name, cwd, model: options.model ?? '', permissionMode: options.permissionMode ?? DEFAULT_PERMISSION_MODE }, this.now());
    if (options.name?.trim() || (formerName && !isNumberedName(formerName))) info.named = true;
    if (options.resumeId) info.resumable = true;
    if (formerName) info.introducedAs = formerName;
    const formerTags = resumeId && this.conversationTags.get(resumeId);
    if (formerTags) info.tags = [...formerTags];
    const formerTitle = resumeId && this.conversationTags.title(resumeId);
    const found = resumeId ? (await listConversations(cwd, new Set(), this.deps.home)).find((conversation) => conversation.id === resumeId) : undefined;
    if (formerTitle) info.title = formerTitle;
    else if (found && !info.named) info.title = (found.preview.startsWith(found.title) ? draftTitle(found.title) : found.title) || undefined;
    // switched off, its session left its thread aside (see forget): it comes back whole
    const restored = options.resumeId ? await rename(this.switchedOffLog(options.resumeId), path.join(this.logsDir, `${options.resumeId}.jsonl`)).then(() => true, () => false) : false;
    if (options.effort) info.effort = options.effort;
    if (options.ultracode) info.ultracode = true;
    if (options.fastMode) info.fastMode = true;
    if (!trusted && options.trust === 'restricted') info.untrusted = true;
    if (provider) info.provider = provider;
    // a run or a pipeline's agent named on an agent works there or not at all: never on Claude instead, without a word
    if (started.provider) {
      const refused = info.untrusted ? st.sessions.agentUntrusted(agentLabel(started.provider)) : this.agentRefused(started.provider);
      if (refused) throw new Error(refused);
      info.provider = started.provider;
    }
    if (info.provider) {
      // ultracode is Claude Code's alone; an effort and fast mode go to the agent's options of those kinds, when it has them (acp-session.ts)
      info.ultracode = undefined;
      if (options.providerModel) info.providerModels = { [info.provider]: options.providerModel };
      if (options.providerOptions) info.providerOptions = { [info.provider]: options.providerOptions };
    }
    // the project of its keys (server/vault.ts), read now from the folder the user chose and kept: never read again from
    // files its agent could write (one naming another repository); its worktrees are of the same repository
    info.project = projectOf(cwd);
    if (started.spawned) info.spawned = true;
    if (started.spawnedBy) info.spawnedBy = started.spawnedBy;
    if (started.fromRun) info.fromRun = true;
    if (started.spawnedBy && info.provider) info.strictModes = true;
    if (started.afterwards === 'close' || started.afterwards === 'hide') info.restWhenDone = true;
    if (started.afterwards === 'hide') info.hidden = true;
    if (started.trigger) info.trigger = started.trigger;
    if (started.team) info.team = started.team;
    if (options.agent) info.agent = options.agent;
    if (started.role) info.role = started.role;
    if (started.allowedTools?.length) info.allowedTools = [...started.allowedTools];
    if (started.restrict && isRestricted(started.restrict)) info.restrict = started.restrict;
    if (started.accountsBrowser && started.accountsBrowser !== (this.deps.accountsBrowser?.() ?? 'shared')) info.accountsBrowser = started.accountsBrowser;
    const preferred = this.deps.defaultAccount?.() ?? MAIN_ACCOUNT;
    const account = options.account ?? (this.full(preferred) && this.deps.accountFallback?.() ? this.spareAccount(preferred) ?? preferred : preferred);
    if (account && this.deps.accounts?.has(account)) info.account = account;
    const log = await this.openLog(info.id);
    const session = this.createSession(info, log);
    if (started.caps) session.limit(started.caps);
    this.logs.set(info.id, log);
    this.sessions.set(info.id, session);
    if (!options.resumeId) this.awaitingTag.add(info.id);
    this.deps.broadcast({ t: 'session', session: session.snapshot() });
    this.save();
    if (!this.folderCommands.has(cwd)) void this.probeFolder(cwd, !!info.untrusted);
    if (info.untrusted && !info.provider && isWorkerCli(options.provider)) session.announce({ k: 'note', text: st.sessions.agentUntrustedStart(agentLabel(options.provider)) });
    if (options.resumeId) {
      session.showHistory(info.title ?? found?.title ?? st.sessions.untitledConversation, restored ? [] : await lastExchanges(cwd, options.resumeId, 8, this.deps.home));
      // its prompt cache as the conversation left it: the first message tells whether it expired meanwhile
      const { cache } = await lastUse(cwd, options.resumeId, this.deps.home);
      if (cache) session.recallCache(cache);
    }
    // on a branch of its own: the worktree is made while the first message waits in the queue; a conversation that
    // was switched off with its branch kept gets that branch's worktree back
    const repo = options.isolate || options.resumeId ? await folderRepo(cwd).catch(() => null) : null;
    const kept = options.resumeId && repo ? await keptBranchOf(repo.root, options.resumeId).catch(() => null) : null;
    // Claude Desktop's goes on in its worktree, or on its branch in a folder made again; else in the main folder, its
    // transcripts copied where --resume looks for them
    const borrowed = resumeId && borrowedFrom && repo && !kept ? await borrowedPlace(repo.root, borrowedFrom, resumeId, this.deps.home).catch(() => null) : null;
    // it merges back into the branch its Desktop session started from (dev, say), when that one is still there
    const source = resumeId && borrowed && repo ? await desktopSourceBranch(resumeId, this.deps.home).catch(() => '') : '';
    const desktopBase = source && repo?.branches.includes(source) ? source : undefined;
    if (resumeId && borrowedFrom && !borrowed?.root) {
      await importConversation(cwd, resumeId, this.deps.home).catch((error) => this.deps.log(`cannot copy the conversation ${resumeId}`, error));
    }
    if (options.isolate || kept || borrowed) session.startPreparing(st.worktree.preparing);
    if (options.text?.trim() || options.images?.length || options.files?.length) {
      try {
        session.send(options.text ?? '', options.images, options.files);
        this.tagFromFirstMessage(session, options.text ?? '');
      } catch (error) {
        await this.forget(info.id);
        throw error;
      }
    }
    // only once its first message is taken: the page that asked reads its id as « started » and lets go of what was typed
    if (options.ref) session.askedBy(options.ref);
    // Remote Control needs the process, which waits for the worktree; there is none on another agent
    const remote = () => (info.provider ? undefined : started.remote ? this.remoteOn(session) : this.remoteByDefault(session));
    if (kept && repo) void this.reviveWorktree(info.id, repo, kept.branch, kept.note.base).then(remote);
    else if (borrowed?.root && repo) void this.borrowWorktree(info.id, repo, borrowed.root, borrowed.branch, desktopBase).then(remote);
    else if (borrowed && repo) void this.reviveWorktree(info.id, repo, borrowed.branch, desktopBase).then(remote);
    else if (options.isolate) void this.prepareWorktree(info.id, cwd, repo, options.isolate.base, options.text ?? '').then(remote);
    else remote();
    return session.snapshot();
  }

  /** A trigger's run in Remote Control, so that it can be followed and answered from the phone. */
  private remoteOn(session: Session) {
    if (!this.sessions.has(session.snapshot().id)) return;
    session.setRemote(true).catch((error) => this.deps.log(`cannot turn Remote Control on for ${session.snapshot().name}`, error));
  }

  /**
   * Room for one more process, at the limit: the session waiting the longest for a message lets its process go (it
   * resumes its conversation on the next one). One at work, asking something or keeping its process is left alone.
   */
  private makeRoom(starting: string): boolean {
    const waiting = [...this.sessions.values()].filter((session) => session.alive && !session.leaving && session.snapshot().id !== starting);
    waiting.sort((a, b) => a.snapshot().stateSince - b.snapshot().stateSince);
    return waiting.some((session) => session.release(st.sessions.stopped.forRoom));
  }

  /** Atrium stops: nothing more leaves its queue, what is sent now is kept there for the next start. */
  holdQueue(id: string) { this.sessions.get(id)?.hold(); }

  liveCount() {
    return [...this.sessions.values()].filter((session) => session.alive && !session.leaving).length;
  }

  /**
   * Its state, null when it is gone. Pipelines and triggers ask it for many sessions every two seconds: list() copies
   * every session at each call.
   */
  stateOf(id: string): SessionInfo['state'] | null { return this.sessions.get(id)?.state ?? null; }

  /** A message sent to it now would start a process: it has none, and nothing else holds its queue (folder being made, usage limit). */
  sleeps(id: string): boolean {
    const session = this.sessions.get(id);
    return !!session && !session.alive && !session.isPreparing && !session.paused;
  }

  /**
   * How many more processes may start now (server/seats.ts): when fewer than `wanted`, the sessions waiting the longest
   * for a message let theirs go first, as makeRoom does for one.
   */
  roomFor(wanted: number): number {
    return this.roomUnder(this.deps.config.maxLive, wanted);
  }

  /**
   * roomFor for the runs and pipeline agents, which stop short of the places kept for the user. When the user's own
   * sessions hold so many that letting idle ones go would still leave no place, none is let go.
   */
  sharedRoomFor(wanted: number): number {
    const max = sharedPlaces(this.deps.config.maxLive);
    const excess = this.liveCount() + wanted - max;
    const idle = [...this.sessions.values()].filter((session) => !session.leaving && session.releasable()).length;
    // with fewer idle than the excess, a place may still come out of it when several were asked for
    return excess - idle >= wanted ? max - this.liveCount() : this.roomUnder(max, wanted);
  }

  private roomUnder(max: number, wanted: number): number {
    let freed = true;
    while (freed && max - this.liveCount() < wanted) freed = this.makeRoom('');
    return max - this.liveCount();
  }

  /** A new session in Remote Control when the settings say so; past the slots it keeps free, it stays off (its button still turns it on). */
  private remoteByDefault(session: Session) {
    if (!this.deps.remoteByDefault?.() || !this.sessions.has(session.snapshot().id)) return;
    const others = [...this.sessions.values()].filter((other) => other !== session && other.alive).length;
    if (others + 1 > this.deps.config.maxLive - REMOTE_FREE_SLOTS) return;
    session.setRemote(true).catch((error) => this.deps.log(`cannot turn Remote Control on for ${session.snapshot().name}`, error));
  }

  private worktreeChoices() {
    const { branchPrefix: prefix, worktreesFolder: folder } = this.deps.worktrees?.() ?? DEFAULT_APP_PREFERENCES;
    return { prefix, folder };
  }

  /** Runs the user's own command for this repository in one of its worktrees; what went wrong, or null. */
  private async runProjectScript(which: keyof ProjectScripts, mainRoot: string, root: string, branch: string): Promise<string | null> {
    const command = this.projectScript(which, mainRoot);
    if (!command || !this.deps.runShell || !existsSync(root)) return null;
    const result = await this.deps.runShell(command, root, undefined, { timeoutMs: SCRIPT_LIMITS_MS[which], env: { ATRIUM_MAIN_ROOT: mainRoot, ATRIUM_WORKTREE: root, ATRIUM_BRANCH: branch } });
    if (result.code === 0) return null;
    return (result.timedOut ? st.worktree.scriptTimedOut : result.output.trim().split('\n').slice(-3).join('\n').slice(-300)) || `exit ${result.code}`;
  }

  private projectScript(which: keyof ProjectScripts, mainRoot: string) {
    const scripts = this.deps.worktrees?.().projectScripts ?? {};
    return Object.entries(scripts).find(([project]) => projectOf(project) === projectOf(mainRoot))?.[1][which].trim() ?? '';
  }

  private async archiveWorktree(mainRoot: string, root: string, branch: string) {
    const failure = await this.runProjectScript('archive', mainRoot, root, branch);
    if (failure) this.deps.log(`the archive script failed in ${root}: ${failure}`);
  }

  /**
   * Removes the worktrees Atrium made that nothing needs any more: untouched for the days the user chose, nothing
   * uncommitted, and all their commits already in the base. Any doubt keeps them.
   */
  async cleanOldWorktrees(now = Date.now()): Promise<number> {
    const days = this.deps.worktrees?.().cleanWorktreesDays ?? 0;
    if (!days) return 0;
    const old = now - days * 86_400_000;
    const mainRoots = new Set([...this.sessions.values()].map((session) => session.snapshot()).map((info) => info.worktree?.mainRoot ?? projectOf(info.cwd)));
    let removed = 0;
    for (const mainRoot of mainRoots) {
      if (!resolveAllowedDirectory(mainRoot, this.roots())) continue;
      for (const row of await listBranches(mainRoot).catch(() => [] as BranchRow[])) {
        if (!row.folder || row.claude || row.inUse || row.dirty || !row.base || row.at > old || await worktreeMadeAt(row.folder) > old) continue;
        const session = this.sessionOn(mainRoot, row);
        if (session && (session.snapshot().stateSince > old || session.snapshot().worktree?.borrowed)) continue;
        if (!row.merged && !await isAbsorbed(mainRoot, row.base, row.head)) continue;
        if (await checkOnBranch(row.folder, row.branch).then(() => false, () => true)) continue;
        if (!(await this.cleanBranches(mainRoot, [{ branch: row.branch, folder: row.folder, head: row.head, dirty: 0 }])).length) removed++;
      }
    }
    return removed;
  }

  // ── worktrees: a branch and a folder of its own per session (server/worktrees.ts) ──
  /** Makes the worktree of a new isolated session, then lets its first message go; on failure it stays in the main checkout, its message queued. */
  private async prepareWorktree(id: string, cwd: string, repo: Omit<FolderRepo, 'merged'> | null, asked: string | undefined, about: string) {
    const session = this.sessions.get(id);
    if (!session) return;
    const info = session.snapshot();
    try {
      if (!repo) throw new Error(st.worktree.notRepo);
      this.checkRepoAllowed(repo);
      const base = asked || repo.branch;
      if (!base) throw new Error(repo.branches.length ? st.worktree.noBase : st.worktree.noCommit);
      if (!repo.branches.includes(base)) throw new Error(st.worktree.unknownBase(base));
      const made = await createWorktree({ mainRoot: repo.root, name: info.name, about: info.tags?.[0] || about, base, note: { name: info.name, sub: repo.sub, conversation: info.id }, ...this.worktreeChoices() });
      await this.settleWorktree(session, repo, made.root, made.branch, base, cwd);
    } catch (error) {
      session.announce({ k: 'note', text: st.worktree.prepareFailed(error instanceof Error ? error.message : String(error), path.basename(cwd)) });
      session.finishPreparing(false);
    }
  }

  /** A kept branch resumed: its worktree again, and the conversation moved there. */
  private async reviveWorktree(id: string, repo: Omit<FolderRepo, 'merged'>, branch: string, base: string | undefined) {
    const session = this.sessions.get(id);
    if (!session) return;
    const info = session.snapshot();
    try {
      this.checkRepoAllowed(repo);
      const root = await recreateWorktree(repo.root, branch, this.worktreeChoices().folder);
      session.announce({ k: 'note', text: st.worktree.revived(branch) });
      await this.settleWorktree(session, repo, root, branch, base || repo.branch, info.cwd);
    } catch (error) {
      session.announce({ k: 'note', text: st.worktree.prepareFailed(error instanceof Error ? error.message : String(error), path.basename(info.cwd)) });
      session.finishPreparing(false);
    }
  }

  /**
   * A Claude Desktop conversation goes on in its own worktree, put away like one of Open Space's (merged, kept, thrown
   * away): the page says first that it goes from Desktop too.
   */
  private async borrowWorktree(id: string, repo: Omit<FolderRepo, 'merged'>, root: string, branch: string, base: string | undefined) {
    const session = this.sessions.get(id);
    if (!session) return;
    const info = session.snapshot();
    try {
      this.checkRepoAllowed(repo);
      session.announce({ k: 'note', text: st.worktree.borrowed(branch) });
      await this.settleWorktree(session, repo, root, branch, base || repo.branch || branch, info.cwd, true);
    } catch (error) {
      // it goes on in the main folder, where --resume needs its transcripts
      await importConversation(info.cwd, info.id, this.deps.home).catch(() => {});
      session.announce({ k: 'note', text: st.worktree.prepareFailed(error instanceof Error ? error.message : String(error), path.basename(info.cwd)) });
      session.finishPreparing(false);
    }
  }

  /** A worktree goes where the repository is: outside the allowed folders, no process could start there. */
  private checkRepoAllowed(repo: Pick<FolderRepo, 'root'>) {
    if (!resolveAllowedDirectory(repo.root, this.roots())) throw new Error(st.worktree.outsideRoots(repo.root));
  }

  /**
   * The worktree is there: what git does not carry is copied, the session moves in, and its queue leaves. `borrowed`:
   * another tool's worktree (Claude Desktop's), which has what it needs and keeps its conversation where it is.
   */
  private async settleWorktree(session: Session, repo: Omit<FolderRepo, 'merged'>, root: string, branch: string, base: string, home: string, borrowed = false) {
    const copied = borrowed ? { copied: 0, failed: 0 } : await copyIncluded(repo.root, root).catch(() => ({ copied: 0, failed: 1 }));
    if (this.sessions.get(session.id) !== session && borrowed) return;
    // switched off while its folder was made: the folder goes, and the branch too when it holds nothing of its own
    if (this.sessions.get(session.id) !== session) {
      await this.putAwayUnused(repo.root, root, branch, base);
      return;
    }
    if (copied.failed) session.announce({ k: 'note', text: st.worktree.notCopied });
    const setup = borrowed ? '' : this.projectScript('setup', repo.root);
    if (setup) {
      session.announce({ k: 'note', text: st.worktree.settingUp(setup.split('\n')[0]!.slice(0, 80)) });
      const failure = await this.runProjectScript('setup', repo.root, root, branch);
      if (failure) session.announce({ k: 'note', text: st.worktree.setupFailed(failure) });
      if (this.sessions.get(session.id) !== session) {
        await this.putAwayUnused(repo.root, root, branch, base);
        return;
      }
    }
    const worktree: WorktreeInfo = { branch, base, root, mainRoot: repo.root, home, canPr: await canOpenPullRequest(repo.root).catch(() => false), ...(borrowed ? { borrowed: true as const } : {}) };
    const inside = path.join(root, repo.sub);
    const cwd = existsSync(inside) ? inside : root;
    // the user agreed to what the main folder runs (trust.ts), not to hooks, MCP servers or settings only the branch has
    const info = session.snapshot();
    if (!info.untrusted && runsCode(folderCode(cwd)) && codeOf(cwd) !== codeOf(home) && !this.trusted.has(cwd) && !trustedInClaudeCode(cwd, this.deps.home)) {
      session.restrict();
      session.announce({ k: 'note', text: st.worktree.restricted });
    }
    // a conversation that goes on (resumed) is looked for by its folder: its transcripts follow it
    if (info.resumable && !borrowed) await moveConversation(info.cwd, cwd, this.conversationIds(info), this.deps.home).catch((error) => this.deps.log(`cannot move the conversation of ${info.name}`, error));
    session.relocate(cwd, worktree);
    session.finishPreparing(true);
    if (!this.folderCommands.has(session.snapshot().cwd)) void this.probeFolder(session.snapshot().cwd, !!session.snapshot().untrusted);
    await this.refreshBranch(session.id);
  }

  private async putAwayUnused(mainRoot: string, root: string, branch: string, base: string) {
    await removeWorktree(mainRoot, root, false).catch((error) => this.deps.log(`cannot remove the worktree ${root}`, error));
    await deleteBranch(mainRoot, branch, base).catch((error) => this.deps.log(`cannot delete the branch ${branch}`, error));
  }

  /** Looks at what an isolated session's branch holds again (after each turn, after a change), for its card. */
  async refreshBranch(id: string) {
    const session = this.sessions.get(id);
    const worktree = session?.snapshot().worktree;
    if (!session || !worktree) return;
    // its folder removed by hand while Open Space runs: back to the main checkout, as at startup
    if (await this.rehome(session)) return;
    const status = await branchStatus(worktree.root, worktree.base).catch(() => null);
    // a remote may have been added since
    const canPr = await canOpenPullRequest(worktree.mainRoot).catch(() => false);
    // read again: a merge may have started or ended meanwhile
    const now = session.snapshot().worktree;
    if (status && now && now.root === worktree.root) session.setWorktree({ ...now, status, ...(canPr ? { canPr } : { canPr: undefined }) });
  }

  /** A turn on an agent goes to the usage ledger with the dollars the agent reported since the last one; a Claude Code turn is read from its transcripts instead. */
  private recordAgentTurn(id: string, tokens?: number) {
    const costUsd = this.agentSpent.get(id);
    this.agentSpent.delete(id);
    const info = this.sessions.get(id)?.snapshot();
    if (!info?.provider || !this.deps.agentTurn) return;
    this.deps.agentTurn({ at: Date.now(), provider: info.provider, model: info.activeModel || info.providerModels?.[info.provider] || '', project: info.cwd, ...(tokens ? { tokens } : {}), ...(costUsd ? { costUsd } : {}) });
  }

  /** A turn of an isolated session is over: the merge it was asked for is checked and done, or its branch looked at again. */
  private onTurnEnd(id: string, how: TurnEnd) {
    this.deps.onTurnEnd?.(id, how);
    if (how === 'done') this.restWhenDone(id);
    if (how === 'done') this.idleCompactPaused = false;
    if (this.switchingBrowsers.has(id)) this.switchBrowsers(id);
    this.fallBack(id);
    void this.refreshGit(id);
    const session = this.sessions.get(id);
    const worktree = session?.snapshot().worktree;
    if (!session || !worktree) return;
    if (worktree.merge?.step === 'asked') {
      if (how === 'done') { void this.completeMerge(id); return; }
      // stopped by the user: no merge, the card comes back; ended on an error or gone: the card says so, with Try again
      session.setWorktree({ ...worktree, merge: how === 'interrupted' ? undefined : { step: 'failed', problem: { kind: 'stopped' }, ...(worktree.merge.thenOff ? { thenOff: true } : {}) } });
    }
    void this.refreshBranch(id);
  }

  /**
   * A session an automaton or a pipeline started rests a moment after a turn done (the bots tell it finished first), so
   * that it frees its place; a turn since, or anything left for the user, keeps it. A message wakes it up.
   */
  private restWhenDone(id: string) {
    const turns = this.sessions.get(id)?.snapshot().turns;
    if (turns === undefined || !this.sessions.get(id)?.snapshot().restWhenDone) return;
    const later = setTimeout(() => {
      const info = this.sessions.get(id)?.snapshot();
      if (!info || info.turns !== turns || !mayRestWhenDone(info)) return;
      this.rest(id).then(() => this.deps.onRestedAlone?.(id)).catch((error: unknown) => this.deps.log(`cannot rest ${info.name}`, error));
    }, REST_WHEN_DONE_MS);
    later.unref();
  }

  /** The user writes to the session from the page: it is followed now, shown again and no longer rests on its own. */
  takeOver(id: string) {
    this.sessions.get(id)?.takeOver();
  }

  /** Looks again at what git says the session's folder holds that is not committed or not pushed; never in a folder not trusted, whose git config could run code. */
  private async refreshGit(id: string) {
    const info = this.sessions.get(id)?.snapshot();
    if (!info || info.untrusted) return;
    await this.readGitFor(info.cwd, [id]);
  }

  private async readGitFor(cwd: string, ids: readonly string[]) {
    const reads = ids.map((id) => {
      const read = (this.gitReads.get(id) ?? 0) + 1;
      this.gitReads.set(id, read);
      return read;
    });
    const git = await (this.deps.readGit ?? readGitPending)(cwd);
    for (const [index, id] of ids.entries()) if (this.gitReads.get(id) === reads[index]) this.sessions.get(id)?.setGit(git);
  }

  private async refreshOpenGit() {
    const folders = new Map<string, string[]>();
    for (const [id, session] of this.sessions) {
      const info = session.snapshot();
      if (info.untrusted || info.state === 'closed') continue;
      folders.set(info.cwd, [...folders.get(info.cwd) ?? [], id]);
    }
    const queue = [...folders];
    const work = async () => {
      for (let next = queue.shift(); next; next = queue.shift()) await this.readGitFor(next[0], next[1]);
    };
    await Promise.all(Array.from({ length: GIT_READS_AT_ONCE }, work));
  }

  private isBusy(info: SessionInfo) { return info.state === 'starting' || info.state === 'work' || info.state === 'perm' || !!info.background; }

  private isolated(id: string): { session: Session; info: SessionInfo; worktree: WorktreeInfo } {
    const session = this.session(id);
    const info = session.snapshot();
    if (!info.worktree) throw new Error(st.worktree.notIsolated);
    return { session, info, worktree: info.worktree };
  }

  /** At work, its folder being made or moved, or a merge under way: what touches its branch waits. */
  private checkFree(session: Session) {
    const info = session.snapshot();
    if (this.isBusy(info) || session.isPreparing || info.worktree?.merge?.step === 'asked') throw new Error(st.worktree.waitTurn(info.name));
  }

  /**
   * Merges an isolated session's branch into its base: the session is asked to squash its work into one commit, catch
   * up with the base and settle the conflicts; at the end of that turn Open Space checks and fast-forwards the base
   * (completeMerge). `thenOff`: switched off once merged.
   */
  async mergeBranch(id: string, thenOff = false): Promise<void> {
    const { session, worktree } = this.isolated(id);
    this.checkFree(session);
    const status = await branchStatus(worktree.root, worktree.base);
    // read again: another click (another tab) may have asked meanwhile
    this.checkFree(session);
    const now = session.snapshot().worktree;
    if (!now || now.root !== worktree.root) throw new Error(st.worktree.notIsolated);
    if (!status.ahead && !status.dirty) {
      if (thenOff) return this.forget(id);
      // nothing left to merge (a merge cut by a restart after the base moved): a failed card goes
      session.setWorktree({ ...now, status, merge: undefined });
      throw new Error(st.worktree.nothingToMerge);
    }
    session.setWorktree({ ...now, status, merge: { step: 'asked', retried: false, ...(thenOff ? { thenOff: true } : {}) } });
    try {
      session.instruct(st.prompt.merge(worktree), st.worktree.mergeBubble(worktree.base));
    } catch (error) {
      session.setWorktree({ ...now, status });
      throw error;
    }
    // after the user's line: the thread reads "merge into main", then why the session catches up first
    if (status.behind) session.announce({ k: 'branch', what: 'moved', branch: worktree.branch, base: worktree.base, behind: status.behind });
  }

  /** The session did its part of a merge: the checks, then the base moves; a base that moved meanwhile is caught up once more. */
  private async completeMerge(id: string) {
    const session = this.sessions.get(id);
    const worktree = session?.snapshot().worktree;
    if (!session || worktree?.merge?.step !== 'asked' || session.isPreparing) return;
    const { merge } = worktree;
    // nothing starts in the worktree, nothing else touches the branch, until it is landed and left
    session.hold();
    const outcome = await landBranch({ mainRoot: worktree.mainRoot, worktreeRoot: worktree.root, branch: worktree.branch, base: worktree.base });
    const thenOff = merge.thenOff ? { thenOff: true as const } : {};
    const fail = (problem: MergeProblem) => { session.setWorktree({ ...worktree, merge: { step: 'failed', problem, ...thenOff } }); void this.refreshBranch(id); };
    if (!outcome.ok) {
      session.finishPreparing(true);
      if (outcome.problem.kind === 'behind' && !merge.retried) {
        const status = await branchStatus(worktree.root, worktree.base).catch(() => null);
        session.announce({ k: 'branch', what: 'moved', branch: worktree.branch, base: worktree.base, ...(status?.behind ? { behind: status.behind } : {}) });
        session.setWorktree({ ...worktree, merge: { step: 'asked', retried: true, ...thenOff } });
        try {
          session.instruct(st.prompt.catchUp(worktree.base), st.worktree.catchUpBubble(worktree.base));
        } catch {
          fail(outcome.problem);
        }
        return;
      }
      fail(outcome.problem);
      return;
    }
    try {
      await this.moveOut(session, 'merged');
    } catch (error) {
      fail({ kind: 'git', text: error instanceof Error ? error.message : String(error) });
      return;
    } finally {
      session.finishPreparing(!merge.thenOff);
    }
    if (merge.thenOff) await this.forget(id);
  }

  /** Puts a failed merge aside: the card goes back to what the branch holds. */
  dismissMerge(id: string) {
    const { session, worktree } = this.isolated(id);
    if (worktree.merge?.step === 'failed') session.setWorktree({ ...worktree, merge: undefined });
  }

  /** Asks an isolated session to push its branch and open a pull request into its base. */
  pullRequest(id: string) {
    const { session, worktree } = this.isolated(id);
    this.checkFree(session);
    session.instruct(st.prompt.pullRequest(worktree), st.worktree.prBubble(worktree.base));
  }

  /** Throws an isolated session's branch away, with its folder: the session goes on in the main checkout. */
  async discardBranch(id: string) {
    const { session } = this.isolated(id);
    this.checkFree(session);
    await this.leaveWorktree(session, 'discarded');
  }

  /** moveOut, with nothing starting in the worktree meanwhile, and nothing else touching the branch. */
  private async leaveWorktree(session: Session, what: 'discarded' | 'cleaned') {
    if (session.isPreparing) throw new Error(st.worktree.waitTurn(session.snapshot().name));
    session.hold();
    try {
      await this.moveOut(session, what);
    } finally {
      session.finishPreparing(true);
    }
  }

  /**
   * An isolated session leaves its worktree for the main checkout, its process stopped first: merged (the folder
   * removed, the branch deleted only when all of it is in the base), thrown away or cleaned (removed whatever they
   * hold). Once the folder is gone, the session moves home whatever else fails; its conversation's transcripts move
   * with it.
   */
  private async moveOut(session: Session, what: 'merged' | 'discarded' | 'cleaned') {
    const info = session.snapshot();
    const worktree = info.worktree;
    if (!worktree) return;
    await session.stopForMove();
    if (!worktree.borrowed) await this.archiveWorktree(worktree.mainRoot, worktree.root, worktree.branch);
    await removeWorktree(worktree.mainRoot, worktree.root, what !== 'merged');
    await deleteBranch(worktree.mainRoot, worktree.branch, what === 'merged' ? worktree.base : undefined)
      .then((deleted) => { if (!deleted) this.deps.log(`kept the branch ${worktree.branch}: it has commits that are not in ${worktree.base}`); })
      .catch((error) => this.deps.log(`cannot delete the branch ${worktree.branch}`, error));
    await moveConversation(info.cwd, worktree.home, this.conversationIds(info), this.deps.home).catch((error) => this.deps.log(`cannot move the conversation of ${info.name}`, error));
    session.relocate(worktree.home, undefined);
    session.announce({ k: 'branch', what, branch: worktree.branch, base: worktree.base });
  }

  /** Whether a folder is in a git repository, its branches, its uncommitted files, and how many branches are left to tidy. */
  async folderInfo(directory: string): Promise<FolderRepo | null> {
    const cwd = resolveAllowedDirectory(directory, this.roots());
    if (!cwd) return null;
    const repo = await folderRepo(cwd).catch(() => null);
    // a repository that starts above the allowed folders cannot have its worktrees there: no branch is offered
    if (!repo || !resolveAllowedDirectory(repo.root, this.roots())) return null;
    const rows = await listBranches(repo.root).catch(() => [] as BranchRow[]);
    return { ...repo, merged: rows.filter((row) => row.merged && !row.inUse && !this.sessionOn(repo.root, row)).length };
  }

  /** The session working on a branch of the cleaning panel, if one does. */
  private sessionOn(mainRoot: string, row: { branch: string; folder: string | null }): Session | undefined {
    return [...this.sessions.values()].find((session) => {
      const worktree = session.snapshot().worktree;
      return !!worktree && worktree.mainRoot === mainRoot && ((row.folder !== null && worktree.root === row.folder) || (!!row.branch && worktree.branch === row.branch));
    });
  }

  /** The branches of a folder's repository, for the cleaning panel. */
  async branches(directory: string): Promise<{ root: string; branches: BranchRow[] }> {
    const cwd = resolveAllowedDirectory(directory, this.roots());
    if (!cwd) throw new Error(st.sessions.outsideRoots);
    const repo = await folderRepo(cwd);
    if (!repo) return { root: '', branches: [] };
    return { root: repo.root, branches: await listBranches(repo.root) };
  }

  /**
   * Removes branches of a folder's repository and their worktrees, as the user checked them. One a session is working
   * on, one still in use (a terminal's Claude Code), and one that got work since the page showed it are left alone; one
   * a session waits or rests on takes it back to the main checkout. Returns the branches that could not go.
   */
  async cleanBranches(directory: string, chosen: readonly CleanedBranch[]): Promise<string[]> {
    const cwd = resolveAllowedDirectory(directory, this.roots());
    if (!cwd) throw new Error(st.sessions.outsideRoots);
    const repo = await folderRepo(cwd);
    if (!repo) return [];
    const rows = await listBranches(repo.root);
    const failed: string[] = [];
    for (const wanted of chosen) {
      const row = rows.find((candidate) => candidate.branch === wanted.branch && candidate.folder === wanted.folder);
      if (!row) continue;
      const session = this.sessionOn(repo.root, row);
      // what the user agreed to lose is what they saw: new commits or more changes since are not part of it
      const changed = !row.merged && (row.head !== wanted.head || row.dirty > wanted.dirty);
      try {
        if (row.inUse || changed || (session && (this.isBusy(session.snapshot()) || session.isPreparing))) { failed.push(row.branch || row.folder || ''); continue; }
        if (session) await this.leaveWorktree(session, 'cleaned');
        else {
          if (row.folder && !row.claude) await this.archiveWorktree(repo.root, row.folder, row.branch);
          await dropBranch(repo.root, row);
        }
      } catch (error) {
        this.deps.log(`cannot clean ${row.branch || row.folder}`, error);
        failed.push(row.branch || row.folder || '');
      }
    }
    return failed;
  }

  /**
   * A new session that goes on from `id`'s conversation as it is now, in the same folder and with the same settings,
   * under another name (`name`, or someone free): the original carries on its own. It waits for a message.
   * `recheck` (a linked device's copy): its folder must still be in the roots, as for `create`, and a folder no longer
   * trusted runs without its settings, the answer a device can give to `create`'s question of trust.
   */
  duplicate(id: string, name?: string, recheck = false): Promise<SessionInfo> { return this.copyOf(id, name, recheck); }

  /** Like `duplicate`, from before the message `before` (null: from now), its thread up to there copied. */
  async fork(id: string, before: number | null, recheck = false): Promise<SessionInfo> {
    const info = this.session(id).snapshot();
    if (info.team) throw new Error(st.rewind.team);
    const point = before === null ? null : await this.pointBefore(id, before);
    const events = point?.earlier ?? visibleEvents((await this.readLog(id, 0)).events);
    return this.copyOf(id, undefined, recheck, { place: point?.place ?? { forkOf: info.forkOf ?? info.conversationId ?? info.id, forkAt: info.forkAt, resumable: false }, events });
  }

  private nextTitle(title: string): string {
    const base = title.replace(/ \d+$/, '');
    const taken = new Set([...this.sessions.values()].map((session) => session.titleShown));
    let number = 2;
    while (taken.has(`${base} ${number}`)) number++;
    return `${base} ${number}`;
  }

  private async copyOf(id: string, name?: string, recheck = false, from?: { place: ConversationPlace; events: readonly LoggedEvent[] }): Promise<SessionInfo> {
    if (this.stopping) throw new Error(st.sessions.stoppingNoCreate);
    this.requireCan(id, 'duplicate');
    const source = this.session(id).snapshot();
    if (!from && !source.resumable && !source.forkOf) throw new Error(st.sessions.nothingToDuplicate);
    const cwd = recheck ? resolveAllowedDirectory(source.cwd, this.roots()) : source.cwd;
    if (!cwd) throw new Error(st.sessions.outsideRoots);
    const untrusted = source.untrusted || (recheck && !this.folderTrusted(cwd));
    const conversation = source.forkOf ?? source.conversationId ?? source.id;
    const taken = new Set([...this.sessions.values()].map((session) => session.snapshot().name));
    const chosen = name?.trim() ? this.freeName(name.trim().slice(0, MAX_NAME)) : null;
    const info = newSessionInfo({ id: randomUUID(), name: chosen ?? pickSessionName(taken), cwd, model: source.model, permissionMode: source.permissionMode }, this.now());
    Object.assign(info, {
      ...(chosen ? { named: true as const } : {}),
      forkOf: conversation, forkAt: source.forkAt, introducedAs: source.introducedAs ?? source.name, context: source.context, ...(source.toldSharedBrowser ? { toldSharedBrowser: true as const } : {}), ...(source.toldChrome ? { toldChrome: true as const } : {}), ...(source.toldSecrets ? { toldSecrets: true as const } : {}), ...(source.toldWorkers ? { toldWorkers: true as const } : {}),
      ...(source.effort ? { effort: source.effort } : {}), ...(source.ultracode ? { ultracode: true } : {}), ...(source.fastMode ? { fastMode: true } : {}), ...(untrusted ? { untrusted: true } : {}), ...(source.project ? { project: source.project } : {}), ...(source.spawned ? { spawned: true as const } : {}), ...(source.fromRun ? { fromRun: true as const } : {}), ...(source.tags ? { tags: [...source.tags] } : {}), ...(source.role ? { role: source.role } : {}), ...(source.allowedTools ? { allowedTools: [...source.allowedTools] } : {}), ...(source.restrict ? { restrict: source.restrict } : {}),
    });
    if (from) {
      const { forkOf, forkAt } = from.place;
      Object.assign(info, {
        forkOf, forkAt, filesMovedOn: true, context: undefined, title: this.nextTitle(source.title ?? source.name),
        toldSharedBrowser: undefined, toldChrome: undefined, toldSecrets: undefined, toldWorkers: undefined,
      });
    }
    const log = await this.openLog(info.id);
    for (const { at, ev } of from?.events ?? []) if (!OWN_EVENTS.has(ev.k)) log.append(at, ev);
    const session = this.createSession(info, log);
    this.logs.set(info.id, log);
    this.sessions.set(info.id, session);
    this.deps.broadcast({ t: 'session', session: session.snapshot() });
    this.save();
    if (from) session.forkedFrom(source.id, source.title ?? source.name);
    else session.showHistory(st.sessions.duplicateOf(source.name), await lastExchanges(source.cwd, conversation, 8, this.deps.home));
    this.remoteByDefault(session);
    return session.snapshot();
  }

  send(id: string, text: string, images?: readonly ImageUpload[], files?: readonly string[], quiet = false) {
    const session = this.session(id);
    // writing to the session again moves on from a failed merge: its card would stay over the new work
    const worktree = session.snapshot().worktree;
    if (worktree?.merge?.step === 'failed') session.setWorktree({ ...worktree, merge: undefined });
    session.send(text, images, files, quiet);
    if (!quiet) this.tagFromFirstMessage(session, text);
  }

  /** A new conversation without tags gets one from its first message, a little later, unless the user put some meanwhile. */
  private tagFromFirstMessage(session: Session, text: string) {
    const info = session.snapshot();
    const tagger = this.deps.tagger;
    if (!this.awaitingTag.has(info.id)) return;
    // a slash command speaks of the subject only by what follows its name: alone, or a message without words, the next one may
    const subject = text.trimStart().startsWith('/') ? text.trimStart().replace(/^\/\S*/, '').trim() : text.trim() && text;
    if (!subject) return;
    this.awaitingTag.delete(info.id);
    if (!tagger || !this.deps.autoTag?.() || info.manual?.tags || info.autoTag) return;
    const choices = this.deps.tagChoices?.() ?? [];
    void tagger(subject, this.deps.tagRule?.(), choices).then((tag) => {
      const current = this.sessions.get(info.id);
      const now = current?.snapshot();
      if (!tag || !current || !now || now.manual?.tags || now.autoTag) return;
      const fallback = this.deps.tagFallback?.() ?? 'set';
      if (fallback === 'set' || isSavedTag(choices, tag)) current.addAutoTag(tag);
      else if (fallback === 'suggest') current.suggestTag(tag);
      this.save();
    });
  }

  async writeResults(since: number, language: Language) {
    const writer = this.deps.resultWriter;
    if (!writer || this.writingResults) return;
    this.writingResults = true;
    try {
      for (const session of [...this.sessions.values()]) {
        const info = session.snapshot();
        const { id, turns } = info;
        const tried = this.resultTries.get(session);
        const count = tried?.turn === turns ? tried.count : 0;
        if (!awaitsResult(info, since) || count >= RESULT_TRIES) continue;
        this.resultTries.set(session, { turn: turns, count: count + 1 });
        const said = this.saidInLastTurn(id);
        const text = said ? await writer(said, language) : null;
        if (!text || this.sessions.get(id) !== session || session.snapshot().turns !== turns) continue;
        session.setResult(text, turns);
        this.save();
      }
    } finally { this.writingResults = false; }
  }

  private saidInLastTurn(id: string): string {
    const events = visibleEvents(this.logs.get(id)?.inMemory ?? []);
    const start = events.findLastIndex(({ ev }) => ev.k === 'start');
    return events.slice(start + 1).flatMap(({ ev }) => (ev.k === 'say' && ev.who === 'chef' ? [ev.text] : [])).join('\n\n');
  }

  answer(id: string, requestId: string, decision: PermissionDecision) { this.session(id).answer(requestId, decision); }
  wholeRequest(id: string, requestId: string) { return this.sessions.get(id)?.wholeRequest(requestId) ?? null; }
  reply(id: string, requestId: string, answers: Record<string, string>) { this.session(id).reply(requestId, answers); }
  askSecrets(id: string, names: string[], why: string, keys?: KeysCard) { return this.session(id).askSecrets(names, why, keys); }

  /** Where a session stands for the vault (server/secrets.ts KeyPlace), but its project: null for an unknown one. */
  placeOf(id: string) { return this.sessions.get(id)?.keyPlace ?? null; }

  /**
   * Keys the user gave a session, in the box of an `os-secret ask` (`requestId`) or on their own, and the keys of the vault
   * they handed over (`consent`): the names kept.
   */
  giveSecrets(id: string, requestId: string | undefined, entries: readonly SecretEntry[], consent?: KeyConsent): string[] {
    const session = this.session(id);
    const kept = this.deps.secrets?.store.give(id, entries, consent) ?? [];
    if (!kept.length) throw new Error(st.sessions.noSecret);
    if (requestId) session.secretsGiven(requestId);
    return kept;
  }

  forgetSecrets(id: string, names?: readonly string[]) {
    this.session(id);
    if (!names) this.deps.secrets?.store.drop(id);
    else for (const name of names) this.deps.secrets?.store.drop(id, name);
  }

  /** The names of a session's keys changed: the page is told (an unknown session, switched off meanwhile, has none). */
  secretsChanged(id: string) { this.sessions.get(id)?.secretsChanged(); }
  interrupt(id: string) { this.session(id).interrupt(); }
  unqueue(id: string, queueId: string) { this.session(id).unqueue(queueId); }
  sendNow(id: string) { this.session(id).sendNow(); }
  close(id: string) {
    const session = this.session(id);
    this.workers?.stopSession(id);
    return session.close();
  }

  attachClaude(runners: Pick<SessionManagerDeps, 'spawnProcess' | 'probeCatalog' | 'askAside' | 'tagger' | 'resultWriter' | 'titler'>) { Object.assign(this.deps, runners); }

  /** Set once the registry of workers exists: it needs the sessions, and they stop its workers with them. */
  attachWorkers(workers: Pick<Workers, 'stopSession' | 'stopAll' | 'available' | 'imageWorkers'>) { this.workers = workers; }

  /** The workers a session may delegate to: none without the open-space tools (an untrusted folder, no MCP server). */
  private workersOf(sessionId: string): WorkerCli[] {
    if (!this.deps.openSpaceMcp?.(sessionId, !!this.sessions.get(sessionId)?.snapshot().untrusted)) return [];
    return this.workers?.available() ?? [];
  }

  private imageWorkersOf(sessionId: string): WorkerCli[] {
    return this.workersOf(sessionId).length ? (this.workers?.imageWorkers() ?? []) : [];
  }

  /**
   * How a worker reaches the session it works for; nothing for an unknown one. Trust is read again at each call: a
   * folder that came to run code since the launch (a worker may write it) gets no worker until the user trusts it.
   */
  workerHost(id: string): WorkerHost | undefined {
    const session = this.sessions.get(id);
    if (!session) return undefined;
    return {
      info: () => {
        if (!this.sessions.has(id)) return undefined;
        const info = session.snapshot();
        return { cwd: info.cwd, untrusted: info.untrusted || !this.sessionTrusted(info) || undefined, workers: info.workers, names: info.subagents.map((subagent) => subagent.name) };
      },
      record: (ev) => {
        if (ev.k === 'hire' || ev.k === 'act' || ev.k === 'act_done' || ev.k === 'say' || ev.k === 'report' || ev.k === 'leave' || ev.k === 'files') session.recordWorker(ev);
      },
      setWorkers: (list: WorkerInfo[]) => session.setWorkers(list),
      send: (text, quiet) => this.send(id, text, undefined, undefined, quiet),
    };
  }
  finishAfterTurn(id: string, quiet = false) { this.session(id).finishAfterTurn(quiet); }
  /** finish_run said the session's last turn had nothing for the user (false for an unknown session) */
  finishesQuietly(id: string) { return this.sessions.get(id)?.finishesQuietly ?? false; }
  tune(id: string, change: TuneChange) { return this.session(id).tune(change); }

  rename(id: string, name: string) {
    const clean = name.trim().slice(0, MAX_NAME).trimEnd();
    if (!clean) throw new Error(st.sessions.emptyName);
    this.session(id).rename(this.freeName(clean, id));
  }

  setTags(id: string, tags: readonly string[], byHand = false) { this.session(id).setTags(tags, byHand); }
  sectionByHand(id: string) { this.sessions.get(id)?.sectionByHand(); }
  async renameTag(from: string, to: string) {
    for (const session of this.sessions.values()) session.renameTag(from, to);
    await this.conversationTags.renameTag(from, to);
  }
  /** The user saw the session up to `seq`, on one of their screens (SessionInfo.seenSeq); nothing for a session gone meanwhile. */
  markSeen(id: string, seq: number) { this.sessions.get(id)?.markSeen(seq); }

  markUnread(id: string) { this.sessions.get(id)?.markUnread(); }
  showResult(id: string, ...args: Parameters<Session['showResult']>) { return this.session(id).showResult(...args); }
  setPending(id: string, items: readonly unknown[]): string[] { return this.session(id).setPending(items); }
  dismissPending(id: string, itemId: string) { this.session(id).dismissPending(itemId); }
  dismissSuggestedTag(id: string) { this.session(id).suggestTag(undefined); this.save(); }
  /** the pull requests linked to a session (server/forges.ts); nothing for a session gone meanwhile */
  setPullRequests(id: string, links: readonly PullRequestLink[]) { this.sessions.get(id)?.setPullRequests(links); }
  rest(id: string) { return this.session(id).rest(); }
  callBack(id: string) { this.session(id).callBack(); }
  release(id: string) { this.sessions.get(id)?.release(st.sessions.stopped.idle); }
  remoteControl(id: string, enabled: boolean) {
    if (enabled) this.requireCan(id, 'remote');
    return this.session(id).setRemote(enabled);
  }
  inspect(id: string, view: InspectView) {
    this.requireCan(id, 'views');
    return this.session(id).inspect(view);
  }
  shell(id: string, command: string) { return this.session(id).shell(command); }
  stopShell(id: string, shellId: string) { this.session(id).stopShell(shellId); }
  stopTask(id: string, taskId: string) { return this.session(id).stopTask(taskId); }
  mcpAction(id: string, server: string, action: McpAction) {
    this.requireCan(id, 'views');
    return this.session(id).mcpAction(server, action);
  }

  /** What only Claude Code does is refused for a session on an agent (providerCan): a toast says so. */
  private requireCan(id: string, capability: ProviderCapability) {
    const provider = this.session(id).snapshot().provider;
    if (!providerCan(provider, capability)) throw new Error(st.sessions.claudeOnly(agentLabel(provider!)));
  }

  /**
   * Removes a session (closed first if it runs) and its log. Claude Code's own transcript is not touched. One on a
   * branch of its own never loses its work silently: `branch` says what becomes of it (merged first, kept without its
   * folder, thrown away); without a word, a branch with work is kept, one without is removed. When its branch cannot be
   * put away safely, nothing is removed and the session stays (the error says why).
   */
  async forget(id: string, branch?: 'merge' | 'keep' | 'discard'): Promise<void> {
    const session = this.session(id);
    this.workers?.stopSession(id);
    this.deps.secrets?.store.drop(id);
    const worktree = session.snapshot().worktree;
    if (worktree && branch === 'merge') return this.mergeBranch(id, true);
    if (worktree) {
      if (session.isPreparing) throw new Error(st.worktree.waitTurn(session.snapshot().name));
      // nothing may start in the worktree while it is put away
      session.hold();
    }
    try {
      if (session.alive) await session.close();
      else await session.stopShells();
      if (worktree) await this.switchOffBranch(session, worktree, branch === 'discard');
    } catch (error) {
      if (worktree) session.finishPreparing(false);
      throw error;
    }
    this.closeAside(id);
    this.sessions.delete(id);
    this.toldTooBig.delete(id);
    const repository = worktree?.mainRoot ?? session.snapshot().cwd;
    void inTurn(id, () => dropCheckpoints(repository, id)).catch((error) => this.deps.log(`cannot drop the checkpoints of ${session.snapshot().name}`, error));
    this.limitQuestions.drop(id);
    this.launchedBrowsers.delete(id);
    this.launchedAccounts.delete(id);
    this.switchingBrowsers.delete(id);
    this.relaunchRequests.delete(id);
    const log = this.logs.get(id);
    this.logs.delete(id);
    await log?.close();
    // its thread is kept aside under its conversation's id, to come back if it is resumed (create)
    await mkdir(switchedOffFolder(this.logsDir), { recursive: true, mode: 0o700 });
    await rename(path.join(this.logsDir, `${id}.jsonl`), this.switchedOffLog(session.conversationId))
      .catch(() => rm(path.join(this.logsDir, `${id}.jsonl`), { force: true }));
    await this.conversationTags.set(session.conversationId, session.snapshot().tags ?? [], session.snapshot().title)
      .catch((error) => this.deps.log('cannot keep the tags of a conversation', error));
    this.deps.broadcast({ t: 'forgotten', sessionId: id });
    this.save();
    this.sweep();
  }

  /**
   * What becomes of a switched off session's branch: thrown away when asked; kept when it holds work (what is left
   * committed as "wip", the folder removed); else removed. Throws, removing nothing, when that cannot be done safely.
   */
  private async switchOffBranch(session: Session, worktree: WorktreeInfo, discard: boolean) {
    const info = session.snapshot();
    const { mainRoot, root, branch, base } = worktree;
    try {
      if (discard) {
        this.deps.beforeWorktreeRemoval?.(info.id);
        if (!worktree.borrowed) await this.archiveWorktree(mainRoot, root, branch);
        await dropBranch(mainRoot, { branch, folder: root });
      } else if (!existsSync(root)) {
        // its folder went (by hand): what was committed stays on the branch, and git forgets the folder
        await setBranchNote(mainRoot, branch, { name: info.name, conversation: info.conversationId ?? info.id, base });
        await removeWorktree(mainRoot, root, true);
      } else {
        // what is not on the branch (a detached HEAD, a rebase under way) would go with the folder
        await checkOnBranch(root, branch);
        if (!worktree.borrowed) await this.archiveWorktree(mainRoot, root, branch);
        const status = await branchStatus(root, base).catch(() => null);
        this.deps.beforeWorktreeRemoval?.(info.id);
        // what cannot be read is kept, rather than lost
        if (!status || status.ahead > 0 || status.dirty > 0) {
          await commitWork(root, info.name);
          await setBranchNote(mainRoot, branch, { name: info.name, conversation: info.conversationId ?? info.id, base });
          await removeWorktree(mainRoot, root, true);
        } else {
          await dropBranch(mainRoot, { branch, folder: root }, base);
        }
      }
    } catch (error) {
      this.deps.log(`cannot put away the branch of ${info.name}`, error);
      throw new Error(st.worktree.putAwayFailed(info.name, error instanceof Error ? error.message : String(error)));
    }
    await moveConversation(info.cwd, worktree.home, this.conversationIds(info), this.deps.home).catch((error) => this.deps.log(`cannot move the conversation of ${info.name}`, error));
  }

  // ── persistence ──
  private save() {
    if (this.saveTimer) return;
    this.saveTimer = setTimeout(() => { this.saveTimer = null; void this.saveNow(); }, SAVE_DELAY_MS);
    this.saveTimer.unref();
  }

  private async saveNow() {
    // a unique temporary name: a timer save and the shutdown save may overlap, and each rename must publish a complete file
    const temporary = `${this.stateFile}.${randomUUID()}.tmp`;
    try {
      await writeFile(temporary, JSON.stringify({ version: 1, sessions: this.list().map(({ workers: _workers, ...stored }) => stored), commands: this.commands, quota: this.quota, quotas: Object.fromEntries(this.quotas), limitQuestions: this.limitQuestions.toJSON() }), { mode: 0o600 });
      await rename(temporary, this.stateFile);
    } catch (error) {
      this.deps.log('cannot save sessions.json', error);
      await rm(temporary, { force: true }).catch(() => {});
    }
  }

  /** Stops every process (waiting ones stay waiting, working ones are marked closed), then writes everything to disk. */
  async shutdown() {
    this.stopping = true;
    this.workers?.stopAll();
    for (const id of [...this.asides.keys()]) this.closeAside(id);
    if (this.saveTimer) clearTimeout(this.saveTimer);
    this.saveTimer = null;
    if (this.limitTimer) clearTimeout(this.limitTimer);
    this.limitTimer = null;
    if (this.releaseTimer) clearInterval(this.releaseTimer);
    this.releaseTimer = null;
    await Promise.all([...this.sessions.values()].map((session) => session.shutdown()));
    await this.saveNow();
    await Promise.all([...this.logs.values()].map((log) => log.close()));
  }
}

/** A session asked for in a folder that runs code of its own and was never trusted: the user must decide first. */
export class TrustNeeded extends Error {
  readonly cwd: string;
  readonly code: FolderCode;
  constructor(cwd: string, code: FolderCode) {
    super(st.sessions.trustNeeded);
    this.cwd = cwd;
    this.code = code;
  }
}

/** Slash commands as stored: a name, maybe a description and an argument hint. */
const storedCommands = (raw: unknown): SlashCommand[] => asArray(raw).map(asJson).filter((c) => asString(c.name))
  .map((c) => ({ name: asString(c.name), description: asString(c.description) || undefined, argumentHint: asString(c.argumentHint) || undefined }));

/** Events that only mean something in the thread of their own session, left out of a copy of it: `cut` names events by number. */
const OWN_EVENTS: ReadonlySet<OfficeEvent['k']> = new Set(['state', 'checkpoint', 'cut', 'uncut']);

/** A stored checkpoint or turn number: a whole number from 1. */
const storedTurn = (value: unknown) => (typeof value === 'number' && Number.isSafeInteger(value) && value >= 1 ? value : undefined);

const storedId = (value: unknown) => (/^[\w-]{1,100}$/.test(asString(value)) ? asString(value) : undefined);
const storedLeft = (raw: unknown) => {
  const left = asArray(raw).flatMap((each) => storedId(each) ?? []);
  return left.length ? left : undefined;
};
const storedPlace = (raw: unknown): ConversationPlace => {
  const place = asJson(raw);
  return { conversationId: storedId(place.conversationId), forkOf: storedId(place.forkOf), forkAt: storedId(place.forkAt), resumable: place.resumable === true };
};
function storedRewound(raw: unknown): Rewound | undefined {
  const cut = isJson(raw) ? storedTurn(raw.cut) : undefined;
  return isJson(raw) && cut ? { cut, place: storedPlace(raw.place), checkpoint: storedTurn(raw.checkpoint) } : undefined;
}
function storedVersions(raw: unknown): AnswerVersions | undefined {
  if (!isJson(raw)) return undefined;
  const list = asArray(raw.list).filter(isJson).map((version) => ({
    from: asNumber(version.from), to: asNumber(version.to), model: asString(version.model), place: storedPlace(version.place), cut: storedTurn(version.cut), checkpoint: storedTurn(version.checkpoint),
  }));
  const shown = asNumber(raw.shown);
  return list.length > 1 && list[shown] ? { list, shown } : undefined;
}

function parseStoredSession(raw: unknown): StoredInfo | null {
  if (!isJson(raw)) return null;
  const id = asString(raw.id);
  const cwd = asString(raw.cwd);
  const state = asString(raw.state);
  if (!/^[\w-]{1,100}$/.test(id) || !cwd || !STATES.has(state)) return null;
  const name = asString(raw.name, id.slice(0, 8));
  const strayTitle = raw.titleDraft === true && !isNumberedName(name);
  const title = strayTitle ? undefined : asString(raw.title).trim().slice(0, 120) || undefined;
  return {
    id, cwd, state: state as SessionInfo['state'], name, model: asString(raw.model), activeModel: asString(raw.activeModel),
    effort: (EFFORTS as readonly unknown[]).includes(raw.effort) ? raw.effort as Effort : undefined,
    ultracode: raw.ultracode === true || undefined,
    fastMode: raw.fastMode === true || undefined,
    // sessions saved before the mode was selectable were all launched in manual mode
    permissionMode: isPermissionMode(raw.permissionMode) ? raw.permissionMode : 'manual',
    introducedAs: asString(raw.introducedAs) || undefined,
    title,
    titleDraft: title && raw.titleDraft === true ? true : undefined,
    named: raw.named === true || (!title && asNumber(raw.turns) > 0) || undefined,
    forkOf: /^[\w-]{1,100}$/.test(asString(raw.forkOf)) ? asString(raw.forkOf) : undefined,
    forkAt: storedId(raw.forkAt),
    quietFrom: typeof raw.quietFrom === 'number' && Number.isInteger(raw.quietFrom) && raw.quietFrom >= 0 ? raw.quietFrom : undefined,
    conversationId: /^[\w-]{1,100}$/.test(asString(raw.conversationId)) ? asString(raw.conversationId) : undefined,
    context: isJson(raw.context) && asNumber(raw.context.max) > 0 ? { used: asNumber(raw.context.used), max: asNumber(raw.context.max) } : undefined,
    cache: parseCache(raw.cache),
    tags: storedTags(raw).length ? storedTags(raw) : undefined,
    seenSeq: typeof raw.seenSeq === 'number' && Number.isInteger(raw.seenSeq) && raw.seenSeq > 0 ? raw.seenSeq : undefined,
    unread: raw.unread === true || undefined,
    suggestedTag: storedTags({ tag: raw.suggestedTag })[0],
    pending: parsePending(raw.pending),
    dismissedPending: parseDismissed(raw.dismissedPending),
    pullRequests: parsePullRequestLinks(raw.pullRequests),
    repo: parseCodeRepo(raw.repo),
    firstMessage: asString(raw.firstMessage).slice(0, MAX_FIRST_MESSAGE) || undefined,
    manual: isJson(raw.manual) && (raw.manual.tags === true || raw.manual.section === true) ? { ...(raw.manual.tags === true ? { tags: true as const } : {}), ...(raw.manual.section === true ? { section: true as const } : {}), ...parseTagsByHand(raw.manual) } : undefined,
    resting: raw.resting === true || undefined,
    remoteSession: /^cse_\w{1,100}$/.test(asString(raw.remoteSession)) ? asString(raw.remoteSession) : undefined,
    untrusted: raw.untrusted === true || undefined,
    project: typeof raw.project === 'string' && path.isAbsolute(raw.project) ? raw.project : undefined,
    spawned: raw.spawned === true || undefined,
    spawnedBy: /^[\w-]{1,100}$/.test(asString(raw.spawnedBy)) ? asString(raw.spawnedBy) : undefined,
    fromRun: raw.fromRun === true || undefined,
    strictModes: raw.strictModes === true || undefined,
    restWhenDone: raw.restWhenDone === true || undefined,
    hidden: raw.hidden === true || undefined,
    queued: parseQueue(raw.queued),
    pausedUntil: typeof raw.pausedUntil === 'number' && raw.pausedUntil > 0 ? raw.pausedUntil : undefined,
    pausedCrons: typeof raw.pausedCrons === 'number' && Number.isInteger(raw.pausedCrons) && raw.pausedCrons > 0 ? raw.pausedCrons : undefined,
    worktree: parseWorktree(raw.worktree),
    toldPlace: asString(raw.toldPlace) || undefined,
    checkpointFrom: storedTurn(raw.checkpointFrom),
    filesMovedOn: raw.filesMovedOn === true || undefined,
    leftConversations: storedLeft(raw.leftConversations),
    rewound: storedRewound(raw.rewound),
    versions: storedVersions(raw.versions),
    toldSharedBrowser: raw.toldSharedBrowser === true || undefined,
    toldChrome: raw.toldChrome === true || undefined,
    accountsBrowser: raw.accountsBrowser === 'chrome' || raw.accountsBrowser === 'shared' ? raw.accountsBrowser : undefined,
    account: typeof raw.account === 'string' && raw.account && ACCOUNT_ID.test(raw.account) ? raw.account : undefined,
    provider: isWorkerCli(raw.provider) ? raw.provider : undefined,
    // an agent's own commands (a session on Claude has its folder's): offered before its process starts again
    commands: isWorkerCli(raw.provider) && Array.isArray(raw.commands) && raw.commands.length ? storedCommands(raw.commands) : undefined,
    providerConversations: storedByCli(raw.providerConversations, isWorkerCli, (value) => (typeof value === 'string' && AGENT_CONVERSATION.test(value) ? value : undefined)),
    providerSeen: storedByCli(raw.providerSeen, (key): key is Provider => key === 'claude' || isWorkerCli(key), (value) => (typeof value === 'number' && Number.isInteger(value) && value >= 0 ? value : undefined)),
    providerModels: storedByCli(raw.providerModels, isWorkerCli, (value) => (typeof value === 'string' && isModelName(value) ? value : undefined)),
    providerOptions: storedByCli(raw.providerOptions, isWorkerCli, storedChoices),
    agentOptions: isWorkerCli(raw.provider) && storedOptions(raw.agentOptions).length ? storedOptions(raw.agentOptions) : undefined,
    limitOrigin: parseLimitOrigin(raw),
    agentLimits: storedByCli(raw.agentLimits, isWorkerCli, (value) => (typeof value === 'number' && value > 0 ? value : undefined)),
    pendingHandoff: parseRelay(raw.pendingHandoff),
    pendingSwitch: isJson(raw.pendingSwitch) && (raw.pendingSwitch.to === 'claude' || isWorkerCli(raw.pendingSwitch.to)) && (raw.pendingSwitch.reason === 'limit' || raw.pendingSwitch.reason === 'user')
      ? { to: raw.pendingSwitch.to, reason: raw.pendingSwitch.reason }
      : undefined,
    accountChosen: raw.accountChosen === true || undefined,
    signedOut: raw.signedOut === true || undefined,
    toldSecrets: raw.toldSecrets === true || undefined,
    toldWorkers: raw.toldWorkers === true || undefined,
    trigger: parseTriggerTag(raw.trigger),
    team: parseTeamTag(raw.team),
    runEnd: RUN_ENDS.find((end) => end === raw.runEnd),
    role: ROLE_NAME.test(asString(raw.role)) ? asString(raw.role) : undefined,
    allowedTools: parseAllowRules(raw.allowedTools)?.length ? parseAllowRules(raw.allowedTools)! : undefined,
    restrict: storedRestrict(raw.restrict),
    // fields of older versions (restricted, permissions, lastSeq) are ignored: they are not stored any more, or recomputed
    stateSince: asNumber(raw.stateSince), createdAt: asNumber(raw.createdAt), turns: asNumber(raw.turns),
    subagents: [], command: asString(raw.command), lastMessage: asString(raw.lastMessage), lastWords: asString(raw.lastWords) || undefined, result: isJson(raw.result) && asString(raw.result.text) ? { text: asString(raw.result.text).slice(0, 400), turn: asNumber(raw.result.turn) } : undefined, error: asString(raw.error) || undefined, resumable: raw.resumable === true,
  };
}

function parseCodeRepo(raw: unknown): CodeRepo | undefined {
  if (!isJson(raw)) return undefined;
  const [root, main, branch] = [raw.root, raw.main, raw.branch].map((value) => asString(value));
  if (!path.isAbsolute(root) || !path.isAbsolute(main)) return undefined;
  return { root, main, ...(branch ? { branch: branch.slice(0, 200) } : {}) };
}

/** The restrictions of a saved session; undefined when none, or when they no longer fit. */
function storedByCli<K extends string, V>(raw: unknown, known: (key: string) => key is K, valid: (value: unknown) => V | undefined): Partial<Record<K, V>> | undefined {
  if (!isJson(raw)) return undefined;
  const kept = Object.fromEntries(Object.keys(raw).filter(known).flatMap((key) => { const value = valid(raw[key]); return value === undefined ? [] : [[key, value]]; }));
  return Object.keys(kept).length ? kept as Partial<Record<K, V>> : undefined;
}

function storedRestrict(raw: unknown): TriggerRestrict | undefined {
  const restrict = raw === undefined ? null : parseRestrict(raw);
  return typeof restrict === 'object' && restrict && isRestricted(restrict) ? restrict : undefined;
}

/** The pending lines of a saved session, with their ids and ages; undefined when none is valid. */
function parsePending(raw: unknown): PendingItem[] | undefined {
  const items = asArray(raw).filter(isJson).filter((item) => /^[\w-]{1,40}$/.test(asString(item.id)) && asNumber(item.since) > 0);
  const previous = items.map((item) => ({ id: asString(item.id), text: asString(item.text), since: asNumber(item.since) }));
  const kept = cleanPending(previous.map((item) => item.text), 0, previous);
  return kept.length ? kept : undefined;
}

/** The pending lines the user removed from a saved session; undefined when none. */
function parseDismissed(raw: unknown): string[] | undefined {
  const lines = asArray(raw).map((line) => asString(line)).filter(Boolean).slice(-MAX_DISMISSED);
  return lines.length ? lines : undefined;
}

/** What a saved session keeps of the trigger that started it. */
function parseTriggerTag(raw: unknown): TriggerTag | undefined {
  if (!isJson(raw) || !TRIGGER_ID.test(asString(raw.id))) return undefined;
  const role = asString(raw.role);
  return { id: asString(raw.id), name: asString(raw.name).slice(0, 60), ...(ROLE_NAME.test(role) ? { role } : {}) };
}

function parseTeamTag(raw: unknown): TeamTag | undefined {
  if (!isJson(raw) || !TEAM_ID.test(asString(raw.runId)) || !TEAM_ID.test(asString(raw.teamId))) return undefined;
  const member = asString(raw.member);
  if (member !== LEAD && !MEMBER_ID.test(member)) return undefined;
  const agent = asString(raw.agent);
  const copy = asNumber(raw.copy);
  return { runId: asString(raw.runId), teamId: asString(raw.teamId), name: asString(raw.name).slice(0, 60), member, ...(AGENT_ID.test(agent) ? { agent } : {}), ...(copy && copy > 0 ? { copy: Math.min(99, Math.floor(copy)) } : {}) };
}

const MERGE_PROBLEMS: ReadonlySet<string> = new Set(['dirty', 'behind', 'overlap', 'elsewhere', 'git', 'stopped']);

/** A saved session's worktree; a merge that was asked when the server stopped is told as stopped (its turn was cut). */
function parseWorktree(raw: unknown): WorktreeInfo | undefined {
  if (!isJson(raw)) return undefined;
  const [branch, base, root, mainRoot, home] = [raw.branch, raw.base, raw.root, raw.mainRoot, raw.home].map((value) => asString(value));
  if (!branch || !base || !path.isAbsolute(root) || !path.isAbsolute(mainRoot) || !path.isAbsolute(home)) return undefined;
  const status = isJson(raw.status) ? {
    ahead: asNumber(raw.status.ahead), behind: asNumber(raw.status.behind), files: asNumber(raw.status.files), dirty: asNumber(raw.status.dirty), head: asString(raw.status.head),
  } : undefined;
  const merge = isJson(raw.merge) ? raw.merge : null;
  const thenOff = merge?.thenOff === true ? { thenOff: true as const } : {};
  const problem = merge && isJson(merge.problem) && MERGE_PROBLEMS.has(asString(merge.problem.kind)) ? merge.problem as MergeProblem : { kind: 'stopped' as const };
  return {
    branch, base, root, mainRoot, home, ...(status ? { status } : {}), ...(raw.canPr === true ? { canPr: true } : {}),
    ...(raw.borrowed === true ? { borrowed: true } : {}),
    ...(merge ? { merge: { step: 'failed' as const, problem: merge.step === 'failed' ? problem : { kind: 'stopped' as const }, ...thenOff } } : {}),
  };
}

/** Who handed a thread over and from which event, as stored; undefined when it does not fit. */
function parseRelay(raw: unknown): SessionInfo['pendingHandoff'] {
  if (!isJson(raw) || !(raw.from === 'claude' || isWorkerCli(raw.from))) return undefined;
  return { from: raw.from, since: typeof raw.since === 'number' && Number.isInteger(raw.since) && raw.since >= 0 ? raw.since : null };
}

/** The agent a limit made it leave; before 2.3.1 only Claude, as two fields. */
function parseLimitOrigin(raw: Record<string, unknown>): SessionInfo['limitOrigin'] {
  const { agent, backAt } = isJson(raw.limitOrigin) ? raw.limitOrigin : { agent: raw.limitHandoff === true ? 'claude' : undefined, backAt: raw.claudeBackAt };
  if (agent !== 'claude' && !isWorkerCli(agent)) return undefined;
  return { agent, ...(typeof backAt === 'number' && backAt > 0 ? { backAt } : {}) };
}

/** The queued messages of a saved session, with how many pictures and files each had (their content is lost: see Session.dropLostAttachments). */
function parseQueue(raw: unknown): SessionInfo['queued'] {
  if (!Array.isArray(raw)) return undefined;
  const count = (value: unknown) => (typeof value === 'number' && Number.isInteger(value) && value > 0 ? value : 0);
  const queued = raw.flatMap((item): QueuedMessage[] => {
    if (!isJson(item) || !asString(item.id)) return [];
    const [images, files] = [count(item.images), count(item.files)];
    if (!asString(item.text) && !images && !files) return [];
    const handoff = item.handoff === 'claude' || isWorkerCli(item.handoff) ? item.handoff : undefined;
    const relay = handoff ? parseRelay(item.relay) : undefined;
    return [{ id: asString(item.id), text: asString(item.text), ...(images ? { images } : {}), ...(files ? { files } : {}), ...(handoff ? { handoff } : {}), ...(relay ? { relay } : {}), ...(item.quiet === true ? { quiet: true as const } : {}) }];
  });
  return queued.length ? queued : undefined;
}
