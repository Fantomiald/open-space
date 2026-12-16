import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { emptyHistory, HISTORY_LIMIT, MERGE_MS, recorded, redone, undone } from './history.ts';

describe('undo history', () => {
  it('undoes and redoes each change in order', () => {
    let history = recorded(emptyHistory<number>(), 1, null, 0);
    history = recorded(history, 2, null, 10);
    const first = undone(history, 3)!;
    assert.equal(first.value, 2);
    const second = undone(first.history, first.value)!;
    assert.equal(second.value, 1);
    assert.equal(undone(second.history, second.value), null);
    const again = redone(second.history, second.value)!;
    assert.equal(again.value, 2);
    assert.equal(redone(again.history, again.value)!.value, 3);
  });

  it('keeps the keystrokes of one field as one step, but not after a pause or in another field', () => {
    let history = recorded(emptyHistory<string>(), '', 'name', 0);
    history = recorded(history, 'a', 'name', 100);
    history = recorded(history, 'ab', 'name', 200);
    assert.deepEqual(history.past, ['']);
    history = recorded(history, 'abc', 'name', 200 + MERGE_MS);
    assert.deepEqual(history.past, ['', 'abc']);
    history = recorded(history, 'abcd', 'note', 200 + MERGE_MS + 10);
    assert.deepEqual(history.past, ['', 'abc', 'abcd']);
  });

  it('forgets what was undone once something new changes', () => {
    let history = recorded(emptyHistory<number>(), 1, null, 0);
    const back = undone(history, 2)!;
    history = recorded(back.history, back.value, null, 10);
    assert.equal(redone(history, 5), null);
  });

  it('keeps a bounded number of steps', () => {
    let history = emptyHistory<number>();
    for (let step = 0; step < HISTORY_LIMIT + 20; step += 1) history = recorded(history, step, null, step * MERGE_MS);
    assert.equal(history.past.length, HISTORY_LIMIT);
    assert.equal(history.past[0], 20);
  });
});
