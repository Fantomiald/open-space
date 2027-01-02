// The browser-side state of Snowkite: connection, sessions, the log of the followed session,
// slash commands and UI selection. Server messages go through `receive`; user actions through the `send` set by net/connection.ts.
import type { Ticket } from '../../shared/tickets.ts';
import type { Absence } from '../../shared/absence.ts';
import { justReturned, resumeFrom, userHere } from '../lib/touch.ts';
import { recapOf, worthOpening } from './recap.ts';
import type { AccountColor } from '../../shared/account-colors.ts';
import { providerOrder } from '../../shared/providers.ts';
import { placeSession } from '../../shared/list-sections.ts';
import type { AccountApi } from '../../shared/api-accounts.ts';
import { NO_AUTOMATA, type AgentRole, type AutomataState } from '../../shared/automata.ts';
import { NO_TRIGGERS, type TriggerError, type TriggerInput, type TriggersState } from '../../shared/triggers.ts';
import { NO_TEAMS, type TeamInput, type TeamsState } from '../../shared/teams.ts';
import { notHidden, runProgress } from './teams.ts';
import { userQueue } from './status.ts';
import type { Agent, LibraryAgent } from '../../shared/agents.ts';
import { blankAgent, freeAgentName } from './agents.ts';
import { DEFAULT_DEVICE_PERMISSIONS, NO_DEVICES, type DeviceScope, type DevicesState } from '../../shared/devices.ts';
import { DEFAULT_PUSH_DETAIL } from '../../shared/push.ts';
import { appendRunEvents, type RunLog } from './automata.ts';
import type { CatalogMod, ModInfo, ModSettings } from '../../shared/mods.ts';
import { heardModEnv, heardModStore } from './mods.ts';
import { heardModAnswer } from './mod-services.ts';
import type { ToolsState } from '../../shared/tools.ts';
import { heardPaths } from './path-mentions.ts';
import { keepToast } from './logs.ts';
import { can } from './scope.ts';
import type { KeysState, SecretEntry, VaultScope } from '../../shared/secrets.ts';
import type { MessengerInput } from '../../shared/messengers.ts';
import { create } from 'zustand';
import { dropWaiting, setGitTransport, setOfflineText, useGit } from './git.ts';
import { floatsOutOfSight } from './browser.ts';
import type { ComputerApp, ComputerState, ComputerSupport } from '../../shared/computer.ts';
import { browserId, type BrowserState } from '../../shared/browser.ts';
import type { AppLog, InstalledApp, SimulatorApp } from '../../shared/simulator-app.ts';
import type { SimulatorSettings } from '../../shared/simulator-settings.ts';
import { mergeLogs } from './simulator-app.ts';
import { type ScreenElement, SIMULATOR_LANE, type SimulatorDevice, type SimulatorState, type AndroidSupport, type SimulatorSupport } from '../../shared/simulator.ts';
import type { BannerChange } from './banner-studio.ts';
import { isRunning } from './labels.ts';
import { wentToPage } from './pip.ts';
import type { ClaudeDefaults } from '../../shared/claude-settings.ts';
import { setClockFormat } from '../lib/format.ts';
import { languageOf, type Language } from '../../shared/i18n.ts';
import type { EditorChoice, TerminalChoice } from '../../shared/terminal.ts';
import { DEFAULT_APP_PREFERENCES, wantsNews } from '../../shared/app-preferences.ts';
import { DEFAULT_LAYOUT_PREFERENCES, DEFAULT_WORKER_PREFERENCES, MAX_SERVER_LOG } from '../../shared/protocol.ts';
import { providerCan } from '../../shared/providers.ts';
import type { AgentProgram, TypedText, AccountInfo, AppUpdate, Aside, BranchRow, LimitQuestion, WorkerCli, WorkerDetails, WorkerSignIn, FolderRepo, StartPoints, LogEntry, ClaudeAccount, ClaudeInfo, ClaudeUpdate, ClientMessage, ForgeStatus, Note, NoteFile, NoteMatch, Preferences, RootSuggestion, Conversation, CrewMember, FolderCode, ImageUpload, ContextUsage, InspectView, LoggedEvent, McpServer, UsageReport, PermissionDecision, SendWhen, SearchHit, Quota, ServerMessage, SessionChanges, SessionInfo, SessionOptions, SlashCommand, ModelChoice } from '../../shared/protocol.ts';
import type { CostReport } from '../../shared/usage.ts';
import { chime, errorChime, sampleChime } from '../lib/chime.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { draftedKeys, keepDrafts, keepRunDrafts, readDraft, runDraft, writeDraft } from './drafts.ts';
import { forgetAnswers, keepLeftOff, keepRunsLeftOff } from './left-off.ts';
import { useLineComments } from './line-comments.ts';
import { language as initialLanguage, setLanguage, t } from '../i18n/index.ts';
import { appendLive, type Earlier, mergeLog, releaseLogs } from './log.ts';
import { addTo, fitColumns, FOCUS_TILING, maxColumns, moveIn, nextFocus, removeFrom, replaceIn, type Columns, type DropSlot } from './stack.ts';
import { modOfTab, pageTabAfter, pageTabOf, parsePageTabs, withPageTab } from './page-tabs.ts';
import { carried, landing, pagesBefore, pagesKept, tabLine } from './tab-line.ts';
import { apart, fixed, gathered, groupOf, inTabOf, keepTabs, leftNow, movedTab, neighbour, NO_TABS, oneTabPerRun, parseTabs, quietTabs, recentTabs, reopened, setAside, settled, shownIn, tabFor, tabSections, withoutTabs, standIns, visitedNow, withTab, type TabsState } from './tabs.ts';
import { canArrange } from '../lib/drag.ts';
import { isTyping } from '../lib/typing.ts';
import { afterEvent, withPartial, type Partials } from './partials.ts';
import { keepSizes, sanitizeWindows, withoutWindow, type FreeLayout, type GridSizes, type WindowsPreference } from './windows.ts';
import { dock, float, modOfSlot, modSlot, modsIn, modsOnly, openSessions, sessionsIn, tidyAll, unfloat } from './docking.ts';
import type { Box } from './room-frame.ts';
import { isPutOff, usePendingLater } from './pending-later.ts';
import { adoptSeen, attentionKind, concernsUser, isWorking, newlyWaiting, type SeenSequences } from './queue.ts';
import { projectOf } from './projects.ts';
import { homeOf, isShut, listed, machineOf, placeOf, saidOfItself, type Home, type Machines, unheard } from './machines.ts';
import type { MachineLinking, MachineSnapshot } from '../../shared/machines.ts';
import { changedElsewhere, isDashboardKey, isWriting, markChanged, lastSaid, markDashboards, NEW_AGENT, NEW_AUTOMATION, NEW_DASHBOARD, newTeamWriter, teamKey, type TeamWriter, withoutPending, writerEnd, writtenAgent, writtenAutomation, writtenBy, writtenDashboard, writtenTeam } from './team-writer.ts';
import { CACHE_PREFERENCES } from '../../shared/cache.ts';
import { openOut } from '../net/out.ts';
import { outKey, outSize, outTarget, parseOut, type OutTarget } from './out.ts';
import { deferring } from './batch.ts';

/** The open windows, kept in this browser so a reload finds them as they were. */
const readLayout = () => readPreference<{ columns: string[][]; selectedId: string | null } | null>('layout', null);
const writeLayout = (columns: Columns, selectedId: string | null) => writePreference('layout', columns.length || selectedId ? { columns, selectedId } : null);

/** stopped: the bridge does not answer; unpaired: it answers but this browser has no valid session cookie */
export type Connection = 'connecting' | 'live' | 'stopped' | 'unpaired';
export type View = 'dashboards' | 'focus';

export const TILING = FOCUS_TILING;

/** a window taken out has one session and no tabs */
const savedTabs = outTarget ? NO_TABS : parseTabs(readPreference('tabs', null));
/** The conversations of the tabs not shown that stay in memory: going back to one is immediate. */
const RECENT_TABS = 6;

const savedLayout = readLayout();
const savedWindows = sanitizeWindows(readPreference('windows', null), Array.isArray(savedLayout?.columns) ? savedLayout.columns.flat() : []);
const writeWindows = (state: CommandPostState) =>
  writePreference('windows', { version: 3, free: state.free, sizes: state.gridSizes } satisfies WindowsPreference);
export function withBoxOf(free: FreeLayout, previous: string, next: string): FreeLayout {
  const box = free.boxes[previous];
  if (!box) return free;
  const { [previous]: _, ...others } = free.boxes;
  return { boxes: { ...others, [next]: box }, order: free.order.map((id) => (id === previous ? next : id)) };
}
export const maxColumnsHere = () => maxColumns(window.innerWidth, TILING);

/** The parts of the settings dialog, in the order of its menu. */
export const SETTINGS_SECTIONS = ['general', 'office', 'sessions', 'memory', 'claude', 'browser', 'tags', 'folders', 'worktrees', 'git', 'accounts', 'connections', 'devices', 'keys', 'usage', 'shortcuts', 'logs', 'about'] as const;
export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];
export interface RuleDraft { repo?: string; branch?: string; tags: string[] }

/** The latest search sent over every session's thread: only its answer is kept. */
let searchId = 0;

export const STUDIO_ASK = '?', STUDIO_SENT = '…';

export interface Toast { id: number; kind: 'info' | 'success' | 'error'; text: string }

/** What the palette or the "new session" dialog starts with. */
/** What the launcher starts with: a command in its field, someone of the crew to take it (a click on a visitor). */
/** `resumeIn`: the launcher opens on that folder's conversations (/resume); `folder`: the folder it starts in (a project's +) */
export type AddonsPage = 'tools' | 'mods';
/** `machine`: the computer `folder` or `resumeIn` is on (none: this one) */
export interface AttachedFile { name: string; url: string }
/** A message of the user's that goes back in the field. */
export interface OwnMessage { text: string; attached: readonly AttachedFile[] }

export interface NewSessionDraft { command?: string; resumeIn?: string; folder?: string; section?: string; machine?: string; ticket?: Ticket }

export type ProjectSearchMode = 'files' | 'text';
/** What the session panel shows under its header: the conversation, what the session changed, its browser, or one of the views of Claude Code. */
export type PanelView = 'thread' | 'changes' | 'browser' | 'simulator' | 'computer' | 'files' | 'pages' | 'flow' | InspectView;
/** The views a window keeps when another one takes the focus; the others go back to its conversation. */
/** The panel a floating picture comes from and goes back to. */
const viewOfLane = (lane: number) => (lane === SIMULATOR_LANE ? 'simulator' as const : 'browser' as const);
export type KeptView = 'files' | 'browser' | 'simulator' | 'computer' | 'pages' | 'changes';
const isKept = (view: PanelView): view is KeptView => view === 'files' || view === 'browser' || view === 'simulator' || view === 'computer' || view === 'pages' || view === 'changes';

/** Whether a session's window shows its browser, focused or not. */
export const showsBrowser = (s: { selectedId: string | null; panelView: PanelView; openIds: string[]; keptViews: Record<string, KeptView> }, sessionId: string) =>
  s.selectedId === sessionId ? s.panelView === 'browser' : s.openIds.includes(sessionId) && s.keptViews[sessionId] === 'browser';
/** A browser of a session (its own: lane 0, or one of its testers'), shown in the floating window over the office. */
export interface PipTarget { sessionId: string; lane: number }
/** The answers to the views of Claude Code of a session, as last asked for. */
export interface Inspections { mcp?: McpServer[]; context?: ContextUsage; usage?: UsageReport }

