import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { WORKER_CLIS } from '../../shared/protocol.ts';
import { agentDefault, agentOrder, movedAgent, workerLimit } from './agent-accounts.ts';

describe('the agents as accounts', () => {
  it('lists every agent once, the saved order first and the others after it', () => {
    const order = agentOrder(['gemini', 'codex', 'gemini']);
    assert.deepEqual(order.slice(0, 2), ['gemini', 'codex']);
    assert.deepEqual([...order].sort(), [...WORKER_CLIS].sort());
  });

  it('moves an agent one place, and leaves the order as it is at either end', () => {
    const order = agentOrder(['codex', 'gemini']);
    assert.deepEqual(movedAgent(order, 'gemini', -1).slice(0, 2), ['gemini', 'codex']);
    assert.deepEqual(movedAgent(order, 'codex', -1), order);
    assert.deepEqual(movedAgent(order, order[order.length - 1], 1), order);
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
