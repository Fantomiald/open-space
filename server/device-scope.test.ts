import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { Messenger } from '../shared/messengers.ts';
import { NO_TRIGGERS, type Trigger } from '../shared/triggers.ts';
import type { ClientMessage, ServerMessage } from '../shared/protocol.ts';
import { deviceMay, deviceMaySwitch, deviceScope, deviceSession, forDevice } from './device-scope.ts';
import { DEFAULT_DEVICE_PERMISSIONS, DEVICE_PERMISSIONS, NO_DEVICES, parseDevicePermissions, type DeviceKind, type DevicePermission, type DevicePermissions } from '../shared/devices.ts';
import { parseClientMessage } from './messages.ts';
import { DEFAULT_PREFERENCES } from './settings.ts';

const NONE: DevicePermissions = { notes: false, files: false, branches: false, triggers: false, preferences: false, full: false };
/** Every permission but full access, which lets everything through. */
const ALL: DevicePermissions = { notes: true, files: true, branches: true, triggers: true, preferences: true, full: false };
const FULL: DevicePermissions = { ...NONE, full: true };
/** The permissions that each open their own messages. */
const SCOPED = DEVICE_PERMISSIONS.filter((permission) => permission !== 'full');

const allowed: ClientMessage[] = [
  { t: 'log', sessionId: 's1', after: 0 },
  { t: 'answer', sessionId: 's1', requestId: 'r1', decision: 'allow' },
  { t: 'reply', sessionId: 's1', requestId: 'r1', answers: { 'Which one?': 'Blue' } },
  { t: 'send', sessionId: 's1', text: 'go on' },
  { t: 'interrupt', sessionId: 's1' },
  { t: 'create', options: { cwd: '/work/app', permissionMode: 'acceptEdits' } },
  { t: 'create', options: { cwd: '/work/app', trust: 'restricted' } },
  { t: 'create', options: { cwd: '/work/app', resumeId: 'c1' } },
  { t: 'create', options: { cwd: '/work/app', provider: 'claude' } },
  { t: 'conversations', cwd: '/work/app' },
  { t: 'presence', active: true },
  { t: 'close', sessionId: 's1' },
  { t: 'forget', sessionId: 's1', branch: 'keep' },
  { t: 'duplicate', sessionId: 's1' },
  { t: 'rename', sessionId: 's1', name: 'Ada' },
  { t: 'tags', sessionId: 's1', tags: ['web'] },
  { t: 'tune', sessionId: 's1', permissionMode: 'plan' },
  { t: 'stopTask', sessionId: 's1', taskId: 't1' },
  { t: 'rest', sessionId: 's1' },
  { t: 'wake', sessionId: 's1' },
  { t: 'unread', sessionId: 's1' },
  { t: 'dismissPending', sessionId: 's1', id: 'p1' },
  { t: 'changes', sessionId: 's1' },
  { t: 'branches', cwd: '/work/app' },
  { t: 'costs' },
  { t: 'modSeen', id: 'ventes' },
  { t: 'pushSubscribe', subscription: { endpoint: 'https://fcm.googleapis.com/fcm/send/abc', keys: { p256dh: 'p', auth: 'a' } } },
  { t: 'pushUnsubscribe' },
];

