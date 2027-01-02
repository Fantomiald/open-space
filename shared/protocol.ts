// The contract between the browser and the bridge (the Node server driving Claude Code).
// Everything goes through one JSON WebSocket. Erasable syntax only: Node reads this file as is
// (no compilation step), and so does Vite.
import type { AppPreferences } from './app-preferences.ts';
import type { GitAction, GitFile, GitOutcome, GitRange, GitState, MergeMethod, PrAction, PrDetail, PrPilot } from './git.ts';
import type { CutReason } from './cuts.ts';
import type { RailPage, RailShortcut } from './rail.ts';
import type { Absence } from './absence.ts';
import type { AccountColor } from './account-colors.ts';
import type { CustomStyle, SavedStyle } from './custom-style.ts';
import type { AccountApi } from './api-accounts.ts';
import type { Dashboard } from './dashboards.ts';
import type { SavedWallpaper, WallpaperVersion } from './wallpapers.ts';
import type { ListSections } from './list-sections.ts';
import type { CodeRepo, TagRules } from './tag-rules.ts';
import type { AgentRole, AutomataState } from './automata.ts';
import type { RunEnd, TriggerInput, TriggerRestrict, TriggersState, TriggerTag } from './triggers.ts';
import type { Agent, LibraryAgent } from './agents.ts';
import { type AddedAgent, addedAgent, type BuiltInCli, BUILT_IN_CLIS, type ImageAgentChoice, isBuiltIn, type Relay, type WorkerCli } from './providers.ts';
import type { TeamInput, TeamsState, TeamTag } from './teams.ts';
import type { KeysCard, KeysState, SecretEntry, VaultScope } from './secrets.ts';
import type { MessengerInput } from './messengers.ts';
import type { BrowserAction, BrowserInput, BrowserState, PageElement } from './browser.ts';
import type { AppLog, InstalledApp, SimulatorApp, SimulatorAppAction } from './simulator-app.ts';
import type { SimulatorSettings, SimulatorSettingsAction } from './simulator-settings.ts';
import type { ScreenElement, SimulatorAction, SimulatorDevice, SimulatorInput, SimulatorState, AndroidSupport, SimulatorSupport } from './simulator.ts';
import type { PathEntry, TextPlace } from './file-mentions.ts';
import type { Ticket } from './tickets.ts';
import type { ClaudeDefaults, ClaudeSettings } from './claude-settings.ts';
import type { Language } from './i18n.ts';
import type { ShortcutAction } from './shortcuts.ts';
import type { ToolLogos } from './tool-logos.ts';
import type { HiddenServers, ToolsState, ToolUses } from './tools.ts';
import type { CatalogMod, ModAnswer, ModInfo, ModSort, ModSettings } from './mods.ts';
import type { DevServer, EditorChoice, OpenedFile, OpenTarget, ProjectCommand, TerminalChoice, TerminalKind, TerminalMode, TerminalTab } from './terminal.ts';
import type { ComputerAnswer, ComputerApp, ComputerState, ComputerSupport } from './computer.ts';
import type { CostReport } from './usage.ts';
import type { MachineInfo, MachineKnown, MachineLinking, MachineSnapshot } from './machines.ts';
import type { DeviceKind, DevicePermissions, DeviceScope, DevicesState, DeviceVia } from './devices.ts';
import type { PushDetail } from './push.ts';
import type { SavedTag, TagFallback, TagsByHand } from './tags.ts';

/**
 * The longest text a message may carry (the server drops a longer one; the page refuses it first and keeps it in the
 * field). Room for a pasted log or document: about 125k tokens.
 */
export const MAX_TEXT = 500_000;

export interface PlanItem { text: string; status: 'pending' | 'in_progress' | 'completed' }

/**
 * What happens in a session. `who` is "chef" (the main agent) or the id of the Task/Agent call
 * that started a sub-agent.
 */
export type OfficeEvent =
  /** a message was sent to the session */
  /** a message from the user; `images`: the pictures sent with it, by name under /attachments/; `files`: the other files */
  | { k: 'start'; text: string; images?: string[]; files?: UploadedFile[]; /** the handoff to another provider, not the user's words */ handoff?: true; /** an external agent's report the thread shows otherwise (an image's): not the user's words either */ quiet?: true; sender?: SessionSender; steered?: true }
  | { k: 'init'; model: string }
  | { k: 'think'; who: string }
  /** `provider`: said by an agent, in a session that runs on it (absent: Claude) */
  /** `renamed`: what `who` is called from there on, another external agent having taken its work over (an image run) */
  | { k: 'say'; who: string; text: string; provider?: WorkerCli; renamed?: string; relay?: { to: WorkerCli; failure: ImageFailure } }
  | { k: 'plan'; items: PlanItem[] }
  /** `workflow`: the workflow it works in, by its description (Claude Code's Workflow tool), absent for an Agent call */
  | { k: 'hire'; id: string; type: string; name: string; task: string; prompt: string; workflow?: string; worker?: WorkerCli }
  | { k: 'act'; who: string; id: string; tool: string; detail: string }
  /** `output`: what it gave back, kept short (server/coding/src/claude/stream/actions.rs); absent in logs of older versions */
  /** `quiet`: an agent's call that gave nothing back: the page shows no "(No content)" for it */
  | { k: 'act_done'; who: string; id: string; ok: boolean; output?: ToolOutput; quiet?: true }
  /** what an Edit, MultiEdit or Write call (`id`, its act) changed in its file, as Claude Code made the diff */
  | { k: 'diff'; who: string; id: string; diff: FileDiff }
  /** the report a sub-agent hands back to the main agent */
  | { k: 'report'; who: string; text: string; provider?: WorkerCli }
  /** a sub-agent finished its work */
  | { k: 'leave'; who: string; ok: boolean; tokens: number; tools: number; ms: number; failure?: ImageFailure }
  /** questions = an AskUserQuestion call, answered with a reply instead of yes/no */
  | { k: 'ask'; who: string; requestId: string; tool: string; detail: string; canAlways: boolean; callId?: string; always?: string[]; questions?: Question[]; secrets?: string[]; keys?: KeysCard; declinable?: boolean; diff?: FileDiff; reason?: string; cause?: string }
  | { k: 'ask_done'; requestId: string; allow: boolean; cancelled?: boolean; reason?: string }
  /** a turn ended */
  | { k: 'end'; ok: boolean; text: string; ms: number; stopped?: boolean }
  | { k: 'error'; message: string }
  /**
   * a message from another Claude Code session (its SendMessage tool), `from`: that session's name. It started the turn
   * it comes with, but Claude Code only tells it at the turn's end: the thread shows it at the top of that turn.
   */
  /** `subagent`: written by one of the session's own sub-agents (the id of its Task call), not by another session */
  | { k: 'peer'; from: string; text: string; subagent?: string }
  /**
   * a command the user ran with "!" in the session's folder, without Claude (like Claude Code's bash mode), then its
   * end: `output` is what it wrote (the end of it when long), `code` null when it was stopped after too long
   */
  | { k: 'shell'; id: string; command: string }
  /** `code` null: stopped, by the user (`byUser`) or after two minutes */
  | { k: 'shell_done'; id: string; code: number | null; output: string; ms: number; byUser?: true }
  /** files a session's Claude (or one of its sub-agents) sent the user with its SendUserFile tool, and what it said of them */
  /** `generated`: a picture an agent made for the session (the generate_image tool): who made it, from what, its size in pixels */
  | { k: 'files'; who: string; caption?: string; files: SentFile[]; generated?: GeneratedPicture; result?: ResultInfo }
  /** a page Claude published on claude.ai with its Artifact tool: its address there, and `stored` the copy of its HTML under /attachments/ (null when it could not be kept) */
  | { k: 'artifact'; who: string; title: string; url: string; stored: string | null; /** the page with the files it loads, served under /pages/ */ bundle?: string }
  /** the conversation was summarized to free its context (/compact, or automatically when full): its size before and after, in tokens */
  | { k: 'compact'; auto: boolean; before: number; after: number; idle?: true }
  /** /clear: Claude goes on in a new, empty conversation */
  | { k: 'cleared' }
  /** a note of Snowkite in the thread ("the last exchanges of the conversation it resumes") */
  | { k: 'note'; text: string }
  /**
   * what became of an isolated session's branch (see WorktreeInfo): its base moved on since it started (`behind`
   * commits, the session catches up before merging), merged into its base, thrown away, kept without its folder, or
   * cleaned from the branches panel; the session then goes on in the main checkout
   */
  | { k: 'branch'; what: BranchNews; branch: string; base: string; behind?: number }
  /** the session changed state (see SessionState) */
  | { k: 'state'; state: SessionState; reason?: string }
  /**
   * what its git repository held at the end of turn `turn`, kept as checkpoint `n` (server/checkpoints.ts), with the
   * `files` that changed since the state before; with `undo`, the files were brought back to the end of turn `undo`
   * (`files` written or removed) and `n` keeps what they were just before
   */
  | { k: 'checkpoint'; n: number; turn: number; files: number; undo?: number }
  /** the events `from` to `to` are out of the thread (shared/cuts.ts), kept in the log: gone back before them, or another version of the last answer shown */
  | { k: 'cut'; why: CutReason; from: number; to: number; exchanges?: number; files?: number }
  /** the cut `of` no longer holds: what it hid is back */
  | { k: 'uncut'; of: number }
  /** a new session that goes on from a message of the session `from` */
  | { k: 'forked'; from: string; name: string };

/**
 * A file a session sent: `title` its own name; `stored` the copy under /attachments/ (null when it could not be kept: too
 * big, gone); `image`: shown in the thread (png, jpeg, gif, webp, svg); `page`: an HTML page shown in a preview, unless
 * Claude sent it as a mere attachment; `video`: played in the page; any other file is offered for download.
 */
/** Sent files read in the viewer (Markdown rendered), served as plain text so they never run in the page. */
export const TEXT_EXTENSIONS: ReadonlySet<string> = new Set(['md', 'markdown', 'txt', 'log', 'csv', 'tsv', 'json', 'yaml', 'yml', 'toml']);

/** A picture an agent made with the generate_image tool (server/coding/src/agents/tasks/registry.rs). */
export interface GeneratedPicture { by: WorkerCli; prompt: string; width?: number; height?: number; run?: string }

export interface ImageFailure { by: WorkerCli; cause: 'limit' | 'signedOut' | 'noImage' | 'error'; reason: string }

export type CheckStatus = 'passed' | 'failed' | 'stale' | 'unseen';
/** `status`: read from the session's own commands (server/result-card.ts), never from what the agent says */
/** `label`: what it checks, in the agent's words; `output`: what it wrote; `fixed`: it failed earlier in the session, and passes now */
export interface ResultCheck { command: string; label?: string; status: CheckStatus; output?: ToolOutput; fixed?: true }
/** A result card (the show_result tool): `labels` name its files, in their order; none when only its checks show the work. */
export interface ResultInfo { title: string; labels: string[]; checks: ResultCheck[] }

export interface SentFile { title: string; stored: string | null; image: boolean; page?: true; video?: true; /** the page with the files it loads, served under /pages/ */ bundle?: string; size: number }

export interface ClaudeInfo { found: boolean; version?: string; path?: string }

/**
 * Who Claude Code is signed in as (`claude auth status`): the account every session uses. `busy` while a login or a
 * logout asked from the settings runs, `failed` why the last one did not work.
 */
export interface ClaudeAccount { loggedIn: boolean; email?: string; org?: string; orgId?: string; plan?: string; via?: string; signedInUntil?: string; busy?: 'login' | 'logout'; failed?: string }
/** `ClaudeAccount.failed` as a phone gets it: the reason can name paths of the computer, so it stays there (server/src/devices/linked/device_scope.rs) */
export const FAILED_ON_COMPUTER = '\u0000computer';

/** The main account: Claude Code's own sign-in (no CLAUDE_CONFIG_DIR). */
export const MAIN_ACCOUNT = '';
/** an account's id: the main one's (empty), or the folder name of an added one */
export const ACCOUNT_ID = /^[a-z0-9-]{0,24}$/;

/**
 * A Claude account the sessions can run on: the main one (id MAIN_ACCOUNT), or one added in Snowkite, signed in in a
 * Claude Code config folder of its own whose other files are the main one's (server/common/src/settings/accounts.rs). `quota`: its last usage.
 */
export interface AccountInfo extends ClaudeAccount { /** signed in as far as Claude Code knows, but Claude refused it */ expired?: true; id: string; name: string; quota: Quota | null; api?: AccountApi; spent?: number; /** models this month's `spent` misses, for want of a price */ uncounted?: string[]; pinnedEmail?: string; color?: AccountColor }

export const needsSignIn = (account: Pick<AccountInfo, 'loggedIn' | 'expired'>): boolean => !account.loggedIn || !!account.expired;

export function accountMoved(account: Pick<AccountInfo, 'loggedIn' | 'email' | 'pinnedEmail'>): boolean {
  return account.loggedIn && !!account.email && !!account.pinnedEmail && account.email.toLowerCase() !== account.pinnedEmail.toLowerCase();
}

/**
 * Where the Mac app is with a new Snowkite: looking for one when asked (`checking`, then `upToDate` or `failed`),
 * downloading the one found (`percent` 0 to 100), then ready to install by restarting the app.
 */
export type AppUpdate = { state: 'checking' } | { state: 'upToDate' } | { state: 'failed'; text: string }
  | { state: 'downloading'; version: string; percent: number } | { state: 'ready'; version: string };

/** Where `claude update` run from the page is: `text` the reason it failed. */
/** An agent's program: its version when it says it, and whether Snowkite knows the command that updates it. */
export interface AgentProgram { version?: string; updates: boolean }
export type ClaudeUpdate = { state: 'checking' } | { state: 'upToDate'; version: string } | { state: 'updated'; from: string; version: string } | { state: 'failed'; text: string };

/** One usage window of the subscription: "five_hour", "seven_day", or another one Claude Code reports. */
export interface QuotaWindow { name: string; utilization: number; resetsAt: number | null }
/**
 * The five-hour window and every window reported, five-hour included. `fiveHour` and `resetsAt` (Unix seconds) are null on
 * a plan without one (Max Ultra: only the week). `seenAt`: when the server last got it (milliseconds), absent before.
 */
