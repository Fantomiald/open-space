import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { addSection, moveSection, NO_SECTIONS, parseListSections, placeSession, removeSection, renameSection } from './list-sections.ts';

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
});
