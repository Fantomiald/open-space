import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { choiceChanges, effortsOf, governsPermissions, speedOption, storedChoices, storedOptions, switchOf, type WorkerOption } from './agent-options.ts';

const effort: WorkerOption = { id: 'reasoning_effort', name: 'Reasoning effort', category: 'thought_level', current: 'high', values: ['low', 'medium', 'high', 'xhigh', 'max', 'ultra'].map((id) => ({ id, name: id })) };
const speed: WorkerOption = { id: 'fast-mode', name: 'Speed', category: 'speed', current: 'off', values: [{ id: 'off', name: 'Off' }, { id: 'fast', name: 'Fast' }] };

describe('an agent\'s own options', () => {
  it('reads Claude Code\'s efforts among an agent\'s, and a speed with an off value as a switch', () => {
    assert.deepEqual(effortsOf([speed, effort]), ['low', 'medium', 'high', 'xhigh', 'max']);
    assert.deepEqual(effortsOf([speed]), []);
    assert.deepEqual(switchOf(speed), { off: 'off', on: 'fast' });
    assert.equal(switchOf(effort), null);
    assert.equal(speedOption([effort, speed]), speed);
    assert.equal(speedOption([{ ...speed, values: [...speed.values, { id: 'turbo', name: 'Turbo' }] }]), undefined, 'three speeds are a choice, not a switch');
  });

  it('never offers an option that governs what the agent may do without asking', () => {
    for (const id of ['mode', 'collaboration_mode', 'approval_policy', 'sandbox', 'permissions', 'full-access']) assert.equal(governsPermissions({ id, name: id }), true, id);
    assert.equal(governsPermissions({ id: 'x', name: 'Trust level' }), true);
    assert.equal(governsPermissions(effort), false);
    assert.equal(governsPermissions(speed), false);
  });

  it('keeps only well-formed options and choices from a file or a client', () => {
    assert.deepEqual(storedOptions([effort, { id: 'bad id\n', values: [] }, { id: 'one', values: [{ id: 'only' }] }, null, 'x']), [effort], 'an option needs two values');
    assert.deepEqual(storedOptions([{ id: 'web', values: [{ id: 'off', name: '' }, { id: 'on' }] }]), [{ id: 'web', name: 'web', current: '', values: [{ id: 'off', name: 'off' }, { id: 'on', name: 'on' }] }]);
    assert.deepEqual(storedChoices({ reasoning_effort: 'high', 'bad\n': 'x', speed: 3, empty: '' }), { reasoning_effort: 'high' });
    assert.equal(storedChoices({}), undefined);
    assert.equal(storedChoices(['a']), undefined);
    assert.deepEqual(choiceChanges({ speed: '', reasoning_effort: 'low' }), { speed: '', reasoning_effort: 'low' }, 'an empty value forgets the choice');
    assert.equal(choiceChanges(undefined), undefined);
    assert.equal(choiceChanges({}), null);
    assert.equal(choiceChanges({ speed: 1 }), null);
    assert.equal(choiceChanges({ 'a\nb': 'x' }), null);
  });
});
