import assert from 'node:assert/strict';
import test from 'node:test';
import { shuffle } from './aquarium.ts';

/** The order given, and the number of chances taken to find it: everything planted after depends on both. */
function shuffled(count: number, seed: number): [number[], number] {
  let state = seed;
  let asked = 0;
  const chance = () => {
    asked++;
    state = (state * 48271) % 2147483647;
    return state / 2147483647;
  };
  const order = shuffle([...new Array(count).keys()], chance);
  return [order, asked];
}

test('a list is shuffled in the same order with the same number of chances in every engine', () => {
  assert.deepEqual(shuffled(3, 12345), [[1, 0, 2], 3]);
  assert.deepEqual(shuffled(3, 424242), [[0, 2, 1], 4]);
  assert.deepEqual(shuffled(5, 12345), [[1, 0, 3, 4, 2], 7]);
  assert.deepEqual(shuffled(5, 424242), [[3, 0, 4, 2, 1], 8]);
  assert.deepEqual(shuffled(8, 12345), [[1, 0, 5, 3, 7, 6, 4, 2], 15]);
  assert.deepEqual(shuffled(8, 424242), [[3, 0, 4, 2, 6, 5, 1, 7], 17]);
});

test('nothing is asked for a list of one or none', () => {
  assert.deepEqual(shuffled(0, 12345), [[], 0]);
  assert.deepEqual(shuffled(1, 12345), [[0], 0]);
});
