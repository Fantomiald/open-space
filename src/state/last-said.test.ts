import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { LoggedEvent, OfficeEvent } from '../../shared/protocol.ts';
import { lastSaid } from './last-said.ts';

const log = (...events: unknown[]) => events.map((ev, index) => ({ seq: index + 1, at: 0, ev: ev as OfficeEvent })) as LoggedEvent[];
const say = (text: string, who = 'chef') => ({ k: 'say', who, text });
const card = { k: 'files', who: 'chef', files: [], result: { title: 'Fixed', labels: [], checks: [] } };

test('the last words of the turn, whole, never those of a sub-agent', () => {
  assert.equal(lastSaid(log({ k: 'start', text: 'Go' }, say('First.'), say('Done, in full.'), say('Mine', 'agent-1'))).text, 'Done, in full.');
});

test('the result card of the turn, not one of a turn before', () => {
  assert.equal(lastSaid(log({ k: 'start', text: 'a' }, card, say('Ok'))).card?.result?.title, 'Fixed');
  assert.equal(lastSaid(log({ k: 'start', text: 'a' }, card, { k: 'start', text: 'b' }, say('Ok'))).card, undefined);
});

test('nothing while the conversation is not read', () => {
  assert.deepEqual(lastSaid([]), {});
});
