import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { addAgentTurn, agentRows, keepRecent, type AgentBucket } from './agent-usage.ts';
import { HOUR_MS } from './usage.ts';

const T0 = Math.floor(Date.UTC(2026, 11, 1, 10) / HOUR_MS) * HOUR_MS;

describe('agent usage buckets', () => {
  it('adds turns of the same hour, agent, model and folder together, cost and tokens only when told', () => {
    let buckets: AgentBucket[] = [];
    buckets = addAgentTurn(buckets, { at: T0 + 5, provider: 'codex', model: 'm1', project: '/work/app' });
    buckets = addAgentTurn(buckets, { at: T0 + 900_000, provider: 'codex', model: 'm1', project: '/work/app', costUsd: 0.25, tokens: 1200 });
    buckets = addAgentTurn(buckets, { at: T0 + 1, provider: 'codex', model: 'm2', project: '/work/app' });
    assert.deepEqual(buckets, [
      { hour: T0, provider: 'codex', model: 'm1', project: '/work/app', turns: 2, tokens: 1200, costUsd: 0.25 },
      { hour: T0, provider: 'codex', model: 'm2', project: '/work/app', turns: 1 },
    ]);
  });

  it('does not change the list it is given', () => {
    const before: AgentBucket[] = [{ hour: T0, provider: 'codex', model: '', project: '', turns: 1 }];
    addAgentTurn(before, { at: T0, provider: 'codex', model: '', project: '' });
    assert.equal(before[0].turns, 1);
  });

  it('adds up per agent and model over a period, without a price when no cost was told', () => {
    const buckets: AgentBucket[] = [
      { hour: T0, provider: 'codex', model: 'm1', project: 'a', turns: 2, costUsd: 0.5 },
      { hour: T0 + HOUR_MS, provider: 'codex', model: 'm1', project: 'b', turns: 1, costUsd: 0.25, tokens: 10 },
      { hour: T0 - 40 * HOUR_MS, provider: 'codex', model: 'm1', project: 'a', turns: 9, costUsd: 9 },
      { hour: T0, provider: 'opencode', model: 'x/y', project: 'a', turns: 4 },
    ];
    assert.deepEqual(agentRows(buckets, (hour) => hour >= T0), [
      { provider: 'opencode', model: 'x/y', turns: 4 },
      { provider: 'codex', model: 'm1', turns: 3, costUsd: 0.75, tokens: 10 },
    ]);
    assert.deepEqual(agentRows(buckets, () => false), []);
  });

  it('keeps 90 days', () => {
    const now = T0 + 100 * 24 * HOUR_MS;
    const old: AgentBucket = { hour: T0, provider: 'codex', model: '', project: '', turns: 1 };
    const fresh: AgentBucket = { hour: now - HOUR_MS, provider: 'codex', model: '', project: '', turns: 1 };
    assert.deepEqual(keepRecent([old, fresh], now), [fresh]);
  });
});