export interface CommandPostState {
  connection: Connection;
  claude: ClaudeInfo | null;
  roots: string[];
  /** the people sessions are named after, with their look; one of them is the user (`self`) */
  crew: CrewMember[];
  showcase: 'whatsNew' | null;
  settingsOpen: boolean;
  /** the part of the settings shown */
  settingsSection: SettingsSection;
  /** the row of the settings to bring into view and light up (picked in the search palette) */
  settingsRow: string | null;
  ruleDraft: RuleDraft | null;
  /** what Claude Code spent on this computer, as last read (null: not asked for yet) */
  costs: CostReport | null;
  /** the search over every session's thread: its latest answer, for `query` */
  searchResults: { id: number; query: string; hits: SearchHit[] } | null;
  /** the whiteboard's notes are open (a click on the whiteboard of the room) */
  boardOpen: boolean;
  /** the journal folder and its notes, as last listed */
  notes: { folder: string; files: NoteFile[] } | null;
  /** the whiteboard's search: what was looked for, and the notes found */
  noteMatches: { query: string; matches: NoteMatch[] } | null;
  /** the last note the server sent: read, saved, or refused because it changed on the disk (see the 'note' message) */
  lastNote: { note: Note; outcome: 'read' | 'saved' | 'conflict' } | null;
  /** the user's mods (shared/mods.ts), as the server last listed them; null until it did */
  mods: ModInfo[] | null;
  /** the mods Snowkite ships, to install (shared/mods.ts) */
  modCatalog: CatalogMod[];
  /** the mods whose window is open, the last one opened or touched last (on top); kept in this browser across reloads */
  openMods: string[];
  modPage: string | null;
  openModPage: (id: string | null) => void;
  teamAsk: { id: string; at: number } | null;
  askTeamLaunch: (id: string) => void;
  /** the page of the tools (MCP servers) or of the mods, when one is open */
  addons: AddonsPage | null;
  openAddons: (page: AddonsPage | null) => void;
  tools: ToolsState | null;
  modsAsked: number;
  describeMod: (request: string, banner?: true) => boolean;
  bannerStudio: string | null;
  bannerReady: string | null;
  bannerChange: BannerChange | null;
  openBannerStudio: (at: string | null) => void;
  changeBanner: (id: string, text: string) => boolean;
  /** the user's automatons, as the server last told them (shared/automata.ts) */
  automata: AutomataState;
  /** the automatons' panel is open, on a run (null: the first at work, or the last ended) */
  automataOpen: boolean;
  recapOpen: boolean;
  recapBack: Pick<CommandPostState, 'view' | 'automataOpen' | 'teamsOpen' | 'addons'> | null;
  absence: Absence | null;
  /** the panel opened on a new trigger's page */
  automataFresh: boolean;
  automatonId: string | null;
  /** the sub-agent of that run whose thread to show first (its Agent call), or null for the run's own */
  automatonAgent: string | null;
  /** the threads of the runs the page asked for, by run id */
  automatonLogs: Record<string, RunLog>;
  /** the triggers and their last firings, as the server last told them (shared/triggers.ts) */
  triggers: TriggersState;
  teams: TeamsState;
  agents: LibraryAgent[];
  teamError: string | null;
  /** the Teams page (focus) or dialog (pixel art) is open, on this team ('new' for a new one, null for none picked) */
  teamsOpen: boolean;
  launching: string | null;
  teamId: string | null;
  /** per team run: its window shows the team's feed (salon, the default) or one agent's conversation */
  teamView: Record<string, 'salon' | 'agent'>;
  aloneId: string | null;
  /** the linked devices and the pairing under way (Settings > Devices), told to the browsers of this computer only */
  devices: DevicesState;
  /** the places of the live sessions and who waits for one, told to the computer's pages and full devices; null before */
  places: Extract<ServerMessage, { t: 'places' }> | null;
  /** this page is a linked device's (a phone, server/src/devices/linked/devices.rs): what it may do is limited, Settings > Devices is not for it */
  device: { id: string; name: string } | null;
  /** on a linked device, its notifications as the server holds them (src/lib/push.ts): the key to subscribe with, and whether it holds a subscription */
  push: { key: string; on: boolean } | null;
  /** on a linked device, what it may send now (src/state/scope.ts can); null on a browser of this computer: everything */
  scope: DeviceScope | null;
  /** the keys of the vault (names only) and how they are kept (Settings > Keys) */
  keys: KeysState;
  /** Settings > Memory: the notes of one project, and what the one opened says */
  memory: Omit<Extract<ServerMessage, { t: 'memory' }>, 't'>;
  memoryNote: Omit<Extract<ServerMessage, { t: 'memoryNote' }>, 't'> | null;
  /** why the last trigger sent could not be saved (shared/triggers.ts TriggerError), until the next one */
  triggerError: TriggerError | null;
  /** the roles a session of a folder can run as, as last asked for (null: not asked yet) */
  agentRoles: { cwd: string; roles: AgentRole[] } | null;
  /** the mod whose settings are open, in the panel at the right of the Mods page or of the dashboards */
  modSettings: string | null;
  /** the mod whose dialog connects it to its service (ModConnect.tsx) */
  modConnecting: string | null;
  /** how many times a mod was connected here: the pages of the mods connected ask again each time */
  modConnections: number;
  directories: string[];
  /** what each session changed in its files, as last asked for */
  changes: Record<string, SessionChanges>;
  /** the sessions' browsers that are running, by browserId: their own and their testers' (see server/drivers/src/browser/) */
  browsers: Record<string, BrowserState>;
  /** a Chrome to launch was found on the computer */
  browserAvailable: boolean;
  /** the sessions' iOS simulators (shared/simulator.ts), and whether this computer runs any */
  simulators: Record<string, SimulatorState>;
  simulatorSupport: SimulatorSupport;
  androidSupport: AndroidSupport;
  /** the devices to pick from, null until asked for */
  simulatorDevices: SimulatorDevice[] | null;
  /** the app of each session's folder on its simulator, its log, and the apps its device holds (shared/simulator-app.ts) */
  simulatorApps: Record<string, SimulatorApp>;
  simulatorLogs: Record<string, AppLog[]>;
  installedApps: Record<string, InstalledApp[]>;
  /** how each session's simulator is set, once asked */
  simulatorSettings: Record<string, SimulatorSettings>;
  /** what is on each session's simulator, while the page asks; null when iOS does not tell */
  simulatorElements: Record<string, { udid: string; elements: ScreenElement[] | null }>;
  /** how many times a draft was filled from outside its field, by session: the field reads it again */
  filledDrafts: Record<string, number>;
  /** the sessions' folders that hold an iOS app */
  iosFolders: string[];
  /** the use of the Mac's apps by session (shared/computer.ts), and whether this computer can */
  computers: Record<string, ComputerState>;
  computerSupport: ComputerSupport;
  /** the ones agreed to for good, told to this computer's pages */
  computerApps: ComputerApp[];
  /** the code editors the server found, for the session menu's Open in… */
  editors: EditorChoice[];
  /** the browser each session's panel shows, when not its own */
  browserLanes: Record<string, number>;
  /** the browser floating over the office, kept in this browser across reloads */
  pip: PipTarget | null;
  /** sessions whose floating browser the user closed: it does not come back by itself before their turn ends */
  pipDismissed: string[];
  /** the windows taken out of this page, by key (src/state/out.ts): shown in their own window, not here */
  outKeys: string[];
  /** the views of Claude Code answered so far, by session */
  inspections: Record<string, Inspections>;
  /** what the focused session's panel shows */
  panelView: PanelView;
  /** the Keys window of a session (SecretPrompt.tsx), with a name to give already typed (/secret NAME) */
  secretsOpen: { sessionId: string; name: string } | null;
  /** the tab each other open window was left on when it lost the focus: its files or its browser stay shown */
  keptViews: Record<string, KeptView>;
  /** the Claude Code conversations found for a folder, to resume one (the last folder and search asked for) */
  conversations: { cwd: string; query: string; everywhere: boolean; list: Conversation[] } | null;
  /** what each folder asked for by the launcher is in git (null: not in a repository), by placeOf(machine, folder) */
  folderRepos: Record<string, FolderRepo | null>;
  startPoints: Record<string, StartPoints>;
  /** the branches panel: the folder whose repository it shows (null: closed), and the branches of each folder asked for */
  branchesFor: { cwd: string; machine?: string } | null;
  branchLists: Record<string, { root: string; rows: BranchRow[]; failed?: string[] }>;
  /** the "ready to merge" cards put off with "Later", by session: the state of the branch then (kept in this browser) */
  branchSnoozes: Record<string, string>;
  openBranches: (cwd: string | null, machine?: string) => void;
  snoozeBranch: (sessionId: string, signature: string) => void;
  sessions: Record<string, SessionInfo>;
  /** the machines this computer drives (machines.ts), and the link being made to one */
  machines: Machines;
  machineLinking: MachineLinking | null;
  /** events of the sessions being followed (selected ones), by session id */
  logs: Record<string, LoggedEvent[]>;
  /** sessions whose log answer has arrived (before that the log is empty because unknown, not because empty) */
  logLoaded: Record<string, boolean>;
  earlier: Record<string, Earlier>;
  closedLogIds: string[];
  /** the messages still being written, in every session */
  partials: Partials;
  /** each session's side question (/btw) and its answer, while it is shown */
  asides: Record<string, Aside>;
  /** the commands of no folder in particular, then those of each session folder (its own included) */
  commands: SlashCommand[];
  folderCommands: Record<string, SlashCommand[]>;
  /** the models Claude Code offers, with their efforts (empty until it was asked) */
  models: ModelChoice[];
  quota: Quota | null;
  /** the session the keyboard, the palette and the panel's views go to: one of `openIds`, or null when none is open */
  selectedId: string | null;
  /**
   * the windows docked in the grid, in columns of three from the right over the room (a click opens one beside the
   * others, see stack.ts): sessions, and `mod:<id>` for the mods docked there (docking.ts)
   */
  columns: Columns;
  openIds: string[];
  /** one of several open sessions shown alone for a while, the others kept in their place (as tmux's zoom) */
  zoomedId: string | null;
  gridSizes: GridSizes | null;
  free: FreeLayout;
  view: View;
  /** the folder whose sessions the header's filter keeps in sight ('' = all): the others are ghosts in the room, out of the list */
  project: string;
  /** the user's settings (kept by the server) */
  preferences: Preferences;
  /** the language the page is shown in: the one chosen in the settings, else the browser's (the App is mounted again when it changes) */
  language: Language;
  /** false until the user went through the first start: the onboarding shows */
  onboarded: boolean;
  /** the folders are set by OFFICE_ROOTS: the page cannot change them */
  rootsLocked: boolean;
  workerStatus: Partial<Record<WorkerCli, WorkerSignIn>>;
  /** the catalog's agents whose program is on the computer, by id (shared/agent-catalog-data.ts) */
  catalogFound: string[];
  workerDetails: Partial<Record<WorkerCli, WorkerDetails>>;
  /** the agents, by id, and 'browser', that cannot run on this computer for want of Node */
  needsNode: string[];
  /** the questions of Claude's usage limit still open (server/coding/src/agents/specs/limit_question.rs) */
  limitQuestions: LimitQuestion[];
  /** what Claude Code runs with where Snowkite sets nothing, and its output styles */
  claudeDefaults: ClaudeDefaults;
  /** where the last `claude update` asked from the page is (null: none since the page opened) */
  claudeUpdate: ClaudeUpdate | null;
  agentPrograms: Partial<Record<WorkerCli, AgentProgram>>;
  agentUpdates: Partial<Record<WorkerCli, ClaudeUpdate>>;
  /** who Claude Code is signed in as (null until the server has asked it) */
  claudeAccount: ClaudeAccount | null;
  /** the Claude accounts the sessions can run on, the main one first */
  accounts: AccountInfo[];
  /** a new Snowkite the Mac app found (null outside the app, or when there is none) */
  appUpdate: AppUpdate | null;
  /** folders offered at the onboarding, once asked for */
  rootSuggestions: RootSuggestion[] | null;
  /** what the other coding apps of this computer hold, asked for at the first start */
  otherApps: Extract<ServerMessage, { t: 'otherApps' }> | null;
  setupGit: string | null | undefined;
  setupChecks: number;
  terminals: TerminalChoice[];
  /** what the forges' CLIs (gh, gt) say, once the server has told (null until then) */
  forges: ForgeStatus[] | null;
  /** changes some of the settings (the server keeps them and tells every tab) */
  setPreferences: (changes: Partial<Preferences>) => boolean;
  /** a ding when a session finishes or needs the user */
  sound: boolean;
  paletteOpen: boolean;
  /** the search in the files of the open session: by their name, or for a text in them */
  projectSearch: ProjectSearchMode | null;
  usageOpen: boolean;
  /** what the search palette's field starts with ("/" for the commands) */
  paletteQuery: string;
  /** a session asked for in a folder that runs code of its own and was never trusted, waiting for the user's answer */
  trustRequest: { cwd: string; code: FolderCode; options: SessionOptions; /** the machine that asks, to answer there */ machine?: string } | null;
  /** the search bar of the open session's thread */
  searchOpen: boolean;
  /** what the thread's search bar starts with (a match picked in the search palette), '' for nothing */
  searchSeed: string;
  newSession: NewSessionDraft | null;
  /** the section the next new session goes in */
  newSessionSection: string | null;
  /** the section whose name is being written in the list */
  namingSection: string | null;
  listHidden: boolean;
  /** the pages open as tabs beside those of the sessions (page-tabs.ts) */
  pageTabs: readonly string[];
  showPageTab: (tab: string) => void;
  closePageTab: (tab: string) => void;
  /** the sessions again, in the place of the page over them */
  showSessions: () => void;
  hideList: (hidden: boolean) => void;
  /** focus mode: the launcher shown as one more window beside the open sessions, rather than in their place */
  launcherOpen: boolean;
  toasts: Toast[];
  /** the toasts this page raised itself, for Settings > Logs (state/logs.ts); the server keeps those it sent */
  shownToasts: LogEntry[];
  /** the server's lines of Settings > Logs, once asked for */
  serverLogs: LogEntry[] | null;
  /** a session was asked for: the next unknown one that appears gets selected */
  awaitingNew: boolean;
  madeHere: string | null;
  /** the catalogue's mod being installed for the dashboard shown: placed there once it is in the list */
  installHere: string | null;
  modsInstalling: string[];
  modsInMaking: readonly string[];
  teamWriters: Readonly<Record<string, TeamWriter>>;
  /** an agent of the library written up, to review: nothing holds it yet */
  agentDraft: Agent | null;
  teamRevisions: Readonly<Record<string, number>>;
  /** what the user has already seen of each session (kept in localStorage) */
  seen: SeenSequences;
  /** false when the message could not leave (not connected) */
  send: (message: ClientMessage) => boolean;

  receive: (message: ServerMessage) => void;
  /** opens this session alone (null: none) */
  select: (sessionId: string | null) => void;
  showAlone: (sessionId: string) => void;
  /** a click on the background: what is docked in the grid closes, conversations and mods; what floats stays */
  clearDesk: () => void;
  /**
   * a click on a session: brought forward if it is open, else shown in place of the one the keyboard is in (in focus
   * mode, beside the open ones while there is room)
   */
  show: (sessionId: string) => void;
  /** Adds the session beside the open ones (nothing when there is no room left), or takes it out */
  toggleOpen: (sessionId: string) => void;
  zoom: (sessionId: string | null) => void;
  /** the sessions open as tabs, when the settings say so (Preferences.sessionLayout) */
  tabs: TabsState;
  setTabs: (tabs: TabsState) => void;
  /** goes to a session's tab, opened in the window in use when it has none; `stays`: the next one opened does not take its place */
  openTab: (sessionId: string, stays?: boolean) => void;
  /** a tab the user writes in or picked stays; `key`: a session, or a pipeline's draft */
  keepTab: (key: string) => void;
  closeTabs: (sessionIds: readonly string[]) => void;
  /** a tab carried to the window of `into`, before the tab `before` (null: last) */
  moveTab: (sessionId: string, into: string, before: string | null) => void;
  /** a tab carried by hand in its bar, before `before` (null: last): a session keeps to its section, a page goes anywhere. `bar`: a session of the window it goes to; null where there are only pages */
  carryTab: (tab: string, bar: string | null, before: string | null) => void;
  /** takes a window away: in tabs, its own join the window before it */
  closeWindow: (sessionId: string) => void;
  /** the sessions go from windows to tabs, or back, as the settings say */
  applyLayout: () => void;
  /** closes the tabs left alone for as long as the settings say */
  closeQuietTabs: () => void;
  /** goes to the next session that waits for the user, then to those with something left to finish (`leftovers`); false when no other does */
  showNextWaiting: (leftovers?: boolean) => boolean;
  /** the session that came up by itself after an answer (Preferences.nextAfterAnswer), a new object each time */
  wentOnTo: { sessionId: string } | null;
  /** goes back to the tab shown before; false without one */
  showLastTab: () => boolean;
  /** one of the open sessions takes the keyboard (the user clicked in it) */
  focus: (sessionId: string, restored?: boolean) => void;
  /** asks the server for a session's conversation, once: its events keep it up to date from then on */
  follow: (sessionId: string) => void;
  /** takes one of the open sessions out */
  closeOpen: (sessionId: string) => void;
  arrange: (columns: Columns, free?: FreeLayout) => void;
  /** a docked window (a session, or `mod:<id>`) dragged to another place of the grid */
  moveWindow: (id: string, to: DropSlot) => void;
  resizeGrid: (sizes: GridSizes | null) => void;
  /** a session's window floating, moved or resized (in fractions of its area): out of the grid, in front of the others */
  placeWindow: (sessionId: string, box: Box) => void;
  /** a floating window (a session, or `mod:<id>`) docked at `to`, or the first place with room; false when there is none (it stays floating) */
  dockWindow: (id: string, to: DropSlot | null) => boolean;
  /** a docked mod's window out of the grid (ModWindows places it where it was dropped) */
  undockMod: (id: string) => void;
  tidyWindows: () => void;
  raiseWindow: (sessionId: string) => void;
  /** after the window shrank: the column that no longer fits closes */
  fitOpen: () => void;
  /** shows a view in the open session's panel; one of Claude Code's is asked for at once */
  showPanel: (view: PanelView) => void;
  /** asks Claude Code one of its views of a session (/mcp, /context, /usage); false, and nothing sent, for a session on an agent (providerCan) */
  inspect: (sessionId: string, view: InspectView) => boolean;
  openSecrets: (sessionId: string | null, name?: string) => void;
  showBrowserLane: (sessionId: string, lane: number) => void;
  /** the page a session's Pages view shows, by its claude.ai address */
  shownPages: Record<string, string>;
  showPage: (sessionId: string, url: string) => void;
  /** takes a browser out of its session's window, which goes back to the conversation */
  /** shows a mod's settings in the mods' panel (null: back to the list) */
  openModSettings: (id: string | null) => void;
  openModConnect: (id: string | null) => void;
  connectMod: (id: string, env: ModSettings['env']) => boolean;
  giveConnection: (id: string, connection: string) => boolean;
  disconnectMod: (id: string) => void;
  configureMod: (id: string, settings: ModSettings) => void;
  /** opens a mod's window, or brings it to the front */
  openMod: (id: string) => void;
  closeMod: (id: string) => void;
  placedHere: () => void;
  deleteMod: (id: string) => void;
  /** installs a mod of the catalogue; `here`: the dashboard shown takes it once it is there */
  installMod: (entry: string, here?: boolean) => void;
  /** one more copy of an installed mod, for another account */
  installAnother: (entry: string) => void;
  installBeside: (id: string) => void;
  besideOf: { id: string; entry: string; known: readonly string[] } | null;
  updateMod: (id: string) => void;
  /** shows the session that works in a mod's folder, or starts one there */
  editMod: (id: string) => void;
  openPip: (target: PipTarget) => void;
  closePip: () => void;
  /** closed by the user: it stays closed while that session's turn goes on */
  dismissPip: () => void;
  /** puts the floating browser back in its session's window */
  dockPip: () => void;
  /** takes a window out into one of its own, or brings that one forward */
  popOut: (target: OutTarget) => void;
  /** a window says it is out, or gone: out, it leaves this page */
  noteOut: (key: string, out: boolean) => void;
  /** a window out goes back into this page */
  putBack: (target: OutTarget) => void;
  /** the user is looking at this session: what it shows now is no longer news */
  markSeen: (sessionId: string, opened?: boolean) => void;
  setView: (view: View) => void;
  setProject: (project: string) => void;
  toggleNotifications: () => void;
  toggleSound: () => void;
  openPalette: (open: boolean, query?: string) => void;
  openProjectSearch: (mode: ProjectSearchMode | null) => void;
  openUsage: (open: boolean) => void;
  openSearch: (open: boolean, seed?: string) => void;
  /** asks the server for the events of every session that hold `query` */
  searchThreads: (query: string) => void;
  /** asks for what Claude Code spent (`fresh`: read its transcripts again now) */
  loadCosts: (fresh?: boolean) => void;
  openShowcase: (showcase: 'whatsNew' | null) => void;
  openSettings:(open: boolean, section?: SettingsSection, row?: string) => void;
  makeRule: (session: SessionInfo) => void;
  /** runs `claude update` on the server */
  updateClaude: () => void;
  /** runs `claude auth login` (the browser opens) or `claude auth logout` on the server */
  claudeLogin: () => void;
  claudeLogout: () => void;
  addAccount: (name: string) => void;
  addApiAccount: (name: string, api: AccountApi, key: string) => void;
  updateApiAccount: (id: string, api: AccountApi, key: string) => void;
  accountLogin: (id: string) => void;
  confirmAccount: (id: string) => void;
  setAccountColor: (id: string, color: AccountColor) => void;
  renameAccount: (id: string, name: string) => void;
  removeAccount: (id: string) => void;
  setSessionAccount: (sessionId: string, account: string) => void;
  /** lets the waiting sessions on an older Claude Code go, so that their next message starts the new one */
  restartOutdated: () => void;
  /** restarts the Mac app on the new Snowkite it downloaded */
  restartApp: () => void;
  /** asks the Mac app to look for a new Snowkite now */
  checkApp: () => void;
  openBoard: (open: boolean) => void;
  /** opens the automatons' panel (on a run, whose thread is then asked for) or closes it */
  /** `fresh`: on the page of a new trigger */
  openAutomata: (open: boolean, runId?: string | null, agent?: string | null, fresh?: boolean) => void;
  /** adds a trigger (no id) or changes one; false when it could not leave */
  saveTrigger: (id: string | null, trigger: TriggerInput) => boolean;
  openTeams: (open: boolean, teamId?: string | null) => void;
  openRecap: (open: boolean) => void;
  saveTeam: (id: string | null, team: TeamInput) => boolean;
  deleteTeam: (id: string) => void;
  /** `stays`: the page that launches it follows the run itself, its lead is not shown in its place */
  launchTeam: (id: string, task: string, account?: string, stays?: boolean) => boolean;
  approveTeamMember: (runId: string, memberId: string, words?: string, go?: false) => void;
  sendBackTeamMember: (runId: string, memberId: string, note: string) => void;
  stopTeamRun: (runId: string) => void;
  haltTeamRun: (runId: string) => void;
  continueTeamRun: (runId: string) => void;
  reopenTeamRun: (runId: string) => void;
  relaunchTeamMember: (runId: string, memberId: string) => void;
  skipTeamMember: (runId: string, memberId: string) => void;
  /** the team's window goes to the feed (`to` null) or to one of its sessions, in the place of `from` */
  teamTab: (runId: string, from: string, to: string | null, lead: string) => void;
  deleteTrigger: (id: string) => void;
  /** puts back a version of a trigger's history, or a deleted trigger (`at`: when it was replaced or deleted) */
  restoreTrigger: (id: string, at: number) => void;
  /** `test`: in plan mode, nothing changed; `body`: posing as a webhook's */
  runTrigger: (id: string, run?: { test?: boolean; body?: string }) => boolean;
  cancelTriggerRun: (id: string) => void;
  /** adds a chat bot (null) or changes one; false when it could not leave */
  saveMessenger: (id: string | null, messenger: MessengerInput) => boolean;
  deleteMessenger: (id: string) => void;
  /** keys a trigger hands each of its runs, added or replaced by name; false when they could not leave */
  setTriggerKeys: (id: string, entries: SecretEntry[]) => boolean;
  linkTriggerKeys: (id: string, keys: string[]) => boolean;
  forgetTriggerKey: (id: string, name: string) => void;
  askAgentRoles: (cwd: string) => void;
  /** the open-space MCP access for other programs: on with a new key, or off */
  setExternalMcp: (enabled: boolean) => void;
  /** false when the message could not leave (not connected) */
  saveAgent: (agent: Agent) => boolean;
  removeAgent: (id: string) => boolean;
  resetAgent: (id: string) => boolean;
  openNewSession: (draft: NewSessionDraft | null) => void;
  /** adds to what is typed in a session's field, for the user to read and send */
  fillDraft: (sessionId: string, text: string) => void;
  rewindPreview: Extract<ServerMessage, { t: 'rewindPreview' }> | null;
  /** the message that comes back in the field once the session went back before it, or was forked there (`fork`) */
  returning: { sessionId: string; message: OwnMessage; fork?: true } | null;
  /** the one that did, taken back out of the field when that is undone */
  sentBack: { sessionId: string; text: string } | null;
  /** what was attached to it, for its field to attach again (Detail) */
  returnedFiles: Record<string, readonly AttachedFile[]>;
  takeReturnedFiles: (sessionId: string) => void;
  rewind: (sessionId: string, before: number, files: boolean, message: OwnMessage | null) => void;
  undoRewind: (sessionId: string) => void;
  fork: (sessionId: string, before: number | null, message: OwnMessage | null) => void;
  closeLauncher: () => void;
  /** `fromServer`: a toast the server sent, which it keeps among its own lines (so the page does not) */
  toast: (kind: Toast['kind'], text: string, fromServer?: boolean) => void;
  dismissToast: (id: number) => void;
  /** empties Settings > Logs: the toasts this page showed and the server's lines */
  clearLogs: () => void;