export interface Quota { fiveHour: number | null; resetsAt: number | null; windows: QuotaWindow[]; seenAt?: number }

/** The quota of the windows Claude Code reported, its five hours taken out when there is one; none without a window. */
export function quotaOf(windows: QuotaWindow[]): Quota | null {
  if (!windows.length) return null;
  const fiveHour = windows.find((window) => window.name === 'five_hour');
  return { fiveHour: fiveHour?.utilization ?? null, resetsAt: fiveHour?.resetsAt ?? null, windows };
}

/** How full the account is: its fullest window still running, 0 without any. */
export function quotaPeak(quota: Quota, nowSeconds: number): number {
  return quota.windows.filter((window) => window.resetsAt === null || window.resetsAt > nowSeconds).reduce((most, window) => Math.max(most, window.utilization), 0);
}

// ════════════════════════════════════════════════════════════════════════════════════════════
// Snowkite's protocol: N sessions, one WebSocket. Every event carries its sessionId and a
// per-session sequence number, so a client that reconnects can ask for what it missed.
// ════════════════════════════════════════════════════════════════════════════════════════════

/**
 * starting: process launching, init not seen yet
 * work:     a turn is running
 * perm:     a tool call waits for the user (a yes/no, or the answers to an AskUserQuestion call)
 * wait:     nothing is running, the ball is in the user's court (turn finished, or session not started yet)
 * done:     the claude process ended by itself, cleanly
 * closed:   the user closed it (resumable)
 * error:    the process died abnormally, or could not start
 */
export type SessionState = 'starting' | 'work' | 'perm' | 'wait' | 'done' | 'closed' | 'error';

export interface QuestionOption { label: string; description: string }

/** One question of an AskUserQuestion call (1 to 4 per call, 2 to 4 options each). */
/** `hint`: what the question is about, under it (the description an MCP server gives a value). */
export interface Question { question: string; header: string; options: QuestionOption[]; multiSelect: boolean; hint?: string }

/** A tool call waiting for the user's yes or no, or, when `questions` is set, for the answers to an AskUserQuestion call. */
/** `always`: what "Toujours" would allow for the rest of the session, in words (one line per rule). */
/**
 * `secrets`: the names of keys the agent asks for with `os-secret ask` (see shared/secrets.ts); `detail` is then what they are for.
 * `diff`: what a file change would change; `reason`: what the agent wrote just before asking.
 */
/** `declinable`: questions an MCP server asks (an elicitation), which the user may refuse to answer with a no. */
export interface PermissionPrompt { requestId: string; who: string; tool: string; detail: string; canAlways: boolean; always?: string[]; questions?: Question[]; secrets?: string[]; keys?: KeysCard; declinable?: boolean; diff?: FileDiff; reason?: string; cause?: string }

/** Claude Code permission modes offered per session (bypassPermissions and dontAsk are left out on purpose). */
export const PERMISSION_MODES = ['auto', 'acceptEdits', 'manual', 'plan'] as const;
export type PermissionMode = (typeof PERMISSION_MODES)[number];
export const DEFAULT_PERMISSION_MODE: PermissionMode = 'auto';
export const isPermissionMode = (value: unknown): value is PermissionMode => PERMISSION_MODES.some((mode) => mode === value);

/** A sub-agent at work: `id` is the id of the Agent/Task call that started it (the `who` of its events). */
export interface SubagentInfo { id: string; name: string; type: string; task?: string }
import type { WorkerOption } from './agent-options.ts';
export type { WorkerOption, WorkerOptionValue } from './agent-options.ts';
export { type AddedAgent, agentClis, IMAGE_AGENTS, type ImageAgentChoice, imageOrder, isWorkerCli, providerCan, providerName, type ProviderCapability, type WorkerCli } from './providers.ts';
/**
 * Each built-in agent of shared/providers.ts in the settings: `<cli>Worker`, whether sessions may hand it work or run on it, when its
 * CLI is found; `<cli>Model`, the model it runs on when the session names none ('' for the CLI's own).
 */
export type WorkerPreferences = { [Cli in BuiltInCli as `${Cli}Worker`]: boolean } & { [Cli in BuiltInCli as `${Cli}Model`]: string };
export const workerKey = (cli: BuiltInCli) => `${cli}Worker` as const;
export const workerModelKey = (cli: BuiltInCli) => `${cli}Model` as const;
/** Every agent on, on its own model. */
export const DEFAULT_WORKER_PREFERENCES = Object.fromEntries(BUILT_IN_CLIS.flatMap((cli) => [[workerKey(cli), true], [workerModelKey(cli), '']])) as WorkerPreferences;
type AgentPreferences = Partial<WorkerPreferences> & { agents?: AddedAgent[] };
/** Whether sessions may use an agent; an added one no longer in the settings is off. */
export const agentOn = (cli: WorkerCli, preferences: AgentPreferences): boolean => (isBuiltIn(cli) ? preferences[workerKey(cli)] !== false : addedAgent(preferences, cli)?.on ?? false);
/** The model an agent runs on when nothing else names one ('' for its own). */
export const agentModel = (cli: WorkerCli, preferences: AgentPreferences): string => (isBuiltIn(cli) ? preferences[workerModelKey(cli)] : addedAgent(preferences, cli)?.model) ?? '';
/** The settings to change for an agent to be on or off, or on another model. */
export function agentChange(cli: WorkerCli, preferences: AgentPreferences, change: { on?: boolean; model?: string }): Partial<Preferences> {
  if (!isBuiltIn(cli)) return { agents: (preferences.agents ?? []).map((agent) => (agent.id === cli ? { ...agent, ...change } : agent)) };
  return { ...(change.on !== undefined ? { [workerKey(cli)]: change.on } : {}), ...(change.model !== undefined ? { [workerModelKey(cli)]: change.model } : {}) };
}
/** A review reads and answers; a task may change files. */
/** `image`: a picture generated from a description, shown in the thread; nothing written in the folder. */
export type WorkerKind = 'review' | 'task' | 'image';
export type WorkerSignIn = 'ready' | 'signedOut';
export interface WorkerModel { id: string; name: string }
export interface WorkerLimit { percent: number; windowMinutes: number; resetsAt: number }
/** `options`: what its sessions can be set to besides the model, as it last said (shared/agent-options.ts) */
export interface WorkerDetails { models: WorkerModel[]; limits: WorkerLimit[]; plan?: string; options?: WorkerOption[]; /** what signs in to another account of an agent, in a terminal */ signIn?: string }
/** A helper another CLI runs for a session (server/coding/src/agents/tasks/registry.rs); `since`: when it started, in ms. */
export interface WorkerInfo { id: string; name: string; worker: WorkerCli; kind: WorkerKind; since: number }
/**
 * A command Claude Code runs in the background (Bash with run_in_background, Monitor…): it wakes the session up when it ends.
 * `kind`: a Bash command (Claude Code also counts a Monitor call as one), or a monitor of an MCP server or a web socket; left
 * out for any other type, and in a session saved before it was kept.
 */
export interface BackgroundTask { id: string; description: string; kind?: 'shell' | 'monitor' }

/** Why a session waits for the user. */
export type AttentionKind = 'permission' | 'question' | 'finished' | 'error';

/** What a folder would run of its own with a session: its hooks and MCP servers ("event : command", "name : command"), and whether it has a CLAUDE.md. */
export interface FolderCode { hooks: string[]; mcpServers: string[]; settings: string[]; instructions: boolean }

/** What the user chose when an agent hit its usage limit ('away') or when it came back ('back'). */
export type LimitChoice = WorkerCli | 'claude' | 'wait' | 'stay' | `account:${string}`;

/**
 * One question for every session the same usage limit stopped (server/coding/src/agents/specs/limit_question.rs): go on with another agent or
 * wait ('away'), or, once the limit resets, go back to the agent they left or stay ('back').
 */
export interface LimitQuestion { id: string; account: string; direction: 'away' | 'back'; resetsAt: number | null; sessions: string[]; answer?: LimitChoice; /** the agent that hit its limit, or that is back; absent: Claude */ agent?: WorkerCli }

export interface SessionSender { id: string; name: string }

export interface QueuedMessage { id: string; text: string; /** how many pictures go with it */ images?: number; /** how many other files */ files?: number; /** the thread so far, for a provider taking over (server/coding/src/agents/specs/handoff.rs): sent alone, shown as one line */ handoff?: WorkerCli | 'claude'; /** with `handoff`: who handed over and from which event, told again with the next message if its turn fails */ relay?: { from: 'claude' | WorkerCli; since: number | null }; /** an external agent's report the thread already shows (an image's): sent alone, not shown */ quiet?: true; /** the pictures as kept in the attachments, the files by their upload ids: found again after a restart */ keptImages?: string[]; keptFiles?: string[]; sender?: SessionSender; /** its turn failed or was stopped by the user: it stays until they send the queue or write again */ held?: true; steering?: true }

/** A file of any kind the user sent with a message: `id` as uploaded (POST /upload, see server/common/src/files/guard/uploads.rs) */
export interface UploadedFile { id: string; name: string; size: number }

export type ImageType = 'image/png' | 'image/jpeg' | 'image/gif' | 'image/webp';
/** A picture sent with a message (a pasted or dropped screenshot), in base64. */
export interface ImageUpload { mediaType: ImageType; data: string }

/**
 * A file a session wrote, against the last commit of its repository. `outside`: not in a git repository, so without a
 * diff. `patch`: its unified diff from the first hunk on, empty when binary, or cut (`truncated`) when too long.
 */
export interface FileChange { path: string; status: 'modified' | 'added' | 'deleted' | 'outside'; added: number; removed: number; patch: string; binary?: true; truncated?: true }

/** A part of a diff: where it starts in the file before and after, and its lines, each after " ", "-" or "+". */
export interface DiffHunk { oldStart: number; newStart: number; lines: string[] }

/**
 * What one Edit, MultiEdit or Write call changed, as Claude Code's own diff of it (structuredPatch): `path` from the
 * session's folder when inside it; `created`: a new file, all added; `truncated`: lines left out past the first ones.
 */
export interface FileDiff { path: string; created: boolean; added: number; removed: number; hunks: DiffHunk[]; truncated?: true }

/** What a tool call gave back, for the thread: its first lines and how many it had (`read`: a file read, only counted). */
/** `image`: the stored name (server/common/src/files/guard/attachments.rs) of the picture a Read call gave back, shown with the detailed actions. */
/** `end`: its last lines, when `lines` stops before them; `tests`: what a test runner counted (server/coding/src/claude/stream/actions.rs) */
export interface ToolOutput { lines: string[]; total: number; read?: true; image?: string; end?: string[]; tests?: TestCount }
export interface TestCount { passed: number; failed: number }
/** What a session changed: the files with changes not committed yet, the latest first; `touched`: all the files it wrote. */
export interface SessionChanges { files: FileChange[]; added: number; removed: number; touched: number }

/** What the page asks of an isolated session's branch (the `branch` message). */
export const BRANCH_ACTIONS = ['merge', 'pr', 'discard', 'refresh', 'dismiss', 'queue', 'leaveQueue'] as const;
export type BranchAction = (typeof BRANCH_ACTIONS)[number];

/** What a thread says of an isolated session's branch (the `branch` event). */
export type BranchNews = 'moved' | 'merged' | 'discarded' | 'kept' | 'cleaned';

/**
 * What an isolated session's branch holds against its base: commits ahead, commits the base got since (`behind`),
 * files changed (committed or not), files with changes not committed (`dirty`), its last commit (`head`), and the
 * ignored files only its folder has, or has in another version (`localFiles`, a folder ending with "/").
 */
export interface BranchStatus { ahead: number; behind: number; files: number; dirty: number; head: string; localFiles?: string[] }

/**
 * Why a merge did not go through: the session left changes not committed, the base moved on again, the main checkout
 * has uncommitted changes in files the branch changes too (`count`), the base is checked out in another worktree, git
 * refused (`text`), or the session stopped before it was done. From the queue: the rebase met conflicts (`files`), the
 * project's check is red, could not start or passed its limit (`output`: the end of what it wrote), or there is no check.
 */
export type MergeProblem =
  | { kind: 'dirty'; count: number } | { kind: 'behind' } | { kind: 'overlap'; count: number } | { kind: 'elsewhere'; folder: string }
  | { kind: 'git'; text: string } | { kind: 'stopped' } | { kind: 'conflict'; files: string[] } | { kind: 'red'; code: number; output: string }
  | { kind: 'noStart'; code: number; output: string } | { kind: 'timedOut'; minutes: number; output: string } | { kind: 'noCheck' };

/** What Snowkite does of a session in the queue of its repository and base; `fixing`: the session works on what stopped it. */
export type QueueStage = 'waiting' | 'preparing' | 'rebasing' | 'checking' | 'landing' | 'fixing';

/**
 * A session working on a branch of its own, in a git worktree (server/coding/src/git/worktrees/), so it never steps on the files of
 * the sessions working in the main checkout. Its `cwd` is then inside the worktree.
 */
export interface WorktreeInfo {
  /** its branch (os/lina-apple-pay) and the branch it merges into (main) */
  branch: string;
  base: string;
  /** the worktree's root, the main checkout's root, and the folder asked for in it, where the session goes back */
  root: string;
  mainRoot: string;
  home: string;
  /** what the branch holds, as looked at after each turn */
  status?: BranchStatus;
  /** a pull request can be opened (a remote, and `gh` installed) */
  canPr?: boolean;
  /** the project has a check command, which the queue runs before it merges */
  canCheck?: boolean;
  /** the folder and branch are a Claude Desktop session's: removing them here takes them from Desktop too, which the page says first */
  borrowed?: true;
  /** the folder was the user's before the session worked in it: switching the session off, or merging, leaves it */
  own?: true;
  /** the project's setup script still runs in it */
  settingUp?: true;
  /**
   * a merge under way: asked of the session (it squashes, catches up, settles the conflicts), then checked and done by
   * Snowkite at the end of its turn (`retried`: asked again once because the base moved meanwhile), or failed;
   * `thenOff`: the session switches off once merged. Or in the queue, since `at`: sent back to its session `returns` times,
   * the last one for `why`; `queued` on a failure: it came from the queue, where trying again takes it back
   */
  merge?: { step: 'asked'; retried: boolean; thenOff?: true } | { step: 'failed'; problem: MergeProblem; thenOff?: true; queued?: true }
    | { step: 'queued'; stage: QueueStage; at: number; returns?: number; why?: 'conflict' | 'red' };
}

