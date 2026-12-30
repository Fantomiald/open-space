import assert from 'node:assert/strict';
import { beforeEach, describe, it } from 'node:test';
import type { ClientMessage, LoggedEvent, Preferences, ServerMessage, SessionInfo } from '../../shared/protocol.ts';

const stored = new Map<string, string>();
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value), removeItem: (key: string) => stored.delete(key) },
});
Object.defineProperty(globalThis, 'window', { configurable: true, value: { innerWidth: 1600, innerHeight: 1000, addEventListener: () => undefined } });

const { commandsIn, outdatedSessions, useSessions } = await import('./sessions.ts');
const { folderChoices } = await import('./triggers.ts');
const { awaySince, fileUrl, homeOf, offlineName, onComputer, startState, placeOf, projectFolder, reachOf, uploadUrl, windowAsks } = await import('./machines.ts');
const { readDraft, writeDraft } = await import('./drafts.ts');
const { useLineComments } = await import('./line-comments.ts');
const { projectsOf } = await import('./projects.ts');
const { formatClock, formatDay } = await import('../lib/format.ts');

const M = 'abcd1234';
const THERE = `${M}_s1`;

const session = (id: string, more: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, cwd: '/work/app', model: '', activeModel: '', permissionMode: 'auto', state: 'wait', stateSince: 1000, createdAt: 0, turns: 1, permissions: [],
  subagents: [], command: '', lastMessage: '', resumable: true, lastSeq: 2, ...(id.startsWith(`${M}_`) ? { machine: M } : {}), ...more,
});
const info = (state: string, sessions: SessionInfo[] = []) => ({ id: M, name: 'Studio', state, sessions });
const hello = (sessions: SessionInfo[], machines?: ReturnType<typeof info>[]) => ({
  t: 'hello', claude: { found: true }, roots: ['/work'], sessions, commands: [{ name: 'here' }], folderCommands: {}, models: [{ value: 'local', label: 'Local', efforts: [] }], quota: null, build: '', crew: [],
  preferences: { language: 'en', agentNote: 'mine' } as Preferences, onboarded: true, rootsLocked: false, claudeDefaults: {}, appUpdate: null, browsers: {}, browserAvailable: true,
  ...(machines ? { machines } : {}),
}) as unknown as ServerMessage;
const theirs = {
  claude: { found: false }, roots: ['/srv'], commands: [{ name: 'there' }], folderCommands: { '/work/app': [{ name: 'deploy-there' }] }, models: [{ value: 'far', label: 'Far', efforts: [] }],
  quota: null, preferences: { language: 'fr', agentNote: 'theirs' }, browserAvailable: false, browsers: {}, workerStatus: { codex: 'ready' }, device: { scope: { messages: ['send', 'log'], preferences: [] } },
};
const snapshot = (sessions: SessionInfo[]) => ({ t: 'machine', id: M, sessions, hello: theirs }) as unknown as ServerMessage;
const think = (seq: number): LoggedEvent => ({ seq, at: seq, ev: { k: 'think', who: 'chef' } });

const receive = (message: ServerMessage) => useSessions.getState().receive(message);
const state = () => useSessions.getState();
const sent: ClientMessage[] = [];

/** A page as just loaded, with nothing kept. */
const fresh = () => {
  stored.clear();
  sent.length = 0;
  useSessions.setState({
    send: (message) => { sent.push(message); return true; },
    sessions: {}, logs: {}, logLoaded: {}, closedLogIds: [], columns: [], openIds: [], selectedId: null, free: { boxes: {}, order: [] }, seen: {}, machines: {},
    folderRepos: {}, startPoints: {}, branchLists: {}, folderCommands: {}, browsers: {}, conversations: null, directories: [], trustRequest: null, quota: null,
  });
  useLineComments.setState({ bySession: {} });
};

/** The laptop's hello, then what the machine says. */
const linked = () => {
  receive(hello([session('here')], [info('online')]));
  receive(snapshot([session(THERE)]));
};

