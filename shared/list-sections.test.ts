import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { addSection, filedRuns, isPinned, keepOpenSessions, moveSection, NO_SECTIONS, parseListSections, pinSession, placementOf, placeRun, placeSession, removeSection, renameSection, renameTagSections, runKey, sectionTags, shiftSection } from './list-sections.ts';

describe('the user\'s sections of the list', () => {
  it('reads back only what is valid', () => {
    assert.equal(parseListSections(null), null);
    assert.equal(parseListSections([]), null);
    const read = parseListSections({ sections: [{ id: 'a', name: '  En   review ' }, { id: 'a', name: 'twice' }, { id: 'b', name: '' }, { id: 'bad id', name: 'x' }, { id: 'c', name: 'À MEP' }], placed: { s1: 'a', s2: 'gone', 's 3': 'a', s4: 7 } });
    assert.deepEqual(read, { sections: [{ id: 'a', name: 'En review' }, { id: 'c', name: 'À MEP' }], placed: { s1: 'a' } });
  });

  it('adds, renames, moves, places and removes', () => {
    let current = addSection(addSection(NO_SECTIONS, 'a', 'Review'), 'b', 'MEP');
    current = renameSection(current, 'a', 'En review');
    assert.equal(renameSection(current, 'a', '   '), current, 'an empty name changes nothing');
    current = moveSection(current, 'b', 'a');
    assert.deepEqual(current.sections.map((section) => section.id), ['b', 'a']);
    assert.deepEqual(moveSection(current, 'b', null).sections.map((section) => section.id), ['a', 'b']);
    current = placeSession(placeSession(current, 's1', 'a'), 's2', 'b');
    assert.deepEqual(placeSession(current, 's1', null).placed, { s2: 'b' });
    current = removeSection(current, 'a');
    assert.deepEqual(current, { sections: [{ id: 'b', name: 'MEP' }], placed: { s2: 'b' } });
  });

  it('moves a section one step up or down, never past an end', () => {
    const three = { sections: ['a', 'b', 'c'].map((id) => ({ id, name: id })), placed: {} };
    const order = (id: string, by: 1 | -1) => shiftSection(three, id, by).sections.map((section) => section.id).join('');
    assert.deepEqual([order('c', -1), order('b', -1), order('a', 1), order('b', 1)], ['acb', 'bac', 'bac', 'acb']);
    assert.equal(shiftSection(three, 'a', -1), three);
    assert.equal(shiftSection(three, 'c', 1), three);
    assert.equal(shiftSection(three, 'gone', 1), three);
  });

  it('forgets the sessions that are no longer open', () => {
    const current = placeSession(placeSession(addSection(NO_SECTIONS, 'a', 'MEP'), 's1', 'a'), 's2', 'a');
    assert.equal(keepOpenSessions(current, new Set(['s1', 's2', 's3'])), current, 'nothing gone, nothing changed');
    assert.deepEqual(keepOpenSessions(current, new Set(['s2'])), { sections: [{ id: 'a', name: 'MEP' }], placed: { s2: 'a' } });
  });

  it('places a pipeline run as one, whoever fronts it', () => {
    const base = addSection(addSection(NO_SECTIONS, 'a', 'MEP'), 'b', 'Review');
    assert.deepEqual(parseListSections({ ...base, placed: { 'run:abcdefgh12': 'a' } })!.placed, { 'run:abcdefgh12': 'a' });
    const current = placeRun(placeSession(base, 'lead1', 'b'), 'abcdefgh12', ['lead1', 'm1'], 'a');
    assert.deepEqual(current.placed, { [runKey('abcdefgh12')]: 'a' }, 'a member\'s own placement goes');
    assert.equal(placementOf(current, { id: 'm1', team: { runId: 'abcdefgh12' } }), 'a');
    assert.equal(placementOf(current, { id: 'lead1', team: { runId: 'abcdefgh12' } }), 'a');
    assert.equal(placementOf(current, { id: 's9' }), undefined);
    assert.deepEqual(placeRun(current, 'abcdefgh12', ['lead1', 'm1'], null).placed, {}, 'back to To sort');
  });

  it('keeps a run\'s place while the run exists, and moves a member\'s old place to its run', () => {
    const base = addSection(NO_SECTIONS, 'a', 'MEP');
    const runs = new Map([['abcdefgh12', ['lead1', 'm1']]]);
    const old = placeSession(placeSession(base, 'lead1', 'a'), 's2', 'a');
    assert.deepEqual(keepOpenSessions(old, new Set(['lead1', 'm1', 's2']), runs).placed, { s2: 'a', 'run:abcdefgh12': 'a' }, 'migrated');
    const placed = placeRun(base, 'abcdefgh12', [], 'a');
    assert.equal(keepOpenSessions(placed, new Set(['m1']), runs), placed, 'the lead closed, the run keeps its place');
    assert.deepEqual(keepOpenSessions(placed, new Set(['m1']), new Map()).placed, {}, 'the run forgotten');
  });

  it('keeps an ended run\'s place while its sessions are all closed, until the run is forgotten', () => {
    const placed = placeRun(addSection(NO_SECTIONS, 'a', 'À déployer'), 'abcdefgh12', ['lead1', 'm1'], 'a');
    assert.equal(keepOpenSessions(placed, new Set(), new Map([['abcdefgh12', ['lead1', 'm1']]])), placed, 'no session open, the run still in the teams');
    assert.deepEqual([...filedRuns(placed)], ['abcdefgh12']);
    assert.deepEqual([...filedRuns(removeSection(placed, 'a'))], [], 'its section removed');
  });

  it('files a session under the section named like its tag, before where it was put by hand, when asked', () => {
    const base = addSection(addSection(NO_SECTIONS, 'a', 'Facturation'), 'b', 'Perso');
    assert.equal(placementOf(base, { id: 's1', tags: ['facturation'] }, true), 'a', 'whatever the case');
    assert.equal(placementOf(base, { id: 's1', tags: ['PÉRSO'] }, true), 'b', 'accents left aside');
    assert.equal(placementOf(placeSession(base, 's1', 'b'), { id: 's1', tags: ['Facturation'] }, true), 'a', 'the tag wins over the hand');
    assert.equal(placementOf(placeSession(base, 's1', 'b'), { id: 's1', tags: ['autre'] }, true), 'b', 'no section of its tag: the hand');
    assert.equal(placementOf(base, { id: 's1', tags: ['autre'] }, true), undefined);
    assert.equal(placementOf(base, { id: 'lead1', team: { runId: 'abcdefgh12' }, tags: ['Perso'] }, true), 'b', 'a run, by its front\'s tags');
    assert.equal(placementOf(placeSession(base, 's1', 'b'), { id: 's1', tags: ['Facturation'] }), 'b', 'the setting off: by hand only');
    assert.equal(placementOf(renameSection(base, 'a', 'Clients'), { id: 's1', tags: ['Facturation'] }, true), undefined, 'renamed, its tag follows its name');
    assert.deepEqual(sectionTags(addSection(base, 'c', 'perso')), ['Facturation', 'Perso'], 'one tag per spelling, for the automatic tag');
  });
});