/** A branch of a repository in the branches panel: a worktree in .claude/worktrees (Snowkite's or Claude Code's), or an os/* branch without one. */
export interface BranchRow {
  /** '' for a worktree on no branch */
  branch: string;
  /** its worktree, null when it has none */
  folder: string | null;
  base: string;
  /** who it is for and the conversation that works on it, as Snowkite noted them */
  name?: string;
  conversation?: string;
  /** its last commit, ms */
  at: number;
  /** its last commit (what the page saw: cleaning is refused if it changed since) */
  head: string;
  /** commits not in its base, and files with changes not committed */
  ahead: number;
  dirty: number;
  /** the ignored files only its folder has, or has in another version */
  localFiles?: string[];
  /** git could not read its folder: it is never cleaned on its own */
  unread?: true;
  /** nothing on it that its base lacks: it can go without losing anything */
  merged: boolean;
  /** made by Claude Code (claude --worktree), not by Snowkite */
  claude: boolean;
  /** its worktree is locked by a program still running (Claude Code in a terminal) or by hand: it is never cleaned */
  inUse?: true;
}

/** A branch the cleaning panel was told to remove, as the page saw it (see BranchRow). */
export interface CleanedBranch { branch: string; folder: string | null; head: string; dirty: number; localFiles?: string[]; unread?: true }

/** What the launcher knows of a folder in a git repository (see server/coding/src/git/worktrees/ folderRepo). */
/** What the new sessions of a project start on: the user's settings of it, then those its repository shares (snowkite.json). */
export interface ProjectDefaults { provider?: 'claude' | WorkerCli; model?: string; permissionMode?: PermissionMode; isolate?: boolean }
export interface FolderRepo {
  project?: ProjectDefaults;
  /** the main checkout's root, the folder's path in it, its branch and its local branches */
  root: string;
  sub: string;
  branch: string;
  branches: string[];
  /** files with changes not committed in the main checkout */
  dirty: number;
  /** branches with nothing left to merge, still lying around: the launcher reminds to tidy them from 3 on */
  merged: number;
}

/** An open pull request or issue of a repository, on its forge. */
export interface StartItem { number: number; title: string; url: string; author: string }

/** What a new session can start from besides the branches here, read when the user looks (the forge is asked). */
export interface StartPoints {
  /** the worktrees already there that no session nor program uses */
  worktrees: { folder: string; branch: string }[];
  /** the branches only the remote has */
  remote: string[];
  pulls: StartItem[];
  issues: StartItem[];
  /** the repository on its forge, "acme/web"; absent on none */
  repo?: string;
  /** why the forge could not be read */
  why?: string;
}

/** When the launcher offers to isolate a session: when another session works in the folder already, always, or never. */
export const ISOLATE_MODES = ['busy', 'always', 'never'] as const;
export type IsolateMode = (typeof ISOLATE_MODES)[number];

/** Where a session is in its Claude Code conversations: `resumable` once that one exists on disk. */
export interface ConversationPlace { conversationId?: string; forkOf?: string; forkAt?: string; resumable: boolean; /** the same for the agents it ran on besides Claude Code */ agents?: AgentsPlace }
export interface AgentsPlace { conversations?: Partial<Record<WorkerCli, string>>; seen?: Partial<Record<'claude' | WorkerCli, number>>; handoff?: { from: 'claude' | WorkerCli; since: number | null } }
/** A rewind that can still be undone: its cut in the thread, where the session was, and the checkpoint of its files then. */
export interface Rewound { cut: number; place: ConversationPlace; checkpoint?: number }
export interface AnswerVersion { from: number; to: number; model: string; place: ConversationPlace; /** its cut, while another one is shown */ cut?: number; checkpoint?: number }
export interface AnswerVersions { shown: number; list: AnswerVersion[] }

export interface SessionInfo {
  /** the machine it runs on (shared/machines.ts), set by this computer: its id then carries that prefix */
  machine?: string;
  /** SessionOptions.ref of the request that started it */
  ref?: string;
  /** also the Claude Code session id (the same UUID is used for --session-id and --resume) */
  id: string;
  name: string;
  cwd: string;
  /** requested model alias or full name; '' = Claude Code default */
  model: string;
  /** the model reported by Claude Code at init */
  activeModel: string;
  /** a duplicate, until it first starts: the Claude Code conversation it goes on from (--resume … --fork-session) */
  forkOf?: string;
  /** with `forkOf`: the message of that conversation it goes on from (--resume-session-at); absent: its end */
  forkAt?: string;
  /** the version of Claude Code its process runs (none without a process) */
  claudeVersion?: string;
  /** its conversation is being compacted: on its own (Claude Code near the limit, or Snowkite after a pause) or asked with /compact */
  compacting?: 'auto' | 'manual';
  /**
   * the last event before Snowkite compacted the conversation on its own, while nothing else happened since: what
   * came after is nothing new to read (no "read what X did" for it)
   */
  quietFrom?: number;
  /** chosen in the session; none = the model's default */
  effort?: Effort;
  /** Claude Code's ultracode: a workflow of several agents on every task, at any effort */
  ultracode?: boolean;
  /** Claude Code's fast mode, asked for: faster answers from the models that take it (in claude -p, this setting is its opt-in) */
  fastMode?: boolean;
  /**
   * why Claude Code does not serve fast mode while it is asked for: its fast_mode_disabled_reason ('extra_usage_disabled'…),
   * or 'cooldown' after a rate limit; told at the start and at each turn's end, not read back after a restart
   */
  fastModeBlocked?: string;
  permissionMode: PermissionMode;
  /** the name the session's Claude was last told it has; differs from `name` after a rename (or for older sessions) */
  introducedAs?: string;
  /** the short labels the user put on the session ("Pro", "PDF"), shown next to its name (shared/tags.ts); absent: none */
  tags?: string[];
  suggestedTag?: string;
  title?: string;
  titleDraft?: true;
  named?: true;
  /** runs without its folder's own settings (hooks, MCP servers): the folder was not trusted */
  untrusted?: boolean;
  /** what its agent says it leaves pending (set_pending tool, shared/pending.ts), oldest first; absent: nothing */
  pending?: PendingItem[];
  /** the pending lines the user removed: never taken back from set_pending (at most MAX_DISMISSED, the latest) */
  dismissedPending?: string[];
  /** what git says its folder holds that is not committed or not pushed (server/coding/src/git/worktrees/pending_git.rs); absent: nothing, or not a repository */
  git?: GitPending;
  /** what it was started for */
  ticket?: Ticket;
  /** the pull requests its agent linked (link_pull_request, server/coding/src/git/changes/forges.rs), oldest first; absent: none */
  pullRequests?: PullRequestLink[];
  repo?: CodeRepo;
  firstMessage?: string;
  manual?: { tags?: true; section?: true } & TagsByHand;
  autoTag?: string;
  /** put to rest by the user: its process is released and it waits in the break room until it gets a message */
  resting?: boolean;
  /** messages sent during a turn, oldest first: they leave together when the turn ends */
  queued?: QueuedMessage[];
  state: SessionState;
  /** epoch ms of the last state change */
  stateSince: number;
  /** epoch ms since which it works (starting, at work or waiting for a permission on the way), while it does */
  busySince?: number;
  /** its session on claude.ai while Remote Control is on, kept across restarts of the server to reattach to it */
  remoteSession?: string;
  createdAt: number;
  /** completed turns */
  turns: number;
  /** tool calls waiting for an answer, oldest first */
  permissions: PermissionPrompt[];
  /** the names of the keys the user gave it (shared/secrets.ts), never their values; absent when none */
  secrets?: string[];
  /** of `secrets`, those handed from the vault (kept for its project or every session, server/common/src/keys/vault.rs); absent when none */
  inheritedSecrets?: string[];
  /** its project for the keys kept for one: the main checkout of its repository (worktrees.ts projectOf), read once when it was made */
  project?: string;
  /** started by an agent or another program through the MCP (create_session): handed no saved key without asking */
  spawned?: true;
  /** the session that started it with create_session: the only one that may put it to rest (rest_session) */
  spawnedBy?: string;
  /** started by an automaton's run or a pipeline, or by a session one of them started: it chooses no agent for the sessions it starts */
  fromRun?: true;
  /** started by another session on an agent: that agent's own modes are never trusted (AcpLaunch.strictModes), until the user moves it by hand */
  strictModes?: true;
  /** put to rest once a turn ends done with nothing left for the user (an automaton's or a pipeline's, SpawnedPolicy) */
  restWhenDone?: true;
  /** kept out of the list and the room unless it asks something (SpawnedPolicy `hide`); writing to it shows it again */
  hidden?: true;
  /** sub-agents currently working, oldest first */
  subagents: SubagentInfo[];
  /** helpers its Claude delegated to (other agents) still working, oldest first; absent when none; not saved */
  workers?: WorkerInfo[];
  /** commands it left running in the background, oldest first; absent when none */
  background?: BackgroundTask[];
  /** wake-ups it planned on its own (a /loop, cron jobs), still to come; absent when none */
  scheduled?: number;
  /** epoch ms until which it is paused by the usage limit: what is sent waits in the queue, then it resumes on its own */
  pausedUntil?: number;
  /** the wake-ups it had planned (`scheduled`) when the limit paused it, told to Claude when it resumes */
  pausedCrons?: number;
  /** the last slash command sent to the session, without the slash (e.g. "kit:design"); '' if none */
  command: string;
  /** last text said by the assistant, its start (what it is about) */
  lastMessage: string;
  /** the same text, its end (the conclusion a pipeline hands on) */
  lastWords?: string;
  result?: { text: string; turn: number };
  /** why the session is in the error state, when it is */
  error?: string;
  turnFailed?: true;
  /** Claude refused its account's sign-in (expired, revoked): it goes on once the account is signed in again */
  signedOut?: true;
  /** a conversation exists on disk, so --resume can work */
  resumable: boolean;
  /** highest event sequence number recorded for this session */
  lastSeq: number;
  /** the furthest event the user has seen, on any of their screens (the computer, a phone): what comes after is new; absent: nothing seen yet */
  seenSeq?: number;
  /** the user marked it to read again: it waits for them as if its last turn were new, until they open it or write to it */
  unread?: true;
  /**
   * the Claude Code conversation the session goes on with: its own id at first, a new one after /clear (Claude Code
   * starts another conversation then); absent = `id`
   */
  conversationId?: string;
  /** how full the conversation's context is, in tokens, as of the last answer (`max`: the model's window) */
  context?: { used: number; max: number };
  /** what it spent on an agent since Snowkite started, in dollars as the agent said them (a session on Claude asks Claude Code: /usage) */
  agentCostUsd?: number;
  /** the prompt cache of its conversation as its agent's last answers left it (shared/cache.ts); absent: no answer yet */
  cache?: SessionCache;
  /** Remote Control is on: the session is also reachable from claude.ai/code and the Claude app, at `url` ('' until known) */
  remote?: RemoteControl;
  /** the page its agent last had in the user's own Chrome (not kept when Snowkite restarts) */
  chrome?: ChromeView;
  /** the next message Claude Code predicts after a turn (Preferences.promptSuggestions), until one is sent (not kept when Snowkite restarts) */
  suggestion?: string;
  /** the browser of the user's accounts it uses, chosen for it in its Browser view; absent: the one of the settings */
  accountsBrowser?: AccountsBrowser;
  /** the Claude account it runs on (AccountInfo.id); absent: the main one */
  account?: string;
  /** the agent it runs on instead of Claude, over ACP (server/coding/src/agents/acp/); absent: Claude */
  provider?: WorkerCli;
  /** each agent's own conversation for this session, to load it again */
  providerConversations?: Partial<Record<WorkerCli, string>>;
  /** the last event of the thread each one has seen, moved only once it got the thread and answered, so a handoff tells it only what happened without it */
  providerSeen?: Partial<Record<'claude' | WorkerCli, number>>;
  /** the agent whose conversation above is another session's, to be copied before anything is said in it */
  providerFork?: WorkerCli;
  /** the model chosen in this session for each agent */
  providerModels?: Partial<Record<WorkerCli, string>>;
  /** what was chosen in this session for each agent's own options (effort, speed…), by option id */
  providerOptions?: Partial<Record<WorkerCli, Record<string, string>>>;
  /** the options the agent it runs on offers this session now, with their current values (ACP configOptions); kept, so the menu has them before the agent starts again */
  agentOptions?: WorkerOption[];
  /** the slash commands of the agent it runs on (ACP available_commands_update), offered by "/" instead of Claude Code's; not kept */
  commands?: SlashCommand[];
  /** the agent a usage limit made it leave, and when that limit resets (epoch ms, absent once it did): it is offered to go back there */
  limitOrigin?: { agent: 'claude' | WorkerCli; backAt?: number };
  agentLimits?: Partial<Record<WorkerCli, number>>;
  /** switched by hand, or a handoff whose turn failed: the thread goes, from `since`, with the next message to the provider now running it, until a turn carrying it succeeds */
  pendingHandoff?: { from: 'claude' | WorkerCli; since: number | null };
  /** a switch of agent asked while it could not happen (a turn, sub-agents, a process stopping): done as soon as it can */
  pendingSwitch?: { to: 'claude' | WorkerCli; reason: 'limit' | 'user' };
  /** the user put it on that account by hand: the fallback (Preferences.accountFallback) no longer moves it, it waits for that account's reset */
  accountChosen?: true;
  /** it works on a branch of its own, in a worktree */
  worktree?: WorktreeInfo;
  /** the oldest of its checkpoints still kept (server/checkpoints.ts); absent when it has none */
  checkpointFrom?: number;
  /** the conversations a rewind or another answer left behind: not offered to resume */
  leftConversations?: string[];
  /** it went back before a message and has not worked since: what undoing it brings back */
  rewound?: Rewound;
  /** the versions of its last answer, once it was asked again (absent: only one) */
  versions?: AnswerVersions;
  /**
   * its folder is in a worktree made outside Snowkite (git worktree add): the same place in the repository's main
   * checkout, the project it works for. Worked out from the folder, never stored.
   */
  checkout?: string;
  /** the folder its conversation was last told it works in (see Session.placeNote); absent for sessions older than worktrees */
  toldPlace?: string;
  /** it went back in its conversation without its files, or was forked: its next message says the files moved on */
  filesMovedOn?: true;
  /** its conversation knows the rules of the shared browser (system prompt or Session.sharedBrowserNote) */
  toldSharedBrowser?: true;
  /** its conversation knows the rules of the user's own Chrome (system prompt or Session.chromeNote); never with toldSharedBrowser */
  toldChrome?: true;
  /** its conversation knows os-secret (server/common/src/keys/secrets.rs): in the system prompt of a new one, else told once in a message */
  toldSecrets?: true;
  /** its conversation knows the workers it may delegate to (server/workers): in the system prompt of a new one, else told once in a message */
  toldWorkers?: true;
  /** its conversation knows what a Snowkite mod is (server/claude/process/prompts.rs): in the system prompt of a new one, else told once in a message */
  toldMods?: true;
  /** started by a trigger (shared/triggers.ts): it stands in the server room as a robot, instead of the office */
  trigger?: TriggerTag;
  /** one of a team's run (shared/teams.ts): its lead or one of its agents, in the team's meeting room */
  team?: TeamTag;
  agent?: string;
  runEnd?: RunEnd;
  /** runs as this role of Claude Code (.claude/agents/<role>.md), given with --agent at every launch */
  role?: string;
  /** what it does without asking, on top of its mode (its trigger's rules), given with --allowedTools at every launch */
  allowedTools?: string[];
  alwaysAllowed?: string[];
  steers?: true;
  /** what it starts without (its trigger's restrictions), merged into --settings at every launch; absent when nothing is */
  restrict?: TriggerRestrict;
}