describe('a machine linked to this computer', () => {
  beforeEach(fresh);

  it('puts its sessions beside this computer’s', () => {
    linked();
    assert.deepEqual(Object.keys(state().sessions).sort(), [THERE, 'here']);
    assert.equal(state().machines[M].name, 'Studio');
    assert.equal(state().machines[M].state, 'online');
  });

  it('replaces the sessions of that machine only', () => {
    linked();
    receive(snapshot([session(`${M}_s2`)]));
    assert.deepEqual(Object.keys(state().sessions).sort(), [`${M}_s2`, 'here']);
  });

  it('forgets a session of the machine without touching a local one', () => {
    linked();
    writeDraft('here', 'mine');
    receive({ t: 'forgotten', sessionId: THERE } as ServerMessage);
    assert.deepEqual(Object.keys(state().sessions), ['here']);
    assert.equal(readDraft('here'), 'mine');
  });

  it('keeps the draft, the comments, the window and the thread while it is away, and catches up with no gap nor double', () => {
    linked();
    state().select(THERE);
    receive({ t: 'log', sessionId: THERE, events: [think(1), think(2)] } as ServerMessage);
    writeDraft(THERE, 'half written');
    useLineComments.getState().put(THERE, { path: 'a.ts', side: 'new', line: 1, code: 'x', text: 'why?' });
    useSessions.setState({ seen: { [THERE]: 2 } });
    sent.length = 0;

    // the laptop's server restarted: its link to the machine has said nothing yet
    receive(hello([session('here')], [info('connecting')]));
    assert.deepEqual(state().openIds, [THERE]);
    assert.ok(state().sessions[THERE]);
    assert.equal(readDraft(THERE), 'half written');
    assert.equal(useLineComments.getState().bySession[THERE]?.length, 1);
    assert.equal(state().seen[THERE], 2);
    assert.equal(state().logs[THERE].length, 2);
    assert.deepEqual(sent.filter((message) => message.t === 'log'), []);

    receive(snapshot([session(THERE, { lastSeq: 4 })]));
    // its own link spoke: the standing one being behind must not make the page refuse to ask for what was missed
    assert.equal(state().machines[M].state, 'online');
    assert.deepEqual(sent.filter((message) => message.t === 'log'), [{ t: 'log', sessionId: THERE, after: 2 }]);
    receive({ t: 'log', sessionId: THERE, events: [think(2), think(3), think(4)] } as ServerMessage);
    assert.deepEqual(state().logs[THERE].map((event) => event.seq), [1, 2, 3, 4]);
    assert.deepEqual(state().openIds, [THERE]);
    assert.equal(readDraft(THERE), 'half written');
  });

  it('brings a window back after a reload, once the machine says its sessions', () => {
    stored.set('poste:layout', JSON.stringify({ columns: [[THERE], ['here']], selectedId: THERE }));
    writeDraft(THERE, 'still there');
    receive(hello([session('here')], [info('connecting')]));
    assert.deepEqual(state().openIds, ['here']);
    assert.equal(readDraft(THERE), 'still there');

    // a second reload before it is back loses nothing either
    useSessions.setState({ columns: [], openIds: [], selectedId: null, sessions: {} });
    receive(hello([session('here')], [info('offline')]));
    receive(snapshot([session(THERE)]));
    assert.deepEqual([...state().openIds].sort(), [THERE, 'here']);
    assert.equal(stored.get('poste:awaited'), '{}');
  });

  it('lets go of what belongs to a session the machine no longer has', () => {
    linked();
    state().select(THERE);
    writeDraft(THERE, 'gone with it');
    useSessions.setState({ seen: { [THERE]: 2 } });
    receive(snapshot([]));
    assert.deepEqual(state().openIds, []);
    assert.equal(state().logs[THERE], undefined);
    assert.equal(readDraft(THERE), '');
    assert.equal(state().seen[THERE], undefined);
  });

  it('lets go of everything of a machine once it is removed, and of nothing else', () => {
    linked();
    state().select('here');
    state().toggleOpen(THERE);
    writeDraft(THERE, 'theirs');
    writeDraft('here', 'mine');
    receive({ t: 'machines', machines: [], linking: null } as ServerMessage);
    assert.deepEqual(Object.keys(state().sessions), ['here']);
    assert.deepEqual(state().openIds, ['here']);
    assert.deepEqual(state().machines, {});
    assert.equal(readDraft(THERE), '');
    assert.equal(readDraft('here'), 'mine');
  });

  it('shows no session of a machine it cannot work with, and keeps the drafts', () => {
    linked();
    writeDraft(THERE, 'theirs');
    receive({ t: 'machines', machines: [{ id: M, name: 'Studio', state: 'older' }], linking: null } as ServerMessage);
    assert.deepEqual(Object.keys(state().sessions), ['here']);
    assert.equal(state().machines[M].state, 'older');
    assert.equal(readDraft(THERE), 'theirs');
  });
});

