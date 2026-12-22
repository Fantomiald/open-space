import assert from 'node:assert/strict';
import { it } from 'node:test';
import { MAX_RAIL_SHORTCUTS, parseRailShortcuts } from './rail.ts';

it('keeps the known shortcuts, once each', () => {
  const pipeline = { kind: 'pipeline', id: 'ca8c' }, command = { kind: 'command', id: 'kit:design' };
  assert.deepEqual(parseRailShortcuts([pipeline, { ...pipeline, extra: 1 }, command, { kind: 'shell', id: 'x' }, { kind: 'command', id: 'rm -rf /' }, null, 'x']), [pipeline, command]);
  assert.equal(parseRailShortcuts('x'), null);
});

it('keeps so many shortcuts at most', () => {
  const many = Array.from({ length: MAX_RAIL_SHORTCUTS + 3 }, (_, index) => ({ kind: 'session', id: `s${index}` }));
  assert.equal(parseRailShortcuts(many)?.length, MAX_RAIL_SHORTCUTS);
});
