import assert from 'node:assert/strict';
import { after, before, beforeEach, describe, it } from 'node:test';
import type { Preferences, ServerMessage, SessionInfo } from '../../shared/protocol.ts';

const stored = new Map<string, string>();
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value), removeItem: (key: string) => stored.delete(key) },
});
const { isCalm, useSessions } = await import('./sessions.ts');
const { NO_TABS } = await import('./tabs.ts');
const { runDraft, writeDraft } = await import('./drafts.ts');

const session = (id: string, more: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, cwd: `/work/${id}`, model: '', activeModel: '', permissionMode: 'auto', state: 'wait', stateSince: 1000, createdAt: 0, turns: 1, permissions: [],
  subagents: [], command: '', lastMessage: '', resumable: true, lastSeq: 5, ...more,
});
const ids = ['a', 'b', 'c', 'd', 'e'];
const get = () => useSessions.getState();
const shown = () => [get().openIds, get().selectedId];
const hello = (sessions: SessionInfo[]) => ({
  t: 'hello', claude: {}, roots: [], sessions, commands: [], folderCommands: {}, models: [], quota: null, build: '', crew: [],
  preferences: { ...get().preferences, language: 'fr' } as Preferences, onboarded: true, rootsLocked: false, claudeDefaults: {}, appUpdate: null, browsers: {}, browserAvailable: false,
}) as unknown as ServerMessage;
const DAY = 24 * 60 * 60 * 1000;

