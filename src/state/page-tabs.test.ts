import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { pageTabAfter, pageTabOf, parsePageTabs, withPageTab } from './page-tabs.ts';

const NOTHING = { view: 'focus', modPage: null, addons: null, teamsOpen: false, automataOpen: false, recapOpen: false };

describe('the tabs of the pages', () => {
  it('a page opens one tab, and the recap none', () => {
    assert.deepEqual(withPageTab(['tools'], 'mods'), ['tools', 'mods']);
    assert.deepEqual(withPageTab(['tools', 'mods'], 'tools'), ['tools', 'mods']);
    assert.equal(pageTabOf({ ...NOTHING, teamsOpen: true }), 'pipelines');
    assert.equal(pageTabOf({ ...NOTHING, teamsOpen: true, modPage: 'costs' }), 'mod:costs');
    assert.equal(pageTabOf({ ...NOTHING, recapOpen: true }), null);
    assert.equal(pageTabOf(NOTHING), null);
  });
  it('one closed gives its place to the one beside it', () => {
    assert.equal(pageTabAfter(['pipelines', 'automata', 'mods'], 'automata'), 'mods');
    assert.equal(pageTabAfter(['pipelines', 'automata', 'mods'], 'mods'), 'automata');
    assert.equal(pageTabAfter(['pipelines'], 'pipelines'), null);
  });
  it('what was kept and is not a page is left out', () => assert.deepEqual(parsePageTabs(['mods', 3, 'sofa', 'mod:a']), ['mods', 'mod:a']));
});
