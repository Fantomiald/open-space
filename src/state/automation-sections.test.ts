import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { NO_SECTIONS, type ListSections } from '../../shared/list-sections.ts';
import { filedGroups, firstFiled, stepSection } from './automation-sections.ts';

const sections: ListSections = {
  sections: [{ id: 'pro', name: 'Pro' }, { id: 'home', name: 'Home' }, { id: 'new', name: 'New' }],
  placed: { p1: 'pro', t1: 'home', t2: 'gone', deleted: 'new' },
};
const known = new Set(['p1', 'p2', 't1', 't2']);
const said = (groups: { section: { id: string } | null; items: { id: string }[] }[]) => groups.map(({ section, items }) => [section?.id ?? null, items.map((item) => item.id)]);
const of = (...ids: string[]) => ids.map((id) => ({ id }));

describe('the sections of the pipelines and the automations', () => {
  it('is one group without a title when there is no section', () => {
    const { groups, apart } = filedGroups(of('p1', 'p2'), NO_SECTIONS, known);
    assert.deepEqual([said(groups), said(apart)], [[[null, ['p1', 'p2']]], []]);
  });

  it('puts those in no section first, and leaves out a section used on the other page only', () => {
    const { groups, apart } = filedGroups(of('p1', 'p2'), sections, known);
    assert.deepEqual(said(groups), [[null, ['p2']], ['pro', ['p1']], ['new', []]], 'a deleted one leaves its section empty');
    assert.deepEqual(said(apart), [['home', []]]);
  });

  it('keeps a place for none when all are filed, and an unknown section counts as none', () => {
    assert.deepEqual(said(filedGroups(of('p1'), sections, known).apart), [['home', []], [null, []]]);
    assert.deepEqual(said(filedGroups(of('t1', 't2'), sections, known).groups), [[null, ['t2']], ['home', ['t1']], ['new', []]]);
    assert.equal(firstFiled(of('t1', 't2'), sections)?.id, 't2');
  });

  it('moves a section past the next one shown', () => {
    const order = (next: ListSections) => next.sections.map((section) => section.id);
    assert.deepEqual(order(stepSection(sections, ['pro', 'new'], 'new', -1)), ['new', 'pro', 'home']);
    assert.deepEqual(order(stepSection(sections, ['pro', 'new'], 'pro', 1)), ['home', 'new', 'pro']);
    assert.equal(stepSection(sections, ['pro', 'new'], 'pro', -1), sections);
    assert.equal(stepSection(sections, ['pro', 'new'], 'home', 1), sections);
  });
});