/** Never a device's, whatever the desktop switched on. */
const refused: ClientMessage[] = [
  { t: 'create', options: { cwd: '/work/app', trust: 'folder' } },
  { t: 'create', options: { cwd: '/work/app', provider: 'opencode', permissionMode: 'auto' } },
  { t: 'saveKey', name: 'TOKEN', value: 'x', scope: { kind: 'all' } },
  { t: 'secrets', sessionId: 's1', entries: [{ name: 'TOKEN', value: 'x' }] },
  { t: 'externalMcp', enabled: true },
  { t: 'deviceOffer', via: 'tailscale', kind: 'mobile' },
  { t: 'accessRetry' },
  { t: 'deviceDecide', requestId: 'r', allow: true },
  { t: 'deviceRevokeAll' },
  { t: 'onboard', preferences: {} as never },
  { t: 'writeFile', sessionId: 's1', path: 'a.ts', text: '', version: '0123456789abcdef' },
  { t: 'fileAction', sessionId: 's1', action: { kind: 'delete', path: 'a.ts' } },
  { t: 'revealFile', sessionId: 's1', path: 'a.ts' },
  { t: 'shell', sessionId: 's1', command: 'ls' },
  { t: 'openTerminal' },
  { t: 'saveTrigger', trigger: {} as never },
  // what writes a command, or brings an older one back
  { t: 'saveTeam', team: {} as never },
  { t: 'restoreTrigger', id: 'abcdef1234', at: 1 },
  { t: 'remoteControl', sessionId: 's1', enabled: true },
  // the user's MCP servers: read, added, removed and signed in to from the computer
  { t: 'tools' }, { t: 'addTool', tool: 'linear' }, { t: 'addServer', name: 'mine', url: 'https://mcp.example.com' }, { t: 'removeServer', name: 'linear' },
  { t: 'connection', id: '0123456789abcdef', do: 'login' }, { t: 'nameConnection', id: '0123456789abcdef', label: 'Work' },
  { t: 'serverLogin', name: 'linear', account: '' }, { t: 'serverLoginCancel', name: 'linear', account: '' }, { t: 'serverLogout', name: 'linear', account: '' },
];

/** What each permission opens, as Settings > Devices promises it. */
const OPENS: Record<Exclude<DevicePermission, 'full'>, ClientMessage[]> = {
  notes: [
    { t: 'notes' }, { t: 'readNote', name: 'a.md' }, { t: 'writeNote', name: 'a.md', text: '', version: null }, { t: 'deleteNote', name: 'a.md' },
    { t: 'renameNote', name: 'a.md', newName: 'b.md' }, { t: 'searchNotes', query: 'x' },
  ],
  files: [{ t: 'listFolder', sessionId: 's1', folder: '' }, { t: 'readFile', sessionId: 's1', path: 'a.ts' }, { t: 'inspect', sessionId: 's1', view: 'mcp' }, { t: 'findPaths', id: 0, query: 'src', sessionId: 's1' }],
  branches: [{ t: 'branch', sessionId: 's1', action: 'merge' }, { t: 'cleanBranches', cwd: '/work/app', branches: [] }, { t: 'forget', sessionId: 's1', branch: 'discard' }, { t: 'rewind', sessionId: 's1', before: 2, files: true }, { t: 'previewRewind', sessionId: 's1', before: 2 }, { t: 'undoRewind', sessionId: 's1' }, { t: 'retry', sessionId: 's1' }, { t: 'showVersion', sessionId: 's1', version: 0 }],
  triggers: [{ t: 'runTrigger', id: 'abcdef1234' }, { t: 'cancelTriggerRun', id: 'abcdef1234' }],
  preferences: [{ t: 'preferences', preferences: { timestamps: true, turnDuration: false } }],
};

/** Every combination of the permissions, without full access. */
const combinations: DevicePermissions[] = Array.from({ length: 2 ** SCOPED.length }, (_, bits) =>
  ({ ...NONE, ...Object.fromEntries(SCOPED.map((permission, index) => [permission, (bits & (1 << index)) !== 0])) }) as DevicePermissions);

/** A device's `preferences` message as the server reads it off the socket. */
const preferencesMessage = (preferences: Record<string, unknown>) => {
  const message = parseClientMessage({ t: 'preferences', preferences });
  assert.ok(message);
  return message;
};

