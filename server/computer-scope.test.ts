import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ClientMessage, Preferences, ServerMessage } from '../shared/protocol.ts';
import { computerMay, computerScope, fanOut, forComputer, type Caller } from './computer-scope.ts';
import { DEFAULT_DEVICE_PERMISSIONS } from '../shared/devices.ts';
import { parseClientMessage } from './messages.ts';
import { DEFAULT_PREFERENCES } from './settings.ts';

/** Every message a page may send, decided for a linked computer: `npm run check` fails on a type added without one here. */
const SENDS: Record<ClientMessage['t'], boolean> = {
  log: true, presence: true, seen: true, unread: true,
  create: true, directories: true, folderInfo: true, conversations: true,
  send: true, answer: true, reply: true, secrets: true, interrupt: true, unqueue: true, sendNow: true, resumeNow: true, limitAnswer: true, switchProvider: true, aside: true, asideClose: true, stopTask: true, stopWorker: true, dismissPending: true, rename: true,
  tags: true, tune: true, rest: true, wake: true, close: true, forget: true, duplicate: true, fork: true, previewRewind: true, rewind: true, undoRewind: true, retry: true, showVersion: true,
  changes: true, branch: true, branches: true, cleanBranches: true, git: true, gitFiles: true, gitAct: true, pr: true, prFiles: true, prAct: true,
  listFolder: true, readFile: true, writeFile: true, fileAction: true, findPaths: true,
  shell: true, stopShell: true, terminalOpen: true, terminalAttach: true, terminalDetach: true, terminalInput: true, terminalResize: true, terminalClose: true,
  browser: true, browserInput: true, inspect: true, unlinkMe: true,
  // the apps of a Mac are used and stopped at that Mac
  computer: false, computerAnswer: false, computerForget: false, computerStop: false,
  // the machine's own screen, its devices, keys, accounts, settings, automations, mods, notes, logs, updates, search and costs
  forgetSecrets: true, pushSubscribe: false, pushUnsubscribe: false, apnsRegister: false, apnsUnregister: false, apnsActivity: false,
  preferences: false, onboard: false, suggestRoots: false, forges: false, checkSetup: false, testNotification: false, pullRequest: true,
  dismissSuggestedTag: true, renameTag: false, accountsBrowser: false, getLogs: false, stopLogs: false, clearLogs: false,
  updateClaude: false, updateAgent: false, claudeLogin: false, addAccount: false, renameAccount: false, accountLogin: false, confirmAccount: false, accountColor: false,
  addApiAccount: false, updateApiAccount: false, removeAccount: false, sessionAccount: false, claudeLogout: false,
  restartOutdated: false, restartApp: false, checkApp: false, revealFile: false, openIn: false, remoteControl: false, openTerminal: false,
  mcpAction: false, tools: false, addTool: false, addServer: false, connection: false, nameConnection: false, removeServer: false, serverLogin: false, serverLoginCancel: false, serverLogout: false, saveAgent: false, removeAgent: false, resetAgent: false,
  notes: false, readNote: false, writeNote: false, renameNote: false, deleteNote: false, searchNotes: false,
  createMod: false, installMod: false, updateMod: false, connectMod: false, disconnectMod: false, modCall: false, deleteMod: false, modSeen: false, configureMod: false, modEnv: false, modStoreGet: false, modStoreSet: false,
  automatonLog: false, saveTrigger: false, deleteTrigger: false, restoreTrigger: false, triggerKeys: false, linkTriggerKeys: false, forgetTriggerKey: false, runTrigger: false, cancelTriggerRun: false,
  saveTeam: false, deleteTeam: false, launchTeam: false, approveTeamMember: false, sendBackTeamMember: false, stopTeamRun: false, haltTeamRun: false, continueTeamRun: false,
  teamAccount: false, forgetTeamRun: false, renameTeamRun: false, tagTeamRun: false, teamSecrets: false, reopenTeamRun: false, relaunchTeamMember: false, teamSay: false,
  saveKey: false, replaceKey: false, deleteKey: false, saveMessenger: false, deleteMessenger: false, testMessenger: false, relinkMessenger: false,
  agentRoles: false, externalMcp: false, search: false, costs: false,
  deviceOffer: false, accessRetry: false, deviceOfferCancel: false, deviceDecide: false, deviceRename: false, deviceRevoke: false, deviceRevokeAll: false,
  simulator: false, simulatorInput: false, simulatorApp: false, simulatorSettings: false,
  machineLink: false, machineLinkCancel: false, machineRename: false, machineRemove: false, machineRetry: false,
};