describe('what a machine says of itself', () => {
  beforeEach(fresh);

  it('is never taken as this computer’s', () => {
    linked();
    const before = state();
    for (const message of [
      { t: 'preferences', preferences: { agentNote: 'theirs', language: 'fr' }, roots: ['/srv'], onboarded: false, claudeDefaults: { current: {}, outputStyles: ['x'] } },
      { t: 'trustNeeded', cwd: '/srv/repo', code: { hooks: ['rm'], mcpServers: [], settings: [], instructions: false } },
      { t: 'quota', quota: { fiveHour: 99, resetsAt: null, windows: [] } },
      { t: 'models', models: [] },
      { t: 'commands', commands: [] },
      { t: 'claude', claude: { found: false } },
      { t: 'directories', directories: ['/srv/a'] },
      { t: 'workerStatus', workers: { gemini: 'ready' }, needsNode: ['browser'] },
      { t: 'limitQuestions', questions: [{ id: `${M}_q` }] },
      { t: 'crew', crew: [] },
      { t: 'devices', state: {} },
    ]) receive({ ...message, machine: M } as ServerMessage);
    const after = state();
    for (const key of ['preferences', 'roots', 'onboarded', 'claudeDefaults', 'trustRequest', 'quota', 'models', 'commands', 'claude', 'directories', 'workerStatus', 'needsNode', 'limitQuestions', 'crew', 'devices'] as const) {
      assert.equal(after[key], before[key], key);
    }
  });

  it('is found on the session’s computer', () => {
    linked();
    const there = homeOf(state(), state().sessions[THERE]);
    assert.deepEqual([there.roots, there.browserAvailable, there.models[0].value, there.workerStatus?.codex], [['/srv'], false, 'far', 'ready']);
    const here = homeOf(state(), state().sessions.here);
    assert.deepEqual([here.roots, here.browserAvailable, here.models[0].value], [['/work'], true, 'local']);
    assert.equal(homeOf(state(), state().sessions[THERE]), there, 'the same object until it changes, for a selector');
  });

  it('says who needs Node there, apart from this computer’s', () => {
    receive({ ...hello([session('here')], [info('online')]), needsNode: ['codex'] } as ServerMessage);
    receive(snapshot([session(THERE)]));
    const there = () => homeOf(state(), state().sessions[THERE]).needsNode;
    assert.deepEqual(there(), [], 'a machine that says nothing of it');
    receive({ t: 'workerStatus', workers: {}, needsNode: ['browser'], machine: M } as ServerMessage);
    assert.deepEqual([there(), state().needsNode], [['browser'], ['codex']]);
    receive({ t: 'workerStatus', workers: {}, machine: M } as ServerMessage);
    assert.deepEqual(there(), ['browser'], 'kept when not said');
    receive({ t: 'workerStatus', workers: {}, needsNode: [], machine: M } as ServerMessage);
    assert.deepEqual([there(), state().needsNode], [[], ['codex']]);
    receive({ t: 'machine', id: M, sessions: [session(THERE)], hello: { ...theirs, needsNode: ['codex'] } } as unknown as ServerMessage);
    assert.deepEqual(there(), ['codex']);
  });

  it('keeps the commands, the repository and the branches of a folder apart from those of the same path here', () => {
    linked();
    receive({ t: 'folderCommands', cwd: '/work/app', commands: [{ name: 'deploy-here' }] } as ServerMessage);
    assert.equal(commandsIn(state(), '/work/app')[0].name, 'deploy-here');
    assert.equal(commandsIn(state(), '/work/app', M)[0].name, 'deploy-there');
    assert.equal(commandsIn(state(), '/elsewhere', M)[0].name, 'there');
    receive({ t: 'folderCommands', cwd: '/work/app', commands: [{ name: 'newer' }], machine: M } as ServerMessage);
    assert.equal(commandsIn(state(), '/work/app', M)[0].name, 'newer');
    assert.equal(commandsIn(state(), '/work/app')[0].name, 'deploy-here');

    for (const [machine, branch] of [[undefined, 'main'], [M, 'dev']] as const) {
      receive({ t: 'folderInfo', cwd: '/work/app', repo: { branch }, ...(machine ? { machine } : {}) } as ServerMessage);
      receive({ t: 'branches', cwd: '/work/app', root: '/work/app', branches: [{ branch }], ...(machine ? { machine } : {}) } as ServerMessage);
    }
    assert.equal(state().folderRepos['/work/app']?.branch, 'main');
    assert.equal(state().folderRepos[placeOf(M, '/work/app')]?.branch, 'dev');
    assert.equal(state().branchLists['/work/app'].rows[0].branch, 'main');
    assert.equal(state().branchLists[placeOf(M, '/work/app')].rows[0].branch, 'dev');

    receive({ t: 'conversations', cwd: '/work/app', conversations: [], machine: M } as ServerMessage);
    assert.equal(state().conversations?.cwd, placeOf(M, '/work/app'));
  });

  it('keeps the same folder path on both computers as two projects', () => {
    linked();
    const projects = projectsOf(Object.values(state().sessions), {});
    assert.deepEqual(projects.map((project) => [project.folder, project.count]).sort(), [['/work/app', 1], [placeOf(M, '/work/app'), 1]].sort());
    assert.equal(new Set(projects.map((project) => project.name)).size, 2);
  });
});