describe('what a linked device may send', () => {
  it('follows, answers, writes to, starts, resumes and manages sessions, with no permission on', () => {
    for (const message of allowed) assert.equal(deviceMay(message, NONE), true, JSON.stringify(message));
  });

  it('never touches the trust, the keys, the MCP access, the devices, the terminal nor a file’s writing, even with every permission on', () => {
    for (const message of refused) assert.equal(deviceMay(message, ALL), false, JSON.stringify(message));
  });

  it('answers Claude’s limit with an agent or by waiting, but never moves sessions onto a paid API-key account', () => {
    assert.equal(deviceMay({ t: 'limitAnswer', questionId: 'q1', choice: 'codex' }, NONE), true);
    assert.equal(deviceMay({ t: 'limitAnswer', questionId: 'q1', choice: 'wait' }, NONE), true);
    assert.equal(deviceMay({ t: 'switchProvider', sessionId: 's1', to: 'gemini' }, NONE), true);
    assert.equal(deviceMay({ t: 'limitAnswer', questionId: 'q1', choice: 'account:router' }, ALL), false);
    assert.equal(deviceMay({ t: 'limitAnswer', questionId: 'q1', choice: 'account:router' }, { ...ALL, full: true }), true);
  });

  it('starts a session on another agent than Claude only with full access', () => {
    const onAgent: ClientMessage = { t: 'create', options: { cwd: '/work/app', provider: 'codex', permissionMode: 'manual' } };
    assert.equal(deviceMay(onAgent, ALL), false);
    assert.equal(deviceMay(onAgent, { ...ALL, full: true }), true);
  });

  it('starts its sessions on Claude whatever the default agent, never on an API-key account', () => {
    const onKey = (account: string) => account === 'router';
    assert.deepEqual(deviceSession({ cwd: '/work/app', permissionMode: 'manual' }, onKey, true), { cwd: '/work/app', permissionMode: 'manual', provider: 'claude' });
    assert.deepEqual(deviceSession({ cwd: '/work/app', permissionMode: 'manual', account: 'perso' }, onKey, true)?.provider, 'claude');
    assert.equal(deviceSession({ cwd: '/work/app', permissionMode: 'manual', account: 'router' }, onKey, true), null);
    assert.deepEqual(deviceSession({ cwd: '/work/app', permissionMode: 'manual', provider: 'claude' }, onKey, false), { cwd: '/work/app', permissionMode: 'manual' }, 'without Claude Code, the agent of the settings');
    assert.equal(deviceSession({ cwd: '/work/app', permissionMode: 'manual', account: 'router' }, onKey, false), null);
  });

  it('moves a session onto another agent only while Claude’s limit holds it, and back to Claude at any time', () => {
    assert.equal(deviceMaySwitch('codex', { provider: undefined }), false);
    assert.equal(deviceMaySwitch('gemini', { provider: 'codex' }), false);
    assert.equal(deviceMaySwitch('codex', { provider: undefined, pausedUntil: 1 }), true);
    assert.equal(deviceMaySwitch('claude', { provider: 'codex' }), true);
    assert.equal(deviceMaySwitch('codex', { provider: 'codex' }), true, 'a pending switch called off');
    assert.equal(deviceMaySwitch('claude', undefined), false, 'a session gone');
  });

  it('is refused a message type nobody listed for it', () => {
    assert.equal(deviceMay({ t: 'machineAdd', name: 'nas' } as unknown as ClientMessage, ALL), false);
  });

  it('sends what a permission opens exactly while it is on, and its scope says so, for every combination', () => {
    for (const permissions of combinations) {
      const scope = deviceScope(permissions);
      for (const permission of SCOPED) {
        for (const message of OPENS[permission]) {
          assert.equal(deviceMay(message, permissions), permissions[permission], `${JSON.stringify(message)} under ${JSON.stringify(permissions)}`);
          if (message.t !== 'forget' && message.t !== 'preferences') assert.equal(scope.messages.includes(message.t), permissions[permission], `${message.t} in the scope under ${JSON.stringify(permissions)}`);
        }
      }
      for (const message of allowed) assert.ok(scope.messages.includes(message.t), `${message.t} always in the scope`);
      for (const message of refused) assert.ok(!scope.messages.includes(message.t) || message.t === 'create', `${message.t} never in the scope`);
    }
  });
});

