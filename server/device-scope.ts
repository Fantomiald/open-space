// What a linked device (a phone, server/devices.ts) may do on the WebSocket: follow the sessions and their threads,
// answer their permissions and questions, write to them, interrupt, rename, tag, tune, rest or switch them off, and
// start one on Claude in a folder already allowed with a mode Open Space offers. On top of that, what the desktop switched on in
// Settings > Devices (Preferences.devicePermissions, shared/devices.ts): the notes, reading the files, the branches, the
// triggers' runs, the display settings. Deny by default: a message type added later is refused to devices until it is
// listed here. The decisions of trust stay at the desktop: settings, trusting a folder (server/trust.ts), the roots, the
// devices, the phone's access and the permissions, the keys and the MCP access are never a device's. What goes out to a
// device is decided per type too (DEVICE_SEES): a type nobody listed never reaches it, and the triggers lose the MCP key,
// the webhooks' tokens and the messengers' link codes. A script, of a trigger or of a pipeline, loses its command and its
// key names.
// Unless the desktop gave it full access (`full`): it then sends and gets everything a browser of this computer does,
// but the permissions, what links another computer to this one or this one to a machine, and letting a session use the
// Mac's apps: done at the computer only.
import { DEVICE_PERMISSIONS, type DeviceKind, type DevicePermission, type DevicePermissions, type DeviceScope, MASTER_ONLY_PREFERENCES } from '../shared/devices.ts';
import { FAILED_ON_COMPUTER, type ClaudeInfo, type ClientMessage, type Preferences, type ServerMessage, type SessionInfo, type SessionOptions } from '../shared/protocol.ts';
import type { Script } from '../shared/scripts.ts';
import type { SimulatorState } from '../shared/simulator.ts';
import type { TeamLead, TeamMember } from '../shared/teams.ts';

type MessageType = ClientMessage['t'];

/** A simulator without what simctl printed when it failed, which may name a path of the computer. */
const withoutDetail = (simulator: SimulatorState): SimulatorState => (simulator.failure ? { ...simulator, failure: { reason: simulator.failure.reason, detail: '' } } : simulator);

/** The messages a device may always send; the page also sends `presence` (handled before) and nothing else on its own at load. */
const ALWAYS: readonly MessageType[] = [
  // the sessions and their threads (log: what a reconnecting page missed), and the search over them
  'log', 'search', 'presence',
  // answering and writing to a session
  'answer', 'reply', 'send', 'interrupt', 'unqueue', 'sendNow', 'resumeNow', 'limitAnswer', 'switchProvider', 'aside', 'asideClose', 'stopTask', 'stopWorker', 'dismissPending',
  // stopping a session's use of the Mac's apps: turning it on and agreeing to an app are the computer's (deviceMay)
  'computerStop',
  // a session's name, tags, model and mode (one Open Space offers, messages.ts), its rest, its end (a branch's fate: `branches`), a copy of it
  'rename', 'tags', 'dismissSuggestedTag', 'seen', 'unread', 'tune', 'rest', 'wake', 'close', 'forget', 'duplicate', 'fork',
  // a new session in an allowed folder, or one going on from a past conversation (sessions.create checks the roots and the trust)
  'create', 'directories', 'folderInfo', 'conversations',
  // what a session changed, a folder's branches, what Claude Code spent: read only
  'changes', 'git', 'gitFiles', 'pr', 'prFiles', 'branches', 'costs',
  // a mod's page shown on the phone: its news seen (the mods themselves are made and changed from the computer)
  'modSeen',
  // its own notifications (server/push.ts): its subscription, or none (the detail level stays the computer's)
  'pushSubscribe', 'pushUnsubscribe', 'apnsRegister', 'apnsUnregister', 'apnsActivity',
  'teamSay', 'approveTeamMember', 'sendBackTeamMember', 'stopTeamRun', 'haltTeamRun', 'continueTeamRun', 'reopenTeamRun', 'relaunchTeamMember', 'forgetTeamRun', 'renameTeamRun', 'tagTeamRun',
];

