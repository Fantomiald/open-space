import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { composeWorkerDetails } from './worker-details.ts';

const old = { percent: 10, windowMinutes: 300, resetsAt: 1 };
const live = { percent: 40, windowMinutes: 300, resetsAt: 2 };

describe('what Settings knows of each external agent', () => {
  it('takes the windows an agent said live over the ones read from its files, and keeps the plan and the models', () => {
    const details = composeWorkerDetails({ codex: { models: [], limits: [old], plan: 'Plus' } }, { codex: [{ id: 'm', name: 'M' }] }, { codex: [live] });
    assert.deepEqual(details.codex, { models: [{ id: 'm', name: 'M' }], limits: [live], plan: 'Plus' });
  });

  it('shows the live windows of an agent whose files say nothing', () => {
    assert.deepEqual(composeWorkerDetails({}, {}, { codex: [live] }).codex, { models: [], limits: [live] });
  });

  it('falls back on the files while no live window came', () => {
    assert.deepEqual(composeWorkerDetails({ codex: { models: [], limits: [old] } }, {}, {}).codex?.limits, [old]);
  });
});
