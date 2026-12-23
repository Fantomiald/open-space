import assert from 'node:assert/strict';
import { it } from 'node:test';
import { isPageShown, moveOnto, togglePage } from './rail.ts';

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
  assert.equal(isPageShown('tools', [], false), true);
  assert.equal(isPageShown('tools', ['tools'], false), false);
  assert.equal(isPageShown('tools', ['tools'], true), true);
  assert.deepEqual(togglePage('tools', ['mods']), ['mods', 'tools']);
  assert.deepEqual(togglePage('tools', ['mods', 'tools']), ['mods']);
});
