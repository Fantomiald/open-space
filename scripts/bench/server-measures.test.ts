import assert from 'node:assert/strict';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import { assertAwake, measureServer } from './server-measures.ts';
import { standIn } from './stand-in-server.ts';
import { throwaway } from './throwaway.ts';

const QUICK = { steps: 2, idleMs: 200, quietMs: 500, limitSeconds: 8 };
const unix = { skip: process.platform === 'win32' };

function round(t: TestContext, fault?: Parameters<typeof standIn>[1]) {
  const here = throwaway();
  t.after(() => here.remove());
  return measureServer({ ...here, root: path.join(here.root, 'round') }, standIn(path.join(here.root, 'checkout'), fault), QUICK);
}

test('measures a server from outside: start, memory idle and writing, delay and the lines received', unix, async (t) => {
  const figures = await round(t);
  // 8 sessions: a start, 6 tool calls and an end each
  assert.equal(figures.lines, 8 * 8);
  assert.equal(figures.delays, 8 * 6);
  assert.ok(figures.startMs > 0 && figures.idleMB > 0 && figures.writingMB > 0 && figures.peakMB >= figures.writingMB);
  assert.ok(figures.delayP50 >= 0 && figures.delayP95 >= figures.delayP50 && figures.delayP95 < 1000);
  assert.ok(figures.processorPercent >= 0);
});

test('a session that never ends its writing is no result', unix, async (t) => {
  await assert.rejects(round(t, 'silent'), /the 8 sessions to finish writing/);
});

test('a server that stops in the middle is no result', unix, async (t) => {
  await assert.rejects(round(t, 'dies'), /is gone/);
});

test('a computer that slept or stalled between two readings is no result', () => {
  assert.doesNotThrow(() => assertAwake(1000, 2000));
  assert.throws(() => assertAwake(1000, 90_000), /slept or stalled/);
});
