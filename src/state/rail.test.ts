import assert from 'node:assert/strict';
import { it } from 'node:test';
import { isPageShown, moveOnto, pinAt, togglePage } from './rail.ts';

it('moves a pinned mod to the place of another, both ways', () => {
  const pins = ['a', 'b', 'c', 'd'];
  assert.deepEqual(moveOnto(pins, 'a', 'c'), ['b', 'c', 'a', 'd']);
  assert.deepEqual(moveOnto(pins, 'd', 'a'), ['d', 'a', 'b', 'c']);
  assert.deepEqual(moveOnto(pins, 'b', 'b'), pins);
  assert.deepEqual(moveOnto(pins, 'x', 'a'), pins);
  assert.deepEqual(moveOnto(pins, 'a', 'x'), pins);
  assert.deepEqual(pins, ['a', 'b', 'c', 'd']);
});

it('hides a page of the rail, except while it is open', () => {
  const rail = { hidden: ['tools'] as const, isOpen: false, small: false, mayHide: true };
  assert.equal(isPageShown('tools', { ...rail, hidden: [] }), true);
  assert.equal(isPageShown('tools', rail), false);
  assert.equal(isPageShown('tools', { ...rail, isOpen: true }), true);
  assert.deepEqual(togglePage('tools', ['mods']), ['mods', 'tools']);
  assert.deepEqual(togglePage('tools', ['mods', 'tools']), ['mods']);
});

it('shows every page where a hidden one could not be brought back: a small screen, a device that may not change the setting', () => {
  const rail = { hidden: ['tools', 'automata'] as const, isOpen: false, small: false, mayHide: true };
  assert.equal(isPageShown('automata', { ...rail, small: true }), true);
  assert.equal(isPageShown('automata', { ...rail, mayHide: false }), true);
});

it('takes a carried mod over the width of the rail and a little below the group, nowhere else', () => {
  const rail = { left: 0, right: 56 }, group = { top: 200, bottom: 312 };
  const pins = [{ id: 'a', top: 200, bottom: 236 }, { id: 'b', top: 238, bottom: 274 }, { id: 'c', top: 276, bottom: 312 }];
  const at = (x: number, y: number) => pinAt({ x, y }, rail, group, pins);
  assert.equal(at(28, 250), 'b');
  assert.equal(at(50, 250), 'b');
  assert.equal(at(28, 316), 'c');
  assert.equal(at(60, 250), null);
  assert.equal(at(28, 190), null);
  assert.equal(at(28, 340), null);
  assert.equal(at(700, 400), null);
});