  /** false when the message could not leave (too long, not connected): the Launcher then keeps what was typed */
  /** `machine`: asked of it instead of this computer; `onStarted` once the session shows there, for what waited for that */
  createSession: (options: SessionOptions, machine?: string, onStarted?: () => void) => boolean;
  /** the session asked of a machine and not there yet, apart from this computer's `awaitingNew`: `ref` names the request */
  /** by session: what was typed for a machine and did not reach it, until its field takes it back */
  returned: Record<string, string>;
  takeBack: (sessionId: string) => void;
  machineStart: { machine: string; ref: string; options: SessionOptions } | null;
  describeTeam: (teamId: string, request: string, options: SessionOptions) => boolean;
  /** a new session going on from this one's conversation; it opens like a new one */
  duplicateSession: (sessionId: string) => void;
  /** opens a terminal on the computer, in the folder of the session (the server finds it); without one, in the default folder */
  openTerminal: (sessionId?: string | null) => void;
  /** the user's answer to `trustRequest`: trust the folder, run without its settings, or give up (null) */
  answerTrust: (choice: 'folder' | 'restricted' | null) => void;
  /** a message to a session, with the pictures attached to it */
  sendText: (sessionId: string, text: string, images?: ImageUpload[], files?: string[], when?: SendWhen) => boolean;
  answerPermission: (sessionId: string, requestId: string, decision: PermissionDecision, reason?: string) => boolean;
  loadEarlier: (sessionId: string) => void;
  answerQuestions: (sessionId: string, requestId: string, answers: Record<string, string>) => boolean;
  /** keys for a session (`requestId`: the os-secret ask they answer), and keys of the vault handed over (`stored`, `always` for its project); values go to the server only */
  giveSecrets: (sessionId: string, requestId: string | undefined, entries: SecretEntry[], consent?: { stored: string[]; always: boolean }) => boolean;
  /** Settings > Keys: adds a key to the vault, replaces one's value, removes one */
  saveKey: (name: string, value: string, scope: VaultScope) => boolean;
  replaceKey: (id: string, value: string) => boolean;
  deleteKey: (id: string) => void;
  /** forgets some of a session's keys, or all of them */
  forgetSecrets: (sessionId: string, names?: string[]) => void;
}

/** Whether the sessions show as tabs here: as the settings say, on a screen wide enough for several windows. */
export const tabbed = (s: Pick<CommandPostState, 'tabs'>) => s.tabs.on && canArrange();
/** Whether the tabs of the sessions are at the top of the page: one window shows them all. */
export const tabsOnTop = (s: Pick<CommandPostState, 'openIds' | 'columns'>) => s.openIds.length <= 1 && s.columns.flat().every((slot) => modOfSlot(slot) === null);

/** A window's tabs in the order the bar shows them. */
export function tabsInOrder(s: Pick<CommandPostState, 'preferences' | 'sessions' | 'teams'>, group: readonly string[]) {
  const { listSections, sectionsByTag, tabsBySection } = s.preferences;
  return tabSections(group, s.sessions, {
    sections: listSections, byTag: sectionsByTag ?? true, grouped: tabsBySection ?? true, tagsOfRun: (runId) => s.teams.runs.find((run) => run.id === runId)?.tags,
  });
}

type LineState = Pick<CommandPostState, 'preferences' | 'sessions' | 'teams' | 'tabs' | 'pageTabs' | 'openIds' | 'columns'>;

/** The tabs on the line of the window that shows `bar`, in their order; those of the pages alone without it. */
export function lineOf(s: LineState, bar: string | null): readonly string[] {
  if (bar === null) return s.pageTabs;
  const sessions = tabsInOrder(s, groupOf(s.tabs, bar) ?? []).flatMap(({ ids }) => ids);
  return tabsOnTop(s) ? tabLine(sessions, s.pageTabs, s.tabs.pages) : sessions;
}

/** Before which tab the one carried lands when let go before `before` (null: last); undefined where it cannot. */
export function tabLanding(s: LineState, tab: string, bar: string | null, before: string | null): string | null | undefined {
  if (s.pageTabs.includes(tab)) return bar === null || tabsOnTop(s) ? before : undefined;
  const group = bar === null ? undefined : groupOf(s.tabs, bar);
  if (!group) return undefined;
  if (!group.includes(tab)) return before;
  const sections = tabsInOrder(s, group);
  return landing(lineOf(s, bar), tab, before, (id) => sections.find(({ ids }) => ids.includes(id))?.key ?? null);
}

/** Where a tab goes one place to the left, and one to the right: before which tab (null: last). */
export function tabSteps(s: LineState, tab: string, bar: string | null): { left?: string | null; right?: string | null } {
  const line = lineOf(s, bar), at = line.indexOf(tab);
  const lands = (before: string | null) => {
    const landed = tabLanding(s, tab, bar, before);
    return landed !== undefined && carried(line, tab, landed).some((id, index) => id !== line[index]) ? before : undefined;
  };
  return { left: at > 0 ? lands(line[at - 1]) : undefined, right: at >= 0 && at < line.length - 1 ? lands(line[at + 2] ?? null) : undefined };
}

/** The tab of the group of `into` that `tab` goes before, to be where the line has it. The group mixes the sections: the last tab of one is told by the tab before it. */
function nextInGroup(s: LineState, line: readonly string[], tab: string, into: string): string | null {
  const group = groupOf(s.tabs, into) ?? [], at = line.indexOf(tab);
  const next = line.slice(at + 1).find((id) => group.includes(id));
  if (!group.includes(tab)) return next ?? null;
  const own = tabsInOrder(s, group).find(({ ids }) => ids.includes(tab))?.ids ?? [];
  if (next && own.includes(next)) return next;
  const last = line.slice(0, at).findLast((id) => group.includes(id));
  const rest = group.filter((id) => id !== tab);
  return last ? rest[rest.indexOf(last) + 1] ?? null : null;
}

/** The tabs once the windows went from showing `before` to what they show now. */
const tabsOnceShown = ({ tabs, sessions, openIds }: Pick<CommandPostState, 'tabs' | 'sessions' | 'openIds'>, before: readonly string[]) =>
  oneTabPerRun(settled(tabs, before, openIds, (id) => !sessions[id]), sessions, openIds);

/** The windows once a tab has one of its own, on the right, `next` taking its place where it was; null when there is no room. */
function standingApart(s: Pick<CommandPostState, 'preferences' | 'sessions' | 'teams' | 'tabs' | 'openIds' | 'columns'>, id: string): { columns: string[][]; next: string | null } | null {
  const shown = s.openIds.includes(id);
  const next = shown ? neighbour(tabsInOrder(s, groupOf(s.tabs, id) ?? []).flatMap(({ ids }) => ids), id) : null;
  if (shown && !next) return null;
  const left = next ? replaceIn(s.columns, id, next) : s.columns;
  const columns = left.length < maxColumnsHere() && left.length ? [...left.map((column) => [...column]), [id]] : addTo(left, id, maxColumnsHere(), TILING);
  return columns && { columns, next };
}

export const hasWindowRoom = (s: Parameters<typeof standingApart>[0], id: string): boolean => standingApart(s, id) !== null;

/** Whether nothing goes on in a session, its background work included, and it asks or leaves nothing to the user. */
const isIdle = (session: SessionInfo) => !isRunning(session) && !isWorking(session) && !session.permissions.length && !session.pending?.length;

/**
 * Whether a tab has nothing to say: its session idle, read, and no message being written to it (`drafted`). A pipeline
 * has one tab, which speaks for all its agents.
 */
export function isCalm({ sessions, seen, teams }: Pick<CommandPostState, 'sessions' | 'seen' | 'teams'>, id: string, drafted: ReadonlySet<string>): boolean {
  const session = sessions[id];
  if (!session) return false;
  if (!session.team) return isIdle(session) && attentionKind(session, seen) === null && !drafted.has(id);
  const { runId } = session.team;
  if (drafted.has(runDraft(runId)) || Object.values(sessions).some((each) => each.team?.runId === runId && !isIdle(each))) return false;
  const run = teams.runs.find((each) => each.id === runId && !each.ended);
  if (!run) return attentionKind(session, seen) === null;
  const { reason } = runProgress(run, sessions, seen);
  return reason === 'resting' || reason === 'halted';
}

/** The sessions that said what only the user can still settle, the oldest first; not those at work, at rest or put off. */
function leftToFinish({ sessions }: Pick<CommandPostState, 'sessions'>): SessionInfo[] {
  const { later } = usePendingLater.getState();
  const since = (session: SessionInfo) => Math.min(...(session.pending ?? []).map((item) => item.since));
  return Object.values(sessions)
    .filter((session) => session.pending?.length && session.state === 'wait' && !session.resting && !session.trigger && !session.team && !isWorking(session) && !isPutOff(later, session))
    .sort((a, b) => since(a) - since(b));
}

/** The answer stays in sight for that long before the next session takes its place. */
const NEXT_AFTER_MS = 500;

/** What a session shows in: its pipeline's conversation, else its own. */
const roomKey = ({ sessions }: Pick<CommandPostState, 'sessions'>, id: string | null) => (id ? sessions[id]?.team?.runId ?? id : null);

/**
 * Goes on to the next session waiting, as the settings say, once `sessionId`, or its pipeline, has nothing more to ask;
 * not under the fingers of a user who types, nor over a page opened meanwhile.
 */
function goOnAfter(sessionId: string) {
  const before = useSessions.getState();
  const room = roomKey(before, sessionId);
  const asked = Object.values(before.sessions).reduce((sum, each) => sum + (roomKey(before, each.id) === room ? each.permissions.length : 0), 0);
  if (!before.preferences.nextAfterAnswer || asked > 1) return;
  setTimeout(() => {
    const s = useSessions.getState();
    if (roomKey(s, s.selectedId) === room && !selectSessionsCovered(s) && !(typeof document !== 'undefined' && isTyping(document.activeElement)) && s.showNextWaiting(false)) wentOn(s.selectedId);
  }, NEXT_AFTER_MS);
}

/** Tells the page which session came up by itself, unless it is in a window of its own. */
function wentOn(from: string | null) {
  const { selectedId } = useSessions.getState();
  if (selectedId && selectedId !== from) useSessions.setState({ wentOnTo: { sessionId: selectedId } });
}

/** A session put to rest or removed leaves the screen, its tab too when it does not show. */
export function putAway(sessionId: string) {
  const { openIds, tabs, closeOpen } = useSessions.getState();
  if (openIds.includes(sessionId) || groupOf(tabs, sessionId)) closeOpen(sessionId);
}

/** `next` takes the place of `previous` in its window, enlarged or floating as it was. */
function swapWindow(previous: string, next: string, focused: boolean) {
  const s = useSessions.getState();
  const zoomed = s.zoomedId === previous;
  s.arrange(replaceIn(s.columns, previous, next), withBoxOf(s.free, previous, next));
  if (zoomed) s.zoom(next);
  if (focused) s.focus(next);
}

/** Set once this browser tab brought its sessions back: a reload is not a launch. */
const LAUNCHED = 'poste:launched';
function isLaunch(): boolean {
  try {
    if (sessionStorage.getItem(LAUNCHED)) return false;
    sessionStorage.setItem(LAUNCHED, '1');
    return true;
  } catch { return false; }
}

function roomOf(s: CommandPostState, sessionId: string): string {
  const runId = s.sessions[sessionId]?.team?.runId;
  if (!runId || (s.teamView[runId] ?? 'salon') !== 'salon') return sessionId;
  const lead = s.teams.runs.find((run) => run.id === runId)?.leadSessionId;
  return s.openIds.find((id) => s.sessions[id]?.team?.runId === runId) ?? (lead && s.sessions[lead] ? lead : sessionId);
}

let toastId = 0;
/** the machine the session asked for is on (undefined: this computer): one of another, appearing meanwhile, is not it */
let awaitedOn: string | undefined;
/** the last session asked for: asked again with the user's answer when its folder needs trusting */
let lastCreate: SessionOptions | null = null;
/** what waits for the session asked of a machine to show: the launcher keeps what was typed until then */
let onStarted: (() => void) | undefined;

const MAX_SENT = 20;
const sentTeams = new Map<string, string[]>();

/** The whole answer of the session that writes up an agent: what it ends with is the agent. */
function readAgent(sessionId: string, events: readonly LoggedEvent[]) {
  const { teamWriters, agents, sessions, toast } = useSessions.getState();
  const writer = teamWriters[NEW_AGENT], session = sessions[sessionId];
  if (!isWriting(writer) || writer.sessionId !== sessionId || !session || isWorking(session) || session.state === 'perm' || !events.length) return;
  const words = t.teams.agents.describe;
  const fields = writtenAgent(lastSaid(events));
  const agentDraft = fields && { ...blankAgent(freeAgentName(agents, fields.name)), role: fields.role, prompt: fields.prompt, skills: fields.skills };
  useSessions.setState({ teamWriters: { ...teamWriters, [NEW_AGENT]: { ...writer, step: agentDraft ? 'done' : 'unchanged' } }, ...(agentDraft ? { agentDraft } : {}) });
  toast(agentDraft ? 'success' : 'info', agentDraft ? words.created(agentDraft.name) : words.unchanged);
}

function followTeamWriter(previous: SessionInfo | undefined, session: SessionInfo) {
  const { teamWriters, teams, toast } = useSessions.getState();
  const teamId = writtenBy(teamWriters, previous, session);
  if (teamId === null) return;
  const writer = { ...teamWriters[teamId], sessionId: session.id };
  const end = writerEnd(previous, session);
  if (!end) { useSessions.setState({ teamWriters: { ...teamWriters, [teamId]: writer } }); return; }
  if (isDashboardKey(teamId)) {
    const words = t.mods.dashboards;
    const made = end === 'failed' ? undefined : writtenDashboard(teamId, writer, useSessions.getState().preferences.dashboards ?? []);
    const step = end === 'failed' ? 'failed' : made ? 'done' : 'unchanged';
    useSessions.setState({ teamWriters: { ...teamWriters, [teamId]: { ...writer, step, made: made?.id } } });
    if (made) toast('success', teamId === NEW_DASHBOARD ? words.created(made.name) : words.updated(made.name));
    else toast(step === 'failed' ? 'error' : 'info', step === 'failed' ? words.failed : words.unchanged);
    return;
  }
  if (teamId === NEW_AGENT) {
    useSessions.setState({ teamWriters: { ...teamWriters, [teamId]: end === 'failed' ? { ...writer, step: 'failed' } : writer } });
    if (end === 'failed') toast('error', t.teams.agents.describe.failed);
    else useSessions.getState().send({ t: 'log', sessionId: session.id, after: 0 });
    return;
  }
  const automation = teamId === NEW_AUTOMATION;
  const words = automation ? t.automata.board.describe : t.teams.describe;
  const made = automation ? writtenAutomation(writer, useSessions.getState().triggers.triggers) : writtenTeam(teamId, writer, teams.teams);
  const step = end === 'failed' ? 'failed' : made ? 'done' : 'unchanged';
  useSessions.setState({ teamWriters: { ...teamWriters, [teamId]: { ...writer, step } } });
  if (step === 'done' && made) toast('success', teamId && !automation ? t.teams.describe.updated(made.name) : words.created(made.name));
  else toast(step === 'failed' ? 'error' : 'info', step === 'failed' ? words.failed : words.unchanged);
}

