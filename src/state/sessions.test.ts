import assert from 'node:assert/strict';
import { after, before, describe, it } from 'node:test';
import type { ClientMessage, Preferences, ServerMessage, SessionInfo } from '../../shared/protocol.ts';

const stored = new Map<string, string>();
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value), removeItem: (key: string) => stored.delete(key) },
});
const { escapeReachesSessions, selectAttentionCount, useSessions } = await import('./sessions.ts');

const session = (id: string): SessionInfo => ({
  id, name: id, cwd: `/work/${id}`, model: '', activeModel: '', permissionMode: 'auto', state: 'wait', stateSince: 1000, createdAt: 0, turns: 1, permissions: [],
  subagents: [], command: '', lastMessage: '', resumable: true, lastSeq: 5,
});

const hello = (sessions: SessionInfo[]) => ({
  t: 'hello', claude: {}, roots: [], sessions, commands: [], folderCommands: {}, models: [], quota: null, build: '', crew: [],
  preferences: { language: 'fr' } as Preferences, onboarded: true, rootsLocked: false, claudeDefaults: {}, appUpdate: null, browsers: {}, browserAvailable: false,
}) as unknown as ServerMessage;

describe('what needs Node on this computer', () => {
  it('is what the hello says, kept when a status says nothing of it, cleared by an empty list', () => {
    const needs = () => useSessions.getState().needsNode;
    const receive = (message: object) => useSessions.getState().receive(message as ServerMessage);
    receive({ ...hello([]), needsNode: ['codex', 'browser'] });
    assert.deepEqual(needs(), ['codex', 'browser']);
    receive({ t: 'workerStatus', workers: {} });
    assert.deepEqual(needs(), ['codex', 'browser']);
    receive({ t: 'workerStatus', workers: {}, needsNode: [] });
    assert.deepEqual(needs(), []);
    receive({ t: 'workerStatus', workers: {}, needsNode: ['codex'] });
    receive(hello([]));
    assert.deepEqual(needs(), [], 'a hello that says nothing of it');
  });
});

describe('the windows a reload brings back', () => {
  it('ask the server for the conversation of each of them, not only of the one with the keyboard', () => {
    stored.set('poste:layout', JSON.stringify({ columns: [['ines'], ['alice']], selectedId: 'alice' }));
    const sent: ClientMessage[] = [];
    useSessions.setState({ send: (message) => { sent.push(message); return true; } });

    useSessions.getState().receive(hello([session('ines'), session('alice')]));

    assert.deepEqual(useSessions.getState().openIds, ['ines', 'alice']);
    const asked = sent.flatMap((message) => (message.t === 'log' ? [message.sessionId] : []));
    assert.deepEqual(asked.sort(), ['alice', 'ines']);
  });
});

describe('the toasts of Settings > Logs', () => {
  it('keeps the toasts the page raised, not those the server sent and keeps itself', () => {
    useSessions.setState({ shownToasts: [] });
    useSessions.getState().receive({ t: 'toast', kind: 'error', text: 'read ECONNRESET' });
    useSessions.getState().toast('info', 'copied');
    assert.deepEqual(useSessions.getState().shownToasts.map((toast) => toast.text), ['copied']);
  });

  it('empties them when the server says the logs were cleared, not on an empty list alone', () => {
    useSessions.setState({ shownToasts: [{ at: 1, level: 'info', source: 'toast', text: 'copied' }] });
    useSessions.getState().receive({ t: 'logs', entries: [] });
    assert.equal(useSessions.getState().shownToasts.length, 1);
    useSessions.getState().receive({ t: 'logs', entries: [], cleared: true });
    assert.deepEqual(useSessions.getState().shownToasts, []);
  });
});

