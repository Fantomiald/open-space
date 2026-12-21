import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { DAYS_NEEDED, ended, FINISHED_NEEDED, FRESH, LATER_DAYS, MOST_POSTPONED, parsePrompt, postponed, starDue, withDay, withFinished } from './star-prompt.ts';

const DAY = 24 * 60 * 60 * 1000;
const start = new Date(2026, 11, 1, 12).getTime();

const used = (days: number, finished: number) => {
  let prompt = FRESH;
  for (let day = 0; day < days; day++) prompt = withDay(prompt, start + day * DAY);
  for (let session = 0; session < finished; session++) prompt = withFinished(prompt, `s${session}`);
  return prompt;
};

describe('the GitHub star prompt', () => {
  it('never asks on the first days nor before enough finished sessions', () => {
    assert.equal(starDue(FRESH, start), false);
    assert.equal(starDue(used(DAYS_NEEDED - 1, FINISHED_NEEDED), start + 30 * DAY), false);
    assert.equal(starDue(used(DAYS_NEEDED, FINISHED_NEEDED - 1), start + 30 * DAY), false);
    assert.equal(starDue(used(DAYS_NEEDED, FINISHED_NEEDED), start + 30 * DAY), true);
  });

  it('counts a day and a session once', () => {
    const prompt = withFinished(withFinished(withDay(withDay(FRESH, start), start + 1000), 'a'), 'a');
    assert.deepEqual(prompt.days.length, 1);
    assert.deepEqual(prompt.finished, ['a']);
    assert.equal(used(10, 40).finished.length, FINISHED_NEEDED);
    assert.equal(used(10, 40).days.length, DAYS_NEEDED);
  });

  it('comes back two weeks after « Later », and stops after a few', () => {
    const due = used(DAYS_NEEDED, FINISHED_NEEDED);
    const later = postponed(due, start);
    assert.equal(starDue(later, start + (LATER_DAYS - 1) * DAY), false);
    assert.equal(starDue(later, start + LATER_DAYS * DAY), true);
    let many = due;
    for (let time = 0; time < MOST_POSTPONED; time++) many = postponed(many, start);
    assert.equal(starDue(many, start + 365 * DAY), false);
  });

  it('never asks again once starred or closed', () => {
    assert.equal(starDue(ended(used(DAYS_NEEDED, FINISHED_NEEDED)), start + 365 * DAY), false);
  });

  it('reads a missing or broken record as a fresh one', () => {
    assert.deepEqual(parsePrompt(null), FRESH);
    assert.deepEqual(parsePrompt({ days: 'x', finished: [1, 'a'], over: 'yes' }), { ...FRESH, finished: ['a'] });
  });
});