/** After an answer, every answer button ignores clicks this long: a double click must not answer the next request, in this session or another. */
export const ANSWER_GUARD_MS = 400;
let lastAnswerAt = 0;
function answerAllowed(): boolean {
  const now = Date.now();
  if (now - lastAnswerAt < ANSWER_GUARD_MS) return false;
  lastAnswerAt = now;
  return true;
}

const writing = (field: Element | null) => (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) && field.value.trim() !== '';
const isVisible = () => typeof document !== 'undefined' && document.visibilityState === 'visible';

/** The language of the settings, or the browser's: the words are switched before the page renders again. */
function languageState(preferences: Preferences): { language: Language } {
  const language = preferences.language ?? languageOf(navigator.languages);
  setLanguage(language);
  setClockFormat(preferences.timeFormat ?? 'auto');
  return { language };
}

// the server's messages come in batches (net/connection.ts): the screen is told once per batch
/**
 * What a reconnection keeps of what was held by session: only that of the sessions the server still has. A session
 * removed while the page was away (from another screen) never sends `forgotten` to this page.
 */
function keptAcrossReconnection(state: CommandPostState, keeps: (id: string) => boolean) {
  return {
    logs: only(state.logs, keeps), logLoaded: only(state.logLoaded, keeps), earlier: only(state.earlier, keeps), closedLogIds: state.closedLogIds.filter(keeps),
    changes: only(state.changes, keeps), inspections: only(state.inspections, keeps), asides: only(state.asides, keeps),
    teamWriters: Object.fromEntries(Object.entries(state.teamWriters).filter(([, writer]) => writer.sessionId === null || keeps(writer.sessionId))),
  };
}

/** The entries of a record whose key passes. */
const only = <T>(record: Readonly<Record<string, T>>, keeps: (key: string) => boolean) =>
  Object.fromEntries(Object.entries(record).filter(([key]) => keeps(key))) as Record<string, T>;

/** The windows of sessions of a machine not heard of yet, each with its box when it floated: kept in this browser until it is. */
type AwaitedWindows = Record<string, Box | null>;
const readAwaited = () => readPreference<AwaitedWindows>('awaited', {});
const writeAwaited = (awaited: AwaitedWindows) => writePreference('awaited', awaited);

/** Opens again the windows that waited for their machine, now that their sessions are there. */
function reopenAwaited() {
  const awaited = readAwaited();
  const back = Object.keys(awaited).filter((id) => useSessions.getState().sessions[id]);
  if (!back.length) return;
  for (const id of back) {
    const { columns, placeWindow, arrange } = useSessions.getState();
    if (tabbed(useSessions.getState())) {
      const { tabs, openIds, selectedId, openTab, setTabs } = useSessions.getState();
      if (!openIds.length) openTab(id, true);
      else if (!groupOf(tabs, id)) setTabs(withTab(tabs, id, selectedId ?? openIds[0], false));
      delete awaited[id];
      continue;
    }
    const box = awaited[id];
    const beside = box ? null : addTo(columns, id, maxColumnsHere(), TILING);
    if (box) placeWindow(id, box);
    else if (beside) arrange(beside);
    delete awaited[id];
  }
  writeAwaited(awaited);
  const { selectedId, openIds, focus } = useSessions.getState();
  if (!selectedId && openIds[0]) focus(openIds[0]);
}

/** The tab of a pipeline shown through an agent that goes stays, through another of its agents. */
function handOver(gone: (id: string) => boolean) {
  const { tabs, sessions, openIds, selectedId, setTabs } = useSessions.getState();
  if (!tabbed(useSessions.getState())) return;
  for (const id of tabs.groups.flat().filter(gone)) {
    const runId = sessions[id]?.team?.runId;
    const other = runId && Object.values(sessions).find((each) => each.team?.runId === runId && !gone(each.id))?.id;
    if (!other || groupOf(tabs, other)) continue;
    if (openIds.includes(id)) swapWindow(id, other, selectedId === id);
    else setTabs(inTabOf(useSessions.getState().tabs, id, other));
  }
}

/** A session whose machine left is no longer shown, its tab waiting for it where it is. */
function stepAside(id: string, gone: (id: string) => boolean) {
  const s = useSessions.getState();
  const next = tabsInOrder(s, groupOf(s.tabs, id) ?? []).flatMap(({ ids }) => ids).find((other) => !gone(other));
  if (next) { swapWindow(id, next, s.selectedId === id); return; }
  const { tabs } = s;
  s.closeWindow(id);
  if (!useSessions.getState().openIds.length) s.setTabs(tabs);
}

/**
 * Takes the sessions `gone` names out of the page. `forever`: with what this browser keeps of them (draft, comments,
 * seen mark); else their machine is only closed to this computer for now, and their windows wait for it.
 */
function letGo(gone: (id: string) => boolean, forever: boolean) {
  const keeps = (id: string) => !gone(id);
  const awaited = forever ? only(readAwaited(), keeps) : readAwaited();
  if (forever) handOver(gone);
  for (let id = useSessions.getState().openIds.find(gone); id; id = useSessions.getState().openIds.find(gone)) {
    if (!forever) awaited[id] = useSessions.getState().free.boxes[id] ?? null;
    if (forever || !tabbed(useSessions.getState())) useSessions.getState().closeOpen(id);
    else stepAside(id, gone);
  }
  writeAwaited(awaited);
  const state = useSessions.getState();
  if (forever) {
    state.setTabs(keepTabs(state.tabs, keeps));
    keepDrafts(keeps);
    keepLeftOff(keeps);
    const comments = useLineComments.getState();
    comments.keep(Object.keys(comments.bySession).filter(keeps));
    writePreference('seen', only(state.seen, keeps));
    writePreference('branchSnoozes', only(state.branchSnoozes, keeps));
    useSessions.setState({ seen: only(state.seen, keeps), branchSnoozes: only(state.branchSnoozes, keeps) });
  }
  useSessions.setState({
    sessions: only(state.sessions, keeps), partials: only(state.partials, keeps), ...keptAcrossReconnection(state, keeps),
    free: Object.keys(state.free.boxes).filter(gone).reduce(withoutWindow, state.free),
  });
  writeWindows(useSessions.getState());
}

/** counts the times a machine spoke (Machine.heard): no two connections share a number */
let snapshots = 0;

/** The session the user asked for showed up: it opens. */
function openAwaited(session: SessionInfo) {
  const s = useSessions.getState();
  // a new session with several open joins them when there is room, else takes the place of the one in use
  // in focus mode it opens where the launcher's window was (the same place in the grid) and that window closes
  useSessions.setState({ launcherOpen: false, newSessionSection: null });
  const { listSections } = s.preferences;
  if (s.newSessionSection && listSections?.sections.some((section) => section.id === s.newSessionSection)) s.setPreferences({ listSections: placeSession(listSections, session.id, s.newSessionSection) });
  // started in another project than the one in sight: the filter follows it, so it does not arrive as a ghost
  const project = projectOf(session);
  if (s.project && s.project !== project) useSessions.getState().setProject(project);
  if (tabbed(s)) { useSessions.getState().openTab(session.id, true); return; }
  const fits = s.openIds.length > 1 && addTo(s.columns, session.id, maxColumnsHere(), TILING);
  if (fits) useSessions.getState().toggleOpen(session.id);
  else useSessions.getState().show(session.id);
}

/** Opens the session asked of a machine when it is among these, told by the request's id and no other way. */
function openAskedOf(sessions: readonly SessionInfo[]) {
  const start = useSessions.getState().machineStart;
  const found = start && sessions.find((session) => session.machine === start.machine && session.ref === start.ref);
  if (!found) return;
  onStarted?.();
  useSessions.setState({ machineStart: null });
  openAwaited(found);
}

/** Stops waiting for a session asked of a machine that cannot say anymore whether it started: what was typed is still there. */
function giveUpStart(lost: (machine: string) => boolean) {
  const { machineStart, machines, toast } = useSessions.getState();
  if (!machineStart || !lost(machineStart.machine)) return;
  useSessions.setState({ machineStart: null });
  toast('error', t.composer.launcher.mayNotHaveStarted(machines[machineStart.machine]?.name ?? ''));
}

/** A machine told its sessions anew: they take the place of the ones it had here, and of no other. */
function heardSnapshot({ id, sessions, hello }: MachineSnapshot) {
  dropWaiting(id);
  const theirs = Object.fromEntries(sessions.map((session) => [session.id, session]));
  const ofIt = (key: string) => machineOf(key) === id;
  const { seen } = useSessions.getState();
  const gone = (key: string) => ofIt(key) && !(key in theirs);
  letGo(gone, true);
  const state = useSessions.getState();
  const seenElsewhere = adoptSeen(state.seen, sessions);
  if (seenElsewhere !== seen) writePreference('seen', seenElsewhere);
  const { device, folderCommands, ...said } = hello;
  const home: Home = {
    ...said, folderCommands: Object.fromEntries(Object.entries(folderCommands).map(([cwd, commands]) => [placeOf(id, cwd), commands])),
    directories: [], workerStatus: said.workerStatus ?? {}, workerDetails: said.workerDetails ?? {}, needsNode: said.needsNode ?? [],
  };
  const followed = Object.keys(state.logs).filter(ofIt);
  useSessions.setState({
    sessions: { ...only(state.sessions, (key) => !ofIt(key)), ...theirs }, seen: seenElsewhere,
    partials: only(state.partials, (key) => !ofIt(key)),
    browsers: { ...only(state.browsers, (key) => !ofIt(key)), ...hello.browsers },
    // this page's link to it just spoke: what it missed must not be refused because the list of machines is behind
    machines: { ...state.machines, [id]: { ...(state.machines[id] ?? { id, name: id }), state: 'online', home, scope: device.scope, heard: ++snapshots } },
  });
  // what was missed while it was away
  for (const sessionId of followed) state.send({ t: 'log', sessionId, after: state.logs[sessionId].at(-1)?.seq ?? 0 });
  reopenAwaited();
  // the session asked of it may have started while the link was away: then only this says so
  openAskedOf(sessions);
  const { selectedId, markSeen, recapOpen } = useSessions.getState();
  if (selectedId && selectedId in theirs && isVisible() && !recapOpen) markSeen(selectedId);
}

/**
 * A message a machine sent about its own computer. It is kept apart, under its id or under its folders' places, and
 * what is not kept there is dropped: never read as this computer's (its settings, its folders, a question of trust).
 */
function heardFrom(machine: string, message: ServerMessage) {
  const state = useSessions.getState();
  const known = state.machines[machine];
  if (!known) return;
  const home = saidOfItself(homeOf(state, { machine }), machine, message);
  if (home) {
    useSessions.setState({ machines: { ...state.machines, [machine]: { ...known, home: { ...homeOf(state, { machine }), ...home } } } });
    return;
  }
  switch (message.t) {
    case 'startPoints': useSessions.setState({ startPoints: { ...state.startPoints, [placeOf(machine, message.cwd)]: message.points } }); break;
    case 'folderInfo': useSessions.setState({ folderRepos: { ...state.folderRepos, [placeOf(machine, message.cwd)]: message.repo } }); break;
    case 'branches': useSessions.setState({ branchLists: { ...state.branchLists, [placeOf(machine, message.cwd)]: branchList(message) } }); break;
    case 'conversations': useSessions.setState({ conversations: { cwd: placeOf(machine, message.cwd), query: message.query ?? '', everywhere: message.everywhere ?? false, list: message.conversations } }); break;
    case 'paths': heardPaths(message.id, message.query, message.paths, machine); break;
    // only for what was just asked of it: the answer then goes back there, never to this computer
    case 'trustNeeded':
      if (state.machineStart?.machine === machine) useSessions.setState({ trustRequest: { cwd: message.cwd, code: message.code, options: state.machineStart.options, machine } });
      break;
    // named, so that it does not read as this computer's
    case 'toast':
      if (message.ref && message.ref === state.machineStart?.ref) useSessions.setState({ machineStart: null });
      if (message.kind === 'error' && awaitedOn === machine) useSessions.setState({ awaitingNew: false });
      giveBack(message.back);
      state.toast(message.kind, `${known.name}: ${message.text}`);
      break;
  }
}

function giveBack(back: readonly TypedText[] = []) {
  if (!back.length) return;
  const returned = { ...useSessions.getState().returned };
  for (const { sessionId, text } of back) returned[sessionId] = returned[sessionId] ? `${returned[sessionId]}\n${text}` : text;
  useSessions.setState({ returned });
}

const branchList = ({ root, branches, failed }: Extract<ServerMessage, { t: 'branches' }>) => ({ root, rows: branches, ...(failed ? { failed } : {}) });