/** What each permission of Settings > Devices opens: the messages, then what the server answers them with (DEVICE_SEES). */
export const PERMISSION_MESSAGES = {
  notes: ['notes', 'readNote', 'writeNote', 'deleteNote', 'renameNote', 'searchNotes'],
  // reading only: never writeFile, fileAction nor revealFile
  files: ['listFolder', 'readFile', 'inspect', 'findPaths'],
  // going back in a session brings its files back too, like throwing a branch away
  branches: ['branch', 'cleanBranches', 'gitAct', 'prAct', 'previewRewind', 'rewind', 'undoRewind', 'retry', 'showVersion'],
  triggers: ['runTrigger', 'cancelTriggerRun'],
  preferences: ['preferences'],
  // everything: deviceMay and forDevice let it all through
  full: [],
} as const satisfies Record<DevicePermission, readonly MessageType[]>;

/**
 * The settings a device may change with the `preferences` permission: how the threads it shows read and look (Settings > General,
 * the window style, the thread's font and look), nothing of the room (a phone does not show it), nothing a session runs with, nothing of access, trust,
 * keys, network or alerts. A message carrying any other is refused whole.
 */
export const DEVICE_PREFERENCES = ['timeFormat', 'timestamps', 'turnDuration', 'detailedActions', 'windowStyle', 'customStyles', 'customStyleId', 'styleOverrides', 'threadFont', 'threadSize', 'threadWidth', 'terminalThread', 'listSections'] as const satisfies readonly (keyof Preferences)[];
/** With the notes, the star of a note (kept in the settings) goes with them. */
const NOTES_PREFERENCES = ['favoriteNotes'] as const satisfies readonly (keyof Preferences)[];

/** What a device may send under these permissions: its page hides the rest (sent in hello.device and `deviceScope`). */
export function deviceScope(permissions: DevicePermissions): DeviceScope {
  const preferences: (keyof Preferences)[] = [...(permissions.preferences ? DEVICE_PREFERENCES : []), ...(permissions.notes ? NOTES_PREFERENCES : [])];
  const granted = DEVICE_PERMISSIONS.flatMap((permission) => (permissions[permission] ? PERMISSION_MESSAGES[permission] : []));
  const messages = new Set<MessageType>([...ALWAYS, ...granted, ...(preferences.length ? ['preferences' as const] : [])]);
  return { messages: [...messages], preferences, ...(permissions.full ? { full: true as const } : {}) };
}

const MACHINE_SETTINGS: ReadonlySet<MessageType> = new Set<MessageType>(['machineLink', 'machineLinkCancel', 'machineRename', 'machineRemove', 'machineRetry']);

/** Never a device's, full access included. */
const AT_THE_COMPUTER: ReadonlySet<MessageType> = new Set(['onboard', 'computer', 'computerAnswer', 'computerForget']);

/**
 * Whether a device may send this message (already parsed by messages.ts) under the permissions in effect now. `pairing`:
 * the kind of device being linked, if any.
 */
export function deviceMay(message: ClientMessage, permissions: DevicePermissions, pairing?: DeviceKind): boolean {
  // the machines this computer drives are linked and managed here only, whatever a phone's access
  if (MACHINE_SETTINGS.has(message.t)) return false;
  // so are the computers that may drive this one: linked by a phone, one would keep its terminal once that phone is gone
  if (message.t === 'deviceOffer' && message.kind === 'computer') return false;
  if (message.t === 'deviceDecide' && pairing === 'computer') return false;
  // the permissions stay the computer's, and so do the settings that hold a command: a message carrying one is refused, and the onboarding, which writes them all
  // Whoever lets a session use the Mac's apps sits at the Mac
  if (permissions.full) return !AT_THE_COMPUTER.has(message.t) && (message.t !== 'preferences' || !MASTER_ONLY_PREFERENCES.some((key) => key in message.preferences));
  const scope = deviceScope(permissions);
  if (!scope.messages.includes(message.t)) return false;
  switch (message.t) {
    // trusting a folder that runs code of its own is the desktop's decision; running it without its settings is not.
    // Another agent than Claude too: a session the phone starts runs on Claude
    case 'create': return message.options.trust !== 'folder' && (message.options.provider === undefined || message.options.provider === 'claude');
    // merging a branch or throwing it away on switching off is a branch's action
    case 'forget': return message.branch === undefined || message.branch === 'keep' || permissions.branches;
    // every setting carried must be one the device may change, or nothing is
    case 'preferences': return Object.keys(message.preferences).every((key) => (scope.preferences as string[]).includes(key));
    // moving sessions onto an API-key account is paid per use: the desktop's decision, like any change of account
    case 'limitAnswer': return !message.choice.startsWith('account:');
    default: return true;
  }
}