describe('the sessions open as tabs', () => {
  let wide = true;
  before(() => {
    Object.defineProperty(globalThis, 'window', { configurable: true, value: { innerWidth: 1600, innerHeight: 1000, matchMedia: () => ({ matches: wide }) } });
  });
  after(() => { Reflect.deleteProperty(globalThis, 'window'); });
  beforeEach(() => {
    stored.clear();
    wide = true;
    useSessions.setState({
      send: () => true, teamView: {}, zoomedId: null, columns: [], openIds: [], selectedId: null, free: { boxes: {}, order: [] }, keptViews: {}, panelView: 'thread', seen: Object.fromEntries(ids.map((id) => [id, 5])),
      sessions: Object.fromEntries(ids.map((id) => [id, session(id)])), tabs: { ...NO_TABS, on: true },
      teams: { ...get().teams, runs: [] }, preferences: { ...get().preferences, sessionLayout: 'tabs', listSections: undefined, quietTabs: 0 },
    });
  });

  it('a click opens a tab in the same window, which the next click replaces', () => {
    get().show('a');
    get().keepTab('a');
    get().show('b');
    get().show('c');
    assert.deepEqual(get().tabs.groups, [['a', 'c']]);
    assert.deepEqual(shown(), [['c'], 'c']);
  });

  it('the very first click is replaced too', () => {
    get().show('a');
    get().show('b');
    assert.deepEqual(get().tabs.groups, [['b']]);
  });

  it('writing in a session keeps its tab, and in a pipeline too', () => {
    const team = { runId: 'run', teamId: 't', name: 'Team', member: 'lead' };
    useSessions.setState({ sessions: { ...get().sessions, a: session('a', { team }) } });
    get().show('a');
    get().keepTab(runDraft('run'));
    get().show('b');
    assert.deepEqual(get().tabs.groups, [['a', 'b']]);
  });

  it('a session open already is gone to, in whichever window it is', () => {
    get().openTab('a', true);
    get().openTab('b', true);
    get().toggleOpen('c');
    assert.deepEqual(get().openIds.toSorted(), ['b', 'c']);
    get().show('a');
    assert.deepEqual(get().openIds.toSorted(), ['a', 'c']);
    assert.deepEqual(get().tabs.groups, [['a', 'b'], ['c']]);
    assert.equal(get().selectedId, 'a');
  });

  it('going to a tab leaves the new session being asked for', () => {
    get().openTab('a', true);
    get().openNewSession({});
    assert.equal(get().launcherOpen, true);
    get().show('a');
    assert.equal(get().launcherOpen, false);
  });

  it('a tab closed gives way to the next, then to none', () => {
    for (const id of ['a', 'b', 'c']) get().openTab(id, true);
    get().show('b');
    get().closeOpen('b');
    assert.deepEqual(shown(), [['c'], 'c']);
    get().closeOpen('c');
    assert.deepEqual(shown(), [['a'], 'a']);
    get().closeOpen('a');
    assert.deepEqual(shown(), [[], null]);
    assert.deepEqual(get().tabs.closed, ['a', 'c', 'b']);
  });

  it('a tab not shown closes without moving anything', () => {
    for (const id of ['a', 'b', 'c']) get().openTab(id, true);
    const { columns } = get();
    get().closeOpen('a');
    assert.equal(get().columns, columns);
    assert.deepEqual(get().tabs.groups, [['b', 'c']]);
  });

  it('closing a window keeps its tabs in the other one', () => {
    get().openTab('a', true);
    get().openTab('b', true);
    get().toggleOpen('c');
    get().closeWindow('c');
    assert.deepEqual(get().tabs.groups, [['a', 'b', 'c']]);
    assert.deepEqual(shown(), [['b'], 'b']);
  });

  it('a tab carried to the other window is shown there, and its own shows the next', () => {
    get().openTab('a', true);
    get().openTab('b', true);
    get().toggleOpen('c');
    get().moveTab('b', 'c', null);
    assert.deepEqual(get().tabs.groups, [['a'], ['c', 'b']]);
    assert.deepEqual(get().openIds.toSorted(), ['a', 'b']);
    get().moveTab('a', 'b', 'c');
    assert.deepEqual(get().tabs.groups, [['a', 'c', 'b']]);
    assert.deepEqual(shown(), [['a'], 'a']);
  });

  it('goes back to the view a session had', () => {
    get().openTab('a', true);
    get().showPanel('files');
    get().openTab('b', true);
    assert.equal(get().panelView, 'thread');
    get().show('a');
    assert.equal(get().panelView, 'files');
  });

  it('shows an agent of a pipeline in the tab of its run', () => {
    const team = (member: string) => ({ team: { runId: 'run', teamId: 't', name: 'Team', member } });
    useSessions.setState({
      sessions: { ...get().sessions, d: session('d', team('lead')), e: session('e', team('m1')) },
      teams: { ...get().teams, runs: [{ id: 'run', teamId: 't', teamName: 'Team', at: 0, task: '', members: [], leadSessionId: 'd' }] },
    });
    get().openTab('a', true);
    get().openTab('d', true);
    get().teamTab('run', 'd', 'e', 'd');
    assert.deepEqual(get().tabs.groups, [['a', 'e']]);
    get().show('a');
    get().show('d');
    assert.deepEqual([get().tabs.groups, get().openIds], [[['a', 'e']], ['e']]);
  });

  it('the windows open become tabs, and tabs become windows while they fit', () => {
    useSessions.setState({ tabs: NO_TABS });
    for (const id of ['a', 'b', 'c']) get().show(id);
    assert.equal(get().openIds.length, 3);
    get().applyLayout();
    assert.deepEqual(shown(), [['c'], 'c']);
    assert.deepEqual(get().tabs.groups[0].toSorted(), ['a', 'b', 'c']);
    get().openTab('d', true);
    useSessions.setState({ preferences: { ...get().preferences, sessionLayout: 'windows' } });
    get().applyLayout();
    assert.equal(get().openIds.length, 3);
    assert.equal(get().selectedId, 'd');
    assert.equal(get().tabs.on, false);
  });

  it('a reload brings the tabs back, without the sessions that are gone', () => {
    for (const id of ['a', 'b', 'c']) get().openTab(id, true);
    useSessions.setState({ columns: [], openIds: [], selectedId: null });
    const left = ['a', 'b'].map((id) => session(id));
    get().receive(hello(left));
    assert.deepEqual(get().tabs.groups, [['a', 'b']]);
    assert.deepEqual(shown(), [['a'], 'a']);
  });

  it('a session removed takes its tab with it, shown or not', () => {
    for (const id of ['a', 'b', 'c']) get().openTab(id, true);
    get().receive({ t: 'forgotten', sessionId: 'c' });
    get().receive({ t: 'forgotten', sessionId: 'a' });
    assert.deepEqual([get().tabs.groups, get().tabs.closed, get().openIds], [[['b']], [], ['b']]);
  });

  it('closes the quiet tabs, not those at work nor with a message being written', () => {
    for (const id of ids) get().openTab(id, true);
    writeDraft('b', 'not sent');
    const long = Date.now() - 8 * DAY;
    useSessions.setState({
      sessions: { ...get().sessions, c: session('c', { state: 'work' }) }, preferences: { ...get().preferences, quietTabs: 7 },
      tabs: { ...get().tabs, visited: { a: long, b: long, c: long, d: Date.now() - DAY, e: long } },
    });
    get().closeQuietTabs();
    assert.deepEqual(get().tabs.groups, [['b', 'c', 'd', 'e']]);
  });

  it('on a narrow screen the tabs wait: the way back closes the session, not its tab', () => {
    get().openTab('a', true);
    get().openTab('b', true);
    wide = false;
    get().closeOpen('b');
    assert.deepEqual(shown(), [[], null]);
    assert.deepEqual(get().tabs.groups, [['a', 'b']]);
    wide = true;
    get().show('c');
    assert.deepEqual(get().tabs.groups.flat().toSorted(), ['a', 'b', 'c']);
    assert.deepEqual(shown(), [['c'], 'c']);
  });

  it('goes to the sessions that wait one after the other, and says when none does', () => {
    get().openTab('a', true);
    assert.equal(get().showNextWaiting(), false);
    const asking = (id: string, stateSince: number) => session(id, { state: 'perm', stateSince, permissions: [{ requestId: id, tool: 'Bash' }] as unknown as SessionInfo['permissions'] });
    useSessions.setState({ sessions: { ...get().sessions, b: asking('b', 1), c: asking('c', 2) } });
    assert.equal(get().showNextWaiting(), true);
    const first = get().selectedId;
    get().showNextWaiting();
    assert.deepEqual([first, get().selectedId].toSorted(), ['b', 'c']);
    get().showNextWaiting();
    assert.equal(get().selectedId, first);
  });

  it('a session removed elsewhere during a cut gives its window to another tab, docked or floating', () => {
    for (const floating of [false, true]) {
      useSessions.setState({ columns: [], openIds: [], selectedId: null, free: { boxes: {}, order: [] }, tabs: { ...NO_TABS, on: true } });
      for (const id of ['a', 'b', 'c']) get().openTab(id, true);
      if (floating) get().placeWindow('c', { left: 0.1, top: 0.1, width: 0.5, height: 0.5 });
      get().receive(hello(['a', 'b'].map((id) => session(id))));
      assert.deepEqual([get().tabs.groups, get().openIds.length, get().selectedId], [[['a', 'b']], 1, get().openIds[0]], `floating: ${floating}`);
      useSessions.setState({ sessions: Object.fromEntries(ids.map((id) => [id, session(id)])) });
    }
  });

  it('the tab shown opens in a new window on the right, its own showing the next, even when it floats', () => {
    for (const id of ['a', 'b', 'c']) get().openTab(id, true);
    get().toggleOpen('c');
    assert.deepEqual([get().columns, get().tabs.groups], [[['b'], ['c']], [['a', 'b'], ['c']]]);
    get().placeWindow('b', { left: 0.1, top: 0.1, width: 0.5, height: 0.5 });
    get().toggleOpen('b');
    assert.deepEqual(Object.keys(get().free.boxes), ['a']);
    assert.ok(get().columns.flat().includes('b'));
  });

  it('a page made wide again shows the last tab, and a session keeps its place before the docked mods', () => {
    for (const id of ['a', 'b']) get().openTab(id, true);
    wide = false;
    get().closeOpen('b');
    wide = true;
    get().fitOpen();
    assert.deepEqual(shown(), [['b'], 'b']);
    useSessions.setState({ columns: [['mod:x'], ['mod:y'], ['b']] });
    window.innerWidth = 700;
    get().fitOpen();
    window.innerWidth = 1600;
    assert.deepEqual(shown(), [['b'], 'b']);
  });

  it('a new session asked for from the dashboards leaves the tabs', () => {
    get().openTab('a', true);
    useSessions.setState({ view: 'dashboards' });
    get().openNewSession({});
    assert.deepEqual([get().view, get().tabs.groups, get().launcherOpen], ['focus', [['a']], true]);
  });

  it('going to windows and back keeps the tabs that had no room among the closed ones', () => {
    for (const id of ids) get().openTab(id, true);
    for (const sessionLayout of ['windows', 'tabs'] as const) {
      useSessions.setState({ preferences: { ...get().preferences, sessionLayout } });
      get().applyLayout();
    }
    assert.deepEqual([...get().tabs.groups.flat(), ...get().tabs.closed].toSorted(), ids);
  });

  it('a closed tab opens again where it was', () => {
    for (const id of ['a', 'b', 'c', 'd']) get().openTab(id, true);
    get().closeOpen('b');
    get().openTab('b', true);
    assert.deepEqual(get().tabs.groups, [['a', 'b', 'c', 'd']]);
  });

  it('the tab of a pipeline stays when the agent it shows goes', () => {
    const team = (member: string) => ({ team: { runId: 'run', teamId: 't', name: 'Team', member } });
    useSessions.setState({ sessions: { ...get().sessions, d: session('d', team('lead')), e: session('e', team('m1')) } });
    get().openTab('a', true);
    get().openTab('e', true);
    get().receive({ t: 'forgotten', sessionId: 'e' });
    assert.deepEqual([get().tabs.groups, get().openIds], [[['a', 'd']], ['d']]);
  });

  it('a session with something left to the user is not calm', () => {
    assert.equal(isCalm(get(), 'a', new Set()), true);
    useSessions.setState({ sessions: { ...get().sessions, a: session('a', { pending: [{ text: 'decide', since: 1 }] as unknown as SessionInfo['pending'] }) } });
    assert.equal(isCalm(get(), 'a', new Set()), false);
    assert.equal(isCalm(get(), 'b', new Set(['b'])), false);
  });

  it('answering a session keeps its tab', () => {
    get().show('a');
    get().answerPermission('a', 'r', 'allow');
    get().show('b');
    assert.deepEqual(get().tabs.groups, [['a', 'b']]);
  });

  it('the next session waiting comes before those with something left to finish, which follow one another', () => {
    const left = (id: string, since: number) => session(id, { pending: [{ id: `${id}1`, text: 'decide', since }] });
    useSessions.setState({ sessions: { ...get().sessions, b: left('b', 2), c: left('c', 1), d: session('d', { state: 'work', pending: [{ id: 'd1', text: 'decide', since: 0 }] }) } });
    get().openTab('a', true);
    const seenInTurn = [1, 2, 3].map(() => { get().showNextWaiting(); return get().selectedId; });
    assert.deepEqual(seenInTurn, ['c', 'b', 'c']);
    useSessions.setState({ sessions: { ...get().sessions, e: session('e', { state: 'perm', permissions: [{ requestId: 'r' }] as unknown as SessionInfo['permissions'] }) } });
    get().showNextWaiting();
    assert.equal(get().selectedId, 'e');
    get().show('a');
    useSessions.setState({ sessions: { ...get().sessions, e: session('e') } });
    assert.equal(get().showNextWaiting(false), false);
  });

  it('goes back to the tab shown before, and back again', () => {
    for (const id of ['a', 'b', 'c']) get().openTab(id, true);
    const back = [1, 2].map(() => { get().showLastTab(); return get().selectedId; });
    assert.deepEqual(back, ['b', 'c']);
    get().closeTabs(['a', 'b']);
    assert.equal(get().showLastTab(), false);
  });

  it('goes on to the next session waiting once one is answered, only when the settings say so and it asks nothing more', (context) => {
    context.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: Date.now() + DAY });
    const asking = (id: string, asks: number) => session(id, { state: 'perm', permissions: Array.from({ length: asks }, (_, at) => ({ requestId: `${id}${at}` })) as unknown as SessionInfo['permissions'] });
    const answer = (id: string) => { get().show(id); context.mock.timers.tick(1000); get().answerPermission(id, `${id}0`, 'allow'); context.mock.timers.tick(1000); return get().selectedId; };
    useSessions.setState({ sessions: { ...get().sessions, a: asking('a', 1), b: asking('b', 2) } });
    assert.equal(answer('a'), 'a');
    useSessions.setState({ preferences: { ...get().preferences, nextAfterAnswer: true } });
    assert.equal(answer('a'), 'b');
    assert.equal(answer('b'), 'b');
  });
});