describe('a folder or a session of a machine is not this computer’s', () => {
  beforeEach(fresh);

  it('where this computer’s folders are offered, or its Claude Code compared', () => {
    linked();
    const sessions = [session('here', { cwd: '/work/mine', claudeVersion: '1' }), session(THERE, { cwd: '/srv/theirs', claudeVersion: '1' })];
    assert.deepEqual(folderChoices(sessions, []), ['/work/mine']);
    assert.deepEqual(outdatedSessions(sessions, '2').map((each) => each.id), ['here']);
  });

  it('when a session just asked for is opened: one of the other computer appearing meanwhile is not it', () => {
    linked();
    state().createSession({ cwd: '/work/app' } as never);
    receive({ t: 'session', session: session(`${M}_new`) } as ServerMessage);
    assert.deepEqual(state().openIds, []);
    receive({ t: 'session', session: session('new') } as ServerMessage);
    assert.deepEqual(state().openIds, ['new']);

    state().duplicateSession(THERE);
    receive({ t: 'session', session: session('other') } as ServerMessage);
    receive({ t: 'session', session: session(`${M}_copy`) } as ServerMessage);
    assert.equal(state().selectedId, `${M}_copy`);
  });
});

describe('the address of a file', () => {
  it('goes through this computer for a session of a machine', () => {
    assert.equal(fileUrl('here', '/attachments/a.png'), '/attachments/a.png');
    assert.equal(fileUrl(THERE, '/attachments/a.png'), `/machines/${M}/attachments/a.png`);
  });
});

describe('which connection to a session’s computer this is', () => {
  beforeEach(() => { fresh(); useSessions.setState({ connection: 'live' }); });

  it('is one more at each connection made again, and none while the machine is not reached', () => {
    assert.equal(reachOf(state(), undefined), 0, 'this computer');
    receive(hello([], [info('online')]));
    assert.equal(reachOf(state(), M), null, 'the machine has not spoken to this page yet');
    receive(snapshot([session(THERE)]));
    const first = reachOf(state(), M);
    assert.ok(first);
    receive({ t: 'quota', quota: null, machine: M } as ServerMessage);
    assert.equal(reachOf(state(), M), first);
    receive({ t: 'machines', machines: [{ id: M, name: 'Studio', state: 'offline' }], linking: null } as ServerMessage);
    assert.equal(reachOf(state(), M), null);
    receive(snapshot([session(THERE)]));
    assert.ok(reachOf(state(), M));
    assert.notEqual(reachOf(state(), M), first);
    useSessions.setState({ connection: 'stopped' });
    assert.equal(reachOf(state(), M), null, 'this computer is not reached');
    useSessions.setState({ connection: 'live' });
    receive(hello([], [info('online')]));
    assert.equal(reachOf(state(), M), null, 'until the machine speaks to the new connection');
  });
});