describe('the logs of the sessions', () => {
  const think = { k: 'think', who: 'chef' } as const;

  it('lets go of the logs of the sessions closed long ago, and asks for one again when it opens', () => {
    const sent: ClientMessage[] = [];
    useSessions.setState({ send: (message) => { sent.push(message); return true; } });
    const ids = ['s1', 's2', 's3', 's4', 's5'];
    useSessions.getState().receive(hello(ids.map(session)));
    useSessions.setState({ logs: {}, logLoaded: {}, closedLogIds: [], changes: {}, selectedId: null });
    for (const id of ids) {
      useSessions.getState().arrange([[id]]);
      useSessions.getState().receive({ t: 'log', sessionId: id, events: [{ seq: 1, at: 1, ev: think }] } as ServerMessage);
      useSessions.getState().receive({ t: 'changes', sessionId: id, changes: {} } as ServerMessage);
    }
    assert.deepEqual(Object.keys(useSessions.getState().logs).sort(), ['s2', 's3', 's4', 's5']);
    assert.deepEqual(Object.keys(useSessions.getState().logLoaded).sort(), ['s2', 's3', 's4', 's5']);
    assert.deepEqual(Object.keys(useSessions.getState().changes), ['s5']);

    useSessions.getState().receive({ t: 'ev', sessionId: 's1', seq: 2, at: 2, ev: think } as ServerMessage);
    assert.equal(useSessions.getState().logs.s1, undefined);

    sent.length = 0;
    useSessions.getState().arrange([['s1']]);
    assert.deepEqual(sent.filter((message) => message.t === 'log'), [{ t: 'log', sessionId: 's1', after: 0 }]);
    assert.equal(useSessions.getState().logLoaded.s1, false);
    assert.deepEqual(useSessions.getState().closedLogIds, ['s3', 's4', 's5']);
  });

  it('forgets everything kept for a forgotten session', () => {
    useSessions.getState().receive({ t: 'aside', sessionId: 's4', aside: { question: 'why?' } } as ServerMessage);
    useSessions.getState().receive({ t: 'forgotten', sessionId: 's4' } as ServerMessage);
    const state = useSessions.getState();
    assert.equal(state.logs.s4, undefined);
    assert.equal(state.logLoaded.s4, undefined);
    assert.equal(state.asides.s4, undefined);
    assert.ok(!state.closedLogIds.includes('s4'));
  });
});

describe('what the user has seen, on every screen', () => {
  it('tells the server what this page saw, and counts as seen what another screen saw', () => {
    const sent: ClientMessage[] = [];
    useSessions.setState({ send: (message) => { sent.push(message); return true; }, seen: {} });
    useSessions.getState().receive(hello([{ ...session('phone'), lastSeq: 9, seenSeq: 7 }, session('mac')]));
    assert.equal(useSessions.getState().seen.phone, 7, 'seen on the phone before this page opened');
    useSessions.getState().receive({ t: 'session', session: { ...session('phone'), lastSeq: 9, seenSeq: 9 } });
    assert.equal(useSessions.getState().seen.phone, 9, 'seen on the phone while this page is open');
    useSessions.getState().markSeen('mac');
    assert.deepEqual(sent.filter((message) => message.t === 'seen'), [{ t: 'seen', sessionId: 'mac', seq: 5 }]);
    useSessions.getState().markSeen('mac');
    assert.equal(sent.filter((message) => message.t === 'seen').length, 1, 'nothing new seen, nothing sent');
  });

  it('keeps the open session marked as unread until the user goes back to it', () => {
    const sent: ClientMessage[] = [];
    const marked = { ...session('mac'), seenSeq: 5, unread: true as const };
    useSessions.setState({ send: (message) => { sent.push(message); return true; }, seen: { mac: 5 }, selectedId: 'mac' });
    useSessions.getState().receive({ t: 'session', session: marked });
    useSessions.getState().markSeen('mac');
    assert.deepEqual(sent.filter((message) => message.t === 'seen'), []);
    useSessions.getState().focus('mac');
    assert.deepEqual(sent.filter((message) => message.t === 'seen'), [{ t: 'seen', sessionId: 'mac', seq: 5 }]);
  });
});

