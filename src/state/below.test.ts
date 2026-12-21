import assert from 'node:assert/strict';
import { it } from 'node:test';
import { belowOf } from './below.ts';
import type { Need } from './list-groups.ts';

const row = (need: Need | null) => ({ need, count: 1, row: true });

it('says what waits for the user below, in the colour of the most urgent', () => {
  assert.equal(belowOf([]), null);
  assert.deepEqual(belowOf([row(null), row(null)]), { need: null, count: 2 });
  assert.deepEqual(belowOf([row(null), row('finished')]), { need: 'finished', count: 1 });
  assert.deepEqual(belowOf([row('finished'), row('error')]), { need: 'error', count: 2 });
  assert.deepEqual(belowOf([row('finished'), { need: 'ask', count: 3, row: false }]), { need: 'ask', count: 4 });
});
