import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../../shared/protocol.ts';
import { apart, fittingTabs, fixed, gathered, keepTabs, movedTab, neighbour, NO_TABS, parseTabs, quietTabs, recentTabs, settled, tabFor, tabSections, withoutTabs, standIns, withTab, type TabsState } from './tabs.ts';

const tabs = (groups: string[][], more: Partial<TabsState> = {}): TabsState => ({ ...NO_TABS, on: true, groups, ...more });
const session = (id: string, more: Partial<SessionInfo> = {}) => ({ id, name: id, ...more }) as SessionInfo;
const sessionsOf = (...list: SessionInfo[]) => Object.fromEntries(list.map((each) => [each.id, each]));

describe('opening a tab', () => {
  it('opens after the one shown', () => assert.deepEqual(withTab(tabs([['a', 'b']]), 'c', 'a', false).groups, [['a', 'c', 'b']]));
  it('a preview takes the place of the one before it, and only of a preview', () => {
    const first = withTab(tabs([['a']]), 'b', 'a', true);
    assert.deepEqual([first.groups, first.previews], [[['a', 'b']], ['b']]);
    const second = withTab(first, 'c', 'b', true);
    assert.deepEqual([second.groups, second.previews], [[['a', 'c']], ['c']]);
    assert.deepEqual(withTab(fixed(second, 'c'), 'd', 'c', true).groups, [['a', 'c', 'd']]);
  });
  it('a tab that stays leaves the preview beside it', () => {
    const next = withTab(tabs([['a', 'b']], { previews: ['b'] }), 'c', 'b', false);
    assert.deepEqual([next.groups, next.previews], [[['a', 'b', 'c']], ['b']]);
  });
  it('one open already is not opened twice, wherever it is', () => assert.deepEqual(withTab(tabs([['a'], ['b']]), 'b', 'a', true).groups, [['a'], ['b']]));
  it('opened again, it is no longer among the closed ones', () => {
    const closed = withoutTabs(tabs([['a', 'b']]), ['b']);
    assert.deepEqual(closed.closed, ['b']);
    assert.deepEqual(withTab(closed, 'b', 'a', false).closed, []);
  });
  it('a pipeline has one tab, whichever of its agents is asked for', () => {
    const sessions = sessionsOf(session('lead', { team: { runId: 'r' } as SessionInfo['team'] }), session('dev', { team: { runId: 'r' } as SessionInfo['team'] }));
    assert.equal(tabFor(tabs([['lead']]), sessions, 'dev'), 'lead');
  });
  it('a click on a preview leaves it one, asking for it to stay does not', () => {
    const state = tabs([['a', 'b']], { previews: ['b'] });
    assert.deepEqual(withTab(state, 'b', 'a', true).previews, ['b']);
    assert.deepEqual(withTab(state, 'b', 'a', false).previews, []);
    assert.deepEqual(apart(state, 'b').previews, []);
  });
});

describe('closing a tab', () => {
  it('shows the one after it, else the one before', () => {
    assert.equal(neighbour(['a', 'b', 'c'], 'b'), 'c');
    assert.equal(neighbour(['a', 'b', 'c'], 'c'), 'b');
    assert.equal(neighbour(['a'], 'a'), null);
  });
  it('remembers the latest first, two hundred at most', () => {
    const many = Array.from({ length: 205 }, (_, index) => `s${index}`);
    const next = many.reduce((state, id) => withoutTabs(state, [id]), tabs([['stays', ...many]]));
    assert.equal(next.closed.length, 200);
    assert.equal(next.closed[0], 's204');
  });
  it('a session that no longer exists leaves the closed ones too', () => assert.deepEqual(keepTabs(tabs([['a', 'b']], { closed: ['c'] }), (id) => id === 'a').closed, []));
});

describe('the tabs once the windows changed', () => {
  it('a session in the place of another takes its tab, preview or not', () => {
    const next = settled(tabs([['a', 'lead', 'b']], { previews: ['lead'] }), ['lead'], ['dev']);
    assert.deepEqual([next.groups, next.previews], [[['a', 'dev', 'b']], ['dev']]);
  });
  it('a tab opened in a window of its own leaves its group', () => assert.deepEqual(settled(tabs([['a', 'b', 'c']]), ['a'], ['b', 'a']).groups, [['a', 'c'], ['b']]));
  it('the window that was there keeps the group, wherever the new one stands in it', () => assert.deepEqual(settled(tabs([['b', 'a', 'c']]), ['a'], ['b', 'a']).groups, [['a', 'c'], ['b']]));
  it('the tabs of a window that closed join the one before', () => assert.deepEqual(settled(tabs([['a'], ['b', 'c']]), ['a', 'b'], ['a']).groups, [['a', 'b', 'c']]));
  it('those of the first window join the next', () => assert.deepEqual(settled(tabs([['a', 'x'], ['b']]), ['a', 'b'], ['b']).groups, [['b', 'a', 'x']]));
  it('a window that joins another brings no second preview', () => assert.deepEqual(settled(tabs([['a'], ['b']], { previews: ['a', 'b'] }), ['a', 'b'], ['a']).previews, ['b']));
  it('a new window has a group of its own', () => assert.deepEqual(settled(tabs([['a']]), ['a'], ['n', 'a']).groups, [['a'], ['n']]));
  it('forgets when the tabs gone were shown', () => assert.deepEqual(withoutTabs(tabs([['a', 'b']], { visited: { a: 1, b: 2 } }), ['a']).visited, { b: 2 }));
  it('with no window left, every tab is closed', () => {
    const next = settled(tabs([['a', 'b']]), ['a'], []);
    assert.deepEqual([next.groups, next.closed], [[], ['a', 'b']]);
  });
  it('is the same object when nothing changed', () => { const state = tabs([['a', 'b']]); assert.equal(settled(state, ['a'], ['a']), state); });
});

