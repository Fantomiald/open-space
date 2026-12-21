import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { WorkerDetails, WorkerLimit } from '../../shared/protocol.ts';
import { setLanguage } from '../i18n/index.ts';
import { agentsInUse, agentsWithLimits, limitWindowName, limitWindowShort, liveLimits, shortestLimit } from './agent-usage.ts';

setLanguage('en');
const limit = (windowMinutes: number, percent = 10, resetsAt = Date.now() + 3_600_000): WorkerLimit => ({ percent, windowMinutes, resetsAt });
const details = (limits: WorkerLimit[]): WorkerDetails => ({ models: [], limits });

describe('limitWindowName', () => {
  it('uses the words Claude\'s windows use for five hours and the week, else its hours or days', () => {
    assert.equal(limitWindowName(300), '5 hours');
    assert.equal(limitWindowName(10_080), '7 days');
    assert.equal(limitWindowName(60), '1 hour');
    assert.equal(limitWindowName(480), '8 hours');
    assert.equal(limitWindowName(1440), '1 day');
    assert.equal(limitWindowName(43_200), '30 days');
    assert.equal(limitWindowName(45), '45 minutes');
    assert.equal(limitWindowName(1), '1 minute');
  });

  it('shortens a window for a ring', () => {
    assert.equal(limitWindowShort(300), '5 h');
    assert.equal(limitWindowShort(10_080), '7 d');
    assert.equal(limitWindowShort(120), '2 h');
    assert.equal(limitWindowShort(20_160), '14 d');
    assert.equal(limitWindowShort(30), '30 min');
  });
});

describe('liveLimits', () => {
  it('shows a window whose reset has passed as empty', () => {
    const now = 1_000_000;
    assert.deepEqual(liveLimits([limit(300, 80, now - 1), limit(10_080, 40, now + 1)], now).map((window) => window.percent), [0, 40]);
  });
});

describe('agentsInUse', () => {
  const all = { codex: details([limit(300), limit(10_080)]), gemini: details([]), kimi: details([limit(300)]) };

  it('lists the agents with windows', () => {
    assert.deepEqual(agentsWithLimits(all), ['codex', 'kimi']);
  });

  it('gives a ring to an agent a session runs on, and to the default agent, only when it has windows', () => {
    assert.deepEqual(agentsInUse(all, [{ provider: 'codex' }, { provider: undefined }, { provider: 'gemini' }], {}), ['codex']);
    assert.deepEqual(agentsInUse(all, [{ provider: undefined }], { defaultProvider: 'kimi' }), ['kimi']);
    assert.deepEqual(agentsInUse(all, [], { defaultProvider: 'claude' }), []);
  });
});

describe('shortestLimit', () => {
  it('takes the shortest window', () => {
    assert.equal(shortestLimit([limit(10_080), limit(300)])?.windowMinutes, 300);
    assert.equal(shortestLimit([]), null);
  });
});
