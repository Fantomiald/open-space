import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { type ModSort, sortedMods } from './mods.ts';

const DAY = 24 * 60 * 60_000, NOW = 100 * DAY;
const mods = [{ name: 'Avis', addedAt: 5 * DAY }, { name: 'Zoo', addedAt: NOW - 1000 }, { name: 'Coûts', addedAt: 2 * DAY }, { name: 'Billing', addedAt: 9 * DAY }, { name: 'Mail', addedAt: NOW - 5000 }];

describe('the order of the mods', () => {
  it('puts the new ones first whatever the order asked', () => {
    const names = (sort: ModSort) => sortedMods(mods, sort, NOW).map((mod) => mod.name);
    assert.deepEqual(names('recent'), ['Zoo', 'Mail', 'Billing', 'Avis', 'Coûts']);
    assert.deepEqual(names('oldest'), ['Zoo', 'Mail', 'Coûts', 'Avis', 'Billing']);
    assert.deepEqual(names('name'), ['Zoo', 'Mail', 'Avis', 'Billing', 'Coûts']);
  });
});
