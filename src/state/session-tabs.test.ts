import assert from 'node:assert/strict';
import { after, before, beforeEach, describe, it } from 'node:test';
import type { Preferences, ServerMessage, SessionInfo } from '../../shared/protocol.ts';

const stored = new Map<string, string>();
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value), removeItem: (key: string) => stored.delete(key) },
});
const launched = new Map<string, string>();
Object.defineProperty(globalThis, 'sessionStorage', { configurable: true, value: { getItem: (key: string) => launched.get(key) ?? null, setItem: (key: string, value: string) => launched.set(key, value) } });
const { hasWindowRoom, isCalm, lineOf, putAway, tabSteps, useSessions } = await import('./sessions.ts');
const { NO_TABS } = await import('./tabs.ts');
const { answersBegun, useOpenedTools } = await import('./left-off.ts');
const { places } = await import('./thread-place.ts');
const { countUnderWay, keepFiles } = await import('./waiting-files.ts');
const { usePendingLater } = await import('./pending-later.ts');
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
    launched.clear();
    wide = true;
    useSessions.setState({
      send: () => true, teamView: {}, zoomedId: null, launcherOpen: false, launching: null, view: 'focus', columns: [], openIds: [], selectedId: null, free: { boxes: {}, order: [] }, keptViews: {}, panelView: 'thread', seen: Object.fromEntries(ids.map((id) => [id, 5])),
      sessions: Object.fromEntries(ids.map((id) => [id, session(id)])), tabs: { ...NO_TABS, on: true },
      teams: { ...get().teams, runs: [] }, preferences: { ...get().preferences, sessionLayout: 'tabs', listSections: undefined, quietTabs: 0, restoreTabs: true, nextAfterAnswer: false },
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

  it('a page is carried among the sessions, and stays there', () => {
    for (const id of ['a', 'b', 'c']) get().openTab(id, true);
    get().showPageTab('tools');
    get().showPageTab('mods');
    get().showSessions();
    const line = () => lineOf(get(), 'a').join(' ');
    assert.equal(line(), 'a b c tools mods');
    get().carryTab('mods', 'a', 'b');
    assert.equal(line(), 'a mods b c tools');
    get().carryTab('a', 'a', null);
    assert.equal(line(), 'mods b c tools a');
    assert.deepEqual(tabSteps(get(), 'mods', 'a'), { left: undefined, right: 'c' });
    get().carryTab('b', 'a', 'mods');
    assert.equal(line(), 'b mods c tools a');
    get().closeOpen('c');
    assert.equal(line(), 'b mods tools a');
    useSessions.setState({ pageTabs: [] });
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

  it('a session read whose sub-agents or commands go on, or that the usage limit pauses, is not calm', () => {
    const busy: Partial<SessionInfo>[] = [
      { subagents: [{ id: 's' }] as unknown as SessionInfo['subagents'] }, { background: [{ id: 'b', kind: 'shell' }] as unknown as SessionInfo['background'] }, { pausedUntil: Date.now() + DAY },
    ];
    for (const more of busy) {
      useSessions.setState({ sessions: { ...get().sessions, a: session('a', more) } });
      assert.equal(isCalm(get(), 'a', new Set()), false, Object.keys(more)[0]);
    }
  });

  it('a pipeline is calm only when all its agents are, and nothing of it waits for the user', () => {
    const team = (member: string) => ({ team: { runId: 'run', teamId: 't', name: 'Team', member } });
    const permissions = [{ requestId: 'r', tool: 'Bash' }] as unknown as SessionInfo['permissions'];
    const calm = (agent: Partial<SessionInfo>, step = 'done', ended?: number) => {
      useSessions.setState({
        sessions: { ...get().sessions, d: session('d', team('lead')), e: session('e', { ...team('m1'), ...agent }) },
        teams: { ...get().teams, runs: [{ id: 'run', teamId: 't', teamName: 'Team', at: 0, task: '', members: [{ memberId: 'm1', step, sessionId: 'e' }], leadSessionId: 'd', ended }] as never },
      });
      return isCalm(get(), 'd', new Set());
    };
    assert.equal(calm({}), true);
    assert.equal(calm({ lastSeq: 9 }), true, 'what an agent handed in is read in the group conversation');
    assert.equal(calm({ state: 'perm', permissions }), false);
    assert.equal(calm({ state: 'work' }), false);
    assert.equal(calm({ background: [{ id: 'b', kind: 'shell' }] as unknown as SessionInfo['background'] }), false);
    assert.equal(calm({}, 'blocked'), false);
    assert.equal(calm({ state: 'work' }, 'done', 1), false);
    assert.equal(calm({}, 'done', 1), true);
  });

  it('a tab shown for days, then left, is not one left alone for days', (context) => {
    context.mock.timers.enable({ apis: ['Date'], now: Date.now() + 10 * DAY });
    useSessions.setState({ preferences: { ...get().preferences, quietTabs: 1 } });
    for (const id of ['a', 'b']) get().openTab(id, true);
    context.mock.timers.tick(2 * DAY);
    get().show('a');
    get().closeQuietTabs();
    assert.deepEqual(get().tabs.groups, [['a', 'b']]);
    get().showLastTab();
    assert.equal(get().selectedId, 'b');
    context.mock.timers.tick(2 * DAY);
    get().closeQuietTabs();
    assert.deepEqual(get().tabs.groups, [['b']]);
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
    assert.equal(get().wentOnTo ?? null, null);
    useSessions.setState({ preferences: { ...get().preferences, nextAfterAnswer: true } });
    assert.equal(answer('a'), 'b');
    assert.deepEqual(get().wentOnTo, { sessionId: 'b' }, 'the page gives it the keyboard and says its name');
    useSessions.setState({ wentOnTo: null });
    assert.equal(answer('b'), 'b');
    assert.equal(get().wentOnTo, null);
  });

  it('does not go on while the user types, nor over a page opened meanwhile', (context) => {
    context.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: Date.now() + 3 * DAY });
    const permissions = [{ requestId: 'r' }] as unknown as SessionInfo['permissions'];
    const answer = (meanwhile: () => void) => {
      useSessions.setState({ sessions: { ...get().sessions, a: session('a', { state: 'perm', permissions }), b: session('b', { state: 'perm', permissions }) }, preferences: { ...get().preferences, nextAfterAnswer: true } });
      get().show('a');
      context.mock.timers.tick(1000);
      get().answerPermission('a', 'r', 'allow');
      meanwhile();
      context.mock.timers.tick(1000);
      return get().selectedId;
    };
    const focused = (tagName: string) => Object.defineProperty(globalThis, 'document', { configurable: true, value: { activeElement: { tagName }, querySelector: () => null, visibilityState: 'visible' } });
    try {
      assert.equal(answer(() => focused('TEXTAREA')), 'a');
      assert.equal(answer(() => focused('BODY')), 'b');
      assert.equal(answer(() => useSessions.setState({ automataOpen: true })), 'a');
    } finally { Reflect.deleteProperty(globalThis, 'document'); useSessions.setState({ automataOpen: false }); }
  });

  it('goes on from the conversation of a pipeline, once none of its agents asks', (context) => {
    context.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: Date.now() + 4 * DAY });
    const team = (member: string) => ({ team: { runId: 'run', teamId: 't', name: 'Team', member } });
    const permissions = [{ requestId: 'r' }] as unknown as SessionInfo['permissions'];
    const answer = (lead: Partial<SessionInfo>) => {
      useSessions.setState({
        sessions: { a: session('a', { state: 'perm', permissions }), d: session('d', { ...team('lead'), ...lead }), e: session('e', { ...team('m1'), state: 'perm', permissions }) },
        teams: { ...get().teams, runs: [{ id: 'run', teamId: 't', teamName: 'Team', at: 0, task: '', members: [{ memberId: 'm1', step: 'started', sessionId: 'e' }], leadSessionId: 'd' }] as never },
        preferences: { ...get().preferences, nextAfterAnswer: true },
      });
      get().openTab('d', true);
      context.mock.timers.tick(1000);
      get().answerPermission('e', 'r', 'allow');
      context.mock.timers.tick(1000);
      return get().selectedId;
    };
    assert.equal(answer({ state: 'perm', permissions }), 'd');
    assert.equal(answer({}), 'a');
  });

  it('going to the next session waiting, or to the last tab, leaves the page that covers the sessions', () => {
    const permissions = [{ requestId: 'r' }] as unknown as SessionInfo['permissions'];
    for (const id of ['a', 'b']) get().openTab(id, true);
    for (const page of ['automataOpen', 'teamsOpen', 'recapOpen'] as const) {
      useSessions.setState({ [page]: true, sessions: { ...get().sessions, b: session('b', { state: 'perm', permissions }) } });
      assert.equal(get().showNextWaiting(), true, 'the one behind the page is not in sight');
      assert.deepEqual([get()[page], get().selectedId], [false, 'b']);
      useSessions.setState({ [page]: true });
      get().showLastTab();
      assert.deepEqual([get()[page], get().selectedId], [false, 'a']);
      get().show('b');
    }
    useSessions.setState({ automataOpen: true, sessions: { ...get().sessions, b: session('b') } });
    assert.equal(get().showNextWaiting(), false);
    assert.equal(get().automataOpen, true);
    useSessions.setState({ automataOpen: false });
  });

  it('a session put to rest leaves the screen: its window, or its tab even when it does not show', () => {
    for (const id of ['a', 'b']) get().openTab(id, true);
    putAway('a');
    putAway('c');
    assert.deepEqual([get().tabs.groups, get().openIds, get().tabs.closed], [[['b']], ['b'], ['a']]);
  });

  it('a new session asked for with nothing shown leaves the tabs that wait, and so does closing the last one known', () => {
    useSessions.setState({ tabs: { ...NO_TABS, on: true, groups: [['machine1_x', 'machine1_y']] } });
    get().openNewSession({});
    assert.deepEqual(get().tabs.groups, [['machine1_x', 'machine1_y']]);
    useSessions.setState({ tabs: { ...NO_TABS, on: true, groups: [['a', 'machine1_x']] }, columns: [['a']], openIds: ['a'], selectedId: 'a' });
    get().closeOpen('a');
    assert.deepEqual([get().tabs.groups, get().tabs.closed, get().openIds], [[['machine1_x']], ['a'], []]);
    useSessions.setState({ tabs: { ...NO_TABS, on: true, groups: [['a', 'b', 'machine1_x']] }, columns: [['a']], openIds: ['a'], selectedId: 'a' });
    get().clearDesk();
    assert.deepEqual([get().tabs.groups, get().tabs.closed], [[['machine1_x']], ['a', 'b']]);
  });

  it('thirty tabs that become windows are all still there, among the closed ones', () => {
    const many = Array.from({ length: 30 }, (_, index) => `n${index}`);
    useSessions.setState({ sessions: Object.fromEntries(many.map((id) => [id, session(id)])) });
    for (const id of many) get().openTab(id, true);
    useSessions.setState({ preferences: { ...get().preferences, sessionLayout: 'windows' } });
    get().applyLayout();
    assert.deepEqual([...get().openIds, ...get().tabs.closed].toSorted(), many.toSorted());
  });

  it('a pipeline has one tab, however another of its agents comes to be shown', () => {
    const team = (member: string) => ({ team: { runId: 'run', teamId: 't', name: 'Team', member } });
    const runs = [{ id: 'run', teamId: 't', teamName: 'Team', at: 0, task: '', members: [], leadSessionId: 'd' }] as never;
    const start = () => useSessions.setState({
      sessions: { ...get().sessions, d: session('d', team('lead')), e: session('e', team('m1')) }, teams: { ...get().teams, runs },
      columns: [], openIds: [], selectedId: null, tabs: { ...NO_TABS, on: true },
    });
    const tabsOfRun = () => get().tabs.groups.flat().filter((id) => id === 'd' || id === 'e');
    const eThenA = () => { start(); get().openTab('e', true); get().openTab('a', true); };
    eThenA();
    get().showAlone('d');
    assert.deepEqual([tabsOfRun(), get().openIds], [['d'], ['d']], 'shown alone');
    eThenA();
    wide = false;
    get().show('d');
    wide = true;
    get().fitOpen();
    assert.deepEqual([tabsOfRun(), get().selectedId], [['d'], 'd'], 'shown while the page was narrow');
    start();
    useSessions.setState({ tabs: NO_TABS, columns: [['d'], ['e'], ['a']], openIds: ['d', 'e', 'a'], selectedId: 'a' });
    get().applyLayout();
    assert.equal(tabsOfRun().length, 1, 'both open in windows before');
    assert.deepEqual(get().tabs.closed, []);
  });

  it('a layout kept with something else than sessions in it opens the others', () => {
    stored.set('poste:layout', JSON.stringify({ columns: [[null, 'a'], 'x', [3]], selectedId: 'a' }));
    useSessions.setState({ tabs: { ...NO_TABS, on: true, groups: [['a', 'b']] } });
    get().receive(hello(ids.map((id) => session(id))));
    assert.deepEqual([get().openIds, get().selectedId], [['a'], 'a']);
  });

  it('a tab with a file waiting, or on its way, is not calm', () => {
    for (const id of ids) get().openTab(id, true);
    const long = Date.now() - 8 * DAY;
    useSessions.setState({ preferences: { ...get().preferences, quietTabs: 7 }, tabs: { ...get().tabs, visited: Object.fromEntries(ids.map((id) => [id, long])) } });
    keepFiles('a', [{ id: 1, kind: 'image', name: 'x.png', preview: '', upload: {} as never }]);
    countUnderWay('b', 1);
    get().closeQuietTabs();
    assert.deepEqual(get().tabs.groups, [['a', 'b', 'e']]);
    keepFiles('a', []);
    countUnderWay('b', -1);
  });

  it('a machine that leaves while its session shows gives the window to another tab, its own waiting where it is', () => {
    const far = session('machine1_x', { machine: 'machine1' });
    useSessions.setState({ sessions: { ...get().sessions, machine1_x: far }, machines: { machine1: { id: 'machine1', name: 'M', state: 'online', heard: 1 } } as never });
    const shut = () => get().receive({ t: 'machines', machines: [{ id: 'machine1', name: 'M', state: 'older' }], linking: null } as unknown as ServerMessage);
    for (const id of ['a', 'machine1_x']) get().openTab(id, true);
    shut();
    assert.deepEqual([get().tabs.groups, ...shown()], [[['a', 'machine1_x']], ['a'], 'a']);
    useSessions.setState({ sessions: { machine1_x: far }, columns: [['machine1_x']], openIds: ['machine1_x'], selectedId: 'machine1_x', tabs: { ...NO_TABS, on: true, groups: [['machine1_x']] } });
    shut();
    assert.deepEqual([get().tabs.groups, get().tabs.closed, get().openIds], [[['machine1_x']], [], []], 'the only tab waits too');
    useSessions.setState({ machines: {} });
  });

  it('a server older than the tabs changes nothing to how this browser shows the sessions', () => {
    for (const on of [true, false]) {
      const tabs = { ...NO_TABS, on, groups: on ? [['a', 'b']] : [] };
      useSessions.setState({ tabs, preferences: { ...get().preferences, sessionLayout: undefined as never } });
      get().applyLayout();
      assert.equal(get().tabs, tabs);
    }
  });

  it('several tabs close in one update, the last one still the first to open again, where it was', () => {
    for (const id of ids) get().openTab(id, true);
    get().show('c');
    let updates = 0;
    const stop = useSessions.subscribe((s, before) => { if (s.tabs !== before.tabs) updates += 1; });
    get().closeTabs(['a', 'b', 'd', 'e']);
    stop();
    assert.equal(updates, 1);
    assert.deepEqual([get().tabs.groups, get().tabs.closed], [[['c']], ['e', 'd', 'b', 'a']]);
    get().openTab('b', true);
    assert.deepEqual(get().tabs.groups, [['b', 'c']]);
  });

  it('what was left off in a session is kept while its tab can open again, and forgotten with the session', () => {
    for (const id of ['a', 'b']) get().openTab(id, true);
    for (const id of ['a', runDraft('run')]) places.set(id, { entry: '1', offset: 0, top: 10, stuck: false, sentSeen: null, awayFrom: 2 });
    useOpenedTools.getState().change('a', ['files']);
    answersBegun.set('a', { requestId: 'r', chosen: {}, other: {}, step: 1 });
    const left = () => [places.has('a'), 'a' in useOpenedTools.getState().of, answersBegun.has('a')];
    get().closeOpen('a');
    assert.deepEqual(left(), [true, true, true]);
    get().receive({ t: 'forgotten', sessionId: 'a' });
    assert.deepEqual(left(), [false, false, false]);
    assert.equal(places.has(runDraft('run')), true);
    get().receive({ t: 'teams', state: { ...get().teams, runs: [] } } as unknown as ServerMessage);
    assert.equal(places.size, 0);
  });

  it('the answers begun go once they are sent, not when another request of the session is answered', (context) => {
    context.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: Date.now() + 5 * DAY });
    answersBegun.set('a', { requestId: 'r', chosen: {}, other: {}, step: 1 });
    get().answerPermission('a', 'other', 'allow');
    assert.equal(answersBegun.has('a'), true);
    context.mock.timers.tick(1000);
    get().answerQuestions('a', 'r', {});
    assert.equal(answersBegun.has('a'), false);
  });

  it('says beforehand whether a tab has room for a window of its own', () => {
    const more = ['f', 'g'].map((id) => session(id));
    useSessions.setState({ sessions: { ...get().sessions, f: more[0], g: more[1] } });
    for (const id of ['a', 'g']) get().openTab(id, true);
    assert.equal(hasWindowRoom(get(), 'a'), true);
    for (const id of ['b', 'c', 'd', 'e', 'f']) get().toggleOpen(id);
    assert.equal(hasWindowRoom(get(), 'a'), false);
    const { length } = get().openIds;
    get().toggleOpen('a');
    assert.equal(get().openIds.length, length);
  });

  it('are kept in the browser as they change', () => {
    get().openTab('a', true);
    assert.deepEqual(JSON.parse(stored.get('poste:tabs') ?? '{}').groups, [['a']]);
  });

  it('come back at launch as the settings say, and always after a reload', () => {
    for (const [reload, groups] of [[false, [['c']]], [true, [['a', 'b', 'c']]]] as const) {
      useSessions.setState({ columns: [], openIds: [], selectedId: null, tabs: { ...NO_TABS, on: true }, preferences: { ...get().preferences, restoreTabs: false } });
      for (const id of ['a', 'b', 'c']) get().openTab(id, true);
      launched.clear();
      if (reload) launched.set('poste:launched', '1');
      get().receive(hello(ids.map((id) => session(id))));
      assert.deepEqual(get().tabs.groups, groups, `reload: ${reload}`);
    }
  });

  it('another tab takes the window as it was: enlarged, or floating', () => {
    for (const id of ['a', 'b']) get().openTab(id, true);
    get().toggleOpen('c');
    get().show('b');
    get().zoom('b');
    get().show('a');
    assert.equal(get().zoomedId, 'a');
    get().show('c');
    assert.equal(get().zoomedId, null);
    const box = { left: 0.1, top: 0.1, width: 0.5, height: 0.5 };
    get().placeWindow('a', box);
    get().show('b');
    assert.deepEqual(get().free.boxes, { b: box });
  });

  it('one session alone gathers the tabs of every window', () => {
    for (const id of ['a', 'b']) get().openTab(id, true);
    get().toggleOpen('c');
    get().showAlone('d');
    assert.deepEqual([get().tabs.groups.length, get().tabs.groups.flat().toSorted(), get().openIds], [1, ['a', 'b', 'c', 'd'], ['d']]);
  });

  it('several close at once, the ones shown too', () => {
    for (const id of ['a', 'b', 'c', 'd']) get().openTab(id, true);
    get().closeTabs(['d', 'c', 'a']);
    assert.deepEqual([get().tabs.groups, ...shown()], [[['b']], ['b'], 'b']);
  });

  it('closing the tab of another window leaves the keyboard where it is', () => {
    for (const id of ['a', 'b']) get().openTab(id, true);
    get().toggleOpen('c');
    get().closeOpen('b');
    assert.deepEqual([get().selectedId, get().openIds.toSorted()], ['c', ['a', 'c']]);
  });

  it('a hidden tab carried to another window is shown there', () => {
    for (const id of ['a', 'b']) get().openTab(id, true);
    get().toggleOpen('c');
    get().moveTab('a', 'c', null);
    assert.deepEqual(get().openIds.toSorted(), ['a', 'b']);
  });

  it('with no room for one more window, the session opens as a tab', () => {
    get().openTab('a', true);
    const more = ['f', 'g'].map((id) => session(id));
    useSessions.setState({ sessions: { ...get().sessions, f: more[0], g: more[1] } });
    for (const id of ['b', 'c', 'd', 'e', 'f']) get().toggleOpen(id);
    const { length } = get().openIds;
    get().toggleOpen('g');
    assert.deepEqual([get().selectedId, get().openIds.length], ['g', length]);
  });

  it('the only tab of a window has no other window to go to', () => {
    get().openTab('a', true);
    get().toggleOpen('a');
    assert.deepEqual(shown(), [['a'], 'a']);
  });

  it('the quiet tabs are left alone while the sessions show in windows', () => {
    useSessions.setState({ tabs: { ...NO_TABS, groups: [['a', 'b']], visited: { a: 1, b: 1 } }, preferences: { ...get().preferences, quietTabs: 7 } });
    get().closeQuietTabs();
    assert.deepEqual(get().tabs.groups, [['a', 'b']]);
  });

  it('a session just started, and a pipeline just launched, get a tab that stays', () => {
    get().openTab('a', true);
    get().toggleOpen('b');
    useSessions.setState({ awaitingNew: true });
    get().receive({ t: 'session', session: session('new') } as unknown as ServerMessage);
    assert.deepEqual([get().selectedId, get().tabs.previews, get().openIds.length], ['new', [], 2]);
    useSessions.setState({ launching: 't', sessions: { ...get().sessions, d: session('d', { team: { runId: 'run', teamId: 't', name: 'Team', member: 'lead' } }) } });
    get().receive({ t: 'teams', state: { ...get().teams, runs: [{ id: 'run', teamId: 't', teamName: 'Team', at: 0, task: '', members: [], leadSessionId: 'd' }] } } as unknown as ServerMessage);
    assert.deepEqual([get().selectedId, get().tabs.previews, get().openIds.length], ['d', [], 2]);
  });

  it('the conversations of the tabs seen lately stay in memory', () => {
    useSessions.setState({ logs: {}, closedLogIds: [] });
    for (const id of ids) get().openTab(id, true);
    get().show('a');
    get().show('e');
    assert.deepEqual(ids.filter((id) => !(id in get().logs)), []);
  });

  it('a session that waits is not calm, nor a pipeline with a message being written', () => {
    const team = { runId: 'run', teamId: 't', name: 'Team', member: 'lead' };
    useSessions.setState({ sessions: { ...get().sessions, b: session('b', { state: 'error', lastSeq: 9 }), d: session('d', { team }) } });
    assert.equal(isCalm(get(), 'b', new Set()), false);
    assert.equal(isCalm(get(), 'd', new Set([runDraft('run')])), false);
  });

  it('the tabs of another computer wait for it, all of them, in their order', () => {
    const far = ['machine1_x', 'machine1_y', 'machine1_z'];
    const machine = { id: 'machine1', name: 'M', state: 'online', sessions: [] };
    const from = (list: SessionInfo[]) => ({ ...hello(list), machines: [machine] }) as unknown as ServerMessage;
    useSessions.setState({ sessions: { ...get().sessions, ...Object.fromEntries(far.map((id) => [id, session(id)])) }, machines: { machine1: { ...machine, heard: 1 } } as never });
    for (const id of far) get().openTab(id, true);
    useSessions.setState({ columns: [], openIds: [], selectedId: null, sessions: {} });
    get().receive(from([]));
    assert.deepEqual([get().tabs.groups, get().openIds], [[far], []]);
    get().receive({ t: 'machine', id: 'machine1', sessions: far.map((id) => session(id)), hello: { device: { scope: 'full' }, folderCommands: {}, browsers: {} } } as unknown as ServerMessage);
    assert.deepEqual([get().tabs.groups, get().openIds.length], [[far], 1]);
    useSessions.setState({ machines: {} });
  });

  it('a closed tab opens again on its conversation', () => {
    for (const id of ['a', 'b']) get().openTab(id, true);
    get().showPanel('files');
    get().closeOpen('b');
    assert.deepEqual(get().keptViews, {});
    get().openTab('b', true);
    assert.equal(get().panelView, 'thread');
  });

  it('the session shown is not the next one, itself or through its pipeline', () => {
    const permissions = [{ requestId: 'r' }] as unknown as SessionInfo['permissions'];
    const team = (member: string) => ({ team: { runId: 'run', teamId: 't', name: 'Team', member } });
    useSessions.setState({
      sessions: { a: session('a', { state: 'perm', permissions }), d: session('d', { ...team('lead'), state: 'perm', permissions }), e: session('e', team('m1')) },
      teams: { ...get().teams, runs: [{ id: 'run', teamId: 't', teamName: 'Team', at: 0, task: '', members: [{ memberId: 'm1', step: 'working', sessionId: 'e' }], leadSessionId: 'd' }] as never },
    });
    get().openTab('e', true);
    get().showNextWaiting();
    assert.equal(get().selectedId, 'a');
    useSessions.setState({ teams: { ...get().teams, runs: [] }, sessions: { a: get().sessions.a } });
    assert.equal(get().showNextWaiting(), false);
  });

  it('what was put off for later is not gone to', () => {
    const later = session('b', { pending: [{ id: 'b1', text: 'decide', since: 1 }] });
    useSessions.setState({ sessions: { ...get().sessions, b: later } });
    usePendingLater.getState().putOff(later);
    get().openTab('a', true);
    assert.equal(get().showNextWaiting(), false);
  });
});
