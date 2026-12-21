import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { dropIndex } from './sortable.ts';

describe('dropping a row', () => {
  it('lands before or after the row it is dropped on, its own place taken out first', () => {
    assert.equal(dropIndex(4, 1, false), 1, 'from below, before the second row');
    assert.equal(dropIndex(4, 1, true), 2, 'from below, after the second row');
    assert.equal(dropIndex(0, 3, false), 2, 'from above, before the fourth row');
    assert.equal(dropIndex(0, 3, true), 3, 'from above, after the fourth row');
  });
});