/**
 * Why an answer wrote its conversation's prompt cache again instead of reading it: `idle`, sent after the cache
 * expired; `compact`, the first after a compaction; `model`, the model changed; `prefix`, the start of the prompt
 * changed (it read less than half of what the previous answer left).
 */
export const CACHE_REBUILD_CAUSES = ['idle', 'compact', 'model', 'prefix'] as const;
export type CacheRebuildCause = (typeof CACHE_REBUILD_CAUSES)[number];

/** How long Anthropic keeps a prompt cache after the last request that wrote or read it. */
export type CacheTtl = '5m' | '1h';

/** How many of a session's last requests its SessionCache keeps. */
export const CACHE_HISTORY = 10;

/** One API request of a session's own agent (its sub-agents left out), as its answer's usage tells it, in tokens. */
export interface CacheRequest {
  /** when it was sent, epoch ms: approximately, the time of the last input before its answer (see Normalizer.prompted) */
  at: number;
  /** the model that answered */
  model: string;
  /** served in fast mode, at twice the price */
  fast?: true;
  /** read from the cache */
  read: number;
  /** written to the cache */
  write: number;
  /** sent without the cache */
  uncached: number;
  /** written by the answer */
  output: number;
  /** how long its cache is kept, from the last write seen in the session; absent: no write seen yet, unknown */
  ttl?: CacheTtl;
  /** it wrote again what was cached before, and why */
  rebuild?: CacheRebuildCause;
  /** what writing it again cost above reading it, in dollars at list prices (with `rebuild`) */
  rebuildUsd?: number;
}

/** The prompt cache of a session's conversation: its last requests, and what all its requests add up to. */
export interface SessionCache {
  /** the last requests, oldest first, at most CACHE_HISTORY */
  requests: CacheRequest[];
  /** every request of the session, in tokens; `rebuilds` and `rebuildUsd` count those with a `rebuild` */
  totals: { requests: number; read: number; write: number; uncached: number; output: number; rebuilds: number; rebuildUsd: number };
}

/** A line a session leaves pending: `since` is when its agent first said it (epoch ms). */
export interface PendingItem { id: string; text: string; since: number }

/** What git says the session's folder holds that is not yet safe elsewhere. */
export interface GitPending { dirty: number; unpushed: number; noUpstream: boolean; branch: string }

export interface RemoteControl { url: string; state: 'connecting' | 'connected' | 'failed' }

/* The session panel's own views of what Claude Code knows (/mcp, /context, /usage), read from it (server/coding/src/claude/stream/inspect.rs) */

/** `pending`: still connecting; `needs-auth`: waits for the user to sign in. */
export type McpState = 'connected' | 'pending' | 'failed' | 'needs-auth' | 'disabled';
/** Where a server is set up: the user's settings, the folder's (project, local), a plugin, claude.ai's connectors. */
export type McpSource = 'user' | 'project' | 'local' | 'plugin' | 'claudeai' | 'other';
export interface McpServer { name: string; state: McpState; source: McpSource; transport: string; tools: number; error?: string }
export type McpAction = 'reconnect' | 'enable' | 'disable' | 'authenticate';

/** `deferred`: loaded only when used, not counted; `buffer`: kept free for the automatic summary. */
export interface ContextCategory { name: string; tokens: number; kind: 'used' | 'deferred' | 'buffer' | 'free' }
export interface ContextUsage {
  model: string;
  used: number;
  max: number;
  categories: ContextCategory[];
  memoryFiles: { path: string; kind: string; tokens: number }[];
  /** the conversation is summarized when it gets this big, null when that is off */
  autoCompactAt: number | null;
}

/** A plan limit: `model` for a weekly limit on one model; `percent` 0-100; `resetsAt` ms. */
export interface UsageLimit { kind: 'session' | 'weekly' | 'weeklyModel' | 'other'; model?: string; percent: number; resetsAt: number | null }
export interface UsageShare { name: string; percent: number }
export interface UsageReport {
  /** "max", "pro"…, '' when not on a plan */
  plan: string;
  limits: UsageLimit[];
  session: { costUsd: number; durationMs: number; apiMs: number; linesAdded: number; linesRemoved: number };
  /** what weighed on the limits these seven days, on this machine, by share of the requests */
  week: { requests: number; sessions: number; skills: UsageShare[]; agents: UsageShare[]; mcpServers: UsageShare[] } | null;
}

export type Inspection = { view: 'mcp'; servers: McpServer[] } | { view: 'context'; usage: ContextUsage } | { view: 'usage'; report: UsageReport };
export type InspectView = Inspection['view'];

/** `aliases`: other names it answers to ("impeccable" for "impeccable:impeccable") */
export interface SlashCommand { name: string; description?: string; argumentHint?: string; aliases?: string[] }

/** How hard Claude thinks (Claude Code's --effort); a session without one runs at the model's default. */
export const EFFORTS = ['low', 'medium', 'high', 'xhigh', 'max'] as const;
export type Effort = (typeof EFFORTS)[number];

/** What the session's model panel changes ('' : the default); what is left out stays as it is. */
/** `options`: an agent's own options, by id (shared/agent-options.ts); they apply to a session on an agent only */
export interface TuneChange { model?: string; effort?: Effort | ''; ultracode?: boolean; fastMode?: boolean; permissionMode?: PermissionMode; options?: Record<string, string> }

/** A model Claude Code offers (from its initialize answer): `value` is what --model takes ('default' : its default). */
/** A model Claude Code offers: `fast` when it takes fast mode. */
export interface ModelChoice { value: string; label: string; description?: string; efforts: Effort[]; fast?: boolean }

export type SendWhen = 'steer' | 'cut';
export type PermissionDecision = 'allow' | 'deny' | 'always';

/** An event as stored in the session log. */
export interface LoggedEvent { seq: number; at: number; ev: OfficeEvent }

export interface SessionOptions {
  /** absolute path, must be inside one of the configured roots */
  cwd: string;
  model?: string;
  effort?: Effort;
  ultracode?: boolean;
  fastMode?: boolean;
  permissionMode?: PermissionMode;
  name?: string;
  /** first message to send, e.g. "/kit:new" */
  text?: string;
  /** pictures sent with the first message */
  images?: ImageUpload[];
  /** other files sent with it, by their upload id */
  files?: string[];
  /** for a folder that runs code of its own and was never trusted (see FolderCode): trust it from now on, or run
   * this session without its settings. Without it, such a folder is refused with a `trustNeeded` message. */
  trust?: 'folder' | 'restricted';
  /** a Claude Code conversation already on disk to go on with (see Conversation), instead of a new one */
  resumeId?: string;
  /**
   * on a branch of its own, in a worktree of the folder's repository: from `base` (a branch here or of the remote; the
   * main checkout's when left out), in a `worktree` already there, or on the branch of a pull request (`pull`, its number)
   */
  isolate?: { base?: string; worktree?: string; pull?: number };
  /** the Claude account it runs on; absent: Preferences.defaultAccount */
  account?: string;
  agent?: string;
  background?: 'pipeline' | 'automation' | 'dashboard';
  /** it starts on another agent instead of Claude, when that agent is signed in (else on Claude); 'claude' is the explicit choice of Claude, absent lets Preferences.defaultProvider decide */
  provider?: WorkerCli | 'claude';
  /** the model of that agent for this session ('' or absent: the setting's); `model` stays Claude's */
  providerModel?: string;
  /** a page's own id for this request, told back on the session and on what refuses it: how it knows which one it asked for */
  ref?: string;
  /** that agent's own options for this session, by id (effort, speed…) */
  providerOptions?: Record<string, string>;
  /** what it is started for: named by its branch and its pull request */
  ticket?: Ticket;
}

/** A Claude Code conversation found on disk for a folder, that a new session can go on with. updatedAt: ms. */
/** `name`: what Snowkite called its session, when it ran there (its custom title); `match`: for a search, its latest message with the words, where they are in it; `archived`: its Claude Desktop session is archived */
export interface Conversation { id: string; title: string; preview: string; updatedAt: number; name?: string; tags?: string[]; archived?: boolean; match?: { text: string; start: number; length: number }; cwd?: string; provider?: WorkerCli }

export interface CrewMember { name: string; self?: boolean }