/**
 * A new session as a device without full access starts it (deviceMay let `create` through): on Claude whatever agent
 * the settings start new sessions on, and never on an account paid per use (`onKey`, an API key), as limitAnswer
 * refuses. Null when it names such an account. Without Claude Code on the computer (`claudeFound` false), the agent is
 * left to the settings: there is no other.
 */
export function deviceSession({ provider: _provider, ...options }: SessionOptions, onKey: (account: string) => boolean, claudeFound: boolean): SessionOptions | null {
  if (options.account !== undefined && onKey(options.account)) return null;
  return claudeFound ? { ...options, provider: 'claude' } : options;
}

/**
 * Whether a device without full access may move `session` to `to` (switchProvider): back to Claude, kept where it is
 * (a pending switch called off), or onto another agent while Claude's usage limit holds it, as limitAnswer offers.
 * Any other move of agent is the desktop's decision, as starting a session there is.
 */
export function deviceMaySwitch(to: NonNullable<SessionInfo['provider']> | 'claude', session: Pick<SessionInfo, 'provider' | 'pausedUntil'> | undefined): boolean {
  if (!session) return false;
  return to === 'claude' || to === session.provider || session.pausedUntil !== undefined;
}

/**
 * What a device gets of each message the server sends, decided for every type (the Record makes `npm run check` fail
 * on a type added without a decision): 'send' as is, 'redact' without its secrets (forDevice), 'deny' never, or a
 * permission's name: sent while the desktop allows it. Denied: what manages the desktop (devices, keys, settings'
 * lists), the answers to requests a device may not make, and what could hold a secret (a mod's variables, its store).
 */
const DEVICE_SEES = {
  // the sessions, their threads and what the page needs to show and drive them
  session: 'send', forgotten: 'send', ev: 'send', aside: 'send', partial: 'send', log: 'send', commands: 'send', folderCommands: 'send',
  models: 'send', directories: 'send', folderInfo: 'send', trustNeeded: 'send', crew: 'send', agents: 'send', quota: 'send', searchResults: 'send',
  paths: 'send', changes: 'send', git: 'send', gitStale: 'send', gitFiles: 'send', gitDone: 'send', pr: 'send', prFiles: 'send', branches: 'send', browser: 'send', computer: 'send', simulator: 'redact', simulatorSupport: 'send', androidSupport: 'send', iosFolders: 'send', toast: 'send', mods: 'send', automata: 'send', automatonEvents: 'send',
  appUpdate: 'send', conversations: 'send', costs: 'send', workerStatus: 'send', limitQuestions: 'send', absence: 'send',
  deviceScope: 'send',
  // whether its own subscription is held: only ever sent to that device (the desktop sees every device's in `devices`)
  push: 'send',
  // the triggers without their keys; Claude Code without where it is installed on the computer (its version only), and the account's failure without its text (it may name that path);
  // the settings without the custom agent's command (its NAME=value words may be keys)
  teamError: 'deny',
  // a machine's sessions, already cut by the machine itself to what a linked computer gets
  machine: 'send', machineCut: 'send', machines: 'redact',
  teams: 'redact', triggers: 'redact', hello: 'redact', claude: 'redact', claudeAccount: 'redact', preferences: 'redact',
  notes: 'notes', note: 'notes', noteMatches: 'notes',
  rewindPreview: 'branches',
  folder: 'files', file: 'files', inspection: 'files',
  devices: 'deny', places: 'deny', keys: 'deny', modEnv: 'deny', modStore: 'deny', modAnswer: 'deny', modCreated: 'deny', rootSuggestions: 'deny', terminals: 'deny', took: 'deny',
  // the answer to `simulator`, which a device does not send: it only watches
  simulatorDevices: 'deny',
  // the build and the log of an app: the computer's paths, and whatever the app prints
  simulatorApp: 'deny', simulatorLog: 'deny', installedApps: 'deny', simulatorSettings: 'deny', simulatorElements: 'deny',
  // the answers to automatonLog, saveTrigger and updateClaude, never a device's (a failed update's text may name Claude Code's path)
  automatonLog: 'deny', triggerError: 'deny', claudeUpdate: 'deny', agentUpdate: 'deny',
  agentRoles: 'deny',
  // the Claude accounts name their emails, the server's log may name anything: the computer's only
  accounts: 'deny', logs: 'deny', logEntry: 'deny',
  terminalTabs: 'deny', terminalOpened: 'deny', terminalOutput: 'deny',
  // the forges' CLI and the accounts they are signed in to: Settings > Connections, the computer's only
  forges: 'deny',
  // the user's MCP servers and the accounts signed in to them: installed and signed in from the computer only
  tools: 'deny',
  setup: 'deny',
  // the apps of the Mac agreed to for good, taken back at the computer
  computerApps: 'deny',
} as const satisfies Record<ServerMessage['t'], 'send' | 'redact' | 'deny' | DevicePermission>;