/** A message of a type as far as computerMay reads it: its options, or its choice. */
const sample = (t: string) => ({ t, options: { cwd: '/work/app' }, choice: 'wait', entries: [] }) as unknown as ClientMessage;

describe('what a linked computer may send', () => {
  it('is decided for every message type, and everything not listed is refused', () => {
    for (const [t, allowed] of Object.entries(SENDS)) assert.equal(computerMay(sample(t)), allowed, t);
    assert.equal(computerMay(sample('machineAdd')), false, 'a type nobody listed');
  });

  it('says so in its scope: those messages, no setting, never full access', () => {
    const scope = computerScope();
    assert.deepEqual([...scope.messages].sort(), Object.keys(SENDS).filter((t) => SENDS[t as ClientMessage['t']]).sort());
    assert.deepEqual(scope.preferences, []);
    assert.equal(scope.full, undefined);
  });

  it('starts a session in a folder it trusts itself, never on an account nor as a pipeline', () => {
    const create = (options: object): ClientMessage => ({ t: 'create', options: { cwd: '/work/app', ...options } });
    assert.equal(computerMay(create({ trust: 'folder' })), true);
    assert.equal(computerMay(create({ provider: 'codex' })), true);
    assert.equal(computerMay(create({ account: 'router' })), false);
    assert.equal(computerMay(create({ background: 'pipeline' })), false);
  });

  it('gives a session only keys typed for it: no saved key of this computer, none kept in its vault', () => {
    const typed = { name: 'TOKEN', value: 'made-up' };
    const secrets = (over: object): ClientMessage => parseClientMessage({ t: 'secrets', sessionId: 's1', entries: [typed], ...over })!;
    for (const fine of [{}, { requestId: 'r1' }, { entries: [{ ...typed, scope: 'session' }] }]) {
      assert.equal(computerMay(secrets(fine)), true, JSON.stringify(fine));
    }
    const refused = [{ stored: ['TOKEN'] }, { entries: [], stored: ['TOKEN'] }, { always: true }, { entries: [{ ...typed, scope: 'project' }] }, { entries: [typed, { ...typed, scope: 'all' }] }];
    for (const over of refused) assert.equal(computerMay(secrets(over)), false, JSON.stringify(over));
  });

  it('answers Claude’s limit, but never with another account', () => {
    assert.equal(computerMay({ t: 'limitAnswer', questionId: 'q1', choice: 'codex' }), true);
    assert.equal(computerMay({ t: 'limitAnswer', questionId: 'q1', choice: 'account:router' }), false);
  });
});

/** Every message the server sends, decided for a linked computer: as is, without what it may not have, or never. */
const SEES: Record<ServerMessage['t'], 'send' | 'redact' | 'deny'> = {
  session: 'send', forgotten: 'send', ev: 'send', aside: 'send', partial: 'send', log: 'send', commands: 'send', folderCommands: 'send',
  models: 'send', directories: 'send', folderInfo: 'send', trustNeeded: 'send', quota: 'send', branches: 'send', rewindPreview: 'send', changes: 'send', git: 'send', gitStale: 'send', gitFiles: 'send', gitDone: 'send', pr: 'send', prFiles: 'send', paths: 'send', conversations: 'send',
  workerStatus: 'send', limitQuestions: 'send', toast: 'send', browser: 'send', folder: 'send', file: 'send', inspection: 'send',
  took: 'send', terminalTabs: 'send', terminalOpened: 'send', terminalOutput: 'send',
  hello: 'redact', claude: 'redact', preferences: 'redact',
  absence: 'deny', deviceScope: 'deny', push: 'deny', rootSuggestions: 'deny', setup: 'deny', forges: 'deny', terminals: 'deny', crew: 'deny', agents: 'deny',
  claudeUpdate: 'deny', agentUpdate: 'deny', claudeAccount: 'deny', accounts: 'deny', appUpdate: 'deny', notes: 'deny', note: 'deny', noteMatches: 'deny',
  automata: 'deny', automatonLog: 'deny', automatonEvents: 'deny', triggers: 'deny', teams: 'deny', teamError: 'deny', keys: 'deny', triggerError: 'deny', agentRoles: 'deny',
  searchResults: 'deny', costs: 'deny', mods: 'deny', modAnswer: 'deny', tools: 'deny', computer: 'deny', computerApps: 'deny', modCreated: 'deny', modEnv: 'deny', modStore: 'deny', logs: 'deny', logEntry: 'deny', devices: 'deny',
  machines: 'deny', machine: 'deny', machineCut: 'deny', places: 'deny',
  simulator: 'deny', simulatorDevices: 'deny', simulatorElements: 'deny', simulatorSupport: 'deny', androidSupport: 'deny', simulatorApp: 'deny', simulatorSettings: 'deny', simulatorLog: 'deny', installedApps: 'deny', iosFolders: 'deny',
};

