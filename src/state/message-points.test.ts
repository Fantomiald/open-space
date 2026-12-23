import assert from 'node:assert/strict';
import { it } from 'node:test';
import type { LoggedEvent, OfficeEvent } from '../../shared/protocol.ts';
import { buildFeed } from './feed.ts';
import { answerOf, lastTurnOf, pointOf } from './message-points.ts';

const log = (...events: OfficeEvent[]): LoggedEvent[] => events.map((ev, i) => ({ seq: i + 1, at: i, ev }));
const say = (text: string): OfficeEvent => ({ k: 'say', who: 'chef', text });
const end: OfficeEvent = { k: 'end', ok: true, text: '', ms: 1 };
const { items } = buildFeed(log({ k: 'start', text: 'a' }, say('one'), say('two'), end, { k: 'start', text: 'b' }, say('three'), end));

it('goes back before a message of the user, and after an answer: before the next message', () => {
  assert.deepEqual(pointOf(items, 5), { fork: 5, rewind: 5 });
  assert.deepEqual(pointOf(items, 2), { fork: 5, rewind: 5 });
  assert.deepEqual(pointOf(items, 6), { fork: null, rewind: null }, 'the last answer: forked from now, nothing to go back to');
});

it('finds the answer a turn ended with, and the last turn', () => {
  assert.equal(answerOf(items, 4)?.text, 'two');
  assert.equal(answerOf(items, 7)?.text, 'three');
  assert.deepEqual([lastTurnOf(items), lastTurnOf(items.slice(0, -1))], [7, null]);
});

it('hides what a rewind took out, and says how to undo it', () => {
  const { items: cut } = buildFeed(log({ k: 'start', text: 'a' }, say('one'), { k: 'start', text: 'b' }, { k: 'cut', why: 'rewind', from: 3, to: 3, exchanges: 1, files: 2 }));
  assert.deepEqual(cut.map((item) => item.kind), ['user', 'assistant', 'rewound']);
});
