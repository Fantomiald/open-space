// What another computer linked to this one (server/devices.ts, a device of kind 'computer') may do on the WebSocket: an
// allow-list of its own, both ways, deny by default. It is asked before Settings > Devices (Preferences.devicePermissions),
// full access included: those are for the phones. A linked computer works here as over SSH: the sessions, their folders,
// files, branches and browser, and a terminal, a full shell of this computer's user. It never gets this computer's devices,
// keys, accounts, settings to change, triggers, messengers, mods, notes, pipelines, logs, updates, search or costs.
import { DEFAULT_DEVICE_PERMISSIONS, type DevicePermissions, type DeviceScope } from '../shared/devices.ts';
import { namedMachine } from '../shared/machines.ts';
import type { ClientMessage, ServerMessage } from '../shared/protocol.ts';
import { forDevice } from './device-scope.ts';
import type { Principal } from './security.ts';

/** Who is at the other end of a WebSocket; `computer`: a linked device that is another computer, not a phone. */
export type Caller = Principal & { computer?: boolean };

const MESSAGES: ReadonlySet<ClientMessage['t']> = new Set<ClientMessage['t']>([
  'log', 'presence', 'seen', 'unread',
  'create', 'directories', 'folderInfo', 'conversations',
  'send', 'answer', 'reply', 'secrets', 'interrupt', 'unqueue', 'sendNow', 'resumeNow', 'limitAnswer', 'switchProvider', 'aside', 'asideClose', 'stopTask', 'stopWorker', 'dismissPending', 'dismissSuggestedTag', 'pullRequest', 'forgetSecrets',
  'rename', 'tags', 'tune', 'rest', 'wake', 'close', 'forget', 'duplicate', 'fork', 'previewRewind', 'rewind', 'undoRewind', 'retry', 'showVersion',
  'changes', 'branch', 'branches', 'cleanBranches',
  'git', 'gitFiles', 'gitAct', 'pr', 'prFiles', 'prAct',
  'listFolder', 'readFile', 'writeFile', 'fileAction', 'findPaths',
  'shell', 'stopShell', 'terminalOpen', 'terminalAttach', 'terminalDetach', 'terminalInput', 'terminalResize', 'terminalClose',
  'browser', 'browserInput', 'inspect',
  'unlinkMe',
]);

/** Whether a linked computer may send this message (already parsed by messages.ts). */
export function computerMay(message: ClientMessage): boolean {
  // a linked computer never reaches the machines of this one: no chains, no loops
  if (!MESSAGES.has(message.t) || namedMachine(message) !== null) return false;
  switch (message.t) {
    // trusting the folder is its to say (a terminal gives as much); this computer's accounts and pipelines are not
    case 'create': return message.options.account === undefined && message.options.background === undefined;
    case 'limitAnswer': return !message.choice.startsWith('account:');
    // keys typed for that one session: never a saved key of this computer handed over or approved, nor one written to its vault
    case 'secrets': return !message.stored?.length && !message.always && message.entries.every((entry) => (entry.scope ?? 'session') === 'session');
    default: return true;
  }
}

/** What its page is told it may send (hello.device.scope). */
export const computerScope = (): DeviceScope => ({ messages: [...MESSAGES], preferences: [] });