describe('the count of sessions waiting for the user (the Sessions tab, the badge)', () => {
  it("leaves out a closed pipeline run and an agent's finished turn, as the list does", () => {
    const base = { cwd: '/w', model: '', activeModel: '', permissionMode: 'auto', state: 'wait', stateSince: 1, createdAt: 0, turns: 1, permissions: [], subagents: [], command: '', lastMessage: '', resumable: true, lastSeq: 5 };
    const team = (runId: string, member: string) => ({ team: { runId, teamId: 't', name: 'Team', member } });
    const sessions = {
      mine: { ...base, id: 'mine', name: 'mine' },
      old: { ...base, id: 'old', name: 'old', ...team('old', 'lead') },
      agent: { ...base, id: 'agent', name: 'agent', ...team('live', 'm1') },
    };
    assert.equal(selectAttentionCount({ sessions, teams: { runs: [{ id: 'old', ended: true, members: [] }, { id: 'live', members: [{ memberId: 'm1', step: 'done', sessionId: 'agent' }, { memberId: 'm2', step: 'waiting' }] }] }, seen: {} } as never), 1);
  });
});

describe('a pipeline run in its window', () => {
  // how many windows fit side by side reads the page's width
  before(() => { Object.defineProperty(globalThis, 'window', { configurable: true, value: { innerWidth: 1600, innerHeight: 1000 } }); });
  after(() => { Reflect.deleteProperty(globalThis, 'window'); });
  const team = (member: string) => ({ team: { runId: 'run', teamId: 't', name: 'Team', member } });
  const setUp = () => {
    useSessions.setState({
      send: () => true, teamView: {}, zoomedId: null,
      sessions: { lead: { ...session('lead'), ...team('lead') }, dev: { ...session('dev'), ...team('m1') }, other: session('other') },
      teams: { ...useSessions.getState().teams, runs: [{ id: 'run', teamId: 't', teamName: 'Team', at: 0, task: '', members: [], leadSessionId: 'lead' }] },
    });
  };

  it('goes from an agent back to the group conversation in the same window, which stays open', () => {
    setUp();
    useSessions.getState().select('lead');
    useSessions.getState().teamTab('run', 'lead', 'dev', 'lead');
    assert.deepEqual(useSessions.getState().openIds, ['dev']);
    useSessions.getState().teamTab('run', 'dev', null, 'lead');
    assert.deepEqual(useSessions.getState().openIds, ['lead']);
    assert.equal(useSessions.getState().selectedId, 'lead');
    assert.equal(useSessions.getState().teamView.run, 'salon');
  });

  it('shows the pipeline chosen in the list over an enlarged conversation, which goes back to its size', () => {
    setUp();
    useSessions.getState().select('other');
    useSessions.getState().show('lead');
    useSessions.getState().zoom('other');
    assert.equal(useSessions.getState().zoomedId, 'other');
    useSessions.getState().teamTab('run', 'lead', null, 'lead');
    assert.equal(useSessions.getState().zoomedId, null);
    assert.equal(useSessions.getState().selectedId, 'lead');
  });

  it('opens one session alone, closing the others and the enlargement', () => {
    setUp();
    useSessions.getState().select('other');
    useSessions.getState().show('lead');
    useSessions.getState().zoom('other');
    useSessions.getState().select('lead');
    assert.deepEqual(useSessions.getState().openIds, ['lead']);
    assert.equal(useSessions.getState().selectedId, 'lead');
    assert.equal(useSessions.getState().zoomedId, null);
  });

  it('opens a pipeline alone on its group conversation, and brings back a session in its own window', () => {
    setUp();
    useSessions.getState().select('other');
    useSessions.getState().show('dev');
    useSessions.setState({ teamView: { run: 'agent' } });
    useSessions.getState().showAlone('lead');
    assert.deepEqual(useSessions.getState().openIds, ['lead']);
    assert.equal(useSessions.getState().teamView.run, 'salon');

    const { popOut } = useSessions.getState();
    const raised: unknown[] = [];
    useSessions.setState({ outKeys: ['session:other'], popOut: (target) => { raised.push(target); } });
    useSessions.getState().showAlone('other');
    useSessions.setState({ outKeys: [], popOut });
    assert.deepEqual(raised, [{ kind: 'session', sessionId: 'other' }]);
    assert.deepEqual(useSessions.getState().openIds, ['lead']);
  });

  it('shows an agent in the window taken out, then the group conversation again', () => {
    setUp();
    useSessions.setState({ aloneId: 'lead' });
    useSessions.getState().focus('lead');
    const { columns } = useSessions.getState();
    useSessions.getState().teamTab('run', 'lead', 'dev', 'lead');
    assert.deepEqual([useSessions.getState().aloneId, useSessions.getState().selectedId, useSessions.getState().teamView.run], ['dev', 'dev', 'agent']);
    useSessions.getState().teamTab('run', 'dev', null, 'lead');
    assert.deepEqual([useSessions.getState().aloneId, useSessions.getState().selectedId, useSessions.getState().teamView.run], ['lead', 'lead', 'salon']);
    assert.equal(useSessions.getState().columns, columns, 'the windows of the page it came from are left as they are');
    useSessions.setState({ aloneId: null });
  });

  it('opens the group conversation on its lead, whichever of its agents asked for it', () => {
    setUp();
    useSessions.setState({ teams: { teams: [], runs: [{ id: 'run', teamId: 't', teamName: 'T', at: 1, task: '', leadSessionId: 'lead', members: [] }] } });
    useSessions.getState().select(null);
    useSessions.getState().show('dev');
    assert.deepEqual(useSessions.getState().openIds, ['lead']);
    useSessions.setState({ teams: { teams: [], runs: [] } });
  });

  it('keeps its place beside another window, and its zoom', () => {
    setUp();
    useSessions.getState().select('other');
    useSessions.getState().show('lead');
    const before = useSessions.getState().columns.flat().indexOf('lead');
    useSessions.getState().zoom('lead');
    useSessions.getState().teamTab('run', 'lead', 'dev', 'lead');
    assert.equal(useSessions.getState().columns.flat().indexOf('dev'), before);
    assert.equal(useSessions.getState().zoomedId, 'dev');
    useSessions.getState().teamTab('run', 'dev', null, 'lead');
    assert.deepEqual([...useSessions.getState().openIds].sort(), ['lead', 'other']);
    assert.equal(useSessions.getState().columns.flat().indexOf('lead'), before);
    assert.equal(useSessions.getState().zoomedId, 'lead');
  });
});

