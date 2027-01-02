import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { carried, landing, pagesBefore, pagesKept, tabLine } from './tab-line.ts';
import { NO_TABS, parseTabs } from './tabs.ts';

const words = (line: string) => line.split(' ').filter(Boolean);
const section = (id: string) => ({ a: 'one', b: 'one', c: 'two', d: 'two' })[id] ?? null;

describe('the sessions and the pages on one line', () => {
  it('a page stands before its session and the others come last', () => {
    const line = tabLine(words('a b c'), words('P Q R'), { Q: 'b', R: 'gone' });
    assert.deepEqual(line, words('a Q b c P R'));
    assert.deepEqual(pagesBefore(line, words('P Q R')), { Q: 'b' });
  });
  it('a tab is carried before another, or last', () => {
    assert.deepEqual(carried(words('a b P'), 'P', 'a'), words('P a b'));
    assert.deepEqual(carried(words('a b P'), 'a', null), words('b P a'));
    assert.deepEqual(carried(words('a b P'), 'b', 'b'), words('a b P'));
  });
  it('a session lands in its section only', () => {
    const lands = (id: string, before: string | null) => landing(words('a b P c d Q'), id, before, section);
    assert.equal(lands('a', 'P'), 'P');
    assert.equal(lands('a', 'c'), 'c');
    assert.equal(lands('a', 'd'), undefined);
    assert.equal(lands('c', null), null);
    assert.equal(lands('a', null), 'P');
  });
  it('a page stays in its place when its session goes', () => {
    const tabs = (group: string) => ({ ...NO_TABS, groups: [words(group)], pages: { P: 'b' } });
    const kept = (group: string) => pagesKept(tabs(group), tabs('a b c'), (ids) => ids).pages;
    assert.deepEqual(kept('a c'), { P: 'c' });
    assert.deepEqual(kept('a x c'), { P: 'x' });
    assert.deepEqual(kept('a'), {});
    assert.deepEqual(kept('b a c'), { P: 'b' });
  });
  it('the places kept by this browser are read again', () => {
    assert.deepEqual(parseTabs({ groups: [['a']], pages: { tools: 'a', mods: 3 } }).pages, { tools: 'a' });
    assert.deepEqual(parseTabs({ groups: [['a']] }).pages, {});
  });
});
