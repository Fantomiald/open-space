import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { addRequest, expiresAt, hitRate, nextCost, parseCache, ttlOf } from './cache.ts';
import type { CacheRequest } from './protocol.ts';

const MINUTE = 60_000;
/** A request of Opus 5.5 ($4 per million input, $0.20 read, so $8 a 1 h write and $5 a 5 min write). */
const request = (fields: Partial<CacheRequest>): CacheRequest => ({ at: 0, model: 'claude-opus-5-5', read: 0, write: 0, uncached: 0, output: 0, ttl: '1h', ...fields });
const close = (actual: number | undefined, expected: number) => assert.ok(actual !== undefined && Math.abs(actual - expected) < 1e-9, `${actual} ≠ ${expected}`);

describe('the prompt cache of a session', () => {
  it('never takes the first request for a rebuild, whatever it writes', () => {
    const cache = addRequest(undefined, request({ write: 50_000 }));
    assert.equal(cache.requests[0].rebuild, undefined);
    assert.equal(cache.totals.rebuilds, 0);
  });

  it('tells why a request wrote again what the previous one left', () => {
    // the previous request leaves 51 000 tokens for the next one to read
    const previous = addRequest(undefined, request({ read: 40_000, write: 10_000, output: 1000 }));
    const cases: [string, CacheRequest, 'compact' | undefined, CacheRequest['rebuild']][] = [
      ['the conversation grows while the cache lasts', request({ at: 10 * MINUTE, read: 51_000, write: 2000 }), undefined, undefined],
      ['sent after the hour the cache lasts', request({ at: 61 * MINUTE, write: 53_000 }), undefined, 'idle'],
      ['another model', request({ at: MINUTE, model: 'claude-sonnet-5', write: 51_000 }), undefined, 'model'],
      ['after a compaction', request({ at: MINUTE, read: 3000, write: 5000 }), 'compact', 'compact'],
      ['less than half read: the start of the prompt changed', request({ at: MINUTE, read: 20_000, write: 31_000 }), undefined, 'prefix'],
      ['nothing written', request({ at: 61 * MINUTE, read: 0, write: 0, uncached: 51_000 }), undefined, undefined],
    ];
    for (const [what, next, reset, cause] of cases) assert.equal(addRequest(previous, next, reset).requests[1].rebuild, cause, what);
  });

  it('does not take a short conversation that reads little for a changed start', () => {
    const previous = addRequest(undefined, request({ write: 3000 }));
    assert.equal(addRequest(previous, request({ at: MINUTE, write: 3000 })).requests[1].rebuild, undefined);
  });

  it('prices a rebuild as the cached tokens written again instead of read', () => {
    const previous = addRequest(undefined, request({ read: 40_000, write: 10_000, output: 1000 }));
    const cache = addRequest(previous, request({ at: 61 * MINUTE, write: 53_000 }));
    // 50 000 tokens were cached (the 1 000 it answered were not), the 3 000 more are new: 50 000 × ($8 − $0.20) per million
    close(cache.requests[1].rebuildUsd, 0.39);
    assert.equal(cache.totals.rebuilds, 1);
    close(cache.totals.rebuildUsd, 0.39);
  });

  it('prices a rebuild of an unknown lifetime as the one its expiry assumes', () => {
    const previous = addRequest(undefined, request({ write: 10_000, ttl: undefined }));
    const cache = addRequest(previous, request({ at: 61 * MINUTE, write: 10_000, ttl: undefined }));
    assert.equal(cache.requests[1].rebuild, 'idle', 'expired after the assumed hour, not before');
    close(cache.requests[1].rebuildUsd, 10_000 * 7.8 / 1_000_000);
  });

  it('keeps the lifetime of the last write for a request that writes nothing, and its expiry follows it', () => {
    const first = addRequest(undefined, request({ write: 9000, ttl: '5m' }));
    const cache = addRequest(first, request({ at: 2 * MINUTE, read: 9000, ttl: undefined }));
    assert.equal(cache.requests[1].ttl, '5m');
    assert.equal(expiresAt(cache.requests[1], 'auto'), 7 * MINUTE);
    assert.equal(expiresAt(cache.requests[1], '1h'), 62 * MINUTE, 'the lifetime chosen in the settings wins');
    assert.equal(expiresAt(request({ ttl: undefined }), 'auto'), 60 * MINUTE, 'unknown: an hour');
    assert.equal(addRequest(cache, request({ at: 8 * MINUTE, write: 9000, ttl: undefined })).requests[2].rebuild, 'idle', 'past its 5 minutes');
  });

  it('reads the lifetime from what an answer wrote, the hour winning', () => {
    assert.equal(ttlOf({ cacheWrite5m: 5, cacheWrite1h: 1 }), '1h');
    assert.equal(ttlOf({ cacheWrite5m: 5, cacheWrite1h: 0 }), '5m');
    assert.equal(ttlOf({ cacheWrite5m: 0, cacheWrite1h: 0 }), undefined);
  });

  it('keeps the last ten requests and counts every one in the totals', () => {
    let cache = addRequest(undefined, request({ write: 1000 }));
    for (let index = 1; index < 12; index += 1) cache = addRequest(cache, request({ at: index * MINUTE, read: 1000, write: 10 }));
    assert.deepEqual(cache.requests.map((each) => each.at / MINUTE), [2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    assert.equal(cache.totals.requests, 12);
    assert.equal(cache.totals.read, 11_000);
    assert.equal(cache.totals.write, 1110);
  });

  it('prices the next message warm (the conversation read, the last answer written) and cold (all of it written)', () => {
    const last = request({ read: 90_000, write: 10_000, output: 1000 });
    const hour = nextCost(last, '1h');
    close(hour.warm, 0.028); // 100 000 read at $0.20 + 1 000 written at $8
    close(hour.cold, 0.808); // 101 000 written at $8
    close(nextCost(last, '5m').cold, 0.505);
    close(nextCost({ ...last, fast: true }, '1h').cold, 1.616);
  });

  it('gives the share read from the cache, nothing sent being none', () => {
    assert.equal(hitRate({ read: 75, write: 20, uncached: 5 }), 0.75);
    assert.equal(hitRate({ read: 0, write: 0, uncached: 0 }), 0);
  });

  it('reads back a saved cache, leaving out what is not one', () => {
    const previous = addRequest(undefined, request({ read: 40_000, write: 10_000, output: 1000, fast: true }));
    const cache = addRequest(previous, request({ at: 61 * MINUTE, write: 53_000, fast: true }));
    assert.deepEqual(parseCache(JSON.parse(JSON.stringify(cache))), cache);
    assert.equal(parseCache({ requests: [] }), undefined, 'no totals');
    assert.equal(parseCache('nope'), undefined);
    assert.deepEqual(parseCache({ ...cache, requests: [{ at: 'soon' }, ...cache.requests] })?.requests, cache.requests, 'a broken request left out');
  });
});
