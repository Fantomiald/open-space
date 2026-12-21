import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { accountsInOrder, agentsInOrder, movedRow, rowOrder } from './account-order.ts';
import { WORKER_CLIS } from './providers.ts';

describe('the order of Settings > Accounts', () => {
  it('with nothing saved: the main account, the other Claude accounts, then the agents', () => {
    assert.deepEqual(rowOrder([], ['', 'pro', 'openrouter'], ['codex', 'gemini']), ['account:', 'account:pro', 'account:openrouter', 'agent:codex', 'agent:gemini']);
  });

  it('keeps the saved order, a new Claude account after the other accounts, a new agent at the end, a gone row out', () => {
    const saved = ['agent:gemini', 'account:pro', 'account:', 'agent:codex', 'account:gone', 'agent:gemini'];
    assert.deepEqual(rowOrder(saved, ['', 'pro', 'new'], ['codex', 'gemini', 'kimi']), ['agent:gemini', 'account:pro', 'account:', 'account:new', 'agent:codex', 'agent:kimi']);
  });

  it('moves a row to an index, clamped', () => {
    const order = rowOrder([], ['', 'pro'], ['codex']);
    assert.deepEqual(movedRow(order, 'agent:codex', 0), ['agent:codex', 'account:', 'account:pro']);
    assert.deepEqual(movedRow(order, 'account:', 99), ['account:pro', 'agent:codex', 'account:']);
    assert.deepEqual(movedRow(order, 'agent:kimi', 0), order, 'a row not in the list moves nothing');
  });

  it('gives the agents in the order of the rows, every agent once', () => {
    const agents = agentsInOrder(['account:', 'agent:gemini', 'account:pro', 'agent:codex']);
    assert.deepEqual(agents.slice(0, 2), ['gemini', 'codex']);
    assert.deepEqual([...agents].sort(), [...WORKER_CLIS].sort());
  });

  it('gives the Claude accounts in the order of the rows, of those asked', () => {
    assert.deepEqual(accountsInOrder(['agent:codex', 'account:pro', 'account:', 'account:gone'], ['', 'pro', 'other']), ['pro', '', 'other']);
  });
});
