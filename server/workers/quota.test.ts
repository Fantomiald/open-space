import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { isoMinutes, limitsOfQuota } from './quota.ts';

describe('limitsOfQuota', () => {
  it('reads the percentage, length and reset of the plan pool the way codex-acp words them', () => {
    const limits = limitsOfQuota({ pools: [
      { poolId: 'codex', meters: [
        { meterId: 'primary', usedPercent: 37, window: 'PT5H', resetsAt: '2026-12-18T15:00:00.000Z' },
        { meterId: 'secondary', usedPercent: 120, window: 'P7D', resetsAt: '2026-12-22T15:00:00.000Z' },
      ] },
      { poolId: 'credits', meters: [{ meterId: 'balance', unit: 'credits', remaining: 4 }] },
    ] });
    assert.deepEqual(limits, [
      { percent: 37, windowMinutes: 300, resetsAt: Date.parse('2026-12-18T15:00:00.000Z') },
      { percent: 100, windowMinutes: 10080, resetsAt: Date.parse('2026-12-22T15:00:00.000Z') },
    ]);
  });

  it('skips a pool with no window and anything malformed', () => {
    assert.deepEqual(limitsOfQuota({ pools: [{ poolId: 'credits', meters: [{ meterId: 'spend_cap', window: 'P1M', used: 1 }] }] }), []);
    assert.deepEqual(limitsOfQuota(null), []);
    assert.deepEqual(limitsOfQuota({ pools: 'x' }), []);
  });

  it('measures ISO durations in minutes', () => {
    assert.equal(isoMinutes('PT5H'), 300);
    assert.equal(isoMinutes('P7D'), 10080);
    assert.equal(isoMinutes('PT90M'), 90);
    assert.equal(isoMinutes('P1M'), null);
    assert.equal(isoMinutes(5), null);
  });
});
