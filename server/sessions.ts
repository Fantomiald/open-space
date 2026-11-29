// The collection of sessions: creation (with the folder and option checks), persistence across restarts,
// the slash command cache, and a clean shutdown of every process.
//
// On disk (OFFICE_DIR):  sessions.json  (the list, rewritten atomically)   logs/<session id>.jsonl  (one event per line)
import { randomUUID } from 'node:crypto';
import { existsSync } from 'node:fs';
import { mkdir, readdir, readFile, rename, rm, stat, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { DEFAULT_PERMISSION_MODE, EFFORTS, isPermissionMode, type Conversation, type ImageUpload, type LoggedEvent, type PermissionDecision, type SearchHit, type Quota, type ServerMessage, type SessionInfo, type SessionOptions, type SlashCommand, type Effort, type ModelChoice, type TuneChange } from '../shared/protocol.ts';
import { isRestricted, parseAllowRules, parseRestrict, ROLE_NAME, TRIGGER_ID, type TriggerRestrict, type TriggerTag } from '../shared/triggers.ts';
import { attachmentsFolder, bundlePage, copyAttachment, saveAttachment, storeBundle, storeSent, sweepAttachments } from './attachments.ts';
import { sweepUploads, uploadPath, uploadsFolder } from './uploads.ts';
import { modsFolder } from './mods.ts';
import { ConversationTags } from './conversation-tags.ts';
import { TrustedFolders, folderCode, folderCodeFrom, runsCode, trustedInClaudeCode } from './trust.ts';
import { MACHINE_ID, remoteHas, withinRoots, type Machine, type RemoteFeature } from '../shared/machines.ts';
import type { DaemonSession } from '../shared/agent-protocol.ts';
import { isAbsolutePath } from '../shared/paths.ts';
import type { MachineLink } from './machine-link.ts';
import { attachRemote, spawnRemote } from './remote-process.ts';
import { hasSharedBrowser } from './browser.ts';
import type { KeyConsent, SecretStore } from './secrets.ts';
import type { KeysCard, SecretEntry } from '../shared/secrets.ts';
import type { ShellRunner } from './shell.ts';
import { findMentions, isNamedBy, mentionNames } from '../shared/mentions.ts';
import type { AccountsBrowser, Aside, BranchRow, CleanedBranch, FolderCode, FolderRepo, GitPending, InspectView, McpAction, MergeProblem, PendingItem, SessionChanges, WorktreeInfo } from '../shared/protocol.ts';
import type { AsideRunner } from './aside.ts';
import type { Tagger } from './auto-tag.ts';
import type { CatalogProbe, LaunchOptions, ProcessFactory, ProcessHandlers } from './claude-process.ts';
import { desktopArchived, desktopSourceBranch } from './claude-desktop.ts';
import type { Config } from './config.ts';
import { importConversation, lastContextUse, lastExchanges, lastName, listConversations, searchConversations, worktreeTranscript } from './conversations.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson } from './json.ts';
import { MAX_NAME } from './messages.ts';
import { storedTags } from '../shared/tags.ts';
import { cleanPending, MAX_DISMISSED } from '../shared/pending.ts';
import { readGitPending } from './pending-git.ts';
import { pickSessionName } from './names.ts';
import { sessionChanges } from './changes.ts';
import { listProjectDirectories, resolveAllowedDirectory } from './paths.ts';
import { Session, newSessionInfo, type SessionDeps, type SessionProcess, type StoredInfo, type TurnEnd } from './session.ts';
import { SessionLog, switchedOffFolder } from './session-log.ts';
import { searchSessions } from './search.ts';
import {
  borrowedPlace, branchStatus, canOpenPullRequest, checkOnBranch, commitWork, copyIncluded, createWorktree, deleteBranch, dropBranch, folderRepo, keptBranchOf, landBranch,
  listBranches, moveConversation, projectOf, recreateWorktree, removeWorktree, setBranchNote,
} from './worktrees.ts';

const STATES: ReadonlySet<string> = new Set(['starting', 'work', 'perm', 'wait', 'done', 'closed', 'error']);
const SAVE_DELAY_MS = 500;
/** A session paused by the usage limit resumes this long after the reset, for claude.ai to have reset it too. */
const LIMIT_RESUME_DELAY_MS = 60_000;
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

/** What the sessions of a remote machine need of its link (server/machine-link.ts). */
export type SessionLink = Pick<MachineLink, 'listen' | 'onWelcome' | 'send' | 'known' | 'rpc' | 'state' | 'machineFacts'>;

/** The remote machines the user added, and the link to each one (server/machine-hub.ts). */
export interface MachineAccess {
  machine: (id: string) => Machine | null;
  /** null while it has none (not paired yet, OpenSSH missing) */
  link: (id: string) => SessionLink | null;
}

/** Throws when a session runs on a remote machine that does not have `feature` yet (shared/machines.ts REMOTE_UNSUPPORTED). */
/** A process of this computer that counts against OFFICE_MAX_LIVE (one asked to go no longer does). */
/** The open-space server's --mcp-config and its key, which goes in claude's environment (MCP_KEY_VARIABLE). */
const mcpLaunch = (mcp: { config: string; key: string } | undefined): Pick<LaunchOptions, 'openSpaceMcp' | 'openSpaceMcpKey'> => (mcp ? { openSpaceMcp: mcp.config, openSpaceMcpKey: mcp.key } : {});
const livesHere = (session: Session) => session.alive && !session.leaving && !session.snapshot().machine;

function requireFeature(on: { machine?: string }, feature: RemoteFeature) {
  if (!remoteHas(on.machine, feature)) throw new Error(st.machines.unsupported);
}

export interface SessionManagerDeps {
  config: Config;
  /** null when Claude Code is not installed: sessions can be listed but not started */
  spawnProcess: ProcessFactory | null;
  broadcast: (message: ServerMessage) => void;
  log: (message: string, error?: unknown) => void;
  now?: () => number;
  /** see SessionDeps.graceMs */
  graceMs?: number;
  /** where Claude Code keeps its conversations (~/.claude); tests point it elsewhere */
  home?: string;
  /** a session now waits for the user (see Session's deps) */
  onAttention?: SessionDeps['onAttention'];
  onSubagentLeft?: (sessionId: string, type: string) => void;
  /** the user's first name and their note for every agent */
  identity?: SessionDeps['identity'];
  claudeSettings?: SessionDeps['claudeSettings'];
  hidden?: SessionDeps['hidden'];
  /** Preferences.promptSuggestions */
  promptSuggestions?: SessionDeps['promptSuggestions'];
  /** asks a side question (/btw); null when Claude Code is not installed */
  askAside?: AsideRunner | null;
  /** names a new session's subject from its first message (Preferences.autoTag); null when Claude Code is not installed */
  tagger?: Tagger | null;
  autoTag?: () => boolean;
  /** Preferences.autoTagRule */
  tagRule?: () => string;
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
  /** opens the user's Chrome when a session starts with it and it is closed (browser.ts openUserChrome) */
  openUserChrome?: () => void;
  /** Preferences.accountsBrowser: the browser of the user's accounts of the sessions without a choice of their own */
  accountsBrowser?: () => AccountsBrowser;
  /**
   * the --mcp-config of the open-space MCP server for a session (server/mcp.ts); nothing for one whose folder was not
   * trusted. `port`: where a remote machine's session reaches it (its daemon's relay), else this bridge's own
   */
  openSpaceMcp?: (sessionId: string, untrusted: boolean, port?: number) => { config: string; key: string } | undefined;
  /** the keys the user gives the sessions, and the variables that let a session's os-secret reach them (server/secrets.ts) */
  secrets?: { store: SecretStore; env: (sessionId: string) => Record<string, string> };
  /** what git says a folder holds that is not committed or not pushed (server/pending-git.ts) */
  readGit?: (cwd: string) => Promise<GitPending | null>;
  /** the remote machines, for the sessions that run on one; without it, none can */
  machines?: MachineAccess;
}

/** The answer of a side question is sent at most this often while it is written. */
const ASIDE_EVERY_MS = 80;


/** "Overage included": a weekly bucket Claude Code reports beside the model's own, with the same figures and no clear meaning to the user. */
const HIDDEN_WINDOW = 'seven_day_overage_included';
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
  /** an idle compaction failed (the session limit, most often): none is tried again until a turn ends well */
  private idleCompactPaused = false;
  private saveTimer: NodeJS.Timeout | null = null;
  /** the save under way: the next one waits for it, so a file written last is never an older state */
  private saving: Promise<void> = Promise.resolve();
  /** wakes the sessions the usage limit paused, a minute after the nearest reset */
  private limitTimer: NodeJS.Timeout | null = null;
  /** set by shutdown(): no new process may start after it */
  private stopping = false;
  private deps: SessionManagerDeps;
  private stateFile: string;
  private logsDir: string;
  private trusted: TrustedFolders;
  private conversationTags: ConversationTags;
  /** the side question of each session that has one, and how to withdraw it while it is asked */
  private asides = new Map<string, { aside: Aside; stop: () => void }>();
  /** each remote machine's roots as the machine resolved them (symlinks followed), kept in memory */
  private realRoots = new Map<string, string[]>();
  /** new conversations started here that have not sent a message with words yet: that message gives their tag */
  private awaitingTag = new Set<string>();
  /** the browsers each session's last process was launched with: what its conversation is told about is what it has */
  private launchedBrowsers = new Map<string, BrowserLaunch>();
  /** sessions whose process waits for the end of a turn to be released for other browsers (switchBrowsers) */
  private switchingBrowsers = new Set<string>();
  /** the sessions switch_browser switches: they go on by themselves once relaunched (see switchBrowserOnRequest) */
  private browserRequests = new Map<string, AccountsBrowser>();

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
    for (const info of stored.sessions) {
      // saved before the vault: its project is read once, then kept (see create)
      if (!info.machine) info.project ??= projectOf(info.worktree?.home ?? info.cwd);
      const log = await this.openLog(info.id);
      const session = this.createSession(info, log);
      // a remote machine's session went on under its daemon: it is followed again at the machine's welcome (machineWelcome)
      if (!info.machine || !this.deps.machines?.machine(info.machine)) session.markInterrupted();
      this.logs.set(info.id, log);
      this.sessions.set(info.id, session);
    }
    this.save();
    this.sweep();
    await this.checkWorktrees();
    for (const id of this.sessions.keys()) void this.refreshGit(id);
    void this.fillContexts();
    void this.probeAll();
    // Remote Control was on when the server stopped: back on, on the same session of claude.ai
    for (const session of this.sessions.values()) {
      if (session.snapshot().remoteSession) session.setRemote(true).catch((error) => this.deps.log(`cannot turn Remote Control back on for ${session.snapshot().name}`, error));
    }
    this.resumeDue();
  }

  /** The sessions the usage limit paused whose reset is a minute past resume; the timer is set for the next one. */
  private resumeDue() {
    this.limitTimer = null;
    const now = this.now();
    for (const session of this.sessions.values()) {
      const until = session.pausedUntil;
      if (until !== undefined && until + LIMIT_RESUME_DELAY_MS <= now) session.resumeAfterLimit();
    }
    this.armLimitTimer();
  }

  private armLimitTimer() {
    if (this.limitTimer) clearTimeout(this.limitTimer);
    this.limitTimer = null;
    const pauses = [...this.sessions.values()].flatMap((session) => session.pausedUntil ?? []);
    if (!pauses.length || this.stopping) return;
    this.limitTimer = setTimeout(() => this.resumeDue(), Math.min(MAX_TIMER_MS, Math.max(0, Math.min(...pauses) + LIMIT_RESUME_DELAY_MS - this.now())));
    this.limitTimer.unref();
  }

  /** The user would not wait for the usage limit to reset: the session resumes now. */
  resumeNow(id: string) { this.session(id).resumeAfterLimit(); }

  /** When the five-hour window of the last usage known resets, in epoch ms, if it is still ahead. */
  private knownReset(): number | null {
    const resetsAt = this.quota?.resetsAt ?? null;
    const resetsAtMs = resetsAt === null ? null : resetsAt < 1e12 ? resetsAt * 1000 : resetsAt;
    return resetsAtMs !== null && resetsAtMs > this.now() ? resetsAtMs : null;
  }

  /**
   * How full the context of the sessions saved without it is (they have not answered since it was recorded), from
   * their conversation on disk. The window's size is not there: it is taken from a session with the same model.
   */
  private async fillContexts() {
    const windows = new Map(this.list().flatMap((info) => (info.context?.max && info.activeModel ? [[info.activeModel, info.context.max] as const] : [])));
    for (const session of this.sessions.values()) {
      const info = session.snapshot();
      // a remote machine's conversation is not on this disk
      if (info.context || !info.resumable || info.machine) continue;
      const last = await lastContextUse(info.cwd, session.conversationId, this.deps.home);
      const max = last && windows.get(last.model || info.activeModel);
      if (last && max) session.recallContext({ used: last.used, max });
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

  /** The browsers a session's process gets when it starts now: the browser of the accounts it uses, its own choice or the setting's. */
  private browserLaunch(id: string): BrowserLaunch {
    const info = this.sessions.get(id)?.snapshot();
    if (!info) return {};
    return this.deps.browserMcp?.(id, !!info.untrusted, info.accountsBrowser ?? this.deps.accountsBrowser?.() ?? 'shared') ?? {};
  }

  /** Whether the process a session runs was launched with other browsers than it would get now. */
  private browsersChanged(id: string): boolean {
    const launched = this.launchedBrowsers.get(id);
    if (!launched) return false;
    const wanted = this.browserLaunch(id);
    return !!launched.chrome !== !!wanted.chrome || hasSharedBrowser(launched.mcpConfig) !== hasSharedBrowser(wanted.mcpConfig);
  }

  /**
   * A session's process runs with other browsers than it now gets: released while it waits, so that its next message
   * starts with them (--resume, the conversation goes on); at work, or keeping its process (Remote Control, background
   * work), once a turn of it is over.
   */
  private switchBrowsers(id: string) {
    const session = this.sessions.get(id);
    if (!session?.alive || !this.browsersChanged(id)) { this.switchingBrowsers.delete(id); this.browserRequests.delete(id); return; }
    const asked = this.browserRequests.get(id);
    const switched = asked ? session.relaunch(st.prompt.browserSwitched(asked), st.sessions.stopped.relaunched) : session.release(st.sessions.stopped.browser);
    if (switched) { this.switchingBrowsers.delete(id); this.browserRequests.delete(id); }
    else this.switchingBrowsers.add(id);
  }

  /** The browser of the user's accounts this session uses; the setting's own: it follows the setting again. */
  setAccountsBrowser(id: string, browser: AccountsBrowser) {
    const session = this.local(id, 'chrome');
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
    if (!this.browsersChanged(id)) return 'same';
    this.browserRequests.set(id, browser);
    this.switchingBrowsers.add(id);
    return 'switching';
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
    this.dropOldThreads()
      .catch((error) => this.deps.log('cannot drop the old threads', error))
      .then(() => sweepAttachments(attachmentsFolder(this.deps.config.dataDir), this.logsDir, this.now(), this.chromePictures()))
      .catch((error) => this.deps.log('cannot sweep the attachments', error));
    sweepUploads(uploadsFolder(this.deps.config.dataDir), this.logsDir, this.now())
      .catch((error) => this.deps.log('cannot sweep the uploads', error));
  }

  private async dropOldThreads() {
    const folder = switchedOffFolder(this.logsDir);
    for (const name of await readdir(folder).catch(() => [] as string[])) {
      const file = path.join(folder, name);
      if (this.now() - (await stat(file)).mtimeMs > SWITCHED_OFF_KEPT_MS) await rm(file, { force: true });
    }
  }

  private async readStoredState(): Promise<{ sessions: StoredInfo[]; commands: SlashCommand[]; quota: Quota | null }> {
    let raw: string;
    try {
      raw = await readFile(this.stateFile, 'utf8');
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'ENOENT') this.deps.log('cannot read sessions.json', error);
      return { sessions: [], commands: [], quota: null };
    }
    try {
      const parsed = asJson(JSON.parse(raw));
      return {
        sessions: asArray(parsed.sessions).map(parseStoredSession).filter((info): info is StoredInfo => info !== null),
        commands: asArray(parsed.commands).map(asJson).filter((c) => asString(c.name)).map((c) => ({ name: asString(c.name), description: asString(c.description) || undefined, argumentHint: asString(c.argumentHint) || undefined })),
        quota: this.storedQuota(parsed.quota),
      };
    } catch (error) {
      // keep the unreadable file for inspection rather than overwriting it with an empty list
      const backup = `${this.stateFile}.corrupt-${this.now()}`;
      await rename(this.stateFile, backup).catch(() => {});
      this.deps.log(`sessions.json is unreadable, moved to ${backup}`, error);
      return { sessions: [], commands: [], quota: null };
    }
  }

  private async openLog(id: string): Promise<SessionLog> {
    const log = new SessionLog(path.join(this.logsDir, `${id}.jsonl`), (error) => {
      this.deps.log(`log write failed for session ${id}`, error);
      const name = this.sessions.get(id)?.snapshot().name ?? id.slice(0, 8);
      this.deps.broadcast({ t: 'toast', kind: 'error', text: st.sessions.logFailed(name, error.message) });
    });
    await log.load();
    return log;
  }

  /**
   * The other sessions a message of `sessionId` names with "@", by name or tag: each woken up (a released process cannot be reached)
   * and introduced to Claude, with how to write to it ('' : none named).
   */
  private introduceMentioned(sessionId: string, text: string): string {
    const others = [...this.sessions.values()].map((session) => ({ session, info: session.snapshot() })).filter(({ info }) => info.id !== sessionId);
    const mentions = findMentions(text, mentionNames(others.map(({ info }) => info)));
    const found = others.flatMap(({ session, info }) => {
      const mention = mentions.find((each) => isNamedBy(each.name, info));
      return mention ? [{ session, info, mention: mention.name }] : [];
    });
    for (const { session } of found) session.wake();
    return found.map(({ info, mention }) => st.prompt.mention(mention, info.name, info.cwd.replace(os.homedir(), '~'))).join('\n');
  }

  private createSession(info: StoredInfo, log: SessionLog): Session {
    // a session never changes machines: one of a remote machine reads, runs and keeps nothing of this computer's
    const machine = info.machine;
    return new Session(info, {
      spawnProcess: (launch, handlers) => {
        if (this.stopping) throw new Error(st.sessions.stoppingNoStart);
        if (machine) return this.spawnOnMachine(machine, info.id, launch, handlers);
        if (!this.deps.spawnProcess) throw new Error(st.sessions.claudeMissing);
        const env = this.deps.secrets?.env(info.id);
        const browsers = this.browserLaunch(info.id);
        this.launchedBrowsers.set(info.id, browsers);
        if (browsers.chrome) this.deps.openUserChrome?.();
        const openSpaceMcp = this.deps.openSpaceMcp?.(info.id, !!this.sessions.get(info.id)?.snapshot().untrusted);
        return this.deps.spawnProcess({ ...launch, addDirs: [uploadsFolder(this.deps.config.dataDir), modsFolder(this.deps.config.dataDir)], ...browsers, ...mcpLaunch(openSpaceMcp), ...(env ? { env } : {}) }, handlers);
      },
      log,
      broadcast: this.deps.broadcast,
      persist: () => this.save(),
      // every mod's session counts in one project, the mods folder (Open Space's own roots)
      projectHome: (cwd) => this.deps.config.ownRoots?.find((root) => path.dirname(cwd) === root) ?? null,
      mentioned: (text) => this.introduceMentioned(info.id, text),
      // a process started: the folder's commands may have changed since they were probed (a skill added); a remote
      // machine's folder is not probed here, its sessions get the commands of no folder
      onInitCommands: (names) => { if (!machine) { if (this.deps.probeCatalog) void this.probeFolder(info.cwd, !!info.untrusted); else this.setCommandNames(names); } },
      onCommandDetails: (details) => { if (!machine && !this.deps.probeCatalog) this.setCommandDetails(details); },
      onQuota: (quota) => this.setQuota(quota),
      knownReset: () => this.knownReset(),
      onPauseChanged: () => this.armLimitTimer(),
      onCleared: () => this.awaitingTag.add(info.id),
      allowedDirectory: (cwd) => (machine ? this.machineFolder(machine, cwd) : resolveAllowedDirectory(cwd, this.roots())),
      saveImage: (image) => saveAttachment(attachmentsFolder(this.deps.config.dataDir), image),
      ...(machine ? {
        // the paths a remote claude reports are its machine's: read there, never on this disk
        copyFile: (file: string) => this.copyFromMachine(info.id, machine, file),
        bundlePage: (page: string, files: Readonly<Record<string, string>>) => this.bundleFromMachine(info.id, machine, page, files),
        reachable: () => this.machineOnline(machine),
        // whoever closed it (the user, its caps, finish_run): the daemon drops what it kept of it
        onClosed: () => this.forgetOnMachine(info.id),
      } : {
        uploadPath: (id: string) => uploadPath(uploadsFolder(this.deps.config.dataDir), id),
        copyFile: (file: string) => copyAttachment(attachmentsFolder(this.deps.config.dataDir), file),
        bundlePage: (page: string, files: Readonly<Record<string, string>>) => bundlePage(attachmentsFolder(this.deps.config.dataDir), page, files),
        hidden: this.deps.hidden,
        runShell: this.deps.runShell,
      }),
      onAttention: (kind, session) => this.deps.onAttention?.(kind, session),
      onSubagentLeft: (type) => this.deps.onSubagentLeft?.(info.id, type),
      sharedBrowser: () => this.hasSharedBrowser(info.id),
      chrome: () => !!this.launchedBrowsers.get(info.id)?.chrome,
      // os-secret is not on a remote machine
      ...(this.deps.secrets && !machine ? { secretNames: () => this.deps.secrets?.store.names(info.id) ?? [] } : {}),
      ...(this.deps.secrets?.store.lasting && !machine ? { inheritedSecrets: () => this.deps.secrets?.store.inherited(info.id) ?? [] } : {}),
      identity: this.deps.identity,
      claudeSettings: this.deps.claudeSettings,
      promptSuggestions: this.deps.promptSuggestions,
      peerName: (address) => this.peerName(address),
      // OFFICE_MAX_LIVE is about this computer: a remote machine's processes are not counted, nor limited
      liveCount: () => (machine ? 0 : [...this.sessions.values()].filter(livesHere).length),
      makeRoom: () => this.makeRoom(info.id),
      maxLive: this.deps.config.maxLive,
      idleMs: this.deps.config.idleMs,
      now: this.deps.now,
      graceMs: this.deps.graceMs,
      onTurnEnd: (session, how) => this.onTurnEnd(session.id, how),
      onAutoCompactFailed: () => { this.idleCompactPaused = true; },
    });
  }

  // ── remote machines (server/machine-hub.ts) ──
  /**
   * A session's `claude` started under its machine's daemon: nothing of this computer goes with it (no folder, browser,
   * key nor file of here), and the open-space MCP server is reached through the machine's relay.
   */
  private spawnOnMachine(machine: string, sessionId: string, launch: LaunchOptions, handlers: ProcessHandlers): SessionProcess {
    const link = this.deps.machines?.link(machine);
    const facts = link?.machineFacts;
    if (link?.state.state !== 'online' || !facts) throw new Error(st.machines.offline);
    const openSpaceMcp = this.deps.openSpaceMcp?.(sessionId, !!launch.untrusted, facts.relayPort);
    return spawnRemote(link, { ...launch, hidden: undefined, ...mcpLaunch(openSpaceMcp) }, handlers, this.deps.config.idleMs);
  }

  private machineOnline(machine: string) { return this.deps.machines?.link(machine)?.state.state === 'online'; }

  /**
   * A remote session's folder, checked again at each start like a local one's: still inside its machine's roots as they
   * are now. The machine resolved it (realpath, rpc resolveDir) when the session was made, so a root given through a
   * symlink holds it only by its real path (realRoots, asked of the machine at each welcome and roots change): the
   * check stays textual, so it works offline too.
   */
  private machineFolder(machine: string, cwd: string): string | null {
    const roots = this.deps.machines?.machine(machine)?.roots ?? [];
    return withinRoots(cwd, [...roots, ...(this.realRoots.get(machine) ?? [])]) ? cwd : null;
  }

  /** The real paths of a machine's roots, as the machine resolves them; one it cannot resolve is left out. */
  private async resolveRoots(machine: string) {
    const link = this.deps.machines?.link(machine);
    const roots = this.deps.machines?.machine(machine)?.roots ?? [];
    if (!link) return;
    const real = await Promise.all(roots.map((root) => link.rpc('resolveDir', { path: root, roots: [root] }).catch(() => null)));
    if (JSON.stringify(roots) === JSON.stringify(this.deps.machines?.machine(machine)?.roots)) this.realRoots.set(machine, real.filter((root) => root !== null));
  }

  /** A machine's roots were changed by the user: the real paths of the old ones no longer count. */
  machineRootsChanged(machine: string) {
    this.realRoots.delete(machine);
    void this.resolveRoots(machine);
  }

  /** A copy of a file a remote session sent, read through its machine; null, with a note in its thread, when it cannot be. */
  /** A file of a remote session's machine, read there (rpc readFile) and kept among the attachments: the copy's path. */
  async fileFromMachine(sessionId: string, file: string): Promise<string> {
    const { machine } = this.session(sessionId).snapshot();
    if (!machine) throw new Error(st.sessions.notFound);
    return this.readFromMachine(machine, file);
  }

  private async readFromMachine(machine: string, file: string): Promise<string> {
    const link = this.deps.machines?.link(machine);
    if (!link) throw new Error(st.machines.offline);
    if (!isAbsolutePath(file)) throw new Error(st.files.missing(file));
    const { data } = await link.rpc('readFile', { path: file });
    const stored = storeSent(attachmentsFolder(this.deps.config.dataDir), file, Buffer.from(data, 'base64'));
    if (!stored) throw new Error(st.machines.fileTooBig);
    return stored;
  }

  private async copyFromMachine(sessionId: string, machine: string, file: string): Promise<string | null> {
    try {
      return await this.readFromMachine(machine, file);
    } catch (error) {
      this.sessions.get(sessionId)?.announce({ k: 'note', text: st.machines.fileNotKept(path.posix.basename(file), error instanceof Error ? error.message : String(error)) });
      return null;
    }
  }

  private async bundleFromMachine(sessionId: string, machine: string, page: string, sources: Readonly<Record<string, string>>): Promise<string | null> {
    const stored = await Promise.all(Object.entries(sources).map(async ([published, source]) => [published, await this.copyFromMachine(sessionId, machine, source)] as const));
    return storeBundle(attachmentsFolder(this.deps.config.dataDir), page, Object.fromEntries(stored));
  }

  /**
   * A machine's daemon said welcome (at each connection): its sessions without a process here get theirs back
   * (attachRemote from their remoteSeq: what it wrote meanwhile goes through the normalizer like anything else), one it
   * does not list any more lost it with the machine's restart, and what waits in their queues leaves.
   */
  machineWelcome(machine: string, listed: readonly DaemonSession[]) {
    const link = this.deps.machines?.link(machine);
    if (!link || this.stopping) return;
    void this.resolveRoots(machine);
    for (const session of this.sessions.values()) {
      const info = session.snapshot();
      if (info.machine !== machine) continue;
      if (!session.alive) {
        // the daemon knows it by the conversation its process was started with: its own id, or the one after a /clear
        const daemon = listed.find((each) => each.sid === (info.conversationId ?? info.id)) ?? listed.find((each) => each.sid === info.id);
        const after = info.remoteSeq ?? 0;
        if (daemon && (daemon.alive || daemon.lastSeq > after)) session.adopt((handlers) => attachRemote(link, daemon.sid, after, handlers));
        else session.lost();
      }
      // once every listener of this welcome ran: a live process asks for what it missed first (RemoteProcess)
      queueMicrotask(() => session.reconnected());
    }
    // what the daemon keeps of a conversation nobody here follows any more (one before a /clear, a forget sent while it
    // was offline): dropped, once its process is gone
    const known = new Set([...this.sessions.values()].flatMap((session) => {
      const info = session.snapshot();
      return info.machine === machine ? [info.conversationId ?? info.id, info.id] : [];
    }));
    for (const each of listed) if (!each.alive && !known.has(each.sid)) link.send({ t: 'forget', sid: each.sid });
  }

  /** The sessions on a machine (closed ones too, until they are forgotten), and whether each has a process. */
  sessionsOn(machine: string): { id: string; alive: boolean }[] {
    return [...this.sessions.values()].flatMap((session) => (session.snapshot().machine === machine ? [{ id: session.id, alive: session.alive }] : []));
  }

  /** A remote session's process cannot be stopped while its machine is offline: refused, rather than waiting for it. */
  private checkStoppable(session: Session) {
    const { machine } = session.snapshot();
    if (machine && session.alive && !this.machineOnline(machine)) throw new Error(st.machines.actionOffline);
  }

  /** The daemon of a remote session's machine drops what it kept of it (its process is gone, or never was). */
  private forgetOnMachine(id: string) {
    const info = this.sessions.get(id)?.snapshot();
    if (!info?.machine) return;
    const link = this.deps.machines?.link(info.machine);
    for (const sid of new Set([info.conversationId ?? info.id, info.id])) link?.send({ t: 'forget', sid });
  }

  /**
   * Who a SendMessage call writes to, for the thread: a session named by Claude Code ("Margot", "app-d6") as is,
   * one of ours answered at its socket by its name, any other socket as "another session" (st.normalizer.recipientUnknown).
   */
  private peerName(address: string): string {
    if (!address.startsWith('uds:') && !address.startsWith('/')) return address;
    return [...this.sessions.values()].find((session) => session.answersAt(address))?.snapshot().name ?? st.normalizer.recipientUnknown;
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
        return (info.context?.used ?? 0) >= IDLE_COMPACT_MIN_TOKENS && now - info.stateSince >= minutes * 60_000 && !info.compacting;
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

  /** the session has a Claude Code process running */
  isAlive(sessionId: string): boolean { return !!this.sessions.get(sessionId)?.alive; }

  /** Whether the session's process was given the shared browser (server/shared-browser.ts). */
  hasSharedBrowser(sessionId: string): boolean { return hasSharedBrowser(this.launchedBrowsers.get(sessionId)?.mcpConfig); }
  getCommands(): SlashCommand[] { return this.commands; }
  getFolderCommands(): Record<string, SlashCommand[]> { return Object.fromEntries(this.folderCommands); }
  getModels(): ModelChoice[] { return this.models; }
  getQuota(): Quota | null { return this.quota; }

  /**
   * A report replaces the windows it carries and keeps the others until they reset: rate_limit_event has no model's
   * own weekly limit (Fable), only get_usage answers have it.
   */
  private setQuota(quota: Quota) {
    const now = this.now();
    const windows = quota.windows.filter((window) => window.name !== HIDDEN_WINDOW);
    const kept = (this.quota?.windows ?? []).filter((window) => window.name !== HIDDEN_WINDOW && !windows.some((fresh) => fresh.name === window.name)
      && (window.resetsAt === null || (window.resetsAt < 1e12 ? window.resetsAt * 1000 : window.resetsAt) > now));
    this.quota = { ...quota, windows: [...windows, ...kept] };
    this.deps.broadcast({ t: 'quota', quota: this.quota });
    this.save();
  }

  /**
   * The last usage Claude Code reported, kept across restarts (it is only sent while a session works), unless its
   * five-hour window has reset since. resetsAt may be in seconds or milliseconds.
   */
  private storedQuota(raw: unknown): Quota | null {
    if (!isJson(raw) || typeof raw.fiveHour !== 'number') return null;
    const resetsAt = typeof raw.resetsAt === 'number' ? raw.resetsAt : null;
    const resetsAtMs = resetsAt === null ? null : resetsAt < 1e12 ? resetsAt * 1000 : resetsAt;
    if (resetsAtMs !== null && resetsAtMs <= this.now()) return null;
    const windows = asArray(raw.windows).flatMap((entry) => (isJson(entry) && typeof entry.name === 'string' && typeof entry.utilization === 'number'
      ? [{ name: entry.name, utilization: entry.utilization, resetsAt: typeof entry.resetsAt === 'number' ? entry.resetsAt : null }] : []));
    return { fiveHour: raw.fiveHour, resetsAt, windows };
  }
  /** The folder of this computer a session works in; null when there is no such session, or it runs on a remote machine. */
  folderOf(id: string): string | null {
    const info = this.sessions.get(id)?.snapshot();
    return info && !info.machine ? info.cwd : null;
  }

  /** The session, once sure it has `feature`: one of a remote machine lacks what reads or runs something in its folder here. */
  private local(id: string, feature: RemoteFeature): Session {
    const session = this.session(id);
    requireFeature(session.snapshot(), feature);
    return session;
  }

  /** Throws for a session of a remote machine without `feature`, as every handler touching a session's folder here asks first. */
  requireLocal(id: string, feature: RemoteFeature) { this.local(id, feature); }

  /** The real folder a session works in on this computer, as long as it stays among the allowed ones; throws otherwise, or for a remote session without `feature`. */
  localFolder(id: string, feature: RemoteFeature): string {
    const root = resolveAllowedDirectory(this.local(id, feature).snapshot().cwd, this.roots());
    if (!root) throw new Error(st.files.outside);
    return root;
  }
  directories(): string[] { return listProjectDirectories(this.deps.config.roots); }

  /** What a session changed in its files (see changes.ts). */
  changes(id: string): Promise<SessionChanges> {
    const { cwd, conversationId, worktree } = this.local(id, 'changes').snapshot();
    return sessionChanges(cwd, conversationId ?? id, (directory) => resolveAllowedDirectory(directory, this.roots()) !== null, this.deps.home, worktree?.base);
  }

  /** The Claude Code conversations of an allowed folder that are not open here yet; with `query`, those that contain its words. */
  async conversations(directory: string, query?: string): Promise<Conversation[]> {
    const cwd = resolveAllowedDirectory(directory, this.roots());
    if (!cwd) throw new Error(st.sessions.outsideRoots);
    const open = new Set([...this.sessions.values()].map((session) => session.conversationId));
    const [found, archived] = await Promise.all([
      query ? searchConversations(cwd, query, open, this.deps.home, this.conversationTags.all()) : listConversations(cwd, open, this.deps.home),
      desktopArchived(this.deps.home).catch(() => new Set<string>()),
    ]);
    return found.map((conversation) => {
      const tags = this.conversationTags.get(conversation.id);
      return { ...conversation, ...(tags ? { tags } : {}), ...(archived.has(conversation.id) ? { archived: true } : {}) };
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
    const info = this.local(id, 'aside').snapshot();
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

  /** The threads of every session (what is in memory) searched for `query`. */
  search(query: string): SearchHit[] {
    return searchSessions([...this.logs].map(([id, log]): [string, LoggedEvent[]] => [id, log.since(0).events]), query);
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
    const folders = new Map([...this.sessions.values()].flatMap((session) => (session.snapshot().machine ? [] : [[session.snapshot().cwd, !!session.snapshot().untrusted] as const])));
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

  /** The folders a session may run in: the user's, and Open Space's own. */
  private roots(): string[] {
    return [...this.deps.config.roots, ...(this.deps.config.ownRoots ?? [])];
  }

  // ── commands from clients ──
  /**
   * A new session. `started`: what only the server sets, for a session a trigger starts (server/triggers.ts): the
   * trigger it comes from, the role it runs as, and Remote Control turned on whatever the settings say.
   */
  async create(options: SessionOptions, started: { trigger?: TriggerTag; role?: string; allowedTools?: string[]; restrict?: TriggerRestrict; remote?: boolean; caps?: { cost: number; minutes: number }; accountsBrowser?: AccountsBrowser; spawned?: boolean } = {}): Promise<SessionInfo> {
    if (this.stopping) throw new Error(st.sessions.stoppingNoCreate);
    if (!options.machine && !this.deps.spawnProcess) throw new Error(st.sessions.claudeMissing);
    const there = options.machine ? await this.remoteFolder(options.machine, options, started) : null;
    const cwd = there ? there.cwd : resolveAllowedDirectory(options.cwd, this.roots());
    if (!cwd) throw new Error(st.sessions.outsideRoots);
    // a folder running code of its own (hooks, MCP servers, settings) needs the user's word once (see trust.ts); a remote
    // folder's is kept under a key of its own, the same path here being another folder
    const code = there ? there.code : folderCode(cwd);
    const trustKey = options.machine ? `machine:${options.machine}:${cwd}` : cwd;
    const trusted = !runsCode(code) || (there ? there.trustedThere : trustedInClaudeCode(cwd, this.deps.home)) || this.trusted.has(trustKey);
    if (!trusted && !options.trust) throw new TrustNeeded(cwd, code);
    if (!trusted && options.trust === 'folder') await this.trusted.add(trustKey);
    if (options.resumeId && this.sessions.has(options.resumeId)) throw new Error(st.sessions.alreadyOpen);
    const taken = new Set([...this.sessions.values()].map((session) => session.snapshot().name));
    // one of Claude Desktop's, kept under the key of a worktree of the folder: its custom title is not a name
    const resumeId = options.resumeId;
    const borrowedFrom = resumeId && !options.isolate ? await worktreeTranscript(cwd, resumeId, this.deps.home) : null;
    // a resumed conversation keeps the name its session had, unless someone else was asked for or took it since
    const former = resumeId && !borrowedFrom && !options.name?.trim() ? await lastName(cwd, resumeId, this.deps.home) : null;
    const formerName = former && !taken.has(former) ? former.slice(0, MAX_NAME) : null;
    const name = options.name?.trim().slice(0, MAX_NAME) || formerName || pickSessionName(taken);
    // a resumed conversation keeps its id: the session goes on with it through --resume
    const info = newSessionInfo({ id: options.resumeId ?? randomUUID(), name, cwd, model: options.model ?? '', permissionMode: options.permissionMode ?? DEFAULT_PERMISSION_MODE }, this.now());
    if (options.machine) info.machine = options.machine;
    if (options.resumeId) info.resumable = true;
    if (formerName) info.introducedAs = formerName;
    const formerTags = resumeId && this.conversationTags.get(resumeId);
    if (formerTags) info.tags = [...formerTags];
    // switched off, its session left its thread aside (see forget): it comes back whole
    const restored = options.resumeId ? await rename(this.switchedOffLog(options.resumeId), path.join(this.logsDir, `${options.resumeId}.jsonl`)).then(() => true, () => false) : false;
    if (options.effort) info.effort = options.effort;
    if (options.ultracode) info.ultracode = true;
    if (options.fastMode) info.fastMode = true;
    if (!trusted && options.trust === 'restricted') info.untrusted = true;
    // the project of its keys (server/vault.ts), read now from the folder the user chose and kept: never read again from
    // files its agent could write (one naming another repository); its worktrees are of the same repository
    if (!options.machine) info.project = projectOf(cwd);
    if (started.spawned) info.spawned = true;
    if (started.trigger) info.trigger = started.trigger;
    if (started.role) info.role = started.role;
    if (started.allowedTools?.length) info.allowedTools = [...started.allowedTools];
    if (started.restrict && isRestricted(started.restrict)) info.restrict = started.restrict;
    if (started.accountsBrowser && started.accountsBrowser !== (this.deps.accountsBrowser?.() ?? 'shared')) info.accountsBrowser = started.accountsBrowser;
    const log = await this.openLog(info.id);
    const session = this.createSession(info, log);
    if (started.caps) session.limit(started.caps);
    this.logs.set(info.id, log);
    this.sessions.set(info.id, session);
    if (!options.resumeId) this.awaitingTag.add(info.id);
    this.deps.broadcast({ t: 'session', session: session.snapshot() });
    this.save();
    if (!options.machine && !this.folderCommands.has(cwd)) void this.probeFolder(cwd, !!info.untrusted);
    if (options.resumeId) {
      const found = (await listConversations(cwd, new Set(), this.deps.home)).find((conversation) => conversation.id === options.resumeId);
      session.showHistory(found?.title ?? st.sessions.untitledConversation, restored ? [] : await lastExchanges(cwd, options.resumeId, 8, this.deps.home));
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
    // Remote Control needs the process, which waits for the worktree
    const remote = () => (started.remote ? this.remoteOn(session) : this.remoteByDefault(session));
    if (kept && repo) void this.reviveWorktree(info.id, repo, kept.branch, kept.note.base).then(remote);
    else if (borrowed?.root && repo) void this.borrowWorktree(info.id, repo, borrowed.root, borrowed.branch, desktopBase).then(remote);
    else if (borrowed && repo) void this.reviveWorktree(info.id, repo, borrowed.branch, desktopBase).then(remote);
    else if (options.isolate) void this.prepareWorktree(info.id, cwd, repo, options.isolate.base, options.text ?? '').then(remote);
    else remote();
    return session.snapshot();
  }

  /**
   * The folder of a new session on a remote machine, resolved there inside its roots, and what it would run of its own
   * (its settings files, read there: untrusted text, see folderCodeFrom). What it does not have yet is refused first.
   */
  private async remoteFolder(id: string, options: SessionOptions, started: { role?: string }): Promise<{ cwd: string; code: FolderCode; trustedThere: boolean }> {
    const machine = this.deps.machines?.machine(id);
    if (!machine) throw new Error(st.machines.unknown);
    if (options.isolate) requireFeature(options, 'worktree');
    if (options.resumeId) requireFeature(options, 'resume');
    if (options.files?.length) requireFeature(options, 'uploads');
    if (started.role) requireFeature(options, 'roles');
    const link = this.deps.machines?.link(id);
    if (link?.state.state !== 'online') throw new Error(st.machines.offline);
    const cwd = await link.rpc('resolveDir', { path: options.cwd, roots: machine.roots });
    if (!cwd) throw new Error(st.sessions.outsideRoots);
    const files = await link.rpc('trustFiles', { cwd });
    return { cwd, code: folderCodeFrom(files), trustedThere: files.trustedInClaudeCode };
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
  private makeRoom(starting: string) {
    const waiting = [...this.sessions.values()].filter((session) => livesHere(session) && session.snapshot().id !== starting);
    waiting.sort((a, b) => a.snapshot().stateSince - b.snapshot().stateSince);
    for (const session of waiting) if (session.release(st.sessions.stopped.forRoom)) return;
  }

  /** A new session in Remote Control when the settings say so; past the slots it keeps free, it stays off (its button still turns it on). */
  private remoteByDefault(session: Session) {
    if (!this.deps.remoteByDefault?.() || !this.sessions.has(session.snapshot().id)) return;
    const others = [...this.sessions.values()].filter((other) => other !== session && other.alive).length;
    if (others + 1 > this.deps.config.maxLive - REMOTE_FREE_SLOTS) return;
    session.setRemote(true).catch((error) => this.deps.log(`cannot turn Remote Control on for ${session.snapshot().name}`, error));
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
      const made = await createWorktree({ mainRoot: repo.root, name: info.name, about: info.tags?.[0] || about, base, note: { name: info.name, sub: repo.sub, conversation: info.id } });
      await this.settleWorktree(session, repo, made.root, made.branch, base, cwd);
    } catch (error) {
      session.announce({ k: 'note', text: st.worktree.prepareFailed(error instanceof Error ? error.message : String(error), info.name, path.basename(cwd)) });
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
      const root = await recreateWorktree(repo.root, branch);
      session.announce({ k: 'note', text: st.worktree.revived(branch) });
      await this.settleWorktree(session, repo, root, branch, base || repo.branch, info.cwd);
    } catch (error) {
      session.announce({ k: 'note', text: st.worktree.prepareFailed(error instanceof Error ? error.message : String(error), info.name, path.basename(info.cwd)) });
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
      session.announce({ k: 'note', text: st.worktree.prepareFailed(error instanceof Error ? error.message : String(error), info.name, path.basename(info.cwd)) });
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
      await removeWorktree(repo.root, root, false).catch((error) => this.deps.log(`cannot remove the worktree ${root}`, error));
      await deleteBranch(repo.root, branch, base).catch((error) => this.deps.log(`cannot delete the branch ${branch}`, error));
      return;
    }
    if (copied.failed) session.announce({ k: 'note', text: st.worktree.notCopied(session.snapshot().name) });
    const worktree: WorktreeInfo = { branch, base, root, mainRoot: repo.root, home, canPr: await canOpenPullRequest(repo.root).catch(() => false), ...(borrowed ? { borrowed: true as const } : {}) };
    const inside = path.join(root, repo.sub);
    const cwd = existsSync(inside) ? inside : root;
    // the user agreed to what the main folder runs (trust.ts), not to hooks, MCP servers or settings only the branch has
    const info = session.snapshot();
    const code = (folder: string) => { const { hooks, mcpServers, settings } = folderCode(folder); return JSON.stringify({ hooks, mcpServers, settings }); };
    if (!info.untrusted && runsCode(folderCode(cwd)) && code(cwd) !== code(home) && !this.trusted.has(cwd) && !trustedInClaudeCode(cwd, this.deps.home)) {
      session.restrict();
      session.announce({ k: 'note', text: st.worktree.restricted(info.name) });
    }
    // a conversation that goes on (resumed) is looked for by its folder: its transcripts follow it
    if (info.resumable && !borrowed) await moveConversation(info.cwd, cwd, this.conversationIds(info), this.deps.home).catch((error) => this.deps.log(`cannot move the conversation of ${info.name}`, error));
    session.relocate(cwd, worktree);
    session.finishPreparing(true);
    if (!this.folderCommands.has(session.snapshot().cwd)) void this.probeFolder(session.snapshot().cwd, !!session.snapshot().untrusted);
    await this.refreshBranch(session.id);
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

  /** A turn of an isolated session is over: the merge it was asked for is checked and done, or its branch looked at again. */
  private onTurnEnd(id: string, how: TurnEnd) {
    if (how === 'done') this.idleCompactPaused = false;
    if (this.switchingBrowsers.has(id)) this.switchBrowsers(id);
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

  /** Looks again at what git says the session's folder holds that is not committed or not pushed; never in a folder not trusted, whose git config could run code. */
  private async refreshGit(id: string) {
    const info = this.sessions.get(id)?.snapshot();
    if (!info || info.untrusted || !remoteHas(info.machine, 'git')) return;
    const read = (this.gitReads.get(id) ?? 0) + 1;
    this.gitReads.set(id, read);
    const git = await (this.deps.readGit ?? readGitPending)(info.cwd);
    if (this.gitReads.get(id) === read) this.sessions.get(id)?.setGit(git);
  }

  private isBusy(info: SessionInfo) { return info.state === 'starting' || info.state === 'work' || info.state === 'perm' || !!info.background; }

  private isolated(id: string): { session: Session; info: SessionInfo; worktree: WorktreeInfo } {
    const session = this.local(id, 'worktree');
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
        else await dropBranch(repo.root, row);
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
   */
  async duplicate(id: string, name?: string): Promise<SessionInfo> {
    if (this.stopping) throw new Error(st.sessions.stoppingNoCreate);
    const source = this.local(id, 'duplicate').snapshot();
    if (!source.resumable) throw new Error(st.sessions.nothingToDuplicate);
    const conversation = source.conversationId ?? source.id;
    const taken = new Set([...this.sessions.values()].map((session) => session.snapshot().name));
    const info = newSessionInfo({ id: randomUUID(), name: name && !taken.has(name) ? name : pickSessionName(taken), cwd: source.cwd, model: source.model, permissionMode: source.permissionMode }, this.now());
    Object.assign(info, {
      forkOf: conversation, introducedAs: source.introducedAs ?? source.name, context: source.context, ...(source.toldSharedBrowser ? { toldSharedBrowser: true as const } : {}), ...(source.toldChrome ? { toldChrome: true as const } : {}), ...(source.toldSecrets ? { toldSecrets: true as const } : {}),
      ...(source.effort ? { effort: source.effort } : {}), ...(source.ultracode ? { ultracode: true } : {}), ...(source.fastMode ? { fastMode: true } : {}), ...(source.untrusted ? { untrusted: true } : {}), ...(source.project ? { project: source.project } : {}), ...(source.spawned ? { spawned: true as const } : {}), ...(source.tags ? { tags: [...source.tags] } : {}), ...(source.role ? { role: source.role } : {}), ...(source.allowedTools ? { allowedTools: [...source.allowedTools] } : {}), ...(source.restrict ? { restrict: source.restrict } : {}),
    });
    const log = await this.openLog(info.id);
    const session = this.createSession(info, log);
    this.logs.set(info.id, log);
    this.sessions.set(info.id, session);
    this.deps.broadcast({ t: 'session', session: session.snapshot() });
    this.save();
    session.showHistory(st.sessions.duplicateOf(source.name), await lastExchanges(source.cwd, conversation, 8, this.deps.home));
    this.remoteByDefault(session);
    return session.snapshot();
  }

  send(id: string, text: string, images?: readonly ImageUpload[], files?: readonly string[]) {
    const session = files?.length ? this.local(id, 'uploads') : this.session(id);
    // writing to the session again moves on from a failed merge: its card would stay over the new work
    const worktree = session.snapshot().worktree;
    if (worktree?.merge?.step === 'failed') session.setWorktree({ ...worktree, merge: undefined });
    session.send(text, images, files);
    this.tagFromFirstMessage(session, text);
  }

  /** A new conversation without tags gets one from its first message, a little later, unless the user put some meanwhile. */
  private tagFromFirstMessage(session: Session, text: string) {
    const info = session.snapshot();
    const tagger = this.deps.tagger;
    if (!this.awaitingTag.has(info.id)) return;
    // a slash command or a message without words says nothing of the subject: the next one may
    if (!text.trim() || text.trimStart().startsWith('/')) return;
    this.awaitingTag.delete(info.id);
    if (!tagger || !this.deps.autoTag?.() || info.tags?.length) return;
    void tagger(text, this.deps.tagRule?.()).then((tag) => {
      const current = this.sessions.get(info.id);
      if (!tag || !current || current.snapshot().tags?.length) return;
      current.setTags([tag]);
      this.save();
    });
  }
  answer(id: string, requestId: string, decision: PermissionDecision) { this.session(id).answer(requestId, decision); }
  reply(id: string, requestId: string, answers: Record<string, string>) { this.session(id).reply(requestId, answers); }
  askSecrets(id: string, names: string[], why: string, keys?: KeysCard) { return this.local(id, 'secrets').askSecrets(names, why, keys); }

  /** Where a session stands for the vault (server/secrets.ts KeyPlace), but its project: null for an unknown one. */
  placeOf(id: string) { return this.sessions.get(id)?.keyPlace ?? null; }

  /**
   * Keys the user gave a session, in the box of an `os-secret ask` (`requestId`) or on their own, and the keys of the vault
   * they handed over (`consent`): the names kept.
   */
  giveSecrets(id: string, requestId: string | undefined, entries: readonly SecretEntry[], consent?: KeyConsent): string[] {
    const session = this.local(id, 'secrets');
    const kept = this.deps.secrets?.store.give(id, entries, consent) ?? [];
    if (!kept.length) throw new Error(st.sessions.noSecret);
    if (requestId) session.secretsGiven(requestId);
    return kept;
  }

  forgetSecrets(id: string, names?: readonly string[]) {
    this.local(id, 'secrets');
    if (!names) this.deps.secrets?.store.drop(id);
    else for (const name of names) this.deps.secrets?.store.drop(id, name);
  }

  /** The names of a session's keys changed: the page is told (an unknown session, switched off meanwhile, has none). */
  secretsChanged(id: string) { this.sessions.get(id)?.secretsChanged(); }
  interrupt(id: string) { this.session(id).interrupt(); }
  unqueue(id: string, queueId: string) { this.session(id).unqueue(queueId); }
  sendNow(id: string) { this.session(id).sendNow(); }
  /** Closes a session; a remote machine's daemon then drops what it kept of it. */
  async close(id: string) {
    const session = this.session(id);
    this.checkStoppable(session);
    await session.close();
  }
  finishAfterTurn(id: string, quiet = false) { this.session(id).finishAfterTurn(quiet); }
  /** finish_run said the session's last turn had nothing for the user (false for an unknown session) */
  finishesQuietly(id: string) { return this.sessions.get(id)?.finishesQuietly ?? false; }
  tune(id: string, change: TuneChange) { return this.session(id).tune(change); }

  rename(id: string, name: string) {
    const clean = name.trim();
    if (!clean) throw new Error(st.sessions.emptyName);
    this.session(id).rename(clean);
  }

  setTags(id: string, tags: readonly string[]) { this.session(id).setTags(tags); }
  setPending(id: string, items: readonly unknown[]): string[] { return this.session(id).setPending(items); }
  dismissPending(id: string, itemId: string) { this.session(id).dismissPending(itemId); }
  async rest(id: string) {
    const session = this.session(id);
    this.checkStoppable(session);
    await session.rest();
  }
  remoteControl(id: string, enabled: boolean) { return this.session(id).setRemote(enabled); }
  inspect(id: string, view: InspectView) { return this.session(id).inspect(view); }
  shell(id: string, command: string) { return this.local(id, 'shell').shell(command); }
  stopShell(id: string, shellId: string) { this.session(id).stopShell(shellId); }
  stopTask(id: string, taskId: string) { return this.session(id).stopTask(taskId); }
  mcpAction(id: string, server: string, action: McpAction) { return this.session(id).mcpAction(server, action); }

  /**
   * Removes a session (closed first if it runs) and its log. Claude Code's own transcript is not touched. One on a
   * branch of its own never loses its work silently: `branch` says what becomes of it (merged first, kept without its
   * folder, thrown away); without a word, a branch with work is kept, one without is removed. When its branch cannot be
   * put away safely, nothing is removed and the session stays (the error says why).
   */
  async forget(id: string, branch?: 'merge' | 'keep' | 'discard'): Promise<void> {
    const session = this.session(id);
    this.checkStoppable(session);
    this.deps.secrets?.store.drop(id);
    const worktree = session.snapshot().worktree;
    if (worktree && branch === 'merge') return this.mergeBranch(id, true);
    if (worktree) {
      if (session.isPreparing) throw new Error(st.worktree.waitTurn(session.snapshot().name));
      // nothing may start in the worktree while it is put away
      session.hold();
    }
    try {
      // closing tells its machine to forget it (onClosed); one already without a process is told here
      if (session.alive) await session.close();
      else {
        await session.stopShells();
        this.forgetOnMachine(id);
      }
      if (worktree) await this.switchOffBranch(session, worktree, branch === 'discard');
    } catch (error) {
      if (worktree) session.finishPreparing(false);
      throw error;
    }
    this.closeAside(id);
    this.sessions.delete(id);
    this.launchedBrowsers.delete(id);
    this.switchingBrowsers.delete(id);
    this.browserRequests.delete(id);
    const log = this.logs.get(id);
    this.logs.delete(id);
    await log?.close();
    // its thread is kept aside under its conversation's id, to come back if it is resumed (create)
    await mkdir(switchedOffFolder(this.logsDir), { recursive: true, mode: 0o700 });
    await rename(path.join(this.logsDir, `${id}.jsonl`), this.switchedOffLog(session.conversationId))
      .catch(() => rm(path.join(this.logsDir, `${id}.jsonl`), { force: true }));
    await this.conversationTags.set(session.conversationId, session.snapshot().tags ?? [])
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
        await dropBranch(mainRoot, { branch, folder: root });
      } else if (!existsSync(root)) {
        // its folder went (by hand): what was committed stays on the branch, and git forgets the folder
        await setBranchNote(mainRoot, branch, { name: info.name, conversation: info.conversationId ?? info.id, base });
        await removeWorktree(mainRoot, root, true);
      } else {
        // what is not on the branch (a detached HEAD, a rebase under way) would go with the folder
        await checkOnBranch(root, branch);
        const status = await branchStatus(root, base).catch(() => null);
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

  private saveNow(): Promise<void> {
    this.saving = this.saving.then(() => this.writeState());
    return this.saving;
  }

  private async writeState() {
    // a unique temporary name: each rename must publish a complete file
    const temporary = `${this.stateFile}.${randomUUID()}.tmp`;
    // the remote processes' lines this file keeps: their daemons may drop them once it is written, not before
    const kept = [...this.sessions.values()].flatMap((session) => session.remoteKept() ?? []);
    try {
      await writeFile(temporary, JSON.stringify({ version: 1, sessions: this.list(), commands: this.commands, quota: this.quota }), { mode: 0o600 });
      await rename(temporary, this.stateFile);
      for (const done of kept) done();
    } catch (error) {
      this.deps.log('cannot save sessions.json', error);
      await rm(temporary, { force: true }).catch(() => {});
    }
  }

  /** Stops every process (waiting ones stay waiting, working ones are marked closed), then writes everything to disk. */
  async shutdown() {
    this.stopping = true;
    for (const id of [...this.asides.keys()]) this.closeAside(id);
    if (this.saveTimer) clearTimeout(this.saveTimer);
    this.saveTimer = null;
    if (this.limitTimer) clearTimeout(this.limitTimer);
    this.limitTimer = null;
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

function parseStoredSession(raw: unknown): StoredInfo | null {
  if (!isJson(raw)) return null;
  const id = asString(raw.id);
  const cwd = asString(raw.cwd);
  const state = asString(raw.state);
  if (!/^[\w-]{1,100}$/.test(id) || !cwd || !STATES.has(state)) return null;
  const machine = MACHINE_ID.test(asString(raw.machine)) ? asString(raw.machine) : undefined;
  return {
    id, cwd, state: state as SessionInfo['state'], name: asString(raw.name, id.slice(0, 8)), model: asString(raw.model), activeModel: asString(raw.activeModel),
    ...(machine ? { machine, ...(Number.isSafeInteger(raw.remoteSeq) && (raw.remoteSeq as number) > 0 ? { remoteSeq: raw.remoteSeq as number } : {}) } : {}),
    effort: (EFFORTS as readonly unknown[]).includes(raw.effort) ? raw.effort as Effort : undefined,
    ultracode: raw.ultracode === true || undefined,
    fastMode: raw.fastMode === true || undefined,
    // sessions saved before the mode was selectable were all launched in manual mode
    permissionMode: isPermissionMode(raw.permissionMode) ? raw.permissionMode : 'manual',
    introducedAs: asString(raw.introducedAs) || undefined,
    forkOf: /^[\w-]{1,100}$/.test(asString(raw.forkOf)) ? asString(raw.forkOf) : undefined,
    quietFrom: typeof raw.quietFrom === 'number' && Number.isInteger(raw.quietFrom) && raw.quietFrom >= 0 ? raw.quietFrom : undefined,
    conversationId: /^[\w-]{1,100}$/.test(asString(raw.conversationId)) ? asString(raw.conversationId) : undefined,
    context: isJson(raw.context) && asNumber(raw.context.max) > 0 ? { used: asNumber(raw.context.used), max: asNumber(raw.context.max) } : undefined,
    tags: storedTags(raw).length ? storedTags(raw) : undefined,
    pending: parsePending(raw.pending),
    dismissedPending: parseDismissed(raw.dismissedPending),
    resting: raw.resting === true || undefined,
    remoteSession: /^cse_\w{1,100}$/.test(asString(raw.remoteSession)) ? asString(raw.remoteSession) : undefined,
    untrusted: raw.untrusted === true || undefined,
    project: typeof raw.project === 'string' && path.isAbsolute(raw.project) ? raw.project : undefined,
    spawned: raw.spawned === true || undefined,
    queued: parseQueue(raw.queued),
    pausedUntil: typeof raw.pausedUntil === 'number' && raw.pausedUntil > 0 ? raw.pausedUntil : undefined,
    pausedCrons: typeof raw.pausedCrons === 'number' && Number.isInteger(raw.pausedCrons) && raw.pausedCrons > 0 ? raw.pausedCrons : undefined,
    worktree: parseWorktree(raw.worktree),
    toldPlace: asString(raw.toldPlace) || undefined,
    toldSharedBrowser: raw.toldSharedBrowser === true || undefined,
    toldChrome: raw.toldChrome === true || undefined,
    accountsBrowser: raw.accountsBrowser === 'chrome' || raw.accountsBrowser === 'shared' ? raw.accountsBrowser : undefined,
    toldSecrets: raw.toldSecrets === true || undefined,
    trigger: parseTriggerTag(raw.trigger),
    role: ROLE_NAME.test(asString(raw.role)) ? asString(raw.role) : undefined,
    allowedTools: parseAllowRules(raw.allowedTools)?.length ? parseAllowRules(raw.allowedTools)! : undefined,
    restrict: storedRestrict(raw.restrict),
    // fields of older versions (restricted, permissions, lastSeq) are ignored: they are not stored any more, or recomputed
    stateSince: asNumber(raw.stateSince), createdAt: asNumber(raw.createdAt), turns: asNumber(raw.turns),
    subagents: [], command: asString(raw.command), lastMessage: asString(raw.lastMessage), error: asString(raw.error) || undefined, resumable: raw.resumable === true,
  };
}

/** The restrictions of a saved session; undefined when none, or when they no longer fit. */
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

function parseQueue(raw: unknown): SessionInfo['queued'] {
  if (!Array.isArray(raw)) return undefined;
  const queued = raw.flatMap((item) => (isJson(item) && asString(item.id) && asString(item.text) ? [{ id: asString(item.id), text: asString(item.text) }] : []));
  return queued.length ? queued : undefined;
}