/** The user's settings, chosen at the first start (the onboarding) and changed later in the page. */
export interface Preferences extends WorkerPreferences, AppPreferences {
  /** Native terminal opened by the room and shortcut; absent in older settings means cmd on Windows. */
  terminal?: TerminalKind;
  /** where the terminal opens: absent in older settings means 'external' (a window of the computer) */
  terminalMode?: TerminalMode;
  /** macOS notifications when a session needs the user and the page is not in front */
  notifications: boolean;
  /** the folders sessions may run in (OFFICE_ROOTS, when set, wins over them) */
  roots: string[];
  /** how many sessions may be alive at once (shared/places.ts; OFFICE_MAX_LIVE, when set, wins): absent means the default */
  maxLive?: number;
  /** where a session starts when no folder is given ('' : the first root) */
  defaultFolder: string;
  /** the model and permission mode a new session starts with ('' : Claude Code's default model) */
  model: string;
  permissionMode: PermissionMode;
  /** a few words for every new session's agent, after its name (how to address the user, which language to answer in) */
  agentNote: string;
  /** a new session gets a tag of one or two words from its first message (server/coding/src/claude/asides/auto_tag.rs) */
  autoTag: boolean;
  /** the user's own rule for that tag ("the ticket key when there is one"), given to the model ('' : none) */
  autoTagRule: string;
  /** the Git panel proposes a commit message as soon as there is something to commit (server/git-panel.ts) */
  gitSuggest: boolean;
  gitStyle: GitStyle;
  /** the user's own rules for commit messages and for pull requests ('' : none) */
  gitRule: string;
  gitPullRule: string;
  /** the autopilot has the changes reviewed before it opens the pull request */
  gitReview: boolean;
  /** how a pull request merges first ('' : as the repository says) */
  gitMerge: MergeMethod | '';
  tagColors: boolean;
  savedTags: SavedTag[];
  autoTagFallback: TagFallback;
  /** a session tagged like one of the user's sections goes in it, before where it was put by hand (shared/list-sections.ts) */
  sectionsByTag: boolean;
  /** several sessions open show side by side, or as tabs, each window holding its own (src/state/tabs.ts) */
  sessionLayout: SessionLayout;
  /** the tabs are gathered by section of the session list */
  tabsBySection: boolean;
  /** a tab nobody opened for that many days closes when its session has nothing to say (0: never) */
  quietTabs: number;
  /** the tabs come back when Snowkite opens, not only the sessions shown */
  restoreTabs: boolean;
  /** once a question or a permission is answered, the next session waiting for the user opens */
  nextAfterAnswer: boolean;
  pipelineNews: boolean;
  absenceRecap: boolean;
  /** Remote Control turned on for each new session, as long as live slots are left (server/src/sessions/) */
  remoteByDefault: boolean;
  /** the bridge also answers on this computer's Tailscale address, for the phone (server/src/app/mod.rs applyPhoneAccess); never changed by a session */
  phoneAccess: boolean;
  tailscaleTrust: boolean;
  /** what the linked phones may do beyond following and driving the sessions (shared/devices.ts); never a device's to change */
  devicePermissions: DevicePermissions;
  /** how much a notification on a linked phone says on its locked screen (shared/push.ts); never a device's to change */
  pushDetail: PushDetail;
  /** the folder of the whiteboard's notes, one Markdown file per project (absolute; ~/Journal by default) */
  journalFolder: string;
  /** the notes starred on the whiteboard, by file name: listed first */
  favoriteNotes: string[];
  /** the Markdown file the office's numbers object shows, kept up to date by the user's scripts or sessions (absolute; '' by default: no object) */
  /** the folder of the user's orchestrator of headless agents, watched read-only (shared/automata.ts; absolute; '' by default: off) */
  automataFolder: string;
  /** the public address a tunnel gives the webhooks' port (shared/triggers.ts hooksAddressOf; '' by default: reachable from this computer only) */
  hooksAddress: string;
  /** the language of the page, the server's messages and new agents' instructions; absent until chosen (the browser's then) */
  language?: Language;
  /** text selected in the page is copied at once, like in a terminal */
  copyOnSelect: boolean;
  /** a tester's browser floats over the office by itself when the tester goes to a page */
  autoPip: boolean;
  /** an agent at work in a browser shows its cursor and an outline around the page */
  agentCursor: boolean;
  /** the effort a new session starts with ('' : the model's default) */
  effort: Effort | '';
  /** Claude Code settings for Snowkite's sessions only (shared/claude-settings.ts); what is left out is Claude Code's own */
  claude: ClaudeSettings;
  /** how the page writes the time of day ('auto' : the language's way) */
  timeFormat: TimeFormat;
  /** the time of each message in the threads */
  timestamps: boolean;
  /** the line at the end of each turn: how long it took and when it ended */
  turnDuration: boolean;
  /**
   * each action of a session on its own in the threads, as Claude Code shows them: what it gave back (a command's
   * first lines), an Edit, MultiEdit or Write with its diff (off: gathered in a run of actions)
   */
  detailedActions: boolean;
  /** after a turn, the next message Claude Code predicts, in grey in the empty field, taken with Tab (claude --prompt-suggestions) */
  promptSuggestions: boolean;
  /** animations and transitions cut short, whatever the system says */
  reduceMotion: boolean;
  windowStyle: WindowStyle;
  customStyles?: SavedStyle[];
  customStyleId?: string;
  styleOverrides?: Partial<Record<WindowStyle, CustomStyle>>;
  wallpaper?: string;
  wallpapers?: SavedWallpaper[];
  wallpaperVersion?: WallpaperVersion;
  panelOpacity?: number;
  /** the mod shown in the banner; '' or none: the banner of `banner` */
  bannerMod?: string;
  threadFont: ThreadFont;
  terminalThread: boolean;
  aquarium: boolean;
  /** minutes without a message after which a long conversation is compacted on its own (0 : never) */
  idleCompact: number;
  /** when the launcher offers to put a new session on a branch of its own (see IsolateMode) */
  isolate: IsolateMode;
  /** where the sessions of trusted folders reach the user's signed-in accounts (see AccountsBrowser) */
  accountsBrowser: AccountsBrowser;
  /** a checkpoint of the repository's files kept at the end of each turn (server/checkpoints.ts); absent: on */
  keepCheckpoints?: boolean;
  /** at the next start, the sessions a stop or a crash cut while they worked go on by themselves; absent: on */
  resumeWork?: boolean;
  /** every agent is given the rules written for the others (CLAUDE.md, AGENTS.md, GEMINI.md) and shares one folder of notes per project, which then go to each provider; absent: off */
  shareMemory?: boolean;
  /** the sites whose logins the shared browser keeps, with their subdomains, on top of Google's (shared/browser.ts keptSiteOf) */
  keptSites: string[];
  /** when an account is at its usage limit, new sessions and the sessions it stopped go on on another signed-in account */
  accountFallback: boolean;
  /** the Claude account the automatons' runs use when theirs is not set: an account id, 'main', or '' for defaultAccount */
  automataAccount: string;
  /** the Claude account new sessions run on (AccountInfo.id, MAIN_ACCOUNT: the main one) */
  defaultAccount: string;
  /** the dashboards of mods (shared/dashboards.ts); absent until the first one is made */
  dashboards?: Dashboard[];
  /** the user's own sections of the session list (shared/list-sections.ts); absent until the first one is made */
  listSections?: ListSections;
  /** the user's own sections of the Pipelines and Automations pages, the same on both, by the ids of what is placed; absent until the first one is made */
  automationSections?: ListSections;
  tagRules?: TagRules;
  railMods?: string[];
  modSort?: ModSort;
  railShortcuts?: RailShortcut[];
  /** the pages taken off the rail; absent: they all show */
  railHidden?: RailPage[];
  /** the user's MCP servers each account's sessions start without (Tools page); absent: every account sees them all */
  hiddenServers?: HiddenServers;
  /** the connection each account or agent uses of each tool (Tools page); absent: the first one */
  toolUses?: ToolUses;
  /** the pictures chosen for the user's own servers (Tools page) */
  toolLogos?: ToolLogos;
  automataPaused: boolean;
  runPermissionMinutes: number;
  /** when an agent hits its usage limit, the sessions it stopped go on with another one, and back, without asking */
  providerFallback: boolean;
  /** who takes over at a usage limit, Claude included, first one first; the default one always goes before them (relayList) */
  providerFallbackOrder: Relay[];
  /** the accounts and agents that never take over, nor are offered at a limit; absent: none */
  relaysOff?: Relay[];
  /** what the last cleaning of the caches freed, in bytes, written by the server alone; absent: nothing yet */
  cachesFreed?: number;
  /** the agent that draws the pictures Claude is asked for (the generate_image tool), or 'auto': the first that draws in providerFallbackOrder */
  imageAgent: ImageAgentChoice;
  /** with a chosen imageAgent: when it makes no picture, the next agent that draws tries (always so in automatic) */
  imageRelay: boolean;
  /** the agent a new session starts on when the page does not say ('claude' when absent) */
  defaultProvider?: WorkerCli | 'claude';
  /** the agents the user added: each carries a launch line, so never changed from a linked device nor by the MCP server */
  agents?: AddedAgent[];
  /** the keyboard shortcuts the user changed, by action (shared/shortcuts.ts); absent or left out: the defaults */
  shortcuts?: Partial<Record<ShortcutAction, string>>;
  /** each session shows when the prompt cache of its conversation expires and what its next message costs (shared/cache.ts); off by default */
  cacheTimer: boolean;
  /** how long that cache is taken to last: 'auto', as each answer wrote it (see CacheRequest.ttl) */
  cacheTtl: CacheTtlChoice;
  /** how many minutes before the cache expires the session warns (see CACHE_LEADS; 0: chosen from the cache's lifetime) */
  cacheLead: number;
  /** the dollars from which writing the cache again counts as costly (see CACHE_COST_LIMITS) */
  cacheCostLimit: number;
  /** how a cost is shown: in dollars, or as how many times the warm one ('times', for a subscription that pays no dollars) */
  cacheCostStyle: CacheCostStyle;
  /** the forges whose CLI Snowkite may call (the only way it reaches GitHub or Gitea); absent or false: off */
  forges?: Partial<Record<Forge, boolean>>;
}

/** The source-control forges Snowkite follows pull requests on, each through its own CLI: gh for GitHub, glab for GitLab, gt for Forgejo / Gitea. */
export const FORGES = ['github', 'gitlab', 'gitea'] as const;
export type Forge = (typeof FORGES)[number];

/** What the server found of a forge's CLI: installed (its version), and the accounts it is signed in to. */
export interface ForgeStatus {
  forge: Forge;
  /** the command run: 'gh' or 'gt' */
  cli: string;
  /** its version, without the command's name ("2.105.0 (2026-11-17)"); absent: not installed */
  version?: string;
  /** the signed-in accounts, by host ("github.com", "https://git.example.com") */
  accounts: { host: string; user: string }[];
  /** why it could not be read, when installed */
  error?: string;
}

export type PullRequestState = 'open' | 'draft' | 'merged' | 'closed';
/** The checks of its head commit, taken together: none reported, some still running, all passed, one failed. */
export type ChecksState = 'none' | 'pending' | 'success' | 'failure';
export type ReviewState = 'approved' | 'changes_requested' | 'commented' | 'none';

/** A pull request linked to a session, as last read from its forge. */
export const GIT_STYLES = ['repo', 'conventional', 'short'] as const;
export type GitStyle = (typeof GIT_STYLES)[number];

export interface PullRequestLink {
  forge: Forge;
  /** "github.com", or the Gitea instance's base URL */
  host: string;
  /** OWNER/REPO */
  repo: string;
  number: number;
  url: string;
  title: string;
  state: PullRequestState;
  base?: string;
  head?: string;
  checks: ChecksState;
  review: ReviewState;
  /** the head commit its checks are of (GitHub): a new one that fails is news even when the previous one failed too */
  headSha?: string;
  /** when the latest review asking for changes was given: a new one is news even when changes were asked already */
  changesAt?: string;
  /** it conflicts with its base; absent: not known */
  conflicts?: boolean;
  /** merged elsewhere first, its code is in main or master now */
  shipped?: boolean;
  /** the server polls it and wakes the session when its checks fail or changes are requested (the rest only updates it) */
  watched: boolean;
  /** epoch ms of the last read from the forge */
  checkedAt: number;
}

/** The choices of Preferences.cacheTtl. */
export const CACHE_TTL_CHOICES = ['auto', '5m', '1h'] as const;
export type CacheTtlChoice = (typeof CACHE_TTL_CHOICES)[number];
/** The choices of Preferences.cacheLead, in minutes (0: chosen from the cache's lifetime). */
export const CACHE_LEADS = [0, 1, 2, 5, 10] as const;
/** The choices of Preferences.cacheCostLimit, in dollars. */
export const CACHE_COST_LIMITS = [0.1, 0.25, 0.5, 1, 2, 5] as const;
/** The choices of Preferences.cacheCostStyle. */
export const CACHE_COST_STYLES = ['usd', 'times'] as const;
export type CacheCostStyle = (typeof CACHE_COST_STYLES)[number];

/**
 * The page a session's agent last had in the user's own Chrome (Preferences.accountsBrowser), read from its
 * claude-in-chrome calls: the tab it worked on, and the last screenshot it took there (`picture`, under /attachments/).
 */
export interface ChromeView { url: string; title: string; at: number; picture?: { name: string; url: string; at: number } }

/**
 * Where the sessions reach the user's signed-in accounts: Snowkite's shared browser (server/drivers/src/browser/shared/), or the
 * user's own Chrome through the Claude in Chrome extension (`claude --chrome`), which reaches every account it is signed in to.
 */
export const ACCOUNTS_BROWSERS = ['shared', 'chrome'] as const;
export type AccountsBrowser = (typeof ACCOUNTS_BROWSERS)[number];


export const RUN_PERMISSION_MINUTES = [0, 5, 10, 30, 60] as const;

/** The choices of Preferences.idleCompact, in minutes. */
export const IDLE_COMPACT_MINUTES = [0, 15, 30, 60, 120, 240] as const;

export const SESSION_LAYOUTS = ['windows', 'tabs'] as const;
export type SessionLayout = (typeof SESSION_LAYOUTS)[number];
/** The choices of Preferences.quietTabs, in days. */
export const QUIET_TABS_DAYS = [0, 1, 7] as const;
export const DEFAULT_LAYOUT_PREFERENCES: Pick<Preferences, 'sessionLayout' | 'tabsBySection' | 'quietTabs' | 'restoreTabs' | 'nextAfterAnswer'> = { sessionLayout: 'windows', tabsBySection: true, quietTabs: 0, restoreTabs: true, nextAfterAnswer: false };

/** How the windows and the thread are dressed, whatever the room's theme: only a skin, every control stays (tokens.css, components.css). */
export const WINDOW_STYLES = ['classic', 'light', 'githublight', 'latte', 'dawn', 'gruvboxlight', 'terminal', 'catppuccin', 'dracula', 'tokyonight', 'nord', 'gruvbox', 'rosepine', 'nightowl', 'onedark', 'github', 'monokai', 'hacker', 'custom'] as const;
export type WindowStyle = (typeof WINDOW_STYLES)[number];
export const THREAD_FONTS = ['ui', 'system', 'inter', 'jakarta', 'mono'] as const;
export type ThreadFont = (typeof THREAD_FONTS)[number];
export const TIME_FORMATS = ['auto', '24h', '12h'] as const;
export type TimeFormat = (typeof TIME_FORMATS)[number];

/**
 * A place of a session's thread where the search over every session found its words: the event (`seq`), who wrote
 * it, and the line around the match (`start`, `length`: where the match is in `snippet`).
 */
export interface SearchHit { sessionId: string; seq: number; at: number; who: 'user' | 'agent' | 'peer'; snippet: string; start: number; length: number }

/** A note of the whiteboard (a Markdown file of the journal folder, see shared/journal.ts): its file name, its last change (ms). */
export interface NoteFile { name: string; mtime: number }
/** A note's text, and its version (a hash of the text): a save carries the version it was made from, and is refused when the file changed since. */
export interface Note extends NoteFile { text: string; version: string }
/** One line of a session's file explorer: a folder or a file directly inside the folder listed. */
export interface FileEntry { name: string; folder: boolean }
/** The largest file the explorer opens to edit (bytes). */
export const MAX_SESSION_FILE = 2_000_000;
/**
 * A file of a session's folder, opened in its explorer: `path` from the session's folder, with "/". `text` is null for a
 * file the editor cannot show (`unreadable`); `notUtf8`: shown but never saved, which would break its characters; `version` (a hash of the text) works as for a note.
 */
export interface SessionFile { path: string; text: string | null; unreadable?: 'binary' | 'tooBig' | 'missing'; notUtf8?: true; version: string; /** bytes, for a file not shown as text */ size?: number }
/** The files the explorer previews instead of opening them as text, by extension, with their type (served under /files/, see http.ts). */
export const PREVIEW_TYPES: Readonly<Record<string, string>> = {
  png: 'image/png', jpg: 'image/jpeg', jpeg: 'image/jpeg', gif: 'image/gif', webp: 'image/webp', avif: 'image/avif', ico: 'image/x-icon', bmp: 'image/bmp', svg: 'image/svg+xml',
  pdf: 'application/pdf',
  mp4: 'video/mp4', m4v: 'video/mp4', webm: 'video/webm', mov: 'video/quicktime',
  mp3: 'audio/mpeg', wav: 'audio/wav', m4a: 'audio/mp4', aac: 'audio/aac', ogg: 'audio/ogg', flac: 'audio/flac',
};
/** What the explorer does to a file or a folder of the session's folder; `folder` and `path` are from the session's folder. */
export type FileAction =
  | { kind: 'newFile' | 'newFolder'; folder: string; name: string }
  | { kind: 'rename'; path: string; name: string }
  | { kind: 'delete'; path: string };