describe('the settings a linked device may change', () => {
  it('changes how the threads read and look once the desktop allows it', () => {
    const message = preferencesMessage({ timeFormat: '24h', timestamps: true, turnDuration: false, detailedActions: true, windowStyle: 'dracula', threadFont: 'mono' });
    assert.equal(deviceMay(message, { ...NONE, preferences: true }), true);
    assert.equal(deviceMay(message, NONE), false);
  });

  it('never changes the settings a phone does not show', () => {
    for (const preferences of [{ copyOnSelect: true }, { aquarium: false }, { reduceMotion: true }, { autoPip: false }]) {
      assert.equal(deviceMay(preferencesMessage(preferences), ALL), false, JSON.stringify(preferences));
    }
  });

  it('never adds, changes nor removes an agent of the user’s, with any permission on, full access included', () => {
    for (const preferences of [{ agents: [{ id: 'acp-goose', name: 'Goose', command: 'goose acp', on: true, model: '' }] }, { agents: [], threadFont: 'mono' }]) {
      assert.equal(deviceMay(preferencesMessage(preferences), ALL), false, JSON.stringify(preferences));
      assert.equal(deviceMay(preferencesMessage(preferences), FULL), false, JSON.stringify(preferences));
    }
  });

  it('never changes the phone’s access nor the devices’ permissions, even with every permission on', () => {
    assert.equal(deviceMay(preferencesMessage({ devicePermissions: ALL }), ALL), false);
    assert.equal(deviceMay(preferencesMessage({ phoneAccess: true }), ALL), false);
  });

  it('never changes what sessions run with, nor the folders, the network or the alerts', () => {
    const forbidden = [
      { permissionMode: 'acceptEdits' }, { roots: ['/'] }, { defaultFolder: '/' }, { model: 'opus' }, { claude: { enableWorkflows: true } }, { hooksAddress: 'https://hooks.example.com' },
      { automataFolder: '/tmp/a' }, { journalFolder: '/tmp/j' }, { agentNote: 'x' }, { notifications: false }, { remoteByDefault: true }, { accountsBrowser: 'chrome' }, { keptSites: ['example.org'] }, { language: 'en' }, { pushDetail: 'full' },
    ];
    for (const preferences of forbidden) assert.equal(deviceMay(preferencesMessage(preferences), ALL), false, JSON.stringify(preferences));
  });

  it('is refused whole when one setting carried is not its to change', () => {
    assert.equal(deviceMay(preferencesMessage({ timestamps: true, phoneAccess: true }), ALL), false);
  });

  it('stars a note with the notes alone, and nothing else of the settings', () => {
    const notesOnly = { ...NONE, notes: true };
    assert.equal(deviceMay(preferencesMessage({ favoriteNotes: ['a.md'] }), notesOnly), true);
    assert.equal(deviceMay(preferencesMessage({ windowStyle: 'classic' }), notesOnly), false);
    assert.deepEqual(deviceScope(notesOnly).preferences, ['favoriteNotes']);
  });
});

describe('a change of the permissions', () => {
  it('applies to the next message and to the scope the device is sent', () => {
    let permissions: DevicePermissions = { ...NONE, files: true };
    const read: ClientMessage = { t: 'readFile', sessionId: 's1', path: 'a.ts' };
    assert.equal(deviceMay(read, permissions), true);
    permissions = { ...permissions, files: false };
    assert.equal(deviceMay(read, permissions), false);
    assert.ok(!deviceScope(permissions).messages.includes('readFile'));
    assert.equal(forDevice({ t: 'folder', sessionId: 's1', folder: '', entries: [] }, permissions), null);
  });
});