describe('what the page asks Claude Code of a session (inspect)', () => {
  it('asks a session on Claude, never one on an agent: no refusal toast answers what the user did not do', () => {
    const sent: ClientMessage[] = [];
    useSessions.setState({ send: (message) => { sent.push(message); return true; } });
    useSessions.getState().receive(hello([session('claude1'), { ...session('agent1'), provider: 'custom' }]));
    sent.length = 0;
    assert.equal(useSessions.getState().inspect('claude1', 'context'), true);
    assert.equal(useSessions.getState().inspect('agent1', 'context'), false);
    assert.equal(useSessions.getState().inspect('agent1', 'usage'), false);
    useSessions.setState({ selectedId: 'agent1' });
    useSessions.getState().showPanel('context');
    assert.deepEqual(sent.map((message) => message.t === 'inspect' && message.sessionId), ['claude1']);
  });
});

describe('a reconnection', () => {
  it('drops the message half written before it: the server sends it again while it is still being written', () => {
    useSessions.setState({ send: () => true });
    useSessions.getState().receive(hello([session('r1')]));
    useSessions.getState().receive({ t: 'partial', sessionId: 'r1', who: 'chef', text: 'Half a' } as ServerMessage);
    useSessions.getState().receive(hello([session('r1')]));
    assert.deepEqual(useSessions.getState().partials, {});
  });

  it('lets go of what was kept for a session removed while the page was away', () => {
    useSessions.setState({ send: () => true });
    useSessions.getState().receive(hello([session('r1'), session('r2')]));
    useSessions.getState().arrange([['r1'], ['r2']]);
    for (const id of ['r1', 'r2']) {
      useSessions.getState().receive({ t: 'log', sessionId: id, events: [{ seq: 1, at: 1, ev: { k: 'think', who: 'chef' } }] } as ServerMessage);
      useSessions.getState().receive({ t: 'changes', sessionId: id, changes: {} } as ServerMessage);
      useSessions.getState().receive({ t: 'aside', sessionId: id, aside: { question: 'why?' } } as ServerMessage);
    }
    useSessions.getState().receive(hello([session('r1')]));
    const state = useSessions.getState();
    assert.deepEqual([Object.keys(state.logs), Object.keys(state.logLoaded), Object.keys(state.changes), Object.keys(state.asides)], [['r1'], ['r1'], ['r1'], ['r1']]);
  });
});