/** A note the whiteboard's search found: by its name or its text (how many times, and the first line it is on) */
export interface NoteMatch { name: string; count: number; excerpt: string }

/** The numbers file as it is on the disk: its text and its last change (ms). */

/** A folder offered at the onboarding as a place for sessions to run in: how many projects it holds (-1: not looked into). */
export interface RootSuggestion { path: string; projects: number }

/** Another coding app of this computer (Orca, Cursor...) and what it holds that Snowkite can take. `theme.text`: the file of a VS Code theme, as it is. */
export interface OtherApp { id: string; name: string; projects: string[]; theme?: { name: string; text: string } }
export interface ConversationCounts { claude: number; codex: number }

/** A line of Settings > Logs, already redacted (shared/redact.ts): an error of the server, or a toast shown. */
export interface LogEntry { at: number; level: 'error' | 'info'; source: 'server' | 'toast'; text: string }
/** How many of the server's lines Settings > Logs keeps (server/common/src/base/server_log.rs), on the server and in an open page. */
export const MAX_SERVER_LOG = 500;

/** What the page asks about the apps of the Mac for a session (shared/computer.ts): the switch, the driver, the two macOS permissions. */
export type ComputerCommand = 'on' | 'off' | 'install' | 'check' | 'askScreen' | 'askAccessibility' | 'openScreen' | 'openAccessibility';

/** A note the agents of a project share: its file, what the index says of it, and who wrote it ('claude' or another agent). */
export interface MemoryNote { name: string; title: string; description: string; agent: WorkerCli | 'claude'; at: number }