describe('what a linked device is sent', () => {
  it('gets neither the devices, the keys, nor a mod’s variables', () => {
    assert.equal(forDevice({ t: 'devices', state: NO_DEVICES }, ALL), null);
    assert.equal(forDevice({ t: 'keys', state: { storage: 'memory', keys: [] } } as unknown as ServerMessage, ALL), null);
    assert.equal(forDevice({ t: 'modEnv', id: 'ventes', env: { KEY: 'v' } }, ALL), null);
  });

  it('gets the sessions’ news, the past conversations and the costs as they are', () => {
    for (const message of [{ t: 'forgotten', sessionId: 's1' }, { t: 'conversations', cwd: '/work/app', conversations: [] }, { t: 'costs', report: {} as never }] satisfies ServerMessage[]) {
      assert.equal(forDevice(message, NONE), message);
    }
  });

  it('gets the notes and the files only while their permission is on', () => {
    const notes: ServerMessage = { t: 'notes', folder: '/j', files: [] };
    const file: ServerMessage = { t: 'file', sessionId: 's1', file: { path: 'a.ts', text: '', version: '0' }, outcome: 'read' };
    assert.equal(forDevice(notes, { ...NONE, notes: true }), notes);
    assert.equal(forDevice(notes, NONE), null);
    assert.equal(forDevice(file, { ...NONE, files: true }), file);
    assert.equal(forDevice(file, NONE), null);
  });

  it('is told what takes the places only with full access', () => {
    const places: ServerMessage = { t: 'places', live: 3, max: 12, shared: 10, locked: false, memory: 1, waiting: [{ title: 'nightly', since: 0 }] };
    assert.equal(forDevice(places, ALL), null);
    assert.equal(forDevice(places, FULL), places);
  });

  it('gets nothing of a message type nobody decided for it', () => {
    assert.equal(forDevice({ t: 'machineSecrets', token: 'x' } as unknown as ServerMessage, ALL), null);
  });

  it('is told the Claude account failed, not the command line that failed', () => {
    const failed = String.raw`Command failed: C:\x\claude.exe auth login`;
    const shown = forDevice({ t: 'claudeAccount', account: { loggedIn: false, failed } }, ALL);
    assert.ok(shown && 'account' in shown && shown.account.failed);
    assert.ok(!JSON.stringify(shown).includes('claude.exe'));
  });

  it('gets Claude Code’s version, never where it is installed on the computer', () => {
    const claude = { found: true, version: '2.1.0', path: '/Users/ada/.local/bin/claude' };
    const messages: ServerMessage[] = [
      { t: 'claude', claude },
      { t: 'hello', claude, sessions: [], preferences: {} } as unknown as ServerMessage,
      { t: 'claudeUpdate', update: { state: 'failed', text: `${claude.path}: permission denied` } },
    ];
    for (const message of messages) {
      const shown = forDevice(message, ALL);
      assert.ok(!JSON.stringify(shown).includes(claude.path), message.t);
      if (shown && 'claude' in shown) assert.deepEqual(shown.claude, { found: true, version: '2.1.0' });
    }
  });

  it('never gets the added agents’ commands, whose NAME=value words may be keys, unless it has full access', () => {
    const agent = { id: 'acp-goose', name: 'Goose', on: true, model: '' } as const;
    const preferences = { agents: [{ ...agent, command: 'OPENAI_API_KEY=sk-live-1 goose acp' }], timeFormat: '24h' } as const;
    const messages: ServerMessage[] = [
      { t: 'preferences', preferences, roots: [], onboarded: true, claudeDefaults: {} } as unknown as ServerMessage,
      { t: 'hello', claude: { found: false }, sessions: [], preferences } as unknown as ServerMessage,
    ];
    for (const message of messages) {
      for (const permissions of [NONE, ALL]) {
        const shown = forDevice(message, permissions);
        assert.ok(shown && 'preferences' in shown, message.t);
        assert.ok(!JSON.stringify(shown).includes('sk-live-1'), message.t);
        assert.deepEqual(shown.preferences.agents, [agent], 'its name is no secret');
        assert.equal(shown.preferences.timeFormat, '24h');
      }
      assert.equal(forDevice(message, FULL), message, 'full access gets it as the computer does');
    }
  });

  it('gets the triggers without the MCP key nor the webhooks’ tokens', () => {
    const trigger = { id: 'abcdef1234', token: 'secret-token', name: 'Jira' } as Trigger;
    const shown = forDevice({ t: 'triggers', state: { ...NO_TRIGGERS, triggers: [trigger], externalMcp: 'http://127.0.0.1:4848/mcp/external/key' } }, ALL);
    assert.equal(shown?.t === 'triggers' && shown.state.externalMcp, null);
    assert.equal(shown?.t === 'triggers' && shown.state.triggers[0]?.token, '');
    assert.equal(shown?.t === 'triggers' && shown.state.triggers[0]?.name, 'Jira');
  });

  it('gets the scripts without their commands nor their key names, in pipelines, in the runs\' crews and in triggers', () => {
    const script = { command: 'deploy --token', minutes: 5, keys: ['DEPLOY_TOKEN'] };
    const push = { id: 'm1', name: 'Push', job: '', command: '', prompt: '', model: '', effort: '' as const, after: [], script };
    const lead = { name: 'Nora', prompt: '', model: '', effort: '' as const };
    const team = { id: 'abcdefgh12', createdAt: 1, name: 'Ship', note: '', cwd: '/work/app', permissionMode: 'auto' as const, lead, members: [push] };
    const run = { id: 'run00001', teamId: team.id, teamName: 'Ship', at: 1, task: '', members: [], crew: { cwd: '/work/app', permissionMode: 'auto' as const, language: 'en' as const, lead, members: [push], agents: {} } };
    const trigger = { id: 'abcdef1234', token: 'secret-token', name: 'News', script: { ...script, cwd: '/work/app', only: true as const } } as unknown as Trigger;
    const messages: ServerMessage[] = [{ t: 'teams', state: { teams: [team], runs: [run] } }, { t: 'triggers', state: { ...NO_TRIGGERS, triggers: [trigger] } }];
    for (const message of messages) {
      for (const permissions of [NONE, ALL]) {
        const shown = JSON.stringify(forDevice(message, permissions));
        assert.ok(!shown.includes('deploy --token') && !shown.includes('DEPLOY_TOKEN'), shown);
        assert.match(shown, /"command":"","minutes":5,"keys":\[\]/, 'still a script, with nothing in it');
      }
      assert.equal(forDevice(message, FULL), message);
    }
    assert.equal(push.script.command, 'deploy --token', 'the computer keeps its own');
  });

  it('gets the messengers without their link codes: linking a chat to a bot is the computer’s decision', () => {
    const bot = { id: 'bot12345', name: 'Ops', linked: false, linkCode: '123456' } as Messenger;
    const shown = forDevice({ t: 'triggers', state: { ...NO_TRIGGERS, messengers: [bot] } }, ALL);
    assert.equal(shown?.t === 'triggers' && shown.state.messengers[0]?.linkCode, null);
    assert.equal(shown?.t === 'triggers' && shown.state.messengers[0]?.name, 'Ops');
  });
});