describe('the session the user just asked for', () => {
  it('is not awaited when the request could not be sent', () => {
    useSessions.setState({ send: () => false, awaitingNew: false });
    useSessions.getState().duplicateSession('r1');
    assert.equal(useSessions.getState().awaitingNew, false);
  });

  it('is no longer awaited after an error from the server, or a reconnection', () => {
    useSessions.setState({ send: () => true, awaitingNew: true });
    useSessions.getState().receive({ t: 'toast', kind: 'error', text: 'refused' });
    assert.equal(useSessions.getState().awaitingNew, false);
    useSessions.setState({ awaitingNew: true });
    useSessions.getState().receive(hello([session('r1')]));
    assert.equal(useSessions.getState().awaitingNew, false);
  });
});

describe('Escape', () => {
  const focus = { view: 'focus', automataOpen: false, teamsOpen: false, recapOpen: false, settingsOpen: false } as const;

  it('is the selected session’s only while nothing lies over it', () => {
    assert.equal(escapeReachesSessions(focus), true);
    assert.equal(escapeReachesSessions({ ...focus, view: 'dashboards' }), false);
    assert.equal(escapeReachesSessions({ ...focus, automataOpen: true }), false);
    assert.equal(escapeReachesSessions({ ...focus, teamsOpen: true }), false);
    assert.equal(escapeReachesSessions({ ...focus, recapOpen: true }), false);
    assert.equal(escapeReachesSessions({ ...focus, settingsOpen: true }), false);
  });
});

describe('the search in the threads', () => {
  it('ends with no result when it could not be sent, rather than searching for ever', () => {
    useSessions.setState({ send: () => false, searchResults: null });
    useSessions.getState().searchThreads('deploy');
    const results = useSessions.getState().searchResults;
    assert.equal(results?.query, 'deploy');
    assert.deepEqual(results?.hits, []);
  });
});

describe('the start of a long thread', () => {
  const store = () => useSessions.getState();
  const events = (from: number, count: number) => Array.from({ length: count }, (_, index) => ({ seq: from + index, at: 0, ev: { k: 'note' as const, text: `${from + index}` } }));
  const seqs = () => store().logs.ines.map((event) => event.seq);

  it('is asked for a page at a time, put first, and kept when the thread goes on', () => {
    const sent: ClientMessage[] = [];
    store().receive(hello([session('ines')]));
    useSessions.setState({ send: (message) => { sent.push(message); return true; }, logs: { ines: [] }, logLoaded: { ines: false }, earlier: {} });
    store().receive({ t: 'log', sessionId: 'ines', events: events(11, 3), truncated: true });
    store().loadEarlier('ines');
    store().loadEarlier('ines');
    assert.deepEqual(sent, [{ t: 'log', sessionId: 'ines', after: 0, before: 11 }]);
    store().receive({ t: 'log', sessionId: 'ines', events: events(6, 5), truncated: true, before: 11 });
    store().receive({ t: 'ev', sessionId: 'ines', seq: 14, at: 0, ev: { k: 'note', text: '14' } });
    assert.deepEqual(seqs(), [6, 7, 8, 9, 10, 11, 12, 13, 14]);
    store().loadEarlier('ines');
    store().receive({ t: 'log', sessionId: 'ines', events: events(1, 5), truncated: false, before: 6 });
    sent.length = 0;
    store().loadEarlier('ines');
    assert.deepEqual([seqs()[0], sent], [1, []]);
  });

  it('stops waiting when an older server answers with the thread again', () => {
    useSessions.setState({ send: () => true, logs: { ines: [] }, logLoaded: { ines: false }, earlier: {} });
    store().receive({ t: 'log', sessionId: 'ines', events: events(11, 3), truncated: true });
    store().loadEarlier('ines');
    store().receive({ t: 'log', sessionId: 'ines', events: events(11, 3), truncated: true });
    assert.deepEqual([store().earlier.ines.loading, store().earlier.ines.none], [false, true]);
  });
});
