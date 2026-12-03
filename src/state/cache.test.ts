import assert from 'node:assert/strict';
import test from 'node:test';
import type { CacheRequest, SessionCache, SessionInfo } from '../../shared/protocol.ts';
import { cacheView, dueCacheAlerts, type CachePrefs } from './cache.ts';

const MIN = 60_000;
const prefs: CachePrefs = { cacheTtl: 'auto', cacheLead: 0, cacheCostLimit: 0.5, cacheCostStyle: 'usd' };
// 100k tokens of Opus 5.5 written again for an hour cost $0.80: costly from $0.50
const request = (extra: Partial<CacheRequest> = {}): CacheRequest => ({ at: 0, model: 'claude-opus-5-5', read: 90_000, write: 5_000, uncached: 1_000, output: 4_000, ttl: '1h', ...extra });
const cache = (...requests: CacheRequest[]): SessionCache => ({ requests, totals: { requests: requests.length, read: 0, write: 0, uncached: 0, output: 0, rebuilds: 0, rebuildUsd: 0 } });
const session = (id: string, extra: Partial<SessionInfo> = {}) => ({ id, name: id, state: 'wait', subagents: [], cache: cache(request()), ...extra }) as unknown as SessionInfo;

test('counts down the lifetime the last answer wrote, an hour when none said, the one chosen over both', () => {
  assert.equal(cacheView(cache(request({ ttl: '5m' })), 2 * MIN, prefs)?.remainingMs, 3 * MIN);
  const unknown = cacheView(cache(request({ ttl: undefined })), 0, prefs);
  assert.equal(unknown?.remainingMs, 60 * MIN);
  assert.equal(unknown?.assumed, true);
  const chosen = cacheView(cache(request({ ttl: '1h' })), 0, { ...prefs, cacheTtl: '5m' });
  assert.equal(chosen?.remainingMs, 5 * MIN);
  assert.equal(chosen?.assumed, false);
});

test('turns soon in the last sixth of its lifetime, late in the last thirtieth, expired once it ran out', () => {
  const phase = (at: number) => cacheView(cache(request()), at, prefs)?.phase;
  assert.deepEqual([phase(49 * MIN), phase(50 * MIN), phase(58 * MIN), phase(60 * MIN)], ['live', 'soon', 'late', 'expired']);
});

test('is costly when writing the conversation again reaches the limit chosen', () => {
  assert.equal(cacheView(cache(request()), 0, prefs)?.costly, true);
  assert.equal(cacheView(cache(request()), 0, { ...prefs, cacheCostLimit: 1 })?.costly, false);
});

test('warns 4 minutes before an hour cache expires, 40 seconds before a 5 minute one, else the minutes chosen', () => {
  assert.equal(cacheView(cache(request({ ttl: '1h' })), 0, prefs)?.leadMs, 4 * MIN);
  assert.equal(cacheView(cache(request({ ttl: '5m' })), 0, prefs)?.leadMs, 40_000);
  assert.equal(cacheView(cache(request()), 0, { ...prefs, cacheLead: 10 })?.leadMs, 10 * MIN);
});

test('never warns earlier than half the lifetime, whatever minutes were chosen', () => {
  assert.equal(cacheView(cache(request({ ttl: '5m' })), 0, { ...prefs, cacheLead: 10 })?.leadMs, 2.5 * MIN);
});

test('warns once of a costly cache about to expire while its session waits for the user', () => {
  const at = 57 * MIN;
  const sessions = [
    session('waiting'),
    session('working', { state: 'work' }),
    session('cheap', { cache: cache(request({ read: 1_000 })) }),
    session('later', { cache: cache(request({ at: 10 * MIN })) }),
  ];
  const due = dueCacheAlerts(sessions, at, prefs, new Set(), 0);
  assert.deepEqual(due.map((alert) => [alert.kind, alert.session.id]), [['expiring', 'waiting']]);
  assert.deepEqual(dueCacheAlerts(sessions, at + MIN, prefs, new Set(due.map((alert) => alert.key)), 0), []);
});

test('still warns of an expiry a late timer missed, up to 90 seconds after, never of an older one', () => {
  const alerts = (now: number) => dueCacheAlerts([session('s')], now, prefs, new Set(), 0).map((alert) => alert.remainingMs);
  assert.deepEqual(alerts(60 * MIN + 89_000), [0]);
  assert.deepEqual(alerts(60 * MIN + 91_000), []);
});

test('announces a costly rebuild only for a request sent since the page loaded', () => {
  const rebuilt = (at: number) => session('s', { state: 'work', cache: cache(request({ at, rebuild: 'idle', rebuildUsd: 0.4 })) });
  assert.deepEqual(dueCacheAlerts([rebuilt(5_000)], 5_000, prefs, new Set(), 1_000).map((alert) => alert.kind), ['rebuilt']);
  assert.deepEqual(dueCacheAlerts([rebuilt(500)], 5_000, prefs, new Set(), 1_000), []);
});