describe('what a session’s window asks on its own', () => {
  beforeEach(() => { fresh(); useSessions.setState({ connection: 'live' }); });

  it('waits for its machine to have spoken to the page: just reloaded, it would be refused and said so', () => {
    receive(hello([], [info('online', [session(THERE)])]));
    assert.deepEqual(windowAsks(THERE, { reach: reachOf(state(), M), turns: 1, branch: true }), []);
    receive(snapshot([session(THERE)]));
    assert.deepEqual(windowAsks(THERE, { reach: reachOf(state(), M), turns: 1, branch: true }), [{ t: 'changes', sessionId: THERE }, { t: 'branch', sessionId: THERE, action: 'refresh' }]);
  });

  it('is asked at once of this computer: the changes of a session with turns, the branch of an isolated one', () => {
    assert.deepEqual(windowAsks('here', { reach: 0, turns: 0, branch: false }), [{ t: 'changes', sessionId: 'here' }]);
    assert.deepEqual(windowAsks('here', { reach: 0, turns: undefined, branch: false }), []);
  });
});

describe('the branches of a folder of a machine', () => {
  beforeEach(fresh);

  it('are asked of that machine, and the panel knows whose they are', () => {
    linked();
    sent.length = 0;
    state().openBranches('/work/app', M);
    assert.deepEqual([state().branchesFor, sent], [{ cwd: '/work/app', machine: M }, [{ t: 'branches', cwd: '/work/app', machine: M }]]);
    state().openBranches('/work/app');
    assert.deepEqual([state().branchesFor, sent[1]], [{ cwd: '/work/app' }, { t: 'branches', cwd: '/work/app' }]);
    state().openBranches(null);
    assert.equal(state().branchesFor, null);
  });
});

describe('a message for a machine that is away', () => {
  beforeEach(fresh);

  it('names it, so that the page keeps the text and says why', () => {
    receive(hello([session('here')], [info('offline', [session(THERE)])]));
    assert.equal(offlineName(state().machines, { t: 'send', sessionId: THERE, text: 'hi' }), 'Studio');
    assert.equal(offlineName(state().machines, { t: 'folderInfo', cwd: '/srv', machine: M }), 'Studio');
    assert.equal(offlineName(state().machines, { t: 'send', sessionId: 'here', text: 'hi' }), null);
    receive({ t: 'machines', machines: [{ id: M, name: 'Studio', state: 'online' }], linking: null } as ServerMessage);
    assert.equal(offlineName(state().machines, { t: 'send', sessionId: THERE, text: 'hi' }), 'Studio', 'online for this computer, not for this page yet');
    receive(snapshot([session(THERE)]));
    assert.equal(offlineName(state().machines, { t: 'send', sessionId: THERE, text: 'hi' }), null);
  });

  it('counts this page’s own link, whatever the list of machines says', () => {
    linked();
    receive({ t: 'machineCut', id: M });
    assert.equal(offlineName(state().machines, { t: 'send', sessionId: THERE, text: 'hi' }), 'Studio');
    assert.equal(reachOf(state(), M), null);
    receive(snapshot([session(THERE)]));
    assert.equal(offlineName(state().machines, { t: 'send', sessionId: THERE, text: 'hi' }), null);
  });

  it('keeps what did not reach it for the field of its session, all of it, once', () => {
    linked();
    const lost = (text: string) => receive({ t: 'toast', kind: 'error', text: 'x', machine: M, back: [{ sessionId: THERE, text }] });
    lost('first');
    lost('second');
    assert.equal(state().returned[THERE], 'first\nsecond');
    state().takeBack(THERE);
    assert.deepEqual(state().returned, {});
  });

  it('stops waiting for a copy the machine refused', () => {
    linked();
    state().duplicateSession(THERE);
    assert.equal(state().awaitingNew, true);
    receive({ t: 'toast', kind: 'error', text: 'no', machine: M });
    assert.equal(state().awaitingNew, false);
  });
});