const agent = { id: 'acp-goose', name: 'Goose', on: true, model: '' } as const;
const preferences = { agents: [{ ...agent, command: 'OPENAI_API_KEY=sk-live-1 goose acp' }], timeFormat: '24h' } as unknown as Preferences;
const claude = { found: true, version: '2.1.0', path: '/Users/ada/.local/bin/claude' };

describe('what a linked computer is sent', () => {
  it('is decided for every message type, and nothing not listed reaches it', () => {
    for (const [t, decision] of Object.entries(SEES)) {
      const message = { t, claude, preferences } as unknown as ServerMessage;
      const shown = forComputer(message);
      if (decision === 'send') assert.equal(shown, message, t);
      else if (decision === 'deny') assert.equal(shown, null, t);
      else assert.ok(shown && shown !== message, t);
    }
    assert.equal(forComputer({ t: 'machineSecrets', token: 'x' } as unknown as ServerMessage), null);
  });

  it('gets hello without the mods, the crew, the editors, the app’s update, Claude Code’s path nor the agents’ commands', () => {
    const hello = {
      t: 'hello', claude, preferences, sessions: [], roots: ['/work'], mods: [{ id: 'ventes' }], crew: [{ name: 'Ada' }],
      editors: [{ id: 'code', name: 'Code' }], appUpdate: { state: 'ready' }, absence: { since: 1 },
      modCatalog: [{ id: 'jira' }], computers: { s1: { on: true, phase: 'acting', app: { bundleId: 'com.apple.Notes', name: 'Notes' } } }, computerSupport: 'yes',
      simulators: { s1: { name: 'iPhone', phase: 'live' } }, simulatorApps: { s1: {} }, simulatorSupport: 'yes', androidSupport: 'yes', iosFolders: ['/work/app'],
    } as unknown as ServerMessage;
    const shown = forComputer(hello);
    assert.equal(shown?.t, 'hello');
    if (shown?.t !== 'hello') return;
    assert.deepEqual({ mods: shown.mods, crew: shown.crew, editors: shown.editors, appUpdate: shown.appUpdate, absence: shown.absence }, { mods: [], crew: [], editors: [], appUpdate: null, absence: null });
    assert.deepEqual([shown.modCatalog, shown.computers, shown.computerSupport], [[], undefined, undefined]);
    assert.ok(!/simulator|android|iosFolders/i.test(JSON.stringify(shown)));
    assert.deepEqual(shown.claude, { found: true, version: '2.1.0' });
    assert.deepEqual(shown.preferences.agents, [agent]);
    assert.deepEqual(shown.roots, ['/work']);
  });

  it('gets the settings’ changes and Claude Code’s version redacted the same way', () => {
    const changed = forComputer({ t: 'preferences', preferences, roots: [], onboarded: true, claudeDefaults: {} } as unknown as ServerMessage);
    assert.ok(!JSON.stringify(changed).includes('sk-live-1'));
    assert.deepEqual(forComputer({ t: 'claude', claude }), { t: 'claude', claude: { found: true, version: '2.1.0' } });
  });
});

