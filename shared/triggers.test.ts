import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { changedFields, DEFAULT_TRIGGER, parseTriggerInput, type TriggerInput } from './triggers.ts';

const hook: TriggerInput = { ...DEFAULT_TRIGGER, name: 'Hook', cwd: '/work/app', prompt: 'Handle it.', kind: 'webhook' };

function atOnce(value: unknown, base: TriggerInput = hook) {
  const parsed = parseTriggerInput({ ...hook, atOnce: value }, base);
  assert.ok('input' in parsed);
  return parsed.input.atOnce;
}

describe('how many runs of a webhook trigger work at once', () => {
  it('is a number, or text holding one, rounded and kept between 1 and 20', () => {
    assert.deepEqual([5, '7', ' 12 ', 1.5, 0, -4, 21, 1000].map((value) => atOnce(value)), [5, 7, 12, 2, 1, 1, 20, 20]);
  });
  it('keeps what the trigger had for anything else, and stays absent when it had none', () => {
    for (const value of ['x', '', '  ', null, true, Number.NaN, Number.POSITIVE_INFINITY, [4], undefined]) {
      assert.equal(atOnce(value, { ...hook, atOnce: 8 }), 8, String(value));
      assert.equal(atOnce(value), undefined, String(value));
    }
    const parsed = parseTriggerInput(hook);
    assert.ok('input' in parsed && !('atOnce' in parsed.input));
  });
  it('is a change like the others, kept in the history', () => {
    assert.deepEqual(changedFields(hook, { ...hook, atOnce: 5 }), ['atOnce']);
  });
});

describe('where each run of a trigger works', () => {
  const runIn = (value: unknown, base: TriggerInput = hook) => {
    const parsed = parseTriggerInput({ ...hook, runIn: value }, base);
    assert.ok('input' in parsed);
    return parsed.input.runIn;
  };
  it('is a known place, absent for a new session in the folder, else what the trigger had', () => {
    const same: TriggerInput = { ...hook, runIn: 'same' };
    assert.deepEqual([runIn('worktree'), runIn('same'), runIn('new', same), runIn('elsewhere', same), runIn(undefined)], ['worktree', 'same', undefined, 'same', undefined]);
    assert.deepEqual(changedFields(hook, same), ['runIn']);
  });
});