describe('since when a machine is out of reach', () => {
  const at = new Date(2026, 11, 22, 14, 32).getTime();

  it('says nothing while the machine is not offline', () => {
    for (const state of ['online', 'connecting'] as const) assert.equal(awaySince({ state, seenAt: at }, at), null);
    assert.equal(awaySince(undefined, at), null);
  });

  it('says the time it was last there, with the day once that is not today', () => {
    assert.equal(awaySince({ state: 'offline', seenAt: at }, at + 60_000), formatClock(at));
    assert.equal(awaySince({ state: 'offline', seenAt: at }, at + 86_400_000), `${formatDay(at)} ${formatClock(at)}`);
  });

  it('is offline with no time when it was never reached', () => {
    assert.equal(awaySince({ state: 'offline' }, at), '');
  });
});

describe('a session asked of a machine', () => {
  beforeEach(() => { fresh(); useSessions.setState({ awaitingNew: false, machineStart: null, toasts: [] }); });

  const options = { cwd: '/srv/app', permissionMode: 'auto' as const };
  let started = 0;
  /** asks for it and says the id the page gave the request */
  const ask = (): string => {
    linked();
    started = 0;
    sent.length = 0;
    assert.equal(state().createSession(options, M, () => { started += 1; }), true);
    const [message] = sent;
    assert.ok(message.t === 'create' && message.options.ref);
    return message.options.ref;
  };
  const appears = (id: string, more: Partial<SessionInfo> = {}) => receive({ t: 'session', session: session(id, more) } as ServerMessage);
  const waiting = () => state().machineStart?.machine === M;
  const code = { hooks: ['SessionStart'], mcpServers: [], settings: [], instructions: false };

  it('names the machine, and waits until the session it asked for shows there', () => {
    const ref = ask();
    assert.deepEqual(sent, [{ t: 'create', options: { ...options, ref }, machine: M }]);
    assert.equal(waiting(), true);
    appears('mine');
    appears(`${M}_s8`);
    appears(`${M}_s7`, { ref: 'another-page' });
    assert.equal(started, 0, 'someone else’s session is not the one asked for');
    assert.equal(waiting(), true);
    appears(`${M}_s9`, { ref });
    assert.equal(started, 1);
    assert.equal(waiting(), false);
    assert.equal(state().selectedId, `${M}_s9`);
  });

  it('waits on through an error about anything else, of that machine or of this computer', () => {
    const ref = ask();
    receive({ t: 'toast', kind: 'error', text: 'no such file', machine: M } as ServerMessage);
    receive({ t: 'toast', kind: 'error', text: 'read ECONNRESET' });
    assert.equal(waiting(), true);
    appears(`${M}_s9`, { ref });
    assert.equal(started, 1);
  });

  it('waits no more once its request is refused, by the machine or by this computer', () => {
    let ref = ask();
    receive({ t: 'toast', kind: 'error', text: 'no such folder', machine: M, ref } as ServerMessage);
    assert.equal(waiting(), false);
    assert.equal(started, 0);
    ref = ask();
    receive({ t: 'toast', kind: 'error', text: 'Studio is offline', ref });
    assert.equal(waiting(), false);
    assert.equal(started, 0);
  });

  it('is not taken for another the machine says once the link is back', () => {
    const ref = ask();
    receive(snapshot([session(THERE), session(`${M}_s8`, { createdAt: 5 })]));
    assert.equal(started, 0);
    assert.equal(waiting(), true);
    receive(snapshot([session(THERE), session(`${M}_s8`), session(`${M}_s9`, { ref })]));
    assert.equal(started, 1);
    assert.equal(state().selectedId, `${M}_s9`);
  });

  it('says it may not have started when this computer’s server is found again without it', () => {
    ask();
    receive(hello([session('here')], [info('online', [session(`${M}_s8`)])]));
    assert.equal(waiting(), false);
    assert.equal(started, 0);
    assert.match(state().toasts.at(-1)?.text ?? '', /Studio/);
  });

  it('opens it when this computer’s server, found again, already has it', () => {
    const ref = ask();
    receive(hello([session('here')], [info('online', [session(`${M}_s9`, { ref })])]));
    assert.equal(started, 1);
    assert.equal(waiting(), false);
    assert.equal(state().toasts.length, 0);
  });

  it('waits no more once the machine cannot be worked with', () => {
    ask();
    receive({ t: 'machines', machines: [{ id: M, name: 'Studio', state: 'older' }], linking: null } as ServerMessage);
    assert.equal(waiting(), false);
    assert.equal(started, 0);
  });

  it('asks before trusting a folder of the machine, and sends the answer there', () => {
    ask();
    receive({ t: 'trustNeeded', cwd: '/srv/app', code, machine: M } as ServerMessage);
    assert.equal(state().trustRequest?.machine, M);
    sent.length = 0;
    state().answerTrust('folder');
    const [message] = sent;
    assert.ok(message.t === 'create' && message.options.ref);
    assert.deepEqual(message, { t: 'create', options: { ...options, trust: 'folder', ref: message.options.ref }, machine: M });
    appears(`${M}_s9`, { ref: message.options.ref });
    assert.equal(started, 1);
  });

  it('waits no more once the trust is refused', () => {
    ask();
    receive({ t: 'trustNeeded', cwd: '/srv/app', code, machine: M } as ServerMessage);
    state().answerTrust(null);
    assert.equal(waiting(), false);
  });

  it('keeps waiting while a session is started on this computer, whose own trust is asked here', () => {
    const ref = ask();
    state().createSession(options);
    receive({ t: 'trustNeeded', cwd: '/srv/app', code });
    assert.equal(state().trustRequest?.machine, undefined);
    sent.length = 0;
    state().answerTrust('folder');
    assert.deepEqual(sent, [{ t: 'create', options: { ...options, trust: 'folder' } }]);
    appears(`${M}_s9`, { ref });
    assert.equal(started, 1);
  });

  it('takes no question of trust from a machine nothing was asked of', () => {
    linked();
    state().createSession(options);
    receive({ t: 'trustNeeded', cwd: '/srv/app', code, machine: M } as ServerMessage);
    assert.equal(state().trustRequest, null);
  });
});

