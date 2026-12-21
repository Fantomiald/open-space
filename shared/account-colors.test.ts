import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { ACCOUNT_COLORS, colorAccounts } from './account-colors.ts';

describe('the colour of each Claude account', () => {
  it('gives each account the first colour no other wears, and keeps the ones chosen', () => {
    assert.deepEqual(colorAccounts(['', 'work', 'client'], {}), { '': 'orange', work: 'green', client: 'violet' });
    assert.deepEqual(colorAccounts(['', 'work', 'client'], { client: 'orange' }), { client: 'orange', '': 'green', work: 'violet' });
  });

  it('forgets an account gone, and starts over once every colour is worn', () => {
    assert.deepEqual(colorAccounts([''], { gone: 'pink', '': 'teal' }), { '': 'teal' });
    const ids = Array.from({ length: ACCOUNT_COLORS.length + 1 }, (_, index) => `a${index}`);
    assert.equal(colorAccounts(ids, {})[`a${ACCOUNT_COLORS.length}`], ACCOUNT_COLORS[0]);
  });
});