describe('a linked device with full access', () => {
  it('is off by default, and read as off from a settings file without it', () => {
    assert.equal(DEFAULT_DEVICE_PERMISSIONS.full, false);
    assert.equal(parseDevicePermissions({ notes: true })?.full, false);
    assert.equal(parseDevicePermissions({ full: 'yes' })?.full, false);
    assert.equal(parseDevicePermissions({ full: true })?.full, true);
  });

  it('sends everything a browser of this computer sends but the onboarding, with no other permission on', () => {
    for (const message of [...allowed, ...refused.filter((message) => message.t !== 'onboard'), ...Object.values(OPENS).flat()]) assert.equal(deviceMay(message, FULL), true, JSON.stringify(message));
    assert.equal(deviceMay(preferencesMessage({ theme: 'office', roots: ['/'], phoneAccess: false }), FULL), true);
    assert.equal(deviceMay({ t: 'restartApp' }, FULL), true);
  });

  it('never changes the devices’ permissions, which stay the computer’s', () => {
    assert.equal(deviceMay(preferencesMessage({ devicePermissions: NONE }), FULL), false);
    assert.equal(deviceMay(preferencesMessage({ language: 'fr', devicePermissions: FULL }), FULL), false);
    assert.equal(deviceMay({ t: 'onboard', preferences: {} as never }, FULL), false, 'the onboarding writes them all');
  });

  it('gets every message as it is, the devices, the keys and the triggers’ tokens included', () => {
    const trigger = { id: 'abcdef1234', token: 'secret-token', name: 'Jira' } as Trigger;
    const messages: ServerMessage[] = [
      { t: 'devices', state: NO_DEVICES },
      { t: 'keys', state: { storage: 'memory', keys: [] } } as unknown as ServerMessage,
      { t: 'modEnv', id: 'ventes', env: { KEY: 'v' } },
      { t: 'triggers', state: { ...NO_TRIGGERS, triggers: [trigger], externalMcp: 'http://127.0.0.1:4848/mcp/external/key' } },
      { t: 'claude', claude: { found: true, version: '2.1.0', path: '/Users/ada/.local/bin/claude' } },
    ];
    for (const message of messages) assert.equal(forDevice(message, FULL), message, message.t);
  });

  it('is told so in its scope, which lists the messages of no permission it lacks', () => {
    assert.equal(deviceScope(FULL).full, true);
    assert.equal(deviceScope(ALL).full, undefined);
  });

  it('lets a device follow and drive a mission\'s group, without its folders and prompts', () => {
    for (const message of [{ t: 'teamSay', runId: 'abcdefgh34', text: 'go' }, { t: 'approveTeamMember', runId: 'abcdefgh34', memberId: 'm1' }, { t: 'stopTeamRun', runId: 'abcdefgh34' }, { t: 'reopenTeamRun', runId: 'abcdefgh34' }, { t: 'relaunchTeamMember', runId: 'abcdefgh34', memberId: 'm1' }] as ClientMessage[]) {
      assert.equal(deviceMay(message, NONE), true, message.t);
    }
    assert.equal(deviceMay({ t: 'launchTeam', id: 'abcdefgh12', task: '' }, NONE), false);
    const lead = { name: 'Nora', prompt: 'secret brief', model: '', effort: '' as const };
    const member = { id: 'm1', name: 'Pico', job: '', command: '', prompt: 'secret part', model: '', effort: '' as const, after: [], afterYou: false };
    const crew = { cwd: '/Users/me/app', permissionMode: 'auto' as const, language: 'fr' as const, lead, members: [member], agents: { a1: { role: 'Dev', prompt: 'secret way', skills: [], model: '', effort: '' as const } } };
    const message: ServerMessage = { t: 'teams', state: { teams: [{ id: 'abcdefgh12', createdAt: 0, name: 'App', note: '', cwd: '/Users/me/app', permissionMode: 'auto', lead, members: [member] }], runs: [{ id: 'abcdefgh34', teamId: 'abcdefgh12', teamName: 'App', at: 0, task: 'go', members: [], crew }] } };
    const shown = JSON.stringify(forDevice(message, NONE));
    for (const secret of ['/Users/me', 'secret brief', 'secret part', 'secret way']) assert.ok(!shown.includes(secret), secret);
    assert.ok(shown.includes('Pico'));
    assert.equal(forDevice(message, FULL), message);
  });
});

