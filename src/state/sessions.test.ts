import assert from 'node:assert/strict';
import { after, before, describe, it } from 'node:test';
import type { ClientMessage, Preferences, ServerMessage, SessionInfo } from '../../shared/protocol.ts';

const stored = new Map<string, string>();
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value), removeItem: (key: string) => stored.delete(key) },
});
const { useSessions } = await import('./sessions.ts');

const session = (id: string): SessionInfo => ({
  id, name: id, cwd: `/work/${id}`, model: '', activeModel: '', permissionMode: 'auto', state: 'wait', stateSince: 1000, createdAt: 0, turns: 1, permissions: [],
  subagents: [], command: '', lastMessage: '', resumable: true, lastSeq: 5,
});

const hello = (sessions: SessionInfo[]) => ({
  t: 'hello', claude: {}, roots: [], sessions, commands: [], folderCommands: {}, models: [], quota: null, build: '', crew: [],
  preferences: { language: 'fr' } as Preferences, onboarded: true, rootsLocked: false, claudeDefaults: {}, appUpdate: null, browsers: {}, browserAvailable: false,
}) as unknown as ServerMessage;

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

describe('the mods and back', () => {
  // 1000 pixels wide: focus mode fits two columns of two windows, the rooms one column of three
  before(() => { Object.defineProperty(globalThis, 'window', { configurable: true, value: { innerWidth: 1000, innerHeight: 900 } }); });
  after(() => { Reflect.deleteProperty(globalThis, 'window'); });
  const ids = ['a', 'b', 'c', 'd'];
  const openFour = (view: 'focus' | 'salle') => {
    useSessions.setState({ send: () => true, sessions: Object.fromEntries(ids.map((id) => [id, session(id)])), view, mode: view === 'focus' ? 'focus' : 'pixel', zoomedId: null });
    useSessions.getState().select('a');
    for (const id of ids.slice(1)) useSessions.getState().show(id);
  };

  it('leaves the windows of focus mode as they were: none closes, none moves', () => {
    openFour('focus');
    const before = useSessions.getState().columns;
    assert.equal(before.flat().length, 4);
    useSessions.getState().setView('dashboards');
    assert.deepEqual(useSessions.getState().columns, before, 'not laid out again for the room while the mods show');
    useSessions.getState().setView('focus');
    assert.deepEqual(useSessions.getState().columns, before);
    assert.deepEqual([...useSessions.getState().openIds].sort(), ids);
  });

  it('leaves the windows of the office as they were too', () => {
    openFour('salle');
    const before = useSessions.getState().columns;
    useSessions.getState().setView('dashboards');
    useSessions.getState().setView('salle');
    assert.deepEqual(useSessions.getState().columns, before);
  });

  it('still lays the windows out for the room when the office is reached from the mods opened in focus mode', () => {
    openFour('focus');
    const focusGrid = useSessions.getState().columns;
    useSessions.getState().setView('dashboards');
    useSessions.getState().setView('salle');
    assert.equal(useSessions.getState().mode, 'pixel');
    assert.ok(useSessions.getState().columns.length <= 1 && useSessions.getState().columns.flat().length <= 3, 'one column of three at most in the room');
    assert.deepEqual(useSessions.getState().grids.focus, focusGrid, 'focus mode keeps its grid for the way back');
  });
});