describe('a tag renamed in the settings', () => {
  it('renames the section named like it, unless one already has the new name', () => {
    const current = { sections: [{ id: 'a', name: 'Pro' }, { id: 'b', name: 'Perso' }], placed: {} };
    assert.deepEqual(renameTagSections(current, 'pro', 'Work').sections, [{ id: 'a', name: 'Work' }, { id: 'b', name: 'Perso' }]);
    assert.equal(renameTagSections(current, 'Pro', 'perso'), current);
    assert.equal(renameTagSections(current, 'Other', 'Work'), current);
  });
});

describe('pinned sessions', () => {
  const run = { id: 'm1', team: { runId: 'abcdefgh12' } };

  it('pins a session or its whole run, and takes it off', () => {
    const pinned = pinSession(pinSession(NO_SECTIONS, { id: 's1' }, true), run, true);
    assert.deepEqual(pinned.pinned, ['s1', 'run:abcdefgh12']);
    assert.equal(isPinned(pinned, { id: 'lead1', team: { runId: 'abcdefgh12' } }), true);
    assert.deepEqual(pinSession(pinSession(pinned, run, false), { id: 's1' }, false), NO_SECTIONS);
  });

  it('keeps the pins of open sessions only, through the settings file too', () => {
    const current = { sections: [], placed: {}, pinned: ['s1', 's2'] };
    assert.deepEqual(keepOpenSessions(current, new Set(['s2'])).pinned, ['s2']);
    assert.equal(keepOpenSessions(current, new Set(['s1', 's2'])), current);
    assert.deepEqual(parseListSections({ sections: [], placed: {}, pinned: ['s1', 's1', 4, '../x'] })?.pinned, ['s1']);
    assert.deepEqual(parseListSections({ sections: [], placed: {} }), NO_SECTIONS, 'a file from before');
  });
});
