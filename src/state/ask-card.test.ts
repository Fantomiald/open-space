import assert from 'node:assert/strict';
import { test } from 'node:test';
import { switchDelay } from './ask-card.ts';

test('a pointer crossing the rows on its way to the card leaves the card time to be reached', () => {
  assert.ok(switchDelay(170, 210) >= 400);
});

test('a pointer going down the list changes card at once', () => {
  assert.ok(switchDelay(170, 170) <= 100);
  assert.ok(switchDelay(170, 150) <= 100);
});
