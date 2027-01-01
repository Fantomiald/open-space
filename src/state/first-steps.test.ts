import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { FIRST_STEPS, firstStepsShown, followFirstSteps, readFirstSteps, sameFirstSteps } from './first-steps.ts';

describe('the first steps', () => {
  it('shows what is done and what is left, for who has something left', () => {
    const kept = followFirstSteps(null, FIRST_STEPS, ['agent', 'folder']);
    const shown = firstStepsShown(kept, FIRST_STEPS)!;
    assert.deepEqual(shown.steps.filter((each) => each.done).map((each) => each.step), ['agent', 'folder']);
    assert.equal(shown.steps.length, 6);
    assert.equal(shown.over, false);
  });

  it('never shows to who has nothing left at the first look', () => {
    assert.equal(firstStepsShown(followFirstSteps(null, FIRST_STEPS, FIRST_STEPS), FIRST_STEPS), null);
    assert.equal(firstStepsShown(followFirstSteps(null, ['agent'], ['agent']), ['agent']), null, 'of the steps offered here');
  });

  it('is over, not gone, once the last one is done', () => {
    const before = followFirstSteps(null, FIRST_STEPS, FIRST_STEPS.slice(1));
    assert.equal(firstStepsShown(before, FIRST_STEPS)!.over, false);
    assert.equal(firstStepsShown(followFirstSteps(before, FIRST_STEPS, FIRST_STEPS), FIRST_STEPS)!.over, true);
  });

  it('keeps a step done when what it was done with is gone', () => {
    const kept = followFirstSteps({ done: ['pipeline'], closed: false }, FIRST_STEPS, ['agent']);
    assert.deepEqual(kept.done, ['agent', 'pipeline']);
  });

  it('stays closed', () => {
    assert.equal(firstStepsShown(followFirstSteps({ done: [], closed: true }, FIRST_STEPS, ['agent']), FIRST_STEPS), null);
  });

  it('shows nothing before the first look, nor where no step is offered', () => {
    assert.equal(firstStepsShown(null, FIRST_STEPS), null);
    assert.equal(firstStepsShown({ done: [], closed: false }, []), null);
  });

  it('reads what was kept, without what it does not know', () => {
    assert.equal(readFirstSteps(null), null);
    assert.deepEqual(readFirstSteps({ done: ['tool', 'rocket', 3], closed: 'yes' }), { done: ['tool'], closed: false });
    assert.equal(sameFirstSteps(readFirstSteps({ done: ['tool'] }), { done: ['tool'], closed: false }), true);
  });
});