export type ClientMessage =
  | { t: 'create'; options: SessionOptions; /** a machine this computer drives (shared/machines.ts), instead of it */ machine?: string }
  /** the Claude Code conversations of a folder, to resume one; with `query`, those whose messages contain its words */
  | { t: 'conversations'; cwd: string; query?: string; machine?: string; everywhere?: true }
  | { t: 'send'; sessionId: string; text: string; images?: ImageUpload[]; files?: string[]; when?: SendWhen }
  | { t: 'answer'; sessionId: string; requestId: string; decision: PermissionDecision; reason?: string }
  | { t: 'forgetAllowed'; sessionId: string; rule: string }
  /** answers to an AskUserQuestion call: question text -> chosen label(s) or the user's own text */
  | { t: 'reply'; sessionId: string; requestId: string; answers: Record<string, string> }
  /** keys given to a session (`requestId`: the `os-secret ask` they answer), or forgotten (`forget`: their names, none = all) */
  /** keys given to a session, in the box of an `os-secret ask` (`requestId`) or its menu; `stored`: keys of the vault handed over, `always` for its project from now on */
  | { t: 'secrets'; sessionId: string; requestId?: string; entries: SecretEntry[]; stored?: string[]; always?: true }
  | { t: 'forgetSecrets'; sessionId: string; names?: string[] }
  | { t: 'interrupt'; sessionId: string }
  /** takes a queued message back */
  | { t: 'unqueue'; sessionId: string; queueId: string }
  /** sends the queued messages at once, interrupting the running turn */
  | { t: 'sendNow'; sessionId: string }
  /** lifts a pause of the usage limit at once: the session resumes, then sends its queue */
  | { t: 'resumeNow'; sessionId: string }
  /** the answer to a question of Claude's usage limit, for all its sessions */
  | { t: 'limitAnswer'; questionId: string; choice: LimitChoice; /** the sessions that go on; the question's others wait. Absent: all of them */ sessions?: string[] }
  /** one session goes on with another provider than the one its limit question chose */
  | { t: 'switchProvider'; sessionId: string; to: WorkerCli | 'claude' }
  /** a side question (/btw): answered from the session's conversation without interrupting it nor entering it */
  | { t: 'aside'; sessionId: string; question: string; /** a reply to the side question shown: it is asked with the exchange so far */ follow?: boolean }
  /** the side question's answer is put away (and the question withdrawn if still asked) */
  | { t: 'asideClose'; sessionId: string }
  /**
   * whether this tab is in front (visible and focused): no macOS notification while one is. `input`: its user just
   * touched it (a browser of this computer only, every 30 s at most): no notification to the phones either (server/src/devices/push/)
   */
  | { t: 'presence'; active: boolean; input?: true; /** a page in a web browser, on screen or not */ inBrowser?: true }
  /** a linked device's notifications (server/src/devices/push/): its browser's subscription (PushSubscription.toJSON()), or none any more */
  | { t: 'pushSubscribe'; subscription: { endpoint: string; keys: { p256dh: string; auth: string } } }
  | { t: 'pushUnsubscribe' }
  /** the native app's token for Apple's push service (server/src/devices/push/apns.rs); `sandbox`: a development build */
  | { t: 'apnsRegister'; token: string; sandbox: boolean }
  | { t: 'apnsUnregister' }
  /** the token of the native app's running Live Activity, null once it runs none (server/src/devices/push/glance_sender.rs) */
  | { t: 'apnsActivity'; token: string | null }
  /** changes some of the settings */
  | { t: 'preferences'; preferences: Partial<Preferences> }
  /** the end of the onboarding: who the user is, and their settings */
  | { t: 'onboard'; preferences: Preferences }
  /** the folders worth offering at the onboarding */
  | { t: 'suggestRoots' }
  /** what the other coding apps of this computer hold, at the first start: answered by `otherApps` */
  | { t: 'findApps' }
  /** reads the forges' CLIs again (answered with `forges`) */
  | { t: 'forges' }
  /** the Tools page is opened: reads the MCP servers and how each stands (server/tools.ts, answered with `tools`); `again`: even those just read; `list`: only which servers there are, for "@" to name them */
  | { t: 'tools'; again?: true; list?: true }
  /** signs in to a tool of the catalogue (shared/tools.ts), or to the user's own server by its address: a new connection each time (server/connections.ts); a `claudeOnly` tool is added to Claude Code instead, which signs `account` in */
  | { t: 'addTool'; tool: string; account?: string }
  /** `key`: of a server that signs nobody in, in `header` (Authorization unless said) */
  | { t: 'addServer'; name: string; url: string; key?: string; header?: string }
  /** a program and its arguments, NAME=value words before it */
  | { t: 'addCommand'; name: string; command: string }
  /** writes the user's settings of a project in its snowkite.json */
  | { t: 'shareProject'; root: string }
  | { t: 'importServer'; from: 'claude' | WorkerCli; name: string }
  /** opens the browser again for a connection, stops waiting for it, or signs it out and forgets it */
  | { t: 'connection'; id: string; do: 'login' | 'cancel' | 'remove' }
  | { t: 'nameConnection'; id: string; label: string }
  /** signs out of a tool everywhere and removes it */
  | { t: 'removeServer'; name: string }
  /** signs an account in to a server (the browser opens), stops waiting for it, or signs it out */
  | { t: 'serverLogin' | 'serverLoginCancel' | 'serverLogout'; name: string; account: string }
  | { t: 'checkSetup' }
  | { t: 'testNotification' }
  /** stops watching a session's pull request (`unlink`: also takes it off the session) */
  | { t: 'pullRequest'; sessionId: string; url: string; watched: false; unlink?: true }
  /** the user's bust as a PNG (base64), drawn by the page from their look: the macOS app's icon (scripts/macos-app.py) */
  | { t: 'close'; sessionId: string }
  | { t: 'rename'; sessionId: string; name: string }
  /** the session's tags, all of them (an empty list takes them all off) */
  | { t: 'tags'; sessionId: string; tags: string[] }
  /** the user saw the session up to this event, on this screen: every other one counts it as seen too */
  | { t: 'seen'; sessionId: string; seq: number }
  | { t: 'unread'; sessionId: string }
  | { t: 'dismissPending'; sessionId: string; id: string }
  | { t: 'dismissSuggestedTag'; sessionId: string }
  | { t: 'renameTag'; from: string; to: string }
  /** the browser of the user's accounts this session uses, whatever the setting (the setting's own: it follows the setting again) */
  | { t: 'accountsBrowser'; sessionId: string; browser: AccountsBrowser }
  /** sends the session to the break room (its process is released; a message calls it back) */
  | { t: 'rest'; sessionId: string }
  | { t: 'wake'; sessionId: string }
  /**
   * switches a session off; one on a branch of its own with work on it says what becomes of the branch (merge it
   * first, keep it without its folder, throw it away), and keeps it when it says nothing
   */
  | { t: 'forget'; sessionId: string; branch?: 'merge' | 'keep' | 'discard' }
  /** what a folder is in git, for the launcher (answered with `folderInfo`) */
  | { t: 'folderInfo'; cwd: string; machine?: string }
  /** what else a session can start from in that folder's repository (answered with `startPoints`) */
  | { t: 'startPoints'; cwd: string; machine?: string }
  /**
   * an isolated session's branch: merge it into its base (asked of the session, then checked), open a pull request
   * (asked of the session), throw it away, look at it again, or put a failed merge aside
   */
  | { t: 'branch'; sessionId: string; action: BranchAction }
  /** the branches of a folder's repository (answered with `branches`) */
  | { t: 'branches'; cwd: string; machine?: string }
  /** removes these branches of a folder's repository and their worktrees; a session left on one goes back to the main checkout */
  | { t: 'cleanBranches'; cwd: string; branches: CleanedBranch[]; machine?: string }
  /** events of a session after a sequence number (0 = from the start) */
  | { t: 'log'; sessionId: string; after: number; before?: number }
  /** the server's lines of Settings > Logs (answered with `logs`), or none of them any more */
  | { t: 'getLogs' }
  | { t: 'stopLogs' }
  | { t: 'clearLogs' }
  | { t: 'directories'; machine?: string }
  /** a new session that goes on from this one's conversation, which stays as it is */
  | { t: 'duplicate'; sessionId: string }
  /** a new session that goes on from this one's conversation as it was before the message `before` (its event's seq; null: as it is now) */
  | { t: 'fork'; sessionId: string; before: number | null }
  /** what going back before the message `before` would take out; the answer comes as rewindPreview */
  | { t: 'previewRewind'; sessionId: string; before: number }
  /** the session goes back before the message `before`, its files too with `files`; undone until its next message */
  | { t: 'rewind'; sessionId: string; before: number; files: boolean }
  | { t: 'undoRewind'; sessionId: string }
  /** asks the last message again, with another model when given; the answer before stays as another version */
  | { t: 'retry'; sessionId: string; model?: string }
  | { t: 'showVersion'; sessionId: string; version: number }
  /** runs `claude update`; the answer comes as claudeUpdate */
  | { t: 'updateClaude' }
  /** runs the agent's own update command; the answer comes as agentUpdate */
  | { t: 'updateAgent'; cli: WorkerCli }
  /** runs `claude auth login` (it opens the browser) or `claude auth logout`; the answer comes as claudeAccount */
  | { t: 'claudeLogin' }
  /** adds a Claude account under this name and signs it in (the browser opens); the answer comes as accounts */
  | { t: 'addAccount'; name: string }
  /** renames an account; an empty name gives the main one its default label back */
  | { t: 'renameAccount'; id: string; name: string }
  /** signs an added account in again */
  | { t: 'accountLogin'; id: string }
  | { t: 'confirmAccount'; id: string }
  | { t: 'accountColor'; id: string; color: AccountColor }
  | { t: 'addApiAccount'; name: string; api: AccountApi; key: string }
  | { t: 'updateApiAccount'; id: string; api: AccountApi; key?: string }
  /** signs an added account out and forgets it; its sessions go back to the main one */
  | { t: 'removeAccount'; id: string }
  | { t: 'agentAccountKey'; cli: WorkerCli; key: string }
  | { t: 'removeAgentAccount'; cli: WorkerCli }
  /** the session goes on on another account: its process restarts with it, the conversation goes on */
  | { t: 'sessionAccount'; sessionId: string; account: string }
  | { t: 'claudeLogout' }
  /** releases the waiting sessions that run an older Claude Code than the one installed */
  | { t: 'restartOutdated' }
  /** restarts the Mac app on the Snowkite it downloaded (appUpdate ready) */
  | { t: 'restartApp' }
  /** asks the Mac app to look for a new Snowkite now; the answer comes as appUpdate */
  | { t: 'checkApp' }
  /** what a session changed in its files */
  | { t: 'changes'; sessionId: string }
  /** the Git panel (shared/git.ts): the session's repositories, the files of a range, an action (`id` comes back in gitDone) */
  | { t: 'git'; sessionId: string }
  | { t: 'gitFiles'; sessionId: string; root: string; range: GitRange }
  | { t: 'gitAct'; sessionId: string; id: string; action: GitAction }
  /** a linked pull request read in detail now (`known`: what is known is enough if recent), its files, an action on it or its pilot */
  | { t: 'pr'; sessionId: string; url: string; known?: true }
  | { t: 'prFiles'; sessionId: string; url: string }
  | { t: 'prAct'; sessionId: string; url: string; id: string; action: PrAction }
  /** the explorer of a session's folder: a folder listed ('' : the session's folder), a file read or saved, a file or a folder made, renamed or deleted */
  | { t: 'listFolder'; sessionId: string; folder: string }
  | { t: 'readFile'; sessionId: string; path: string }
  | { t: 'writeFile'; sessionId: string; path: string; text: string; version: string }
  | { t: 'fileAction'; sessionId: string; action: FileAction }
  /** shows a file of the session's folder in the Finder (the Explorer on Windows) */
  | { t: 'revealFile'; sessionId: string; path: string }
  /** the session's folder in the file manager or an editor (server/common/src/terminal/desktop.rs), from a browser of this computer only */
  | { t: 'openIn'; sessionId: string; target: OpenTarget; file?: OpenedFile }
  /**
   * the files and folders "@" offers in the message field for what follows it (shared/file-mentions.ts): in a session's
   * folder, or in a folder of the launcher before its session exists (answered with `paths` carrying the same `id`)
   */
  | { t: 'findPaths'; id: number; query: string; sessionId: string; filesOnly?: true }
  | { t: 'findPaths'; id: number; query: string; cwd: string; machine?: string; filesOnly?: true }
  | { t: 'searchText'; id: number; query: string; sessionId: string }
  /** turns Remote Control on or off for a session (its process starts if needed, and stays while it is on) */
  /** changes the model, the effort, ultracode, fast mode or the permission mode of a session, at once if its process runs, else from its next launch ('' : the default) */
  | ({ t: 'tune'; sessionId: string } & TuneChange)
  | { t: 'remoteControl'; sessionId: string; enabled: boolean }
  /** opens a terminal window on the user's computer, in the folder of the session given (the server finds it), else the default folder */
  | { t: 'openTerminal'; sessionId?: string }
  /** runs a command typed with "!" in the session's folder, without Claude; Claude learns of it with the next message */
  | { t: 'shell'; sessionId: string; command: string }
  | { t: 'stopShell'; sessionId: string; shellId: string }
  /** stops one of the session's background tasks (SessionInfo.background), through Claude Code's stop_task */
  | { t: 'stopTask'; sessionId: string; taskId: string }
  | { t: 'stopWorker'; sessionId: string; workerId: string }
  /** asks a session's Claude Code for one of the panel's views (its process starts if needed) */
  | { t: 'inspect'; sessionId: string; view: InspectView }
  /** reconnects, turns on or off, or signs in to one of a session's MCP servers; the MCP view follows */
  | { t: 'mcpAction'; sessionId: string; server: string; action: McpAction }
  /** adds a crew member (previousName null) or updates the one called previousName */
  | { t: 'saveAgent'; agent: Agent }
  | { t: 'removeAgent'; id: string }
  | { t: 'resetAgent'; id: string }
  /** someone of the crew becomes the user */
  /** the notes of the whiteboard (the journal folder) */
  | { t: 'notes' }
  | { t: 'readNote'; name: string }
  /** saves a note made from `version` (null: a new one); the folder is created if needed */
  | { t: 'writeNote'; name: string; text: string; version: string | null }
  /** renames a note's file, never over another note */
  | { t: 'renameNote'; name: string; newName: string }
  /** puts a note's file in the Trash (deleted where there is none) */
  | { t: 'deleteNote'; name: string }
  /** the notes whose name or text holds `query`, case and accents aside */
  | { t: 'searchNotes'; query: string }
  /** a new mod (shared/mods.ts): its folder is made, and a session starts there with what the user asks it to be */
  | { t: 'createMod'; text: string; background?: true; banner?: true }
  | { t: 'changeMod'; id: string; text: string }
  /** installs a mod of the catalogue (shared/mods.ts CatalogMod): a copy in the user's mods; `another`: one more, for another account */
  | { t: 'installMod'; entry: string; another?: true }
  /** brings a mod installed from the catalogue to the catalogue's version: its page is replaced, its data and settings stay */
  | { t: 'updateMod'; id: string }
  /** puts a mod's folder in the Trash */
  | { t: 'deleteMod'; id: string }
  /** the user has a mod's window open: its data counts as seen */
  | { t: 'modSeen'; id: string }
  /** what the user set in a mod's settings */
  | { t: 'configureMod'; id: string; settings: ModSettings }
  /** the user connects a mod to its service: it may read and act there, with the variables it asked for */
  | { t: 'connectMod'; id: string; env: { name: string; value: string }[] }
  /** the same, with a connection of the Tools page instead */
  | { t: 'connectMod'; id: string; connection: string }
  /** ends it, and forgets the variables it asked for */
  | { t: 'disconnectMod'; id: string }
  /** an operation a mod's page asks of its service through the server (answered with `modAnswer`, under the same `call`) */
  | { t: 'modCall'; id: string; call: string; operation: string; args: Record<string, unknown> }
  /** the variables the user gave a mod, which its page asks for (answered with `modEnv`) */
  | { t: 'modEnv'; id: string }
  /** a value a mod's page saved (answered with `modStore`) */
  | { t: 'modStoreGet'; id: string; name: string }
  /** a mod's page saves a value: every page showing the mod gets it (`modStore`) */
  | { t: 'modStoreSet'; id: string; name: string; value: unknown }
  /** reads the numbers file to show it: its numbers then count as seen */
  /** the thread of an automaton's run so far (answered with `automatonLog`) */
  | { t: 'automatonLog'; runId: string }
  /** adds a trigger (no `id`) or changes one (answered with `triggers`, or a `triggerError`) */
  | { t: 'saveTrigger'; id?: string; trigger: TriggerInput }
  | { t: 'deleteTrigger'; id: string }
  /** puts back a version of a trigger's history (`at`: when it was replaced), or a trigger deleted at `at` */
  | { t: 'restoreTrigger'; id: string; at: number }
  | { t: 'saveTeam'; id?: string; team: TeamInput }
  | { t: 'deleteTeam'; id: string }
  /** `account`: the Claude account of this run (an id, 'main' for the main one, '' for the default one); absent: the pipeline's */
  | { t: 'launchTeam'; id: string; task: string; account?: string }
  | { t: 'approveTeamMember'; runId: string; memberId: string; go?: false; words?: string }
  | { t: 'sendBackTeamMember'; runId: string; memberId: string; note: string }
  | { t: 'stopTeamRun'; runId: string }
  /** cuts the turns under way of a run's sessions and freezes it: nothing starts or unlocks until continueTeamRun */
  | { t: 'haltTeamRun'; runId: string }
  | { t: 'continueTeamRun'; runId: string }
  | { t: 'teamAccount'; runId: string; account: string }
  | { t: 'forgetTeamRun'; runId: string }
  | { t: 'renameTeamRun'; runId: string; name: string }
  | { t: 'tagTeamRun'; runId: string; tags: string[] }
  | { t: 'teamSecrets'; runId: string; entries: SecretEntry[] }
  | { t: 'reopenTeamRun'; runId: string }
  | { t: 'relaunchTeamMember'; runId: string; memberId: string }
  | { t: 'skipTeamMember'; runId: string; memberId: string }
  | { t: 'teamSay'; runId: string; text: string; images?: ImageUpload[]; files?: string[] }
  /** keys a trigger hands each of its runs' `os-secret` (in the vault, else server/common/src/keys/key_file.rs), added or replaced */
  | { t: 'triggerKeys'; id: string; entries: SecretEntry[] }
  /** links saved keys (`keys`, their ids in the vault) to a trigger, whose runs then get them; forgetTriggerKey undoes it */
  | { t: 'linkTriggerKeys'; id: string; keys: string[] }
  /** Settings > Keys: a key added to the vault (`scope`, a project's folder checked by the server) or one replaced (`id`) */
  | { t: 'saveKey'; name: string; value: string; scope: VaultScope }
  | { t: 'replaceKey'; id: string; value: string }
  | { t: 'deleteKey'; id: string }
  /** Settings > Memory: the notes the agents of a project share, else of the first that has some */
  | { t: 'memory'; project?: string }
  /** what one of them says (`name`: its file), the user's words in its place, or its end */
  | { t: 'memoryNote'; project: string; name: string }
  | { t: 'saveMemoryNote'; project: string; name: string; text: string }
  | { t: 'deleteMemoryNote'; project: string; name: string }
  /** adds a chat bot (no `id`) or changes one (shared/messengers.ts) */
  | { t: 'saveMessenger'; id?: string; messenger: MessengerInput }
  | { t: 'deleteMessenger'; id: string }
  /** sends a test message to a bot's chat, or forgets its chat so that a new code links another */
  | { t: 'testMessenger'; id: string }
  | { t: 'relinkMessenger'; id: string }
  /** forgets one of a trigger's keys */
  | { t: 'forgetTriggerKey'; id: string; name: string }
  /** starts a trigger's run now, whatever its kind and even turned off */
  /** `test`: a run in plan mode (nothing changed), `body` posing as a webhook's for a webhook trigger */
  | { t: 'runTrigger'; id: string; test?: boolean; body?: string }
  /** takes a webhook call out of its trigger's queue before it starts */
  | { t: 'cancelTriggerRun'; id: string }
  /** the roles a session of this folder can run as (answered with `agentRoles`) */
  | { t: 'agentRoles'; cwd: string }
  /** the open-space MCP access for other programs of this computer: on with a new key (the old one stops working), or off */
  | { t: 'externalMcp'; enabled: boolean }
  /** the threads of every session searched for `query` (answered with `searchResults` carrying the same `id`) */
  | { t: 'search'; id: number; query: string }
  /** what Claude Code spent on this computer, read again if it is older than a minute (`fresh`: read again now) */
  | { t: 'costs'; fresh?: boolean }
  /** the session's browser (shared/browser.ts): opened, taken to an address, another tab shown, stopped */
  | { t: 'browser'; sessionId: string; lane: number; action: BrowserAction }
  /** a click, a scroll or a key of the user over the picture of the session's browser */
  | { t: 'browserInput'; sessionId: string; lane: number; input: BrowserInput }
  /** what element of the page is at this point of its picture; `pick`: described and pictured, to be shown to the agent */
  | { t: 'pointElement'; sessionId: string; lane: number; x: number; y: number; pick: boolean }
  /** the session's iOS simulator (shared/simulator.ts): a device started, stopped, its buttons, the devices to pick from */
  /** `sessionId`: a session, or one of the devices beside its own (simulatorId); `all`: every device of the session */
  | { t: 'simulator'; sessionId: string; action: SimulatorAction; all?: true }
  /** a touch, a scroll, a key or text of the user over the picture of the session's simulator */
  | { t: 'simulatorInput'; sessionId: string; input: SimulatorInput; all?: true }
  /** the app of the session's folder on its simulator (shared/simulator-app.ts): launched, reloaded, its log, the apps installed */
  | { t: 'simulatorApp'; sessionId: string; action: SimulatorAppAction }
  /** how the session's simulator is set to test an app (shared/simulator-settings.ts) */
  | { t: 'simulatorSettings'; sessionId: string; action: SimulatorSettingsAction }
  /** the session's use of the Mac's apps, and the yes or no to a card asking for one: from the computer only */
  | { t: 'computer'; sessionId: string; action: ComputerCommand }
  | { t: 'computerAnswer'; sessionId: string; cardId: string; answer: ComputerAnswer }
  /** the Stop button, which a linked device may press too */
  | { t: 'computerStop'; sessionId: string }
  /** an app agreed to for good asks again */
  | { t: 'computerForget'; bundleId: string }
  /**
   * Settings > Devices (shared/devices.ts), from a browser of this computer only (never a device, server/src/devices/linked/device_scope.rs):
   * a new offer for the QR code, through one access and for one kind of device, a phone or another computer (it replaces
   * the one shown), the offer put away, the yes or no to the request made on it, a device renamed, one unlinked, or all of them; Tailscale tried again now
   */
  | { t: 'deviceOffer'; via: DeviceVia; kind: DeviceKind }
  | { t: 'accessRetry' }
  | { t: 'deviceOfferCancel' }
  | { t: 'deviceDecide'; requestId: string; allow: boolean }
  | { t: 'deviceRename'; id: string; name: string }
  | { t: 'deviceRevoke'; id: string }
  | { t: 'deviceRevokeAll' }
  /** from a linked computer only (server/src/devices/linked/computer_scope.rs): it unlinks itself */
  | { t: 'unlinkMe' }
  /**
   * The machines this computer drives (shared/machines.ts), from a browser of this computer only: link the one that
   * printed `address` (the link to paste), give up, rename one, forget one, try one again now
   */
  | { t: 'machineLink'; address: string }
  | { t: 'machineLinkCancel' }
  | { t: 'machineRename'; id: string; name: string }
  | { t: 'machineRemove'; id: string }
  | { t: 'machineRetry'; id: string }
  /** the integrated terminal (shared/terminal.ts): a new tab with a shell in the session's folder, answered by `terminalTabs` */
  | { t: 'terminalOpen'; sessionId: string; cols: number; rows: number; /** echoed back to this page only, by terminalOpened */ requestId: string; /** runs this command of the project alone, as it was shown to the user who pressed it */ run?: ProjectCommand }
  /** what the session's project offers to run, answered to this page only; nothing runs */
  | { t: 'projectCommands'; sessionId: string }
  /** stops a server of `devServers`, with what it was launched with */
  | { t: 'stopServer'; sessionId: string; port: number }
  /** this page shows the tab: it gets its recent output once (`replay`), then what follows; `terminalDetach` stops that */
  | { t: 'terminalAttach'; terminalId: string }
  | { t: 'terminalDetach'; terminalId: string }
  /** keys typed or text pasted into the tab, as is (a command sent from a code block ends with "
" only to run it) */
  | { t: 'terminalInput'; terminalId: string; data: string }
  | { t: 'terminalResize'; terminalId: string; cols: number; rows: number }
  /** kills the tab's shell and removes the tab */
  | { t: 'terminalClose'; terminalId: string };

export interface TypedText { sessionId: string; text: string }

/** `machine`: on what a machine sent that no prefixed id says it of (an answer about one of its folders, its models). */
export type ServerMessage = OwnMessage & { machine?: string };