/** What a linked computer gets of each message the server sends: the Record makes `npm run check` fail on a type added without a decision. */
const COMPUTER_SEES = {
  session: 'send', forgotten: 'send', ev: 'send', aside: 'send', partial: 'send', log: 'send', commands: 'send', folderCommands: 'send',
  models: 'send', directories: 'send', folderInfo: 'send', trustNeeded: 'send', quota: 'send', conversations: 'send', workerStatus: 'send', limitQuestions: 'send', toast: 'send',
  changes: 'send', rewindPreview: 'send', git: 'send', gitStale: 'send', gitFiles: 'send', gitDone: 'send', pr: 'send', prFiles: 'send', branches: 'send', folder: 'send', file: 'send', paths: 'send', inspection: 'send', browser: 'send',
  took: 'send',
  terminalTabs: 'send', terminalOpened: 'send', terminalOutput: 'send',
  hello: 'redact', claude: 'redact', preferences: 'redact',
  devices: 'deny', deviceScope: 'deny', push: 'deny', keys: 'deny', claudeAccount: 'deny', accounts: 'deny', logs: 'deny', logEntry: 'deny',
  triggers: 'deny', triggerError: 'deny', automata: 'deny', automatonLog: 'deny', automatonEvents: 'deny', teams: 'deny', teamError: 'deny', agentRoles: 'deny',
  // the apps of a Mac are turned on, agreed to and seen at that Mac
  computer: 'deny', computerApps: 'deny',
  // the simulators run and are driven at this computer, with the builds and the logs of its apps
  simulator: 'deny', simulatorDevices: 'deny', simulatorElements: 'deny', simulatorSupport: 'deny', androidSupport: 'deny', simulatorApp: 'deny', simulatorSettings: 'deny', simulatorLog: 'deny', installedApps: 'deny', iosFolders: 'deny',
  tools: 'deny', mods: 'deny', modAnswer: 'deny', modCreated: 'deny', modEnv: 'deny', modStore: 'deny', notes: 'deny', note: 'deny', noteMatches: 'deny',
  searchResults: 'deny', costs: 'deny', claudeUpdate: 'deny', agentUpdate: 'deny', appUpdate: 'deny', rootSuggestions: 'deny', setup: 'deny', forges: 'deny', terminals: 'deny',
  absence: 'deny', crew: 'deny', agents: 'deny', machines: 'deny', machine: 'deny', machineCut: 'deny',
  // its places and what waits for one (titles of its runs): the limit is this computer's setting
  places: 'deny',
} as const satisfies Record<ServerMessage['t'], 'send' | 'redact' | 'deny'>;

/** A message as a linked computer gets it; null when it gets nothing of it (any type not listed above). */
export function forComputer(message: ServerMessage): ServerMessage | null {
  const decision: string | undefined = (COMPUTER_SEES as Readonly<Record<string, string>>)[message.t];
  if (decision === 'send') return message;
  if (decision !== 'redact') return null;
  // redacted as for a phone without full access (device-scope.ts), and hello without what only this computer's screen shows
  const shown = forDevice(message, DEFAULT_DEVICE_PERMISSIONS);
  if (shown?.t !== 'hello') return shown;
  const hello = { ...shown, mods: [], modCatalog: [], crew: [], editors: [], appUpdate: null, absence: null };
  delete hello.machines;
  delete hello.computers;
  delete hello.computerSupport;
  delete hello.simulators;
  delete hello.simulatorApps;
  delete hello.simulatorSupport;
  delete hello.androidSupport;
  delete hello.iosFolders;
  return hello;
}

/** A message as this caller gets it, null for nothing. Its kind is asked before the phones' permissions, full access included. */
export function shownTo(caller: Caller, message: ServerMessage, permissions: DevicePermissions): ServerMessage | null {
  if (caller.kind === 'master') return message;
  return caller.computer ? forComputer(message) : forDevice(message, permissions);
}

/**
 * One broadcast, what each caller gets of it: `payload` (the message as this computer's browsers get it) or what its kind
 * leaves of the message, worked out once for the phones and once for the linked computers; null for nothing.
 */
export function fanOut(message: ServerMessage, payload: string, permissions: DevicePermissions, to: 'all' | 'master') {
  const devices = new Map<boolean, string | null>();
  return (caller: Caller): string | null => {
    if (caller.kind === 'master') return payload;
    // what is for this computer's browsers goes to a phone with full access too, never to a linked computer
    if (to === 'master' && (caller.computer || !permissions.full)) return null;
    const computer = !!caller.computer;
    let found = devices.get(computer);
    if (found === undefined) {
      const shown = shownTo(caller, message, permissions);
      found = shown && (shown === message ? payload : JSON.stringify(shown));
      devices.set(computer, found);
    }
    return found;
  };
}
