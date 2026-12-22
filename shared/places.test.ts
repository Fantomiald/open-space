import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { DEFAULT_MAX_LIVE, heavyFor, KEPT_PLACES, MAX_MAX_LIVE, MIN_MAX_LIVE, sharedPlaces } from './places.ts';

const GB = 1024 ** 3;

describe('the places of the live sessions', () => {
  it('keeps two for the sessions opened by hand, and always one for runs and pipelines', () => {
    assert.deepEqual([12, 40, 3, 2, 1].map(sharedPlaces), [10, 38, 1, 1, 1]);
    assert.deepEqual([DEFAULT_MAX_LIVE, MIN_MAX_LIVE, MAX_MAX_LIVE, KEPT_PLACES], [12, 3, 40, 2]);
  });

  it('calls a number heavy when its sessions would need more than half of the memory', () => {
    assert.deepEqual([heavyFor(16, 16 * GB), heavyFor(17, 16 * GB), heavyFor(24, 24 * GB), heavyFor(25, 24 * GB)], [false, true, false, true]);
  });
});