type OwnMessage =
  /** the machines this computer drives, and the link being made to one; a phone gets no address */
  | { t: 'machines'; machines: (Omit<MachineInfo, 'address'> & { address?: string })[]; linking: MachineLinking | null }
  /** a machine's sessions and what it says of itself, told anew at each connection of this page's link to it */
  | MachineSnapshot
  /** this page's own link to a machine dropped: nothing passes until the next snapshot, whatever `machines` says */
  | { t: 'machineCut'; id: string }
  | { t: 'hello'; claude: ClaudeInfo; roots: string[]; sessions: SessionInfo[]; commands: SlashCommand[]; folderCommands: Record<string, SlashCommand[]>; models: ModelChoice[]; quota: Quota | null; build: string; absence?: Absence | null; activeAt?: number; /** what this server knows how to do (shared/capabilities.ts); none from a server older than the list */ capabilities?: string[]; crew: CrewMember[]; preferences: Preferences; onboarded: boolean; rootsLocked: boolean; claudeDefaults: ClaudeDefaults; appUpdate: AppUpdate | null; workerStatus?: Partial<Record<WorkerCli, WorkerSignIn>>; workerDetails?: Partial<Record<WorkerCli, WorkerDetails>>; catalogFound?: string[]; /** the agents, and 'browser', that cannot run there for want of Node; left out when none */ needsNode?: string[]; /** the questions of Claude's usage limit still open */ limitQuestions?: LimitQuestion[]; /** by browserId (shared/browser.ts) */ browsers: Record<string, BrowserState>; simulators?: Record<string, SimulatorState>; simulatorApps?: Record<string, SimulatorApp>; simulatorSupport?: SimulatorSupport; androidSupport?: AndroidSupport; iosFolders?: string[]; browserAvailable: boolean; /** the machines this computer drives, each with its last sessions known */ machines?: (Omit<MachineKnown, 'address'> & { address?: string })[]; /** none from a server older than the mods */ mods?: ModInfo[]; modCatalog?: CatalogMod[]; /** the code editors found on this computer (Open in…) */ editors?: EditorChoice[]; /** by sessionId (shared/computer.ts) */ computers?: Record<string, ComputerState>; computerSupport?: ComputerSupport; /** to a linked computer only: the version of Snowkite here */ version?: string; /** a random id of this run of the server: what was sent to another run is not sent again */ boot?: string; /** this page is a linked device's (server/devices.ts): what it may do is limited, and the server says which one */ device?: { id: string; name: string; scope: DeviceScope; /** its notifications: the key its subscription is for (VAPID, public), and whether the server holds one */ push?: { key: string; on: boolean } } }
  | { t: 'workerStatus'; workers: Partial<Record<WorkerCli, WorkerSignIn>>; details?: Partial<Record<WorkerCli, WorkerDetails>>; catalogFound?: string[]; /** all of them each time, an empty list clears */ needsNode?: string[] }
  /** the questions Claude's usage limit asks now (server/coding/src/agents/specs/limit_question.rs), all of them each time */
  | { t: 'limitQuestions'; questions: LimitQuestion[] }
  | { t: 'absence'; absence: Absence }
  /** to whoever sent a message with this `mid`: it is done with here (server/common/src/base/once.rs), not to be sent again */
  | { t: 'took'; mid: string }
  /** the next message is that long: on a slow link, nothing is heard until the whole of it is there */
  | { t: 'coming'; bytes: number }
  /** a linked device's scope changed (the desktop's Settings > Devices): to that device only */
  | { t: 'deviceScope'; scope: DeviceScope }
  /** whether the server holds this device's subscription now: to that device only */
  | { t: 'push'; on: boolean }
  /** a session asked for in a folder that runs code of its own and was never trusted: the user decides (SessionOptions.trust) */
  | { t: 'trustNeeded'; cwd: string; code: FolderCode }
  /** the settings changed (from any tab); `roots`: the folders in effect */
  | { t: 'preferences'; preferences: Preferences; roots: string[]; onboarded: boolean; claudeDefaults: ClaudeDefaults }
  | { t: 'rootSuggestions'; suggestions: RootSuggestion[] }
  | { t: 'otherApps'; apps: OtherApp[]; conversations: ConversationCounts; recent: Conversation[] }
  | { t: 'setup'; git: string | null; agents?: Partial<Record<WorkerCli, AgentProgram>> }
  | { t: 'agentUpdate'; cli: WorkerCli; update: ClaudeUpdate }
  /** what the forges' CLIs say (on connect and after `forges`) */
  | { t: 'forges'; forges: ForgeStatus[] }
  /** the user's MCP servers, once the Tools page asked, then at every change */
  | { t: 'tools'; state: ToolsState }
  | { t: 'terminals'; choices: TerminalChoice[] }
  /** every tab of the integrated terminal, sent on connect and whenever one opens, ends or closes; `available` false: no pseudo-terminal on this computer (node-pty did not load) */
  | { t: 'terminalTabs'; available: boolean; tabs: TerminalTab[] }
  /** to the page that sent terminalOpen only: its tab (`terminalId`), or why none was opened (`error`, a text for the user) */
  | { t: 'terminalOpened'; requestId: string; terminalId: string }
  | { t: 'terminalOpened'; requestId: string; error: string }
  /** to the page that sent pointElement only */
  | { t: 'pointedElement'; sessionId: string; lane: number; pick: boolean; element: PageElement | null }
  | { t: 'projectCommands'; sessionId: string; commands: ProjectCommand[] }
  /** the servers the sessions' own programs listen with, on connect and at every change */
  | { t: 'devServers'; servers: DevServer[] }
  /** output of a tab, to the pages attached to it; `replay`: its recent output, sent once on attach (the page clears the tab first) */
  | { t: 'terminalOutput'; terminalId: string; data: string; replay?: boolean }
  | { t: 'crew'; crew: CrewMember[] }
  | { t: 'agents'; agents: LibraryAgent[] }
  | { t: 'conversations'; cwd: string; query?: string; everywhere?: true; conversations: Conversation[] }
  /** `repo` null: not in a git repository */
  | { t: 'folderInfo'; cwd: string; repo: FolderRepo | null }
  | { t: 'startPoints'; cwd: string; points: StartPoints }
  /** the branches of a repository (`root`, its main checkout), for the folder asked; `failed`: what went wrong while cleaning */
  | { t: 'branches'; cwd: string; root: string; branches: BranchRow[]; failed?: string[] }
  | { t: 'session'; session: SessionInfo }
  | { t: 'forgotten'; sessionId: string }
  | { t: 'ev'; sessionId: string; seq: number; at: number; ev: OfficeEvent }
  /** a session's side question and its answer so far (null: put away); never logged */
  | { t: 'aside'; sessionId: string; aside: Aside | null }
  /** the text of a message still being written by `who`, so far: not logged, the whole message follows as a `say` event */
  | { t: 'partial'; sessionId: string; who: string; text: string }
  | { t: 'log'; sessionId: string; events: LoggedEvent[]; truncated: boolean; before?: number }
  /** the commands of no folder in particular (the user's own, the plugins', Claude Code's) */
  | { t: 'commands'; commands: SlashCommand[] }
  /** the commands of a session folder: the ones above and the folder's own */
  | { t: 'folderCommands'; cwd: string; commands: SlashCommand[] }
  | { t: 'models'; models: ModelChoice[] }
  | { t: 'directories'; directories: string[] }
  /** the Claude Code installed, read again now and then (its own updater replaces it in the background) */
  | { t: 'claude'; claude: ClaudeInfo }
  | { t: 'claudeUpdate'; update: ClaudeUpdate }
  | { t: 'claudeAccount'; account: ClaudeAccount }
  | { t: 'accounts'; accounts: AccountInfo[] }
  /** where the Mac app is with a new Snowkite (only when the bridge runs inside it) */
  | { t: 'appUpdate'; update: AppUpdate }
  | { t: 'changes'; sessionId: string; changes: SessionChanges }
  | { t: 'git'; sessionId: string; state: GitState }
  /** something changed in the session's repositories: a page that shows them asks again */
  | { t: 'gitStale'; sessionId: string }
  | { t: 'gitFiles'; sessionId: string; root: string; range: GitRange; files: GitFile[] }
  | { t: 'gitDone'; id: string; outcome: GitOutcome }
  | { t: 'pr'; sessionId: string; url: string; detail?: PrDetail; pilot: PrPilot; error?: string }
  | { t: 'prFiles'; sessionId: string; url: string; files: GitFile[]; error?: string }
  /** a folder of a session's explorer; `entries` null: it is not there any more */
  | { t: 'folder'; sessionId: string; folder: string; entries: FileEntry[] | null }
  /** a file of a session's explorer: read, saved, or not saved because it changed on the disk since (as it is now) */
  | { t: 'file'; sessionId: string; file: SessionFile; outcome: 'read' | 'saved' | 'conflict' }
  | { t: 'inspection'; sessionId: string; inspection: Inspection }
  | { t: 'quota'; quota: Quota }
  /** the journal folder and its notes, by name */
  | { t: 'notes'; folder: string; files: NoteFile[] }
  /** a note as it is on the disk: read, just saved, or changed since the version a save was made from (`conflict`: not saved) */
  | { t: 'note'; note: Note; outcome: 'read' | 'saved' | 'conflict' }
  /** the answer to 'searchNotes' */
  | { t: 'noteMatches'; query: string; matches: NoteMatch[] }
  /** whether the numbers file changed since the page last showed it (the badge on the numbers object); sent at connection and when it flips */
  /** the automatons (shared/automata.ts): sent at connection and whenever a run, a task or a role changes */
  | { t: 'automata'; state: AutomataState }
  /** a run's thread read from its transcript, its last events only (`truncated`: older ones left out) */
  | { t: 'automatonLog'; runId: string; events: LoggedEvent[]; truncated: boolean }
  /** what a run at work did since, from the end of its transcript */
  | { t: 'automatonEvents'; runId: string; events: LoggedEvent[] }
  /** the triggers and their last firings (shared/triggers.ts): sent at connection and whenever they change */
  | { t: 'triggers'; state: TriggersState }
  | { t: 'teams'; state: TeamsState }
  | { t: 'teamError'; error: string }
  /** the keys of the vault (names only) and how they are kept: at connection, and whenever they change */
  | { t: 'keys'; state: KeysState }
  /** a trigger could not be saved: the reason's key (shared/triggers.ts TriggerError) */
  | { t: 'triggerError'; error: string }
  | { t: 'agentRoles'; cwd: string; roles: AgentRole[] }
  | { t: 'searchResults'; id: number; query: string; hits: SearchHit[] }
  /** the answer to 'findPaths': the best paths for `query`, at most MAX_PATH_MATCHES */
  | { t: 'paths'; id: number; query: string; paths: PathEntry[] }
  /** the answer to 'searchText'; `more`: there are other places than these */
  | { t: 'textFound'; id: number; sessionId: string; query: string; matches: TextPlace[]; more: boolean }
  | { t: 'costs'; report: CostReport }
  /** what a mod's service answered its page (`modCall`) */
  | { t: 'modAnswer'; call: string; answer: ModAnswer }
  /** the user's mods, whenever one is made, changed or removed */
  | { t: 'mods'; mods: ModInfo[] }
  /** the mod just made for the user's request, and the session writing it */
  | { t: 'modCreated'; id: string; sessionId: string }
  /** the variables the user gave a mod, for its page alone */
  | { t: 'modEnv'; id: string; env: Record<string, string> }
  /** a value a mod's page saved (null: none) */
  | { t: 'modStore'; id: string; name: string; value: unknown }
  /** `files`: those that would change (null: they cannot come back, `why` says it); no `exchanges`: there is no going back at all */
  | { t: 'rewindPreview'; sessionId: string; before: number; exchanges: number; files: string[] | null; why?: string }
  /** `ref`: an error that refuses the request for a session of that id (SessionOptions.ref) */
  | { t: 'toast'; kind: 'info' | 'error'; text: string; ref?: string; /** what was typed for a session of a machine and did not reach it: back in its field */ back?: TypedText[] }
  /** the server's lines of Settings > Logs, oldest first, redacted (server/common/src/base/server_log.rs); `cleared`: emptied from a page, every page empties its own toasts too */
  | { t: 'logs'; entries: LogEntry[]; cleared?: true }
  /** the projects that hold notes, by their folders, and those of one of them, the latest first */
  | { t: 'memory'; projects: string[]; project: string | null; notes: MemoryNote[] }
  | { t: 'memoryNote'; project: string; name: string; text: string }
  /** a line the server just kept for Settings > Logs, redacted */
  | { t: 'logEntry'; entry: LogEntry }
  /** a session's browser changed tabs or address; null once it is closed */
  | { t: 'browser'; sessionId: string; lane: number; browser: BrowserState | null }
  /** a session's simulator changed; null once it has none */
  | { t: 'simulator'; sessionId: string; simulator: SimulatorState | null }
  /** the devices to pick from, to the page that asked */
  | { t: 'simulatorDevices'; devices: SimulatorDevice[] }
  /** what is on the screen of a session's simulator, to the page that asked; null when iOS does not tell */
  | { t: 'simulatorElements'; sessionId: string; udid: string; elements: ScreenElement[] | null }
  | { t: 'simulatorSupport'; support: SimulatorSupport }
  | { t: 'androidSupport'; support: AndroidSupport }
  /** the app of a session's folder as it builds and runs; null once the session is over */
  | { t: 'simulatorApp'; sessionId: string; app: SimulatorApp | null }
  /** the settings of its device, after each change and each time they are asked */
  | { t: 'simulatorSettings'; sessionId: string; settings: SimulatorSettings }
  /** lines of its log, one sent again when its level is known better; `cleared`: they replace those the page has */
  | { t: 'simulatorLog'; sessionId: string; entries: AppLog[]; cleared: boolean }
  /** the apps on the session's device, to the page that asked */
  | { t: 'installedApps'; sessionId: string; apps: InstalledApp[] }
  /** the sessions' folders that hold an iOS app: the Simulator tab shows there */
  | { t: 'iosFolders'; folders: string[] }
  /** where a session stands with the Mac's apps; null once it has nothing to show */
  | { t: 'computer'; sessionId: string; computer: ComputerState | null }
  /** the apps of the Mac agreed to for good: to the pages of this computer */
  | { t: 'computerApps'; apps: ComputerApp[] }
  /** the linked devices and the pairing under way (Settings > Devices): to the browsers of this computer only */
  | { t: 'devices'; state: DevicesState }
  /**
   * The places of the live sessions: `live` taken out of `max`, `shared` of which runs and pipeline agents may take,
   * `locked` by OFFICE_MAX_LIVE, the computer's `memory` in bytes, and who waits for a place, oldest first
   */
  | { t: 'places'; live: number; max: number; shared: number; locked: boolean; memory: number; waiting: { title: string; since: number }[] };

/** A side question (/btw) and its answer. */
export interface AsideExchange { question: string; answer: string }
export interface Aside { question: string; answer: string; state: 'asking' | 'answered' | 'failed'; /** the exchange before this question, when it replies to it */ earlier?: AsideExchange[] }
