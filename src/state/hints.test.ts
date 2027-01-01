import assert from 'node:assert/strict';
import { test } from 'node:test';
import { isCompacting } from './hints.ts';

test('a compaction asked for is known from the queue until it is done', () => {
  const queued = (text: string) => ({ queued: [{ id: 'q', text }] });
  assert.ok(isCompacting({ compacting: 'manual' }));
  assert.ok(isCompacting(queued('/compact Keep the decisions')));
  assert.ok(!isCompacting(queued('/compacted')));
  assert.ok(!isCompacting({}));
});
