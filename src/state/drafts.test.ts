import assert from 'node:assert/strict';
import { test } from 'node:test';

const kept = new Map<string, string>();
globalThis.localStorage = { getItem: (key: string) => kept.get(key) ?? null, setItem: (key: string, value: string) => { kept.set(key, value); }, removeItem: (key: string) => { kept.delete(key); } } as unknown as Storage;
const { keepDrafts, keepRunDrafts, readDraft, runDraft, writeDraft } = await import('./drafts.ts');

test('what is typed to a pipeline stays until its run is gone', () => {
  writeDraft('s1', 'to a session');
  writeDraft(runDraft('r1'), 'to a pipeline');
  writeDraft(runDraft('r2'), 'to another');
  keepDrafts((id) => id === 's2');
  assert.deepEqual([readDraft('s1'), readDraft(runDraft('r1'))], ['', 'to a pipeline']);
  writeDraft('s2', 'still here');
  keepRunDrafts(['r1']);
  assert.deepEqual([readDraft(runDraft('r1')), readDraft(runDraft('r2')), readDraft('s2')], ['to a pipeline', '', 'still here']);
});