describe('a phone and the machines of this computer', () => {
  const full = { ...DEFAULT_DEVICE_PERMISSIONS, full: true };
  const info = { id: 'abcdefgh', name: 'box', address: 'https://box.example.ts.net', state: 'online' as const };

  it('never links nor manages one, full access or not', () => {
    for (const permissions of [DEFAULT_DEVICE_PERMISSIONS, full]) {
      for (const message of [{ t: 'machineLink', address: 'x' }, { t: 'machineLinkCancel' }, { t: 'machineRename', id: info.id, name: 'x' }, { t: 'machineRemove', id: info.id }, { t: 'machineRetry', id: info.id }] as const) assert.equal(deviceMay(message, permissions), false);
    }
  });

  it('hears of them without their address, full access or not', () => {
    for (const permissions of [DEFAULT_DEVICE_PERMISSIONS, full]) {
      assert.deepEqual(forDevice({ t: 'machines', machines: [info], linking: { code: '123456' } }, permissions), { t: 'machines', machines: [{ id: info.id, name: 'box', state: 'online' }], linking: null });
      const hello = { t: 'hello', claude: { found: false }, preferences: DEFAULT_PREFERENCES, machines: [{ ...info, sessions: [] }] } as unknown as ServerMessage;
      const shown = JSON.stringify(forDevice(hello, permissions));
      assert.ok(shown.includes('box') && !shown.includes('ts.net'), shown);
    }
  });

  it('keeps which machine a message is about, once redacted', () => {
    assert.deepEqual(forDevice({ t: 'claude', claude: { found: true, path: '/bin/claude' }, machine: info.id }, DEFAULT_DEVICE_PERMISSIONS), { t: 'claude', claude: { found: true }, machine: info.id });
  });
});

