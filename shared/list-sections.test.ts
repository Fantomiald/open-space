import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { addSection, allSectionTags, filedRuns, keepOpenSessions, moveSection, NO_SECTIONS, parseListSections, placementOf, placeRun, placeSession, removeSection, renameSection, runKey, sectionTags, setSectionTags } from './list-sections.ts';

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

  it('files a session under the section of its tag, before where it was put by hand', () => {
    const base = addSection(addSection(NO_SECTIONS, 'a', 'Pro'), 'b', 'Perso');
    assert.equal(placementOf(base, { id: 's1', tags: ['pro'] }), 'a', 'a section takes the tag of its name, whatever its case');
    assert.equal(placementOf(base, { id: 's1', tags: ['PÉRSO'] }), 'b', 'accents left aside');
    assert.equal(placementOf(placeSession(base, 's1', 'b'), { id: 's1', tags: ['Pro'] }), 'a', 'the tag wins over the hand');
    assert.equal(placementOf(placeSession(base, 's1', 'b'), { id: 's1', tags: ['autre'] }), 'b', 'no section\'s tag: the hand');
    assert.equal(placementOf(base, { id: 's1', tags: ['autre'] }), undefined);
    assert.equal(placementOf(base, { id: 'lead1', team: { runId: 'abcdefgh12' }, tags: ['Perso'] }), 'b', 'a run, by its front\'s tags');
  });

  it('lets a section take other tags than its name, or none', () => {
    let current = addSection(addSection(NO_SECTIONS, 'a', 'Pro'), 'b', 'Clients');
    assert.deepEqual(sectionTags(current.sections[0]), ['Pro']);
    current = setSectionTags(current, 'b', ['kiin', 'Kiin', ' expresscv ', '']);
    assert.deepEqual(sectionTags(current.sections[1]), ['kiin', 'expresscv']);
    assert.equal(placementOf(current, { id: 's1', tags: ['ExpressCV'] }), 'b');
    assert.equal(placementOf(current, { id: 's1', tags: ['Clients'] }), undefined, 'its name no longer counts once it has its own tags');
    current = setSectionTags(current, 'a', []);
    assert.equal(placementOf(current, { id: 's1', tags: ['Pro'] }), undefined, 'no tags: filed by hand only');
    assert.deepEqual(renameSection(addSection(NO_SECTIONS, 'c', 'MEP'), 'c', 'Prod').sections[0], { id: 'c', name: 'Prod' }, 'renamed, its default tag follows');
    const read = parseListSections({ sections: [{ id: 'a', name: 'Pro', tags: ['x', 7, 'x'] }, { id: 'b', name: 'Perso', tags: [] }, { id: 'c', name: 'MEP', tags: 'x' }], placed: {} });
    assert.deepEqual(read?.sections, [{ id: 'a', name: 'Pro', tags: ['x'] }, { id: 'b', name: 'Perso', tags: [] }, { id: 'c', name: 'MEP' }]);
    assert.deepEqual(allSectionTags(read!), ['x', 'MEP']);
  });
});