export const useSessions = create<CommandPostState>(deferring((set, get) => ({
  connection: 'connecting',
  claude: null,
  roots: [],
  crew: [],
  showcase: null,
  settingsOpen: false,
  settingsSection: 'general',
  settingsRow: null,
  ruleDraft: null,
  costs: null,
  searchResults: null,
  boardOpen: false,
  notes: null,
  noteMatches: null,
  lastNote: null,
  automata: NO_AUTOMATA,
  automataOpen: false,
  recapOpen: false,
  recapBack: null,
  absence: null,
  automataFresh: false,
  automatonId: null,
  automatonAgent: null,
  automatonLogs: {},
  triggers: NO_TRIGGERS,
  teams: NO_TEAMS,
  agents: [],
  teamError: null,
  teamsOpen: false,
  launching: null,
  teamId: null,
  teamView: {},
  aloneId: null,
  devices: NO_DEVICES,
  places: null,
  device: null,
  push: null,
  scope: null,
  keys: { storage: 'memory', keys: [] },
  memory: { projects: [], project: null, notes: [] },
  memoryNote: null,
  triggerError: null,
  agentRoles: null,
  directories: [],
  changes: {},
  browsers: {},
  browserAvailable: false,
  simulators: {},
  simulatorSupport: 'notMac',
  androidSupport: 'noSdk',
  simulatorDevices: null,
  simulatorApps: {},
  simulatorLogs: {},
  installedApps: {},
  simulatorSettings: {},
  simulatorElements: {},
  filledDrafts: {},
  rewindPreview: null,
  returning: null,
  returnedFiles: {},
  sentBack: null,
  iosFolders: [],
  computers: {},
  computerSupport: 'notMac',
  computerApps: [],
  editors: [],
  browserLanes: {},
  mods: null,
  modCatalog: [],
  openMods: readPreference<string[]>('mods-open', []),
  modPage: readPreference<string | null>('mod-page', null),
  openModPage: (id) => {
    const s = get();
    if (!id) {
      const was = s.modPage;
      if (!was) return;
      set({ modPage: null });
      writePreference('mod-page', null);
      if (!s.columns.flat().includes(modSlot(was))) s.closeMod(was);
      return;
    }
    if (s.outKeys.includes(outKey({ kind: 'mod', modId: id }))) { s.popOut({ kind: 'mod', modId: id }); return; }
    if (s.modPage === id) return;
    s.setView('focus');
    const openMods = [...get().openMods.filter((each) => each !== id), id];
    set({ modPage: id, openMods, searchOpen: false });
    writePreference('mod-page', id);
    writePreference('mods-open', openMods);
  },
  teamAsk: null,
  askTeamLaunch: (id) => { get().openTeams(true, id); set({ teamAsk: { id, at: Date.now() } }); },
  addons: null,
  openAddons: (page) => {
    if (page && get().modPage) get().openModPage(null);
    if (page && get().view !== 'focus') get().setView('focus');
    if (page) set({ automataOpen: false, teamsOpen: false, recapOpen: false, recapBack: null });
    set({ addons: page, modSettings: null });
  },
  tools: null,
  modsAsked: 0,
  describeMod: (request, banner) => {
    if (!get().send({ t: 'createMod', text: request, background: true, banner })) return false;
    set((s) => ({ modsAsked: s.modsAsked + 1, ...(banner ? { bannerStudio: STUDIO_SENT } : {}) }));
    return true;
  },
  bannerStudio: null,
  bannerReady: null,
  bannerChange: null,
  openBannerStudio: (at) => set((s) => ({ bannerStudio: at, bannerReady: at === s.bannerReady ? null : s.bannerReady })),
  changeBanner: (id, text) => {
    if (!get().send({ t: 'changeMod', id, text })) return false;
    set({ bannerChange: { id, text, at: Date.now() } });
    return true;
  },
  modSettings: null,
  modConnecting: null,
  modConnections: 0,
  pip: readPreference<PipTarget | null>('pip', null),
  pipDismissed: [],
  outKeys: [],
  inspections: {},
  panelView: 'thread',
  secretsOpen: null,
  keptViews: {},
  conversations: null,
  folderRepos: {},
  startPoints: {},
  branchesFor: null,
  branchLists: {},
  branchSnoozes: readPreference<Record<string, string>>('branchSnoozes', {}),
  sessions: {},
  machines: {},
  machineLinking: null,
  logs: {},
  logLoaded: {},
  earlier: {},
  closedLogIds: [],
  partials: {},
  asides: {},
  commands: [],
  folderCommands: {},
  models: [],
  quota: null,
  selectedId: null,
  columns: [],
  openIds: [],
  zoomedId: null,
  tabs: savedTabs,
  wentOnTo: null,
  gridSizes: savedWindows.sizes,
  free: savedWindows.free,
  view: readPreference<string>('view', 'focus') === 'dashboards' ? 'dashboards' : 'focus',
  project: readPreference('project', ''),
  // the server's setting, given with its hello
  // the server's settings, given with its hello
  preferences: { notifications: true, roots: [], defaultFolder: '', model: '', permissionMode: 'auto', agentNote: '', journalFolder: '', favoriteNotes: [], automataFolder: '', hooksAddress: '', copyOnSelect: false, autoPip: true, agentCursor: true, effort: '', claude: {}, timeFormat: 'auto', timestamps: false, turnDuration: true, detailedActions: false, promptSuggestions: true, reduceMotion: false, windowStyle: 'classic', threadFont: 'ui', terminalThread: false, aquarium: false, idleCompact: 0, isolate: 'busy', accountsBrowser: 'shared', keptSites: [], defaultAccount: '', accountFallback: true, automataAccount: '', autoTag: false, autoTagRule: '', gitSuggest: true, gitStyle: 'repo', gitRule: '', gitPullRule: '', gitReview: true, gitMerge: '', savedTags: [], autoTagFallback: 'suggest', sectionsByTag: true, tagColors: true, ...DEFAULT_LAYOUT_PREFERENCES, pipelineNews: true, absenceRecap: true, remoteByDefault: false, phoneAccess: false, tailscaleTrust: false, devicePermissions: DEFAULT_DEVICE_PERMISSIONS, pushDetail: DEFAULT_PUSH_DETAIL, automataPaused: false, runPermissionMinutes: 10, ...DEFAULT_WORKER_PREFERENCES, providerFallback: false, providerFallbackOrder: providerOrder({}), imageAgent: 'off', imageRelay: true, ...CACHE_PREFERENCES, ...DEFAULT_APP_PREFERENCES },
  onboarded: true,
  language: initialLanguage,
  rootsLocked: false,
  workerStatus: {},
  catalogFound: [],
  workerDetails: {},
  needsNode: [],
  limitQuestions: [],
  claudeDefaults: { current: {}, outputStyles: [] },
  claudeUpdate: null,
  agentPrograms: {},
  agentUpdates: {},
  claudeAccount: null,
  accounts: [],
  appUpdate: null,
  rootSuggestions: null,
  otherApps: null,
  setupGit: undefined,
  setupChecks: 0,
  terminals: [],
  forges: null,
  // a window out stays quiet: Snowkite's page rings already
  sound: !outTarget && readPreference('sound', true),
  paletteOpen: false,
  projectSearch: null,
  usageOpen: false,
  paletteQuery: '',
  trustRequest: null,
  searchOpen: false,
  searchSeed: '',
  newSession: null,
  newSessionSection: null,
  namingSection: null,
  pageTabs: outTarget ? [] : parsePageTabs(readPreference('pageTabs', [])),
  showPageTab: (tab) => {
    const s = get(), mod = modOfTab(tab);
    if (mod !== null) s.openModPage(mod);
    else if (tab === 'pipelines') s.openTeams(true);
    else if (tab === 'automata') s.openAutomata(true);
    else if (tab === 'dashboards') s.setView('dashboards');
    else s.openAddons(tab as AddonsPage);
  },
  closePageTab: (tab) => {
    const s = get(), next = pageTabAfter(s.pageTabs, tab), shown = pageTabOf(s) === tab;
    if (shown && next && !s.selectedId) s.showPageTab(next);
    else if (shown) s.showSessions();
    set({ pageTabs: get().pageTabs.filter((each) => each !== tab) });
  },
  showSessions: () => { if (selectSessionsCovered(get())) get().setView('focus'); },
  listHidden: readPreference<boolean>('listHidden', false),
  hideList: (hidden) => { writePreference('listHidden', hidden); set({ listHidden: hidden }); },
  launcherOpen: false,
  toasts: [],
  shownToasts: [],
  serverLogs: null,
  awaitingNew: false,
  machineStart: null,
  returned: {},
  takeBack: (sessionId) => set((s) => {
    const { [sessionId]: _taken, ...returned } = s.returned;
    return { returned };
  }),
  madeHere: null,
  installHere: null,
  modsInstalling: [],
  modsInMaking: [],
  teamWriters: {},
  agentDraft: null,
  teamRevisions: {},
  seen: readPreference<SeenSequences>('seen', {}),
  send: () => false,

  toast: (kind, text, fromServer = false) => {
    const id = ++toastId;
    set((s) => ({ toasts: [...s.toasts.filter((toast) => toast.kind !== kind || toast.text !== text), { id, kind, text }].slice(-4), ...(fromServer ? {} : { shownToasts: keepToast(s.shownToasts, kind === 'error' ? 'error' : 'info', text, Date.now()) }) }));
    setTimeout(() => get().dismissToast(id), kind === 'error' ? 8000 : 4500);
  },
  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((toast) => toast.id !== id) })),

  clearLogs: () => {
    // only once the server has the order: otherwise both lists stay as they are
    if (get().send({ t: 'clearLogs' })) set({ shownToasts: [], serverLogs: [] });
  },

  receive: (message) => {
    if (message.t !== 'machine' && message.machine !== undefined) { heardFrom(message.machine, message); return; }
    const s = get();
    switch (message.t) {
      case 'hello': {
        const machines = unheard(listed(message.machines ?? [], s.machines));
        // the sessions of each machine: as this computer's server last knew them, else as the page still has them
        const theirs = (message.machines ?? []).flatMap((machine) => {
          if (isShut(machine)) return [];
          return machine.sessions.length ? machine.sessions : Object.values(s.sessions).filter((session) => session.machine === machine.id);
        });
        const sessions = Object.fromEntries([...message.sessions, ...theirs].map((session) => [session.id, session]));
        // a machine has not spoken to this connection yet: nothing of its own is let go before it says its sessions
        const away = (id: string) => (machineOf(id) ?? '') in machines;
        const held = (id: string) => id in sessions || away(id);
        keepDrafts(held);
        keepLeftOff(held);
        const comments = useLineComments.getState();
        comments.keep(Object.keys(comments.bySession).filter(held));
        if (message.activeAt) resumeFrom(message.activeAt);
        const seenElsewhere = adoptSeen(s.seen, Object.values(sessions));
        if (seenElsewhere !== s.seen) { writePreference('seen', seenElsewhere); set({ seen: seenElsewhere }); }
        // a simulator does not outlive Snowkite: the window it floated in goes with it
        if (s.pip?.lane === SIMULATOR_LANE && !message.simulators?.[s.pip.sessionId]) get().closePip();
        // the browser's language becomes the setting until the user picks one: the server speaks it too (a device may not set it)
        if (!message.preferences.language && !message.device) s.send({ t: 'preferences', preferences: { language: languageOf(navigator.languages) } });
        set({
          device: message.device ? { id: message.device.id, name: message.device.name } : null,
          push: message.device?.push ?? null,
          scope: message.device?.scope ?? null,
          ...languageState(message.preferences),
          claude: message.claude, roots: message.roots, crew: message.crew, sessions, machines, commands: message.commands, // a server started before these existed does not send them
          folderCommands: message.folderCommands ?? {}, models: message.models ?? [], quota: message.quota,
          preferences: message.preferences, onboarded: message.onboarded, rootsLocked: message.rootsLocked, workerStatus: message.workerStatus ?? {}, workerDetails: message.workerDetails ?? {}, catalogFound: message.catalogFound ?? [], needsNode: message.needsNode ?? [], limitQuestions: message.limitQuestions ?? [], absence: message.absence ?? null, claudeDefaults: message.claudeDefaults, appUpdate: message.appUpdate,
          browsers: { ...only(s.browsers, away), ...message.browsers }, browserAvailable: message.browserAvailable ?? false, computers: message.computers ?? {}, computerSupport: message.computerSupport ?? 'notMac', simulators: message.simulators ?? {}, simulatorApps: message.simulatorApps ?? {}, simulatorLogs: {}, installedApps: {}, simulatorSettings: {}, simulatorElements: {}, simulatorSupport: message.simulatorSupport ?? 'notMac', androidSupport: message.androidSupport ?? 'noSdk', iosFolders: message.iosFolders ?? [], mods: message.mods ?? null, modCatalog: message.modCatalog ?? [], editors: message.editors ?? [],
          awaitingNew: false, partials: {}, ...keptAcrossReconnection(s, held),
        });
        // after a reconnection the windows stay; after a reload they come back as they were
        const saved = s.selectedId ? null : readLayout();
        const layout = s.selectedId ? { columns: s.columns as string[][], selectedId: s.selectedId } : saved;
        const kept = layout && { ...layout, columns: (Array.isArray(layout.columns) ? layout.columns : []).map((column) => (Array.isArray(column) ? column.filter((id) => typeof id === 'string') : [])) };
        // the windows of a machine's sessions not known yet wait for it
        const awaited = only(readAwaited(), away);
        for (const id of [...(kept?.columns.flat() ?? []), ...Object.keys(s.free.boxes)]) {
          if (!sessions[id] && away(id)) awaited[id] = s.free.boxes[id] ?? null;
        }
        writeAwaited(awaited);
        // the floating windows of sessions still there (none when the layout is gone), out of the grid
        const prune = (layout: FreeLayout): FreeLayout => {
          const boxes = Object.fromEntries(Object.entries(layout.boxes).filter(([id]) => kept && sessions[id]));
          return { boxes, order: layout.order.filter((id) => id in boxes) };
        };
        const launch = isLaunch();
        const inTabs = tabbed(s), shownBefore = new Set(kept ? [...kept.columns.flat(), ...Object.keys(s.free.boxes)] : []);
        const stays = (id: string) => (id in sessions || away(id)) && (!launch || message.preferences.restoreTabs !== false || shownBefore.has(id));
        const replaced = inTabs ? standIns([...shownBefore], s.tabs, (id) => modOfSlot(id) !== null || (id in sessions && stays(id))) : new Map<string, string>();
        const free = prune([...replaced].reduce((layout, [gone, other]) => withBoxOf(layout, gone, other), s.free));
        const floating = free;
        const keeps = (id: string) => { const mod = modOfSlot(id); return mod !== null ? s.openMods.includes(mod) : !!sessions[id] && !floating.boxes[id]; };
        if (inTabs) get().setTabs(keepTabs(s.tabs, stays));
        const waiting = get().tabs;
        const columns = (kept?.columns ?? []).map((column) => column.map((id) => replaced.get(id) ?? id).filter(keeps)).filter((column) => column.length > 0);
        set({ free });
        get().arrange(columns, floating);
        const open = get().openIds;
        // none of them is known yet (another machine's): the tabs wait for it
        if (inTabs && !open.length) get().setTabs(waiting);
        const wanted = kept?.selectedId ? replaced.get(kept.selectedId) ?? kept.selectedId : null;
        const focused = wanted && open.includes(wanted) ? wanted : open[0];
        if (focused) get().focus(focused, true);
        else set({ selectedId: null });
        // resynchronise the followed sessions: ask for what was missed while disconnected (a machine's once it speaks)
        for (const id of Object.keys(s.logs)) {
          if (sessions[id] && !machineOf(id)) s.send({ t: 'log', sessionId: id, after: s.logs[id].at(-1)?.seq ?? 0 });
        }
        reopenAwaited();
        // asked of a machine: there already, or the link that held the request went with the connection
        openAskedOf(theirs);
        giveUpStart(() => true);
        break;
      }
      case 'machine': heardSnapshot(message); break;
      case 'machineCut': {
        dropWaiting(message.id);
        const cut = s.machines[message.id];
        if (cut) set({ machines: { ...s.machines, [message.id]: { ...cut, heard: undefined } } });
        break;
      }
      case 'machines': {
        const machines = listed(message.machines, s.machines);
        const removed = new Set(Object.keys(s.machines).filter((id) => !(id in machines)));
        const shut = new Set(message.machines.filter(isShut).map((machine) => machine.id));
        set({ machines, machineLinking: message.linking });
        for (const id of Object.keys(s.machines)) if (machines[id]?.state !== 'online') dropWaiting(id);
        if (removed.size) letGo((id) => removed.has(machineOf(id) ?? ''), true);
        if (Object.keys(get().sessions).some((id) => shut.has(machineOf(id) ?? ''))) letGo((id) => shut.has(machineOf(id) ?? ''), false);
        giveUpStart((machine) => removed.has(machine) || shut.has(machine));
        break;
      }
      case 'session': {
        const previous = s.sessions;
        const seenElsewhere = adoptSeen(s.seen, [message.session]);
        if (seenElsewhere !== s.seen) writePreference('seen', seenElsewhere);
        set({ sessions: { ...previous, [message.session.id]: message.session }, seen: seenElsewhere });
        followTeamWriter(previous[message.session.id], message.session);
        const back = s.returning;
        if (back && (back.fork ? s.awaitingNew && !previous[message.session.id] && message.session.machine === awaitedOn : back.sessionId === message.session.id && message.session.rewound)) {
          const { text, attached } = back.message;
          set({ returning: null, sentBack: { sessionId: message.session.id, text }, ...(attached.length ? { returnedFiles: { ...s.returnedFiles, [message.session.id]: attached } } : {}) });
          get().fillDraft(message.session.id, text);
        }
        if (s.awaitingNew && !previous[message.session.id] && message.session.machine === awaitedOn) {
          set({ awaitingNew: false });
          openAwaited(message.session);
        }
        openAskedOf([message.session]);
        // only the window the user is in: another open one that finishes still rings and waits to be seen
        if (s.selectedId === message.session.id && isVisible() && !s.recapOpen) get().markSeen(message.session.id);
        const waiting = newlyWaiting(previous, [message.session], get().seen);
        if (s.sound) chime(waiting.filter((item) => wantsNews(item.kind, s.preferences) && concernsUser(item) && notHidden(item.session)));
        if (s.sound && s.preferences.notifyErrors && previous[message.session.id] && previous[message.session.id].state !== 'error' && message.session.state === 'error') errorChime();
        break;
      }
      case 'workerStatus': set({ workerStatus: message.workers, ...(message.details ? { workerDetails: message.details } : {}), ...(message.catalogFound ? { catalogFound: message.catalogFound } : {}), ...(message.needsNode ? { needsNode: message.needsNode } : {}) }); break;
      case 'limitQuestions': set({ limitQuestions: message.questions }); break;
      case 'absence': {
        set({ absence: message.absence });
        if (outTarget || !isVisible() || !justReturned()) break;
        const { sessions, teams, seen, triggers, preferences, onboarded, selectedId } = get();
        const recap = recapOf({ sessions, teamRuns: teams.runs, seen, triggers: triggers.triggers, runs: triggers.runs, dismissed: readPreference<string[]>('automata-dismissed', []), absence: message.absence });
        const busy = !!document.querySelector('dialog[open]') || writing(document.activeElement);
        if (!onboarded || !preferences.absenceRecap || busy || !worthOpening(recap)) { if (selectedId) get().markSeen(selectedId); break; }
        get().openRecap(true);
        break;
      }
      case 'preferences': set({ teamWriters: markDashboards(s.teamWriters, s.preferences.dashboards ?? [], message.preferences.dashboards ?? []), ...languageState(message.preferences), preferences: message.preferences, roots: message.roots, onboarded: message.onboarded, claudeDefaults: message.claudeDefaults }); break;
      case 'otherApps': set({ otherApps: message }); break;
      case 'rootSuggestions': set({ rootSuggestions: message.suggestions }); break;
      case 'setup': set((s) => ({ setupGit: message.git, setupChecks: s.setupChecks + 1, agentPrograms: message.agents ?? s.agentPrograms })); break;
      case 'agentUpdate': set((s) => ({
        agentUpdates: { ...s.agentUpdates, [message.cli]: message.update },
        ...(message.update.state === 'updated' ? { agentPrograms: { ...s.agentPrograms, [message.cli]: { updates: true, version: message.update.version } } } : {}),
      })); break;
      case 'terminals': set({ terminals: message.choices }); break;
      case 'forges': set({ forges: message.forges }); break;
      case 'tools': set({ tools: message.state }); break;
      case 'trustNeeded': if (lastCreate) set({ trustRequest: { cwd: message.cwd, code: message.code, options: lastCreate } }); break;
      case 'forgotten': letGo((id) => id === message.sessionId, true); break;
      case 'aside': {
        const { [message.sessionId]: _old, ...asides } = s.asides;
        set({ asides: message.aside ? { ...asides, [message.sessionId]: message.aside } : asides });
        break;
      }
      case 'partial': {
        set({ partials: withPartial(s.partials, message.sessionId, message.who, message.text) });
        break;
      }
      case 'ev': {
        const partials = afterEvent(s.partials, message.sessionId, message.ev);
        if (partials !== s.partials) set({ partials });
        const current = s.logs[message.sessionId];
        if (!current) break;
        const result = appendLive(current, { seq: message.seq, at: message.at, ev: message.ev }, s.earlier[message.sessionId]?.count);
        if (result.kind === 'appended') set({ logs: { ...s.logs, [message.sessionId]: result.log } });
        else if (result.kind === 'gap' && s.logLoaded[message.sessionId]) s.send({ t: 'log', sessionId: message.sessionId, after: result.after });
        break;
      }
      case 'log': {
        if (message.before === undefined) readAgent(message.sessionId, message.events);
        const current = s.logs[message.sessionId];
        if (!current) break;
        const known = s.earlier[message.sessionId];
        if (message.before !== undefined) {
          if (!known) break;
          const older = message.events.filter((event) => event.seq < (current[0]?.seq ?? 1));
          set({
            logs: { ...s.logs, [message.sessionId]: [...older, ...current] },
            earlier: { ...s.earlier, [message.sessionId]: { ...known, count: known.count + older.length, loading: false, none: older.length === 0 } },
          });
          break;
        }
        if (known?.loading) set({ earlier: { ...s.earlier, [message.sessionId]: { ...known, loading: false, none: true } } });
        set({
          logs: { ...s.logs, [message.sessionId]: mergeLog(current, message.events, known?.count) },
          logLoaded: { ...s.logLoaded, [message.sessionId]: true },
        });
        break;
      }
      case 'commands': set({ commands: message.commands }); break;
      case 'folderCommands': set({ folderCommands: { ...s.folderCommands, [message.cwd]: message.commands } }); break;
      case 'models': set({ models: message.models }); break;
      case 'directories': set({ directories: message.directories }); break;
      case 'claude': set({ claude: message.claude }); break;
      case 'claudeUpdate': set({ claudeUpdate: message.update }); break;
      case 'claudeAccount': set({ claudeAccount: message.account }); break;
      case 'accounts': set({ accounts: message.accounts }); break;
      case 'appUpdate': set({ appUpdate: message.update }); break;
      case 'git': case 'gitStale': case 'gitFiles': case 'gitDone': case 'pr': case 'prFiles': useGit.getState().receive(message); break;
      case 'rewindPreview': set({ rewindPreview: message }); break;
      case 'changes': set({ changes: { ...s.changes, [message.sessionId]: message.changes } }); break;
      case 'browser': {
        const id = browserId(message.sessionId, message.lane);
        const { [id]: _closed, ...browsers } = s.browsers;
        set({ browsers: message.browser ? { ...browsers, [id]: message.browser } : browsers });
        // a tester takes its browser to a page while it is out of sight: it floats over the office. A session's own agent
        // only lights its globe: it mostly checks the pages it writes, which is not worth a window.
        const session = s.sessions[message.sessionId];
        const testing = floatsOutOfSight(message.lane);
        const dismissed = s.pipDismissed.includes(message.sessionId) && session && isRunning(session);
        const inView = showsBrowser(s, message.sessionId);
        if (s.preferences.autoPip && testing && !s.pip && !dismissed && !inView && session && wentToPage(s.browsers[id], message.browser)) get().openPip({ sessionId: message.sessionId, lane: message.lane });
        // its browser closed: nothing left to float
        if (!message.browser && s.pip && browserId(s.pip.sessionId, s.pip.lane) === id) get().closePip();
        break;
      }
      case 'simulator': {
        const { [message.sessionId]: _gone, ...simulators } = s.simulators;
        set({ simulators: message.simulator ? { ...simulators, [message.sessionId]: message.simulator } : simulators });
        // another device, or the same one made blank: its settings are asked again
        if (message.simulator?.phase !== 'live') {
          const { [message.sessionId]: _set, ...simulatorSettings } = s.simulatorSettings;
          set({ simulatorSettings });
        }
        if (!message.simulator && s.pip?.sessionId === message.sessionId && s.pip.lane === SIMULATOR_LANE) get().closePip();
        break;
      }
      case 'simulatorApp': {
        const { [message.sessionId]: _gone, ...simulatorApps } = s.simulatorApps;
        if (message.app) { set({ simulatorApps: { ...simulatorApps, [message.sessionId]: message.app } }); break; }
        const { [message.sessionId]: _log, ...simulatorLogs } = s.simulatorLogs;
        const { [message.sessionId]: _apps, ...installedApps } = s.installedApps;
        set({ simulatorApps, simulatorLogs, installedApps });
        break;
      }
      case 'simulatorLog': set({ simulatorLogs: { ...s.simulatorLogs, [message.sessionId]: mergeLogs(message.cleared ? [] : s.simulatorLogs[message.sessionId] ?? [], message.entries) } }); break;
      case 'simulatorElements': set({ simulatorElements: { ...s.simulatorElements, [message.sessionId]: { udid: message.udid, elements: message.elements } } }); break;
      case 'simulatorSettings': set({ simulatorSettings: { ...s.simulatorSettings, [message.sessionId]: message.settings } }); break;
      case 'installedApps': set({ installedApps: { ...s.installedApps, [message.sessionId]: message.apps } }); break;
      case 'simulatorDevices': set({ simulatorDevices: message.devices }); break;
      case 'simulatorSupport': set({ simulatorSupport: message.support }); break;
      case 'androidSupport': set({ androidSupport: message.support }); break;
      case 'iosFolders': set({ iosFolders: message.folders }); break;
      case 'computerApps': set({ computerApps: message.apps }); break;
      case 'computer': {
        const computers = { ...s.computers };
        if (message.computer) computers[message.sessionId] = message.computer;
        else delete computers[message.sessionId];
        set({ computers });
        break;
      }
      case 'inspection': {
        const { inspection } = message;
        const answer: Inspections = inspection.view === 'mcp' ? { mcp: inspection.servers } : inspection.view === 'context' ? { context: inspection.usage } : { usage: inspection.report };
        set({ inspections: { ...s.inspections, [message.sessionId]: { ...s.inspections[message.sessionId], ...answer } } });
        break;
      }
      case 'conversations': set({ conversations: { cwd: message.cwd, query: message.query ?? '', everywhere: message.everywhere ?? false, list: message.conversations } }); break;
      case 'startPoints': set({ startPoints: { ...s.startPoints, [message.cwd]: message.points } }); break;
      case 'folderInfo': set({ folderRepos: { ...s.folderRepos, [message.cwd]: message.repo } }); break;
      case 'branches': set({ branchLists: { ...s.branchLists, [message.cwd]: branchList(message) } }); break;
      case 'crew': set({ crew: message.crew }); break;
      case 'agents': set({ agents: message.agents }); break;
      case 'quota': set({ quota: message.quota }); break;
      case 'notes': set({ notes: { folder: message.folder, files: message.files } }); break;
      case 'note': set({ lastNote: { note: message.note, outcome: message.outcome } }); break;
      case 'noteMatches': set({ noteMatches: { query: message.query, matches: message.matches } }); break;
      case 'automata': set({ automata: message.state }); break;
      case 'triggers': set({ triggers: { ...message.state, deleted: message.state.deleted ?? [], history: message.state.history ?? {} } }); break;
      case 'teams': {
        keepRunDrafts(message.state.runs.map((run) => run.id));
        keepRunsLeftOff(message.state.runs.map((run) => run.id));
        const before = new Set(get().teams.runs.map((run) => run.id));
        const changed = changedElsewhere(s.teams.teams, message.state.teams, sentTeams);
        const teamRevisions = { ...s.teamRevisions };
        for (const id of changed) teamRevisions[id] = (teamRevisions[id] ?? 0) + 1;
        set({ teams: message.state, ...(changed.length ? { teamRevisions, teamWriters: markChanged(s.teamWriters, changed) } : {}) });
        const launching = get().launching;
        const launched = launching ? message.state.runs.find((run) => run.teamId === launching && !before.has(run.id)) : undefined;
        if (launched) { set({ launching: null }); if (launched.leadSessionId && !launched.ended) { set({ launcherOpen: false }); if (tabbed(get())) get().openTab(launched.leadSessionId, true); else get().select(launched.leadSessionId); } }
        break;
      }
      case 'teamError': {
        const launching = get().launching;
        if (launching) { set({ launching: null }); get().openTeams(true, launching); }
        set({ teamError: message.error });
        break;
      }
      case 'devices': set({ devices: message.state }); break;
      case 'places': set({ places: message }); break;
      case 'deviceScope': set({ scope: message.scope }); break;
      case 'push': if (s.push) set({ push: { ...s.push, on: message.on } }); break;
      case 'keys': set({ keys: message.state }); break;
      case 'memory': set({ memory: { projects: message.projects, project: message.project, notes: message.notes } }); break;
      case 'memoryNote': set({ memoryNote: { project: message.project, name: message.name, text: message.text } }); break;
      case 'triggerError': set({ triggerError: message.error as TriggerError }); break;
      case 'agentRoles': set({ agentRoles: { cwd: message.cwd, roles: message.roles } }); break;
      case 'automatonLog': set({ automatonLogs: { ...s.automatonLogs, [message.runId]: { events: message.events, truncated: message.truncated } } }); break;
      // a run's events only count once its thread was read: they follow it
      case 'automatonEvents': {
        const log = s.automatonLogs[message.runId];
        if (log) set({ automatonLogs: { ...s.automatonLogs, [message.runId]: appendRunEvents(log, message.events) } });
        break;
      }
      // an answer to an older query, overtaken by the one typed since, is dropped
      case 'searchResults': if (message.id === searchId) set({ searchResults: { id: message.id, query: message.query, hits: message.hits } }); break;
      case 'paths': heardPaths(message.id, message.query, message.paths); break;
      case 'costs': set({ costs: message.report }); break;
      case 'mods': {
        const ready = message.mods.filter((mod) => !mod.draft && s.modsInMaking.includes(mod.id));
        const gone = s.modsInMaking.filter((id) => !message.mods.some((mod) => mod.id === id));
        const installed = s.installHere ? message.mods.find((mod) => mod.catalog?.id === s.installHere) : undefined;
        set({ mods: message.mods, modsInstalling: s.modsInstalling.filter((id) => !message.mods.some((mod) => mod.catalog?.id === id)), ...(installed ? { installHere: null, madeHere: installed.id } : {}), ...(ready.length || gone.length ? { modsInMaking: s.modsInMaking.filter((id) => !gone.includes(id) && !ready.some((mod) => mod.id === id)) } : {}) });
        const beside = s.besideOf && message.mods.find((mod) => mod.catalog?.id === s.besideOf?.entry && !s.besideOf?.known.includes(mod.id));
        if (s.besideOf && beside) {
          const { id } = s.besideOf, { openModPage, closeMod, openMod } = get();
          set({ besideOf: null });
          openModPage(null);
          if (!get().columns.flat().includes(modSlot(id))) { closeMod(id); openMod(id); }
          openMod(beside.id);
        }
        const made = ready.find((mod) => mod.banner);
        if (made && s.bannerStudio !== made.id) set({ bannerReady: made.id });
        for (const mod of ready) if (!mod.banner || (s.settingsOpen && s.bannerStudio !== mod.id)) s.toast('success', t.mods.ready(mod.name));
        break;
      }
      case 'modCreated':
        if (s.modsAsked) set({ modsAsked: s.modsAsked - 1, modsInMaking: [...s.modsInMaking, message.id], ...(s.bannerStudio === STUDIO_SENT ? { bannerStudio: message.id } : {}) });
        else get().openMod(message.id);
        break;
      case 'modEnv': heardModEnv(message.id, message.env); break;
      case 'modAnswer': heardModAnswer(message.call, message.answer); break;
      case 'modStore': heardModStore(message.id, message.name, message.value); break;
      case 'toast':
        if (message.kind === 'error' && s.bannerStudio === STUDIO_SENT) set({ bannerStudio: STUDIO_ASK, modsAsked: 0 });
        s.toast(message.kind, message.text, true);
        if (message.kind === 'error') set({ awaitingNew: false, returning: null, modsInstalling: [], modsAsked: 0, besideOf: null, teamWriters: withoutPending(s.teamWriters) });
        if (message.ref && message.ref === s.machineStart?.ref) set({ machineStart: null });
        giveBack(message.back);
        break;
      // emptied from a page (this one or another): this page's own toasts go too
      case 'logs': set({ serverLogs: message.entries, ...(message.cleared ? { shownToasts: [] } : {}) }); break;
      // once Settings > Logs asked for the list: before, the list it asks for will hold this line
      case 'logEntry': if (s.serverLogs) set({ serverLogs: [...s.serverLogs, message.entry].slice(-MAX_SERVER_LOG) }); break;
    }
  },

  select: (sessionId) => {
        // the other sessions close, docked or floating; the docked mods stay
    const s = get(), mods = modsOnly(s.columns);
    if (sessionId && tabbed(s)) s.setTabs(gathered(s.tabs, sessionId, s.selectedId));
    set({ free: { boxes: {}, order: [] }, zoomedId: null });
    get().arrange(sessionId ? (addTo(mods, sessionId, maxColumnsHere(), TILING) ?? [[sessionId]]) : mods, { boxes: {}, order: [] });
    if (sessionId) get().focus(sessionId);
    else set({ selectedId: null, searchOpen: false, panelView: 'thread' });
  },

  clearDesk: () => {
    const s = get();
    set({ zoomedId: null });
    for (const id of modsIn(s.columns)) s.closeMod(id);
    get().arrange([]);
    const open = get().openIds;
    if (open.length) get().focus(open.at(-1)!);
    else set({ selectedId: null, searchOpen: false, panelView: 'thread' });
  },

  show: (sessionId) => {
    if (get().recapOpen || get().modPage || get().addons) get().setView('focus');
    const s = get();
    if (s.outKeys.includes(outKey({ kind: 'session', sessionId }))) { s.popOut({ kind: 'session', sessionId }); return; }
    sessionId = roomOf(s, sessionId);
    if (tabbed(s)) { s.openTab(sessionId); return; }
    if (s.openIds.includes(sessionId)) { if (s.zoomedId && s.zoomedId !== sessionId) s.zoom(null); s.focus(sessionId); return; }
    const beside = s.selectedId && addTo(s.columns, sessionId, maxColumnsHere(), TILING);
    if (beside) { set({ zoomedId: null }); s.arrange(beside); s.focus(sessionId); return; }
    // no room left: it takes the place of the window in use, or of the first docked session when that one floats
    const replaced = s.selectedId && s.columns.flat().includes(s.selectedId) ? s.selectedId : sessionsIn(s.columns)[0];
    if (s.openIds.length < 2 || !replaced) { s.select(sessionId); return; }
    set({ zoomedId: null });
    s.arrange(replaceIn(s.columns, replaced, sessionId));
    s.focus(sessionId);
  },

  showAlone: (sessionId) => {
    if (get().recapOpen || get().modPage) get().setView('focus');
    const s = get();
    if (s.outKeys.includes(outKey({ kind: 'session', sessionId }))) { s.popOut({ kind: 'session', sessionId }); return; }
    const runId = s.sessions[sessionId]?.team?.runId;
    if (runId) set({ teamView: { ...s.teamView, [runId]: 'salon' } });
    s.select(roomOf(get(), sessionId));
  },

  toggleOpen: (sessionId) => {
    const s = get();
    if (s.outKeys.includes(outKey({ kind: 'session', sessionId }))) { s.popOut({ kind: 'session', sessionId }); return; }
    if (!s.selectedId) { s.select(sessionId); return; }
    if (tabbed(s)) {
      const id = tabFor(s.tabs, s.sessions, sessionId);
      const apartNow = standingApart(s, id);
      if (!apartNow) { s.openTab(id, true); return; }
      const { columns: beside, next } = apartNow;
      s.setTabs(apart(s.tabs, id));
      set({ zoomedId: null, launcherOpen: false });
      s.arrange(beside, next ? withBoxOf(s.free, id, next) : s.free);
      s.focus(id);
      return;
    }
        if (s.openIds.includes(sessionId)) {
      if (s.openIds.length > 1) s.closeOpen(sessionId);
      return;
    }
    const columns = addTo(s.columns, sessionId, maxColumnsHere(), TILING);
    if (!columns) return;
    set({ zoomedId: null });
    s.arrange(columns);
    s.focus(sessionId);
  },

  setTabs: (next) => {
    const s = get(), tabs = pagesKept(next, s.tabs, (group) => tabsInOrder(s, group).flatMap(({ ids }) => ids));
    if (tabs === s.tabs) return;
    set({ tabs });
    writePreference('tabs', tabs);
  },

  openTab: (sessionId, stays = false) => {
    const s = get();
    const id = tabFor(s.tabs, s.sessions, sessionId);
    const group = groupOf(s.tabs, id);
    const here = group ? shownIn(group, s.openIds) : (s.selectedId && s.openIds.includes(s.selectedId) ? s.selectedId : s.openIds[0]);
    s.setTabs(stays && !group ? reopened(s.tabs, id, here ?? null) : withTab(s.tabs, id, here ?? null, !stays));
    set({ launcherOpen: false });
    if (s.zoomedId && s.zoomedId !== here) s.zoom(null);
    if (here === id) s.focus(id);
    else if (here) swapWindow(here, id, true);
    else { s.arrange(addTo(s.columns, id, maxColumnsHere(), TILING) ?? [[id]]); s.focus(id); }
  },

  keepTab: (key) => {
    const { tabs, sessions, setTabs } = get();
    if (!tabs.on || !tabs.previews.length) return;
    const id = tabs.previews.find((each) => each === key || (sessions[each]?.team && runDraft(sessions[each].team.runId) === key));
    if (id) setTabs(fixed(tabs, id));
  },

  closeTabs: (sessionIds) => {
    get().setTabs(withoutTabs(get().tabs, sessionIds.filter((id) => !get().openIds.includes(id)).reverse()));
    for (const id of sessionIds.filter((each) => get().openIds.includes(each))) get().closeOpen(id);
  },

  moveTab: (sessionId, into, before) => {
    const s = get();
    const from = groupOf(s.tabs, sessionId), to = groupOf(s.tabs, into);
    if (!from || !to) return;
    const target = shownIn(to, s.openIds);
    if (from === to || !target) { s.setTabs(movedTab(s.tabs, sessionId, into, before)); return; }
    const next = s.openIds.includes(sessionId) ? neighbour(tabsInOrder(s, from).flatMap(({ ids }) => ids), sessionId) : null;
    const left = !s.openIds.includes(sessionId) ? { columns: s.columns, free: s.free }
      : next ? { columns: replaceIn(s.columns, sessionId, next), free: withBoxOf(s.free, sessionId, next) }
      : { columns: removeFrom(s.columns, sessionId, TILING), free: withoutWindow(s.free, sessionId) };
    s.setTabs(movedTab(s.tabs, sessionId, into, before));
    set({ zoomedId: null });
    s.arrange(replaceIn(left.columns, target, sessionId), withBoxOf(left.free, target, sessionId));
    s.focus(sessionId);
  },

  carryTab: (tab, bar, asked) => {
    const s = get(), before = tabLanding(s, tab, bar, asked);
    if (before === undefined) return;
    const line = carried(lineOf(s, bar), tab, before);
    if (s.pageTabs.includes(tab)) {
      const { [tab]: _left, ...others } = s.tabs.pages;
      const beside = before === null ? undefined : s.tabs.pages[before];
      s.setTabs({ ...s.tabs, pages: bar !== null ? pagesBefore(line, s.pageTabs) : beside ? { ...others, [tab]: beside } : others });
      set({ pageTabs: line.filter((id) => s.pageTabs.includes(id)) });
      return;
    }
    if (bar === null) return;
    s.moveTab(tab, bar, nextInGroup(s, line, tab, bar));
    if (tabsOnTop(get())) get().setTabs({ ...get().tabs, pages: pagesBefore(line, s.pageTabs) });
  },

  applyLayout: () => {
    const s = get();
    const { sessionLayout } = s.preferences;
    const on = sessionLayout === 'tabs';
    // a server older than the tabs sends no layout: what this browser has stays
    if (!sessionLayout || on === s.tabs.on) return;
    if (on) {
      s.setTabs({ ...s.tabs, on, previews: [], groups: s.openIds.length ? [[...s.openIds]] : [] });
      if (s.openIds.length && tabbed(get())) s.select(s.selectedId ?? s.openIds[0]);
      return;
    }
    const hidden = recentTabs(s.tabs, s.openIds, s.tabs.groups.flat().length).filter((id) => s.sessions[id]);
    const room = s.openIds.length && canArrange() ? Math.max(0, maxColumnsHere() - s.columns.length) : 0;
    const back = hidden.slice(0, room);
    s.setTabs(setAside(s.tabs, [...s.openIds, ...back]));
    if (back.length) s.arrange([...s.columns, ...back.map((id) => [id])]);
  },

  closeQuietTabs: () => {
    const s = get();
    const drafted = draftedKeys();
    if (s.tabs.on) s.setTabs(withoutTabs(s.tabs, quietTabs(s.tabs, s.openIds, s.preferences.quietTabs ?? 0, Date.now(), (id) => isCalm(s, id, drafted))));
  },

  showNextWaiting: (leftovers = true) => {
    const s = get();
    const covered = selectSessionsCovered(s);
    const inSight = covered ? null : roomKey(s, s.selectedId);
    const after = (waiting: readonly SessionInfo[]) => {
      const at = waiting.findIndex((session) => roomKey(s, session.id) === inSight);
      return [...waiting.slice(at + 1), ...waiting.slice(0, Math.max(0, at))][0];
    };
    const next = after(userQueue(Object.values(s.sessions), s.teams.runs, s.seen).map(({ session }) => session)) ?? (leftovers ? after(leftToFinish(s)) : undefined);
    if (!next) return false;
    if (covered) s.setView('focus');
    s.show(next.id);
    return true;
  },

  showLastTab: () => {
    const s = get();
    const last = tabbed(s) ? recentTabs(s.tabs, s.selectedId ? [s.selectedId] : [], s.tabs.groups.flat().length).find((id) => s.sessions[id]) : undefined;
    if (!last) return false;
    if (selectSessionsCovered(s)) s.setView('focus');
    s.show(last);
    return true;
  },

  zoom: (sessionId) => set({ zoomedId: sessionId && get().openIds.length > 1 ? sessionId : null }),

  focus: (sessionId, restored = false) => {
    const s = get();
    if (sessionId !== s.selectedId) {
      const { [sessionId]: kept, ...others } = s.keptViews;
      const keptViews = s.selectedId && isKept(s.panelView) ? { ...others, [s.selectedId]: s.panelView } : others;
      set({ selectedId: sessionId, searchOpen: false, panelView: kept ?? 'thread', keptViews });
    }
    const { tabs } = get();
    if (tabs.on && groupOf(tabs, sessionId) && (sessionId !== s.selectedId || !tabs.visited[sessionId])) s.setTabs(visitedNow(tabs, sessionId, Date.now()));
    s.markSeen(sessionId, !restored);
    writeLayout(get().columns, sessionId);
    s.follow(sessionId);
  },

  follow: (sessionId) => {
    const s = get();
    if (s.logs[sessionId]) return;
    const { [sessionId]: _, ...earlier } = s.earlier;
    set({ logs: { ...s.logs, [sessionId]: [] }, logLoaded: { ...s.logLoaded, [sessionId]: false }, earlier });
    s.send({ t: 'log', sessionId, after: 0 });
  },

  closeOpen: (sessionId) => {
    const s = get();
    const group = tabbed(s) ? groupOf(s.tabs, sessionId) : undefined;
    if (!group) { s.closeWindow(sessionId); return; }
    const shown = s.openIds.includes(sessionId);
    const next = shown ? neighbour(tabsInOrder(s, group).flatMap(({ ids }) => ids), sessionId) : null;
    s.setTabs(withoutTabs(s.tabs, [sessionId]));
    if (!shown) return;
    if (!next) { s.closeWindow(sessionId); return; }
    swapWindow(sessionId, next, s.selectedId === sessionId);
    const { [sessionId]: _closed, ...keptViews } = get().keptViews;
    set({ keptViews });
  },

  closeWindow: (sessionId) => {
    const s = get();
    const docked = modsOnly(s.columns).length ? s.columns.map((column) => column.filter((id) => modOfSlot(id) === null)).filter((column) => column.length > 0) : s.columns;
    const next = s.selectedId === sessionId
      ? ((sessionsIn(docked).includes(sessionId) ? nextFocus(docked, sessionId) : null) ?? s.openIds.filter((id) => id !== sessionId).at(-1) ?? null)
      : s.selectedId;
    set({ free: withoutWindow(s.free, sessionId) });
    s.arrange(removeFrom(s.columns, sessionId, TILING), get().free);
    if (next) s.focus(next);
    else s.select(null);
    const { [sessionId]: _closed, ...keptViews } = get().keptViews;
    set({ keptViews });
  },

  arrange: (columns, free) => {
    const floating = free ?? get().free;
    const openIds = openSessions(columns, floating), before = get().openIds;
    set((state) => ({
      gridSizes: keepSizes(state.columns, columns, state.gridSizes),
      free: floating,
      columns, openIds, zoomedId: state.zoomedId && openIds.includes(state.zoomedId) && openIds.length > 1 ? state.zoomedId : null,
      launcherOpen: state.launcherOpen && columns.length > 0,
    }));
    if (tabbed(get())) get().setTabs(tabsOnceShown(get(), before));
    if (get().tabs.on) get().setTabs(leftNow(get().tabs, before.filter((id) => !openIds.includes(id)), Date.now()));
    writeLayout(columns, get().selectedId);
    writeWindows(get());
    for (const sessionId of openIds) get().follow(sessionId);
    const s = get();
    const kept = s.selectedId ? [...openIds, s.selectedId] : openIds;
    const followed = releaseLogs({ logs: s.logs, logLoaded: s.logLoaded, closedLogIds: s.closedLogIds }, [...kept, ...recentTabs(s.tabs, kept, RECENT_TABS)]);
    const staleChanges = Object.keys(s.changes).some((id) => !kept.includes(id));
    if (followed.logs === s.logs && followed.logLoaded === s.logLoaded && followed.closedLogIds === s.closedLogIds && !staleChanges) return;
    set({ ...followed, changes: staleChanges ? Object.fromEntries(Object.entries(s.changes).filter(([id]) => kept.includes(id))) : s.changes });
  },

  moveWindow: (id, to) => {
    const s = get();
    s.arrange(moveIn(s.columns, id, to, maxColumnsHere(), TILING));
  },

  resizeGrid: (sizes) => {
    set({ gridSizes: sizes });
    writeWindows(get());
  },

  placeWindow: (sessionId, box) => {
    const s = get();
    const placed = float(s.columns, s.free, sessionId, box, TILING);
    s.arrange(placed.columns, placed.free);
  },

  dockWindow: (id, to) => {
    const s = get();
    const columns = dock(s.columns, id, to, maxColumnsHere(), TILING);
    if (!columns) return false;
    s.arrange(columns, unfloat(s.free, id));
    return true;
  },

  undockMod: (id) => {
    const s = get();
    if (s.columns.flat().includes(modSlot(id))) s.arrange(removeFrom(s.columns, modSlot(id), TILING));
  },

  tidyWindows: () => {
    const s = get();
    const docked = new Set(modsIn(s.columns));
    const outKeys = new Set(s.outKeys);
    const floatingMods = s.openMods.filter((id) => !docked.has(id) && !outKeys.has(outKey({ kind: 'mod', modId: id })) && s.mods?.some((mod) => mod.id === id)).map(modSlot);
    const tidied = tidyAll(s.columns, s.free, floatingMods, maxColumnsHere(), TILING);
    set({ zoomedId: null });
    s.arrange(tidied.columns, tidied.free);
  },

  raiseWindow: (sessionId) => {
    const { boxes, order } = get().free;
    if (order.at(-1) === sessionId || !boxes[sessionId]) return;
    set({ free: { boxes, order: [...order.filter((id) => id !== sessionId), sessionId] } });
    writeWindows(get());
  },


  fitOpen: () => {
    const s = get();
    const max = maxColumnsHere(), tiling = TILING;
    const fitted = fitColumns(s.columns, max, tiling);
    // in tabs a session stays shown: the mods make room for it
    const columns = tabbed(s) && sessionsIn(s.columns).length && !sessionsIn(fitted).length ? fitColumns([sessionsIn(s.columns), modsIn(s.columns).map(modSlot)], max, tiling) : fitted;
    if (tabbed(s) && !s.openIds.length) {
      const last = recentTabs(s.tabs, [], s.tabs.groups.flat().length).find((id) => s.sessions[id]);
      if (last) s.openTab(last);
      return;
    }
    if (tabbed(s)) {
      s.setTabs(tabsOnceShown(s, s.openIds));
      if (JSON.stringify(columns) === JSON.stringify(s.columns)) return;
      s.arrange(columns);
      const { selectedId, openIds } = get();
      if (openIds.length && (!selectedId || !openIds.includes(selectedId))) s.focus(openIds[0]);
      return;
    }
    if (JSON.stringify(columns) === JSON.stringify(s.columns)) return;
    // the sessions with no room left close; the mods float instead
    for (const id of sessionsIn(s.columns).filter((id) => !columns.flat().includes(id))) s.closeOpen(id);
    get().arrange(fitColumns(get().columns, max, tiling));
  },

  showPanel: (view) => {
    const s = get();
    set({ panelView: view });
    if (s.selectedId && view !== 'thread' && view !== 'changes' && view !== 'browser' && view !== 'simulator' && view !== 'computer' && view !== 'files' && view !== 'pages' && view !== 'flow') s.inspect(s.selectedId, view);
  },

  inspect: (sessionId, view) => {
    const s = get();
    if (!providerCan(s.sessions[sessionId]?.provider, 'views')) return false;
    return s.send({ t: 'inspect', sessionId, view });
  },

  openSecrets: (sessionId, name = '') => set({ secretsOpen: sessionId ? { sessionId, name } : null }),

  showBrowserLane: (sessionId, lane) => set({ browserLanes: { ...get().browserLanes, [sessionId]: lane } }),

  shownPages: {},
  showPage: (sessionId, url) => {
    set({ shownPages: { ...get().shownPages, [sessionId]: url } });
    if (get().selectedId === sessionId) get().showPanel('pages');
  },

  openModSettings: (id) => {
    if (id && get().view !== 'dashboards') get().openAddons('mods');
    set({ modSettings: id });
  },
  openModConnect: (id) => set({ modConnecting: id }),
  connectMod: (id, env) => {
    const s = get();
    if (!s.send({ t: 'connectMod', id, env })) return false;
    set({ modConnections: s.modConnections + 1 });
    return true;
  },
  giveConnection: (id, connection) => {
    const s = get();
    if (!s.send({ t: 'connectMod', id, connection })) return false;
    set({ modConnections: s.modConnections + 1 });
    return true;
  },
  disconnectMod: (id) => { get().send({ t: 'disconnectMod', id }); },

  configureMod: (id, settings) => { get().send({ t: 'configureMod', id, settings }); },

  openMod: (id) => {
    if (get().outKeys.includes(outKey({ kind: 'mod', modId: id }))) { get().popOut({ kind: 'mod', modId: id }); return; }
    if (get().modPage && get().modPage !== id) get().openModPage(null);
    const s = get(), opening = !s.openMods.includes(id);
    const openMods = [...s.openMods.filter((each) => each !== id), id];
    set({ openMods });
    writePreference('mods-open', openMods);
    if (!opening || s.columns.flat().includes(modSlot(id))) return;
    const columns = addTo(s.columns, modSlot(id), maxColumnsHere(), TILING);
    if (!columns) return;
    if (s.view !== 'focus') s.setView('focus');
    set({ zoomedId: null });
    get().arrange(columns);
  },

  closeMod: (id) => {
    if (get().modPage === id) { set({ modPage: null }); writePreference('mod-page', null); }
    const openMods = get().openMods.filter((each) => each !== id);
    set({ openMods });
    writePreference('mods-open', openMods);
    get().undockMod(id);
  },


  placedHere: () => set({ madeHere: null }),

  fillDraft: (sessionId, text) => {
    const typed = readDraft(sessionId).trimEnd();
    writeDraft(sessionId, typed && text ? `${typed}\n\n${text}` : typed || text);
    set((s) => ({ filledDrafts: { ...s.filledDrafts, [sessionId]: (s.filledDrafts[sessionId] ?? 0) + 1 } }));
  },

  deleteMod: (id) => {
    get().closeMod(id);
    get().send({ t: 'deleteMod', id });
  },

  installMod: (entry, here = false) => {
    if (get().send({ t: 'installMod', entry })) set((s) => ({ modsInstalling: [...s.modsInstalling, entry], ...(here ? { installHere: entry } : {}) }));
  },
  besideOf: null,
  installBeside: (id) => {
    const mods = get().mods ?? [], entry = mods.find((mod) => mod.id === id)?.catalog?.id;
    if (entry && get().send({ t: 'installMod', entry, another: true })) set({ besideOf: { id, entry, known: mods.map((mod) => mod.id) } });
  },
  installAnother: (entry) => { get().send({ t: 'installMod', entry, another: true }); },
  updateMod: (id) => { get().send({ t: 'updateMod', id }); },

  editMod: (id) => {
    const s = get();
    const mod = s.mods?.find((each) => each.id === id);
    if (!mod) return;
    s.setView('focus');
    const session = Object.values(s.sessions).find((each) => !each.machine && each.cwd === mod.folder);
    if (session) s.show(session.id);
    else s.createSession({ cwd: mod.folder, model: (s.preferences.defaultProvider ?? 'claude') === 'claude' ? s.preferences.model || undefined : undefined, permissionMode: s.preferences.permissionMode });
  },

  openPip: (target) => {
    const s = get();
    // out in a window of its own already, where it shows
    if (s.outKeys.includes(outKey({ kind: 'browser', ...target }))) return;
    const { [target.sessionId]: _floated, ...keptViews } = s.keptViews;
    set({ pip: target, pipDismissed: s.pipDismissed.filter((id) => id !== target.sessionId), keptViews, ...(s.selectedId === target.sessionId && s.panelView === viewOfLane(target.lane) ? { panelView: 'thread' } : {}) });
    writePreference('pip', target);
  },

  closePip: () => {
    set({ pip: null });
    writePreference('pip', null);
  },

  dismissPip: () => {
    const { pip, pipDismissed } = get();
    if (pip && pip.lane !== SIMULATOR_LANE) set({ pipDismissed: [...pipDismissed.filter((id) => id !== pip.sessionId), pip.sessionId] });
    get().closePip();
  },

  dockPip: () => {
    const s = get();
    if (!s.pip) return;
    const { sessionId, lane } = s.pip;
    s.closePip();
    if (!s.sessions[sessionId]) return;
    s.show(sessionId);
    if (lane !== SIMULATOR_LANE) s.showBrowserLane(sessionId, lane);
    get().showPanel(viewOfLane(lane));
  },

  popOut: (target) => {
    const mod = target.kind === 'mod' ? get().mods?.find((each) => each.id === target.modId) : undefined;
    openOut(target, outSize(target, mod));
  },

  noteOut: (key, out) => {
    const s = get();
    const outKeys = s.outKeys.filter((each) => each !== key);
    set({ outKeys: out ? [...outKeys, key] : outKeys });
    const target = parseOut(key);
    if (!out || !target) return;
    // it leaves this page once its window is there (a popup a browser blocks takes nothing away)
    if (target.kind === 'session' && s.openIds.includes(target.sessionId)) s.closeOpen(target.sessionId);
    if (target.kind === 'mod' && s.openMods.includes(target.modId)) s.closeMod(target.modId);
    if (target.kind === 'browser' && s.pip?.sessionId === target.sessionId && s.pip.lane === target.lane) s.closePip();
  },

  putBack: (target) => {
    const s = get();
    set({ outKeys: s.outKeys.filter((each) => each !== outKey(target)) });
    if (target.kind === 'session' && s.sessions[target.sessionId]) s.show(target.sessionId);
    if (target.kind === 'mod') s.openMod(target.modId);
    if (target.kind === 'browser' && s.sessions[target.sessionId]) s.openPip({ sessionId: target.sessionId, lane: target.lane });
  },

  markSeen: (sessionId, opened = false) => {
    const s = get();
    const session = s.sessions[sessionId];
    if (!userHere() || !session) return;
    if (session.unread ? !opened : (s.seen[sessionId] ?? 0) >= session.lastSeq) return;
    const seen = { ...s.seen, [sessionId]: session.lastSeq };
    writePreference('seen', seen);
    set({ seen });
    // the user's other screens count it as seen too (SessionInfo.seenSeq)
    if (session.unread || (session.seenSeq ?? 0) < session.lastSeq) s.send({ t: 'seen', sessionId, seq: session.lastSeq });
  },

  setProject: (project) => {
    writePreference('project', project);
    set({ project });
  },

  setView: (view) => {
    const s = get();
    if (s.recapOpen) set({ recapOpen: false, recapBack: null });
    if (s.automataOpen) set({ automataOpen: false });
    if (s.teamsOpen) set({ teamsOpen: false });
    if (s.addons || s.modSettings) set({ addons: null, modSettings: null });
    if (s.modPage) s.openModPage(null);
    writePreference('view', view);
    if (view !== 'focus') set({ launcherOpen: false });
    set({ view });
  },

  toggleSound: () => {
    const sound = !get().sound;
    writePreference('sound', sound);
    set({ sound });
    if (sound) sampleChime();
  },
  // the server keeps the setting and tells every tab (see the 'preferences' message)
  toggleNotifications: () => { get().send({ t: 'preferences', preferences: { notifications: !get().preferences.notifications } }); },
  setPreferences: (changes) => get().send({ t: 'preferences', preferences: changes }),

  openPalette: (open, query = '') => set({ paletteOpen: open, paletteQuery: query }),
  openProjectSearch: (mode) => set({ projectSearch: mode && get().selectedId ? mode : null }),
  openUsage: (open) => set({ usageOpen: open }),
  openSearch: (open, seed = '') => set({ searchOpen: open, searchSeed: seed }),
  searchThreads: (query) => {
    const id = ++searchId;
    if (!get().send({ t: 'search', id, query })) set({ searchResults: { id, query, hits: [] } });
  },
  loadCosts: (fresh) => { get().send({ t: 'costs', ...(fresh ? { fresh } : {}) }); },
  openShowcase: (showcase) => set({ showcase }),
  updateClaude: () => { get().send({ t: 'updateClaude' }); },
  claudeLogin: () => { get().send({ t: 'claudeLogin' }); },
  claudeLogout: () => { get().send({ t: 'claudeLogout' }); },
  addAccount: (name) => { get().send({ t: 'addAccount', name }); },
  addApiAccount: (name, api, key) => { get().send({ t: 'addApiAccount', name, api, key }); },
  updateApiAccount: (id, api, key) => { get().send({ t: 'updateApiAccount', id, api, ...(key ? { key } : {}) }); },
  accountLogin: (id) => { get().send({ t: 'accountLogin', id }); },
  setAccountColor: (id, color) => { get().send({ t: 'accountColor', id, color }); },
  confirmAccount: (id) => { get().send({ t: 'confirmAccount', id }); },
  renameAccount: (id, name) => { get().send({ t: 'renameAccount', id, name }); },
  removeAccount: (id) => { get().send({ t: 'removeAccount', id }); },
  setSessionAccount: (sessionId, account) => { get().send({ t: 'sessionAccount', sessionId, account }); },
  restartOutdated: () => { get().send({ t: 'restartOutdated' }); },
  restartApp: () => { get().send({ t: 'restartApp' }); },
  checkApp: () => { get().send({ t: 'checkApp' }); },
  // opened without a section: from the top (General), not where they were last left
  makeRule: (session) => set({ settingsOpen: true, settingsSection: 'tags', settingsRow: 'tagRules', ruleDraft: { repo: session.repo?.main, branch: session.repo?.branch || session.pullRequests?.at(-1)?.head || session.worktree?.branch, tags: session.tags ?? [] } }),
  openSettings: (open, section, row) => set((state) => ({ ...(open ? {} : { bannerStudio: null }), settingsOpen: open, settingsRow: row ?? null, settingsSection: section ?? (open && !state.settingsOpen ? 'general' : state.settingsSection) })),
  openBoard: (open) => set({ boardOpen: open, ...(open ? {} : { lastNote: null }) }),
  openAutomata: (open, runId = null, agent = null, fresh = false) => {
    if (open && get().modPage) get().openModPage(null);
    if (open && get().view !== 'focus') get().setView('focus');
    if (open && get().teamsOpen) set({ teamsOpen: false });
    if (open && get().addons) set({ addons: null });
    if (open && get().recapOpen) set({ recapOpen: false, recapBack: null });
    // a thread is read again each time it is shown: what was kept may have missed events while the page was away
    set((state) => ({ automataOpen: open, automataFresh: open && fresh, automatonId: open ? runId : null, automatonAgent: open && runId ? agent : null, automatonLogs: !open ? {} : runId ? Object.fromEntries(Object.entries(state.automatonLogs).filter(([id]) => id !== runId)) : state.automatonLogs }));
    if (open && runId && can(get().scope, 'automatonLog')) get().send({ t: 'automatonLog', runId });
  },
  openRecap: (open) => {
    if (open && get().modPage) get().openModPage(null);
    const { view, automataOpen, teamsOpen, addons, recapOpen, recapBack } = get();
    if (open === recapOpen) return;
    if (open) set({ recapOpen: true, recapBack: { view, automataOpen, teamsOpen, addons }, view: 'focus', automataOpen: false, teamsOpen: false, addons: null });
    else set({ recapOpen: false, recapBack: null, ...recapBack });
  },
  openTeams: (open, teamId = null) => {
    if (open && get().modPage) get().openModPage(null);
    if (open && get().view !== 'focus') get().setView('focus');
    if (open && get().automataOpen) set({ automataOpen: false });
    if (open && get().addons) set({ addons: null });
    if (open && get().recapOpen) set({ recapOpen: false, recapBack: null });
    set({ teamsOpen: open, teamId: open ? teamId : null, teamError: null });
  },
  saveTeam: (id, team) => {
    set({ teamError: null });
    // the account is said even when it is the default one, or the server keeps the old one
    if (!get().send({ t: 'saveTeam', ...(id ? { id } : {}), team: { ...team, account: team.account ?? '' } })) return false;
    if (id) sentTeams.set(id, [...(sentTeams.get(id) ?? []), teamKey(team)].slice(-MAX_SENT));
    return true;
  },
  deleteTeam: (id) => get().send({ t: 'deleteTeam', id }),
  launchTeam: (id, task, account, stays) => {
    set({ teamError: null });
    const sent = get().send({ t: 'launchTeam', id, task, ...(account !== undefined ? { account } : {}) });
    if (sent && !stays) { set({ launching: id }); get().openTeams(false); }
    return sent;
  },
  approveTeamMember: (runId, memberId, words, go) => get().send({ t: 'approveTeamMember', runId, memberId, ...(go === false ? { go } : {}), ...(words?.trim() ? { words: words.trim() } : {}) }),
  sendBackTeamMember: (runId, memberId, note) => get().send({ t: 'sendBackTeamMember', runId, memberId, note }),
  stopTeamRun: (runId) => get().send({ t: 'stopTeamRun', runId }),
  haltTeamRun: (runId) => get().send({ t: 'haltTeamRun', runId }),
  continueTeamRun: (runId) => get().send({ t: 'continueTeamRun', runId }),
  reopenTeamRun: (runId) => get().send({ t: 'reopenTeamRun', runId }),
  relaunchTeamMember: (runId, memberId) => get().send({ t: 'relaunchTeamMember', runId, memberId }),
  skipTeamMember: (runId, memberId) => get().send({ t: 'skipTeamMember', runId, memberId }),
  teamTab: (runId, from, to, lead) => {
    const target = to ?? lead;
    set((state) => ({ teamView: { ...state.teamView, [runId]: to === null ? 'salon' : 'agent' } }));
    const s = get();
    if (s.aloneId) { set({ aloneId: target }); s.focus(target); return; }
    if (target === from && s.openIds.includes(target)) { if (s.zoomedId && s.zoomedId !== target) s.zoom(null); s.focus(target); return; }
    if (s.openIds.includes(from) && !s.openIds.includes(target)) {
      swapWindow(from, target, true);
      return;
    }
    s.show(target);
    if (from !== target && get().openIds.includes(from)) get().closeOpen(from);
  },
  saveTrigger: (id, trigger) => {
    set({ triggerError: null });
    return get().send({ t: 'saveTrigger', ...(id ? { id } : {}), trigger });
  },
  deleteTrigger: (id) => get().send({ t: 'deleteTrigger', id }),
  restoreTrigger: (id, at) => {
    set({ triggerError: null });
    get().send({ t: 'restoreTrigger', id, at });
  },
  runTrigger: (id, run) => get().send({ t: 'runTrigger', id, ...run }),
  cancelTriggerRun: (id) => get().send({ t: 'cancelTriggerRun', id }),
  saveMessenger: (id, messenger) => get().send({ t: 'saveMessenger', ...(id ? { id } : {}), messenger }),
  deleteMessenger: (id) => get().send({ t: 'deleteMessenger', id }),
  setTriggerKeys: (id, entries) => get().send({ t: 'triggerKeys', id, entries }),
  linkTriggerKeys: (id, keys) => get().send({ t: 'linkTriggerKeys', id, keys }),
  forgetTriggerKey: (id, name) => get().send({ t: 'forgetTriggerKey', id, name }),
  askAgentRoles: (cwd) => get().send({ t: 'agentRoles', cwd }),
  setExternalMcp: (enabled) => get().send({ t: 'externalMcp', enabled }),
  saveAgent: (agent) => get().send({ t: 'saveAgent', agent }),
  removeAgent: (id) => get().send({ t: 'removeAgent', id }),
  resetAgent: (id) => get().send({ t: 'resetAgent', id }),
  /**
   * The launcher shows when no session is open: a draft closes the open one and goes to the launcher's field. In focus
   * mode the open ones stay, and the launcher opens beside them.
   */
  openNewSession: (draft) => {
    if (draft && (get().recapOpen || get().modPage || get().addons || get().view !== 'focus')) get().setView('focus');
    const s = get();
    if (draft && s.view === 'focus' && (s.openIds.length || s.columns.length)) set({ launcherOpen: true, zoomedId: null });
    else if (draft) s.select(null);
    set({ newSession: draft, ...(draft ? { newSessionSection: draft.section ?? null } : {}) });
  },
  closeLauncher: () => set({ launcherOpen: false }),
  openBranches: (cwd, machine) => {
    const where = cwd ? { cwd, ...(machine ? { machine } : {}) } : null;
    set({ branchesFor: where });
    if (where) get().send({ t: 'branches', ...where });
  },
  snoozeBranch: (sessionId, signature) => {
    const branchSnoozes = { ...get().branchSnoozes, [sessionId]: signature };
    writePreference('branchSnoozes', branchSnoozes);
    set({ branchSnoozes });
  },

  openTerminal: (sessionId) => get().send(sessionId ? { t: 'openTerminal', sessionId } : { t: 'openTerminal' }),
  takeReturnedFiles: (sessionId) => set(({ returnedFiles: { [sessionId]: _taken, ...returnedFiles } }) => ({ returnedFiles })),
  rewind: (sessionId, before, files, message) => { if (get().send({ t: 'rewind', sessionId, before, files })) set({ returning: message && { sessionId, message } }); },
  undoRewind: (sessionId) => {
    if (!get().send({ t: 'undoRewind', sessionId })) return;
    const { sentBack } = get();
    if (sentBack?.sessionId !== sessionId || readDraft(sessionId).trim() !== sentBack.text.trim()) return;
    writeDraft(sessionId, '');
    set((s) => ({ sentBack: null, filledDrafts: { ...s.filledDrafts, [sessionId]: (s.filledDrafts[sessionId] ?? 0) + 1 } }));
  },
  fork: (sessionId, before, message) => {
    if (!get().send({ t: 'fork', sessionId, before })) return;
    awaitedOn = machineOf(sessionId) ?? undefined;
    set({ awaitingNew: true, newSessionSection: get().preferences.listSections?.placed[sessionId] ?? null, returning: message && { sessionId, message, fork: true } });
  },
  duplicateSession: (sessionId) => {
    if (!get().send({ t: 'duplicate', sessionId })) return;
    awaitedOn = machineOf(sessionId) ?? undefined;
    set({ awaitingNew: true, newSessionSection: get().preferences.listSections?.placed[sessionId] ?? null });
  },
  createSession: (options, machine, then) => {
    if (machine) {
      // the machine tells it back: what tells its session and its refusal from anyone else's
      const ref = crypto.randomUUID();
      if (!get().send({ t: 'create', options: { ...options, ref }, machine })) return false;
      get().openModPage(null);
      onStarted = then;
      set({ machineStart: { machine, ref, options } });
      return true;
    }
    if (!get().send({ t: 'create', options })) return false;
    if (!options.background) { get().openModPage(null); awaitedOn = undefined; set({ awaitingNew: true }); }
    lastCreate = options;
    return true;
  },

  describeTeam: (teamId, request, options) => {
    if (isWriting(get().teamWriters[teamId])) return false;
    const automation = teamId === NEW_AUTOMATION, dashboard = isDashboardKey(teamId);
    if (!get().createSession({ ...options, background: automation ? 'automation' : dashboard ? 'dashboard' : 'pipeline' })) return false;
    const known = automation ? get().triggers.triggers : dashboard ? get().preferences.dashboards ?? [] : get().teams.teams;
    set({ teamWriters: { ...get().teamWriters, [teamId]: newTeamWriter(request, known) } });
    return true;
  },
  answerTrust: (choice) => {
    const request = get().trustRequest;
    set({ trustRequest: null });
    // a machine's question ends its own wait, and leaves this computer's alone
    if (request?.machine) set({ machineStart: null });
    else if (!request || !choice) set({ awaitingNew: false, teamWriters: withoutPending(get().teamWriters) });
    if (!request || !choice) return;
    const agent = request.options.provider !== undefined && request.options.provider !== 'claude';
    get().createSession({ ...request.options, ...(agent && choice === 'restricted' ? { provider: 'claude' as const, providerModel: undefined } : {}), trust: choice }, request.machine, onStarted);
  },
  sendText: (sessionId, text, images, files, when) => get().send({ t: 'send', sessionId, text, ...(images?.length ? { images } : {}), ...(files?.length ? { files } : {}), ...(when ? { when } : {}) }),
  loadEarlier: (sessionId) => {
    const s = get();
    const before = s.logs[sessionId]?.[0]?.seq ?? 1;
    const known = s.earlier[sessionId];
    if (before <= 1 || !s.logLoaded[sessionId] || known?.loading || known?.none) return;
    if (!s.send({ t: 'log', sessionId, after: 0, before })) return;
    set({ earlier: { ...s.earlier, [sessionId]: { from: known?.from ?? before, count: known?.count ?? 0, loading: true, none: false } } });
  },
  answerPermission: (sessionId, requestId, decision, reason) => {
    const sent = answerAllowed() && get().send({ t: 'answer', sessionId, requestId, decision, ...(reason ? { reason } : {}) });
    if (sent) { forgetAnswers(sessionId, requestId); get().keepTab(sessionId); goOnAfter(sessionId); }
    return sent;
  },
  giveSecrets: (sessionId, requestId, entries, consent) => get().send({ t: 'secrets', sessionId, ...(requestId ? { requestId } : {}), entries, ...(consent?.stored.length ? { stored: consent.stored } : {}), ...(consent?.always ? { always: true as const } : {}) }),
  saveKey: (name, value, scope) => get().send({ t: 'saveKey', name, value, scope }),
  replaceKey: (id, value) => get().send({ t: 'replaceKey', id, value }),
  deleteKey: (id) => { get().send({ t: 'deleteKey', id }); },
  forgetSecrets: (sessionId, names) => { get().send({ t: 'forgetSecrets', sessionId, ...(names ? { names } : {}) }); },
  answerQuestions: (sessionId, requestId, answers) => {
    const sent = answerAllowed() && get().send({ t: 'reply', sessionId, requestId, answers });
    if (sent) { forgetAnswers(sessionId, requestId); get().keepTab(sessionId); goOnAfter(sessionId); }
    return sent;
  },
})));

