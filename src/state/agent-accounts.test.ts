import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { BUILT_IN_CLIS, providerOrder } from '../../shared/providers.ts';
import { agentDefault, movedAgent, workerLimit } from './agent-accounts.ts';

describe('the agents as accounts', () => {
  it('lists every agent once, the saved order first and the others after it', () => {
    const order = providerOrder({ providerFallbackOrder: ['gemini', 'codex', 'gemini'] });
    assert.deepEqual(order.slice(0, 2), ['gemini', 'codex']);
    assert.deepEqual([...order].sort(), ['claude', ...BUILT_IN_CLIS].sort());
  });

  it('moves an agent one place, and leaves the order as it is at either end', () => {
    const order = providerOrder({ providerFallbackOrder: ['codex', 'opencode', 'gemini', 'claude'] });
    const shown = ['codex', 'gemini', 'claude'] as const;
    assert.deepEqual(movedAgent({ providerFallbackOrder: order }, shown, 'gemini', -1).slice(0, 4), ['gemini', 'opencode', 'codex', 'claude'], 'over the one not shown');
    assert.deepEqual(movedAgent({ providerFallbackOrder: order }, shown, 'codex', -1), order);
    assert.deepEqual(movedAgent({ providerFallbackOrder: order }, shown, 'claude', 1), order);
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