/** A message as a device gets it under the permissions in effect: without what it may not have; null when it gets nothing of it (any type not listed above). */
export function forDevice(message: ServerMessage, permissions: DevicePermissions): ServerMessage | null {
  // a phone never learns a machine's address, full access or not
  if (message.t === 'machines') return { ...message, machines: message.machines.map(withoutAddress), linking: null };
  // nor the address that links another computer to this one, or who asks for it
  if (message.t === 'devices' && message.state.pairing?.kind === 'computer') message = { ...message, state: { ...message.state, pairing: null } };
  const told = message.t === 'hello' && message.machines ? { ...message, machines: message.machines.map(withoutAddress) } : message;
  return permissions.full ? told : cut(told, permissions);
}

/** forDevice for a device without full access. */
function cut(message: ServerMessage, permissions: DevicePermissions): ServerMessage | null {
  const decision: string | undefined = (DEVICE_SEES as Readonly<Record<string, string>>)[message.t];
  if (decision === 'send' || (DEVICE_PERMISSIONS.some((permission) => permission === decision && permissions[permission]))) return message;
  if (decision !== 'redact') return null;
  switch (message.t) {
    case 'triggers': {
      const { state } = message;
      return { t: 'triggers', state: { ...state, externalMcp: null, messengers: state.messengers.map((messenger) => ({ ...messenger, linkCode: null })), triggers: state.triggers.map((trigger) => ({ ...blankScript(trigger), token: '' })), history: {}, deleted: [], links: {}, projects: {} } };
    }
    case 'teams': {
      const { state } = message;
      const lead = (lead: TeamLead): TeamLead => ({ ...lead, prompt: '' });
      const members = (list: readonly TeamMember[]) => list.map((member) => ({ ...blankScript(member), prompt: '' }));
      return {
        t: 'teams',
        state: {
          teams: state.teams.map((team) => ({ ...team, cwd: '', lead: lead(team.lead), members: members(team.members) })),
          runs: state.runs.map(({ crew, ...run }) => (crew ? { ...run, crew: { ...crew, cwd: '', lead: lead(crew.lead), members: members(crew.members), agents: {} } } : run)),
        },
      };
    }
    case 'simulator': return { ...message, simulator: message.simulator && withoutDetail(message.simulator) };
    case 'hello': return { ...message, simulatorApps: undefined, ...(message.simulators ? { simulators: Object.fromEntries(Object.entries(message.simulators).map(([id, simulator]) => [id, withoutDetail(simulator)])) } : {}), claude: withoutPath(message.claude), preferences: withoutCommand(message.preferences) };
    case 'preferences': return { ...message, preferences: withoutCommand(message.preferences) };
    case 'claude': return { ...message, claude: withoutPath(message.claude) };
    case 'claudeAccount': {
      const { failed, ...account } = message.account;
      return { t: 'claudeAccount', account: failed ? { ...account, failed: FAILED_ON_COMPUTER } : account };
    }
    default: return null;
  }
}

const withoutAddress = <T extends { address?: string }>({ address: _address, ...machine }: T) => machine;

/** A trigger or a member whose script, when it has one, says nothing of what it runs. */
const blankScript = <T extends { script?: Script }>(owner: T): T => (owner.script ? { ...owner, script: { ...owner.script, command: '', keys: [] } } : owner);

/** The settings as a device sees them: without the added agents' commands, whose NAME=value words may be API keys, nor the projects' scripts. */
const withoutCommand = (preferences: Preferences): Preferences => ({ ...preferences, projectScripts: {}, ...(preferences.agents ? { agents: preferences.agents.map(({ command: _command, ...agent }) => agent) } : {}) });

/** Claude Code as a device sees it: found or not and its version, never its path on the computer. */
const withoutPath = ({ found, version }: ClaudeInfo): ClaudeInfo => (version === undefined ? { found } : { found, version });
