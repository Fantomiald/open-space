import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { BUILT_IN_CLIS, providerOrder } from '../../shared/providers.ts';
import { agentDefault, droppedRelay, movedRelay, workerLimit } from './agent-accounts.ts';

describe('the agents as accounts', () => {
  it('lists every agent once, the saved order first and the others after it', () => {
    const order = providerOrder({ providerFallbackOrder: ['gemini', 'codex', 'gemini'] });
    assert.deepEqual(order.slice(0, 2), ['gemini', 'codex']);
    assert.deepEqual([...order].sort(), ['claude', ...BUILT_IN_CLIS].sort());
  });

  it('moves an agent one place, and leaves the order as it is at either end', () => {
    const order = providerOrder({ providerFallbackOrder: ['codex', 'opencode', 'gemini', 'claude'] });
    const shown = ['codex', 'gemini', 'claude'] as const;
    assert.deepEqual(movedRelay(order, shown, 'gemini', -1).slice(0, 4), ['gemini', 'opencode', 'codex', 'claude'], 'over the one not shown');
    assert.deepEqual(movedRelay(order, shown, 'codex', -1), order);
    assert.deepEqual(movedRelay(order, shown, 'claude', 1), order);
  });

  it('starts new sessions on the default agent only while it is signed in', () => {
    assert.equal(agentDefault({ defaultProvider: 'codex' }, { codex: 'ready' }), 'codex');
    assert.equal(agentDefault({ defaultProvider: 'codex' }, { codex: 'signedOut' }), null);
    assert.equal(agentDefault({ defaultProvider: 'claude' }, { codex: 'ready' }), null);
    assert.equal(agentDefault({}, { codex: 'ready' }), null);
  });

  it('shows the fullest usage window, one past its reset counting as empty', () => {
    const now = 1_000;
    const limits = [{ percent: 80, windowMinutes: 300, resetsAt: 500 }, { percent: 30, windowMinutes: 10_080, resetsAt: 5_000 }];
    assert.deepEqual(workerLimit({ models: [], limits }, now), limits[1]);
    assert.equal(workerLimit(undefined, now), null);
  });
});

describe('a relay dropped on another', () => {
  it('lands before or after it, and stays when dropped on itself or on one out of the order', () => {
    const order = ['claude', 'codex', 'gemini', 'account:second'] as const;
    assert.deepEqual(droppedRelay(order, 'gemini', 'codex', false), ['claude', 'gemini', 'codex', 'account:second']);
    assert.deepEqual(droppedRelay(order, 'codex', 'account:second', true), ['claude', 'gemini', 'account:second', 'codex']);
    assert.deepEqual(droppedRelay(order, 'codex', 'codex', true), [...order]);
    assert.deepEqual(droppedRelay(order, 'codex', 'kimi', true), [...order]);
  });
});