describe('a phone and the other computers linked to this one', () => {
  const full = { ...DEFAULT_DEVICE_PERMISSIONS, full: true };
  const offered = (kind: DeviceKind): ServerMessage => ({
    t: 'devices', state: { ...NO_DEVICES, pairing: { via: 'tailscale', kind, url: 'https://laptop.example.ts.net/computer#id.code', expiresAt: 1, request: { id: 'r', name: 'box', code: '123456' } } },
  });

  it('never offers to link one nor answers one that asks, full access or not', () => {
    for (const permissions of [DEFAULT_DEVICE_PERMISSIONS, full]) {
      assert.equal(deviceMay({ t: 'deviceOffer', via: 'tailscale', kind: 'computer' }, permissions), false);
      for (const allow of [true, false]) assert.equal(deviceMay({ t: 'deviceDecide', requestId: 'r', allow }, permissions, 'computer'), false);
    }
  });

  it('still adds a phone with full access', () => {
    assert.equal(deviceMay({ t: 'deviceOffer', via: 'tailscale', kind: 'mobile' }, full), true);
    assert.equal(deviceMay({ t: 'deviceDecide', requestId: 'r', allow: true }, full, 'mobile'), true);
  });

  it('hears nothing of one being linked: neither its address nor who asks', () => {
    assert.equal(forDevice(offered('computer'), DEFAULT_DEVICE_PERMISSIONS), null);
    assert.deepEqual(forDevice(offered('computer'), full), { t: 'devices', state: NO_DEVICES });
    assert.deepEqual(forDevice(offered('mobile'), full), offered('mobile'));
  });
});

describe('the iOS simulator on a linked device', () => {
  const messages: ClientMessage[] = [
    { t: 'simulator', sessionId: 's1', action: { kind: 'home' } },
    { t: 'simulatorInput', sessionId: 's1', input: { kind: 'touch', type: 'begin', x: 0.5, y: 0.5 } },
    { t: 'simulatorApp', sessionId: 's1', action: { kind: 'launch' } },
    { t: 'simulatorSettings', sessionId: 's1', action: { kind: 'erase' } },
  ];

  it('is watched, never touched, whatever is allowed but full access', () => {
    for (const message of messages) {
      assert.equal(deviceMay(message, NONE), false, message.t);
      assert.equal(deviceMay(message, ALL), false, message.t);
      assert.equal(deviceMay(message, FULL), true, message.t);
    }
    const seen: ServerMessage = { t: 'simulator', sessionId: 's1', simulator: null };
    assert.deepEqual(forDevice(seen, NONE), seen);
    const failed = { t: 'simulator', sessionId: 's1', simulator: { name: 'iPhone', phase: 'failed', failure: { reason: 'boot', detail: '/Users/me/Library' } } } as unknown as ServerMessage;
    assert.ok(!JSON.stringify(forDevice(failed, ALL)).includes('/Users/me'), 'what simctl printed stays on the computer');
    assert.equal(forDevice({ t: 'simulatorDevices', devices: [] }, ALL), null);
    for (const message of [{ t: 'simulatorApp', sessionId: 's1', app: null }, { t: 'simulatorLog', sessionId: 's1', entries: [], cleared: true }, { t: 'installedApps', sessionId: 's1', apps: [] }, { t: 'simulatorElements', sessionId: 's1', udid: 'U', elements: [] }, { t: 'simulatorSettings', sessionId: 's1', settings: { appearance: null, contrast: null, textSize: null, place: null, bundleId: null, permissions: null } }] satisfies ServerMessage[]) assert.equal(forDevice(message, ALL), null, message.t);
  });
});

describe('the Mac apps, from a linked device', () => {
  const stop: ClientMessage = { t: 'computerStop', sessionId: 's1' };
  const computerOnly: ClientMessage[] = [
    { t: 'computer', sessionId: 's1', action: 'on' },
    { t: 'computer', sessionId: 's1', action: 'resume' },
    { t: 'computerAnswer', sessionId: 's1', cardId: 'c1', answer: 'allow' },
    { t: 'computerForget', bundleId: 'com.apple.Notes' },
  ];

  it('can always be stopped, and is turned on or agreed to at the computer only, full access included', () => {
    for (const permissions of [NONE, ALL, FULL]) {
      assert.equal(deviceMay(stop, permissions), true);
      for (const message of computerOnly) assert.equal(deviceMay(message, permissions), false, JSON.stringify(message));
    }
  });

  it('shows where it stands', () => {
    const message: ServerMessage = { t: 'computer', sessionId: 's1', computer: null };
    assert.equal(forDevice(message, NONE), message);
  });
});