/** Sessions waiting for the user and not seen yet, for the tab title. */
export const selectAttentionCount = (state: CommandPostState) => userQueue(Object.values(state.sessions), state.teams.runs, state.seen).length;

type Pages = Pick<CommandPostState, 'view' | 'automataOpen' | 'teamsOpen' | 'recapOpen'> & Partial<Pick<CommandPostState, 'modPage' | 'addons'>>;
export const selectSessionsCovered = (state: Pages) => !!state.modPage || !!state.addons || state.view === 'dashboards' || state.automataOpen || state.teamsOpen || state.recapOpen;

/** Whether Escape is the selected session's (interrupt it, close a side view, close it): not while Settings or a page lies over it. */
export const escapeReachesSessions = (state: Pages & Pick<CommandPostState, 'settingsOpen'>) => !state.settingsOpen && !selectSessionsCovered(state);

/** The commands offered in a session folder (the ones of no folder until it was probed), or with no folder, on its computer. */
export const commandsIn = (state: CommandPostState, cwd?: string, machine?: string): SlashCommand[] => {
  const home = homeOf(state, { machine });
  return (cwd && home.folderCommands[placeOf(machine, cwd)]) || home.commands;
};

/**
 * The sessions whose process runs another Claude Code than the one installed here (`version`): the next launch takes it.
 * A machine's run its own.
 */
export const outdatedSessions = (sessions: readonly SessionInfo[], version: string | undefined) =>
  version ? sessions.filter((session) => !session.machine && session.claudeVersion !== undefined && session.claudeVersion !== version) : [];
export const selectOutdatedCount = (state: CommandPostState) => outdatedSessions(Object.values(state.sessions), state.claude?.version).length;

setOfflineText(() => t.git.offline);
setGitTransport((message) => useSessions.getState().send(message));
useSessions.subscribe((state, before) => { if (state.connection !== before.connection && state.connection !== 'live') dropWaiting(); });

useSessions.subscribe((state, before) => {
  const pageTabs = withPageTab(state.pageTabs, pageTabOf(state));
  if (pageTabs !== state.pageTabs) useSessions.setState({ pageTabs });
  else if (state.pageTabs !== before.pageTabs) writePreference('pageTabs', state.pageTabs);
});
