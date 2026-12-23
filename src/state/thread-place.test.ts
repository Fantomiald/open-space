import assert from 'node:assert/strict';
import { it } from 'node:test';
import { entryAt } from './thread-place.ts';

it('the entry at the top of a thread is the last that starts there or above, else the first', () => {
  const tops = [-300, -120, 0, 80, 400];
  const at = (edge: number, among = tops) => entryAt(among.length, (index) => among[index], edge);
  assert.deepEqual([at(0), at(-1), at(79), at(1000), at(-500)], [2, 1, 2, 4, 0]);
  assert.deepEqual([at(0, []), at(0, [50]), at(0, [-50])], [-1, 0, 0]);
});