describe('moving a tab', () => {
  it('before another of its window', () => assert.deepEqual(movedTab(tabs([['a', 'b', 'c']]), 'c', 'a', 'a').groups, [['c', 'a', 'b']]));
  it('dropped on itself, it stays where it is and is no longer a preview', () => {
    const next = movedTab(tabs([['a', 'b', 'c']], { previews: ['b'] }), 'b', 'a', 'b');
    assert.deepEqual([next.groups, next.previews], [[['a', 'b', 'c']], []]);
  });
  it('to another window, where it stays', () => {
    const next = movedTab(tabs([['a', 'b'], ['c']], { previews: ['b'] }), 'b', 'c', null);
    assert.deepEqual([next.groups, next.previews], [[['a'], ['c', 'b']], []]);
  });
  it('the last one of a window takes the window with it', () => assert.deepEqual(movedTab(tabs([['a'], ['c']]), 'a', 'c', 'c').groups, [['a', 'c']]));
  it('gathers every window in one', () => assert.deepEqual(gathered(tabs([['a'], ['c', 'd']]), 'n', 'a').groups, [['a', 'n', 'c', 'd']]));
});

describe('the tabs a reload brings back', () => {
  it('reads anything', () => {
    assert.deepEqual(parseTabs('x'), NO_TABS);
    assert.deepEqual(parseTabs({ on: true, groups: [['a', 3, 'b'], ['b'], 'x'], previews: ['z'] }).groups, [['a', 'b']]);
  });
  it('a session gone gives its window to another tab of it', () => {
    const known = (id: string) => id !== 'gone';
    assert.deepEqual([...standIns(['gone', 'c'], tabs([['gone', 'c', 'b']]), known)], [['gone', 'b']]);
    assert.deepEqual([...standIns(['gone'], tabs([['gone']]), known)], []);
  });
});

describe('the quiet tabs', () => {
  const now = 10 * 24 * 60 * 60 * 1000;
  const state = tabs([['shown', 'old', 'busy', 'recent', 'undated']], { visited: { shown: 0, old: 0, busy: 0, recent: now - 1000 } });
  it('are those not opened for long that have nothing to say', () => assert.deepEqual(quietTabs(state, ['shown'], 7, now, (id) => id !== 'busy'), ['old']));
  it('count in days', () => assert.deepEqual(quietTabs(state, ['shown'], 11, now, () => true), []));
  it('stay when the setting is off', () => assert.deepEqual(quietTabs(state, ['shown'], 0, now, () => true), []));
  it('the last ones shown keep their conversation', () => assert.deepEqual(recentTabs(state, ['shown'], 1), ['recent']));
});

describe('the bar', () => {
  const sections = { sections: [{ id: 'pro', name: 'Pro' }, { id: 'home', name: 'Perso' }], placed: { a: 'home', b: 'pro' } };
  const sessions = sessionsOf(session('a'), session('b'), session('c'), session('d', { tags: ['perso'] }));
  const grouping = { sections, byTag: true, grouped: true, tagsOfRun: () => undefined };
  it('follows the sections of the list, their order and the tags', () => assert.deepEqual(tabSections(['a', 'b', 'gone', 'c', 'd'], sessions, grouping).map(({ name, ids }) => [name, ids]), [[null, ['c']], ['Pro', ['b']], ['Perso', ['a', 'd']]]));
  it('follows the tags of a pipeline, and a section that is gone holds nothing', () => {
    const run = session('r', { team: { runId: 'run' } as SessionInfo['team'] });
    const gone = { ...sections, placed: { a: 'deleted' } };
    assert.deepEqual(tabSections(['a', 'r'], { ...sessions, r: run }, { ...grouping, sections: gone, tagsOfRun: () => ['pro'] }).map(({ name, ids }) => [name, ids]), [[null, ['a']], ['Pro', ['r']]]);
  });
  it('ungrouped, keeps the order they were opened in', () => assert.deepEqual(tabSections(['a', 'b'], sessions, { ...grouping, grouped: false }).map(({ ids }) => ids), [['a', 'b']]));
  it('keeps the tab shown and the first ones when they do not all fit', () => {
    const row = ['a', 'b', 'c', 'd'].map((id) => ({ id, need: 100 }));
    assert.deepEqual([...fittingTabs(row, 'd', 400, 40)], ['a', 'b', 'c', 'd']);
    assert.deepEqual([...fittingTabs(row, 'd', 300, 40)], ['d', 'a']);
    assert.deepEqual([...fittingTabs(row, 'd', 50, 40)], ['d']);
  });
  it('leaves no tab out before a smaller one', () => assert.deepEqual([...fittingTabs([{ id: 'a', need: 100 }, { id: 'b', need: 200 }, { id: 'c', need: 50 }], 'a', 250, 40)], ['a']));
  it('those shown last come before the first ones', () => {
    const row = [{ id: 'a', visited: 1 }, { id: 'b', visited: 9 }, { id: 'c', visited: 5 }, { id: 'd', visited: 2 }].map((tab) => ({ ...tab, need: 100 }));
    assert.deepEqual([...fittingTabs(row, 'd', 340, 40)].toSorted(), ['b', 'c', 'd']);
  });
});