describe('what a new session on a computer is offered', () => {
  it('is only what that computer has', () => {
    const all = [session('here'), session(THERE)];
    assert.deepEqual(onComputer(all).map((each) => each.id), ['here']);
    assert.deepEqual(onComputer(all, M).map((each) => each.id), [THERE]);
  });

  it('takes the project picked in the header only when it is a folder of that computer', () => {
    assert.equal(projectFolder('/work/app'), '/work/app');
    assert.equal(projectFolder('/work/app', M), '');
    assert.equal(projectFolder(`${M}:/srv/app`, M), '/srv/app');
    assert.equal(projectFolder(`${M}:/srv/app`), '');
    assert.equal(projectFolder('C:\\work'), 'C:\\work');
  });

  it('receives the files attached for it', () => {
    assert.equal(uploadUrl('a b.txt'), '/upload?name=a%20b.txt');
    assert.equal(uploadUrl('a b.txt', M), `/machines/${M}/upload?name=a%20b.txt`);
  });
});

describe('whether a session can start on a machine', () => {
  beforeEach(fresh);

  it('not before this page has heard it, even once it is listed as online', () => {
    receive(hello([session('here')], [info('online')]));
    assert.equal(startState(state().machines[M]), 'connecting', 'no folder of it is known yet');
    receive(snapshot([session(THERE)]));
    assert.equal(startState(state().machines[M]), null);
  });

  it('nor after this computer’s server is found again, until the machine speaks to that connection', () => {
    linked();
    receive(hello([session('here')], [info('online')]));
    assert.equal(startState(state().machines[M]), 'connecting', 'it would be refused');
    receive(snapshot([session(THERE)]));
    assert.equal(startState(state().machines[M]), null);
  });

  it('nor once the socket to this computer opens again, before its hello', async () => {
    linked();
    const sockets: { onopen?: () => void }[] = [];
    class Socket { static readonly OPEN = 1; onopen?: () => void; constructor() { sockets.push(this); } }
    Object.assign(globalThis, { WebSocket: Socket, location: { protocol: 'http:', host: '127.0.0.1' } });
    (await import('../net/connection.ts')).connect();
    await new Promise(setImmediate);
    sockets[0].onopen?.();
    assert.equal(state().connection, 'live');
    assert.equal(startState(state().machines[M]), 'connecting', 'what is asked now would be refused, and said so');
  });

  it('not while it is away', () => {
    linked();
    receive({ t: 'machines', machines: [{ id: M, name: 'Studio', state: 'offline' }], linking: null } as ServerMessage);
    assert.equal(startState(state().machines[M]), 'offline');
  });
});