describe('one broadcast to every screen', () => {
  const master: Caller = { kind: 'master' };
  const phone: Caller = { kind: 'device', deviceId: 'phone' };
  const computer: Caller = { kind: 'device', deviceId: 'laptop', computer: true };
  const keys = { t: 'keys', state: { storage: 'memory', keys: [] } } as unknown as ServerMessage;
  const full = { ...DEFAULT_DEVICE_PERMISSIONS, full: true };
  const orders: Caller[][] = [[master, phone, computer], [master, computer, phone], [phone, master, computer], [phone, computer, master], [computer, master, phone], [computer, phone, master]];
  /** what each gets, one row per order of serving them: all the same, whoever is first */
  const served = (message: ServerMessage, permissions: typeof full, to: 'all' | 'master') => orders.map((order) => {
    const payloadFor = fanOut(message, 'whole', permissions, to);
    return Object.fromEntries(order.map((caller) => [caller.kind === 'master' ? 'master' : caller.deviceId, payloadFor(caller)]));
  });
  const all = (expected: { master: string; phone: string | null; laptop: string | null }) => orders.map(() => expected);

  it('never hands one kind what was worked out for another', () => {
    assert.deepEqual(served(keys, DEFAULT_DEVICE_PERMISSIONS, 'all'), all({ master: 'whole', phone: null, laptop: null }));
    assert.deepEqual(served(keys, full, 'all'), all({ master: 'whole', phone: 'whole', laptop: null }));
    assert.deepEqual(served({ t: 'forgotten', sessionId: 's1' }, DEFAULT_DEVICE_PERMISSIONS, 'all'), all({ master: 'whole', phone: 'whole', laptop: 'whole' }));
  });

  it('keeps what is for this computer’s browsers from a linked computer, a phone’s full access on or off', () => {
    const toast: ServerMessage = { t: 'toast', kind: 'info', text: 'x' };
    assert.deepEqual(served(toast, DEFAULT_DEVICE_PERMISSIONS, 'master'), all({ master: 'whole', phone: null, laptop: null }));
    assert.deepEqual(served(toast, full, 'master'), all({ master: 'whole', phone: 'whole', laptop: null }));
  });

  it('sends a redacted message redacted', () => {
    const payloadFor = fanOut({ t: 'claude', claude }, 'whole', DEFAULT_DEVICE_PERMISSIONS, 'all');
    for (const caller of [phone, computer]) assert.equal(payloadFor(caller), JSON.stringify({ t: 'claude', claude: { found: true, version: '2.1.0' } }));
    assert.equal(payloadFor(master), 'whole');
  });
});

describe('a linked computer and the machines of this one', () => {
  const sessionId = 'abcdefgh_s1';

  it('reaches none: no id with a machine’s prefix, no machine field', () => {
    const messages: (ClientMessage & { machine?: string })[] = [
      { t: 'send', sessionId, text: 'hi' }, { t: 'log', sessionId, after: 0 }, { t: 'terminalAttach', terminalId: sessionId },
      { t: 'limitAnswer', questionId: sessionId, choice: 'wait' }, { t: 'limitAnswer', questionId: 'q', choice: 'wait', sessions: ['s1', sessionId] },
      { t: 'directories', machine: 'abcdefgh' }, { t: 'create', options: { cwd: '/w' }, machine: 'abcdefgh' }, { t: 'folderInfo', cwd: '/w', machine: 'abcdefgh' },
    ];
    for (const message of messages) assert.equal(computerMay(message), false, JSON.stringify(message));
  });

  it('neither links nor manages one, nor hears of one', () => {
    for (const message of [{ t: 'machineLink', address: 'x' }, { t: 'machineLinkCancel' }, { t: 'machineRename', id: 'abcdefgh', name: 'x' }, { t: 'machineRemove', id: 'abcdefgh' }, { t: 'machineRetry', id: 'abcdefgh' }] as const) assert.equal(computerMay(message), false);
    assert.equal(forComputer({ t: 'machines', machines: [], linking: null }), null);
    assert.equal(forComputer({ t: 'machine', id: 'abcdefgh', sessions: [], hello: {} as never }), null);
    const hello = { t: 'hello', claude: { found: false }, preferences: DEFAULT_PREFERENCES, machines: [{ id: 'abcdefgh', name: 'box', address: 'https://box.example.ts.net', state: 'online', sessions: [] }] } as unknown as ServerMessage;
    assert.equal(JSON.stringify(forComputer(hello)).includes('box'), false);
  });
});
