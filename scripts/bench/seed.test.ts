import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import { seed } from './seed.ts';

const root = mkdtempSync(path.join(os.tmpdir(), 'snowkite-bench-test-'));
after(() => rmSync(root, { recursive: true, force: true }));

test('writes the sessions asked for, and the ones the bench drives are among them, with their threads', () => {
  const data = seed(root, 200);
  const saved = JSON.parse(readFileSync(path.join(data.office, 'sessions.json'), 'utf8')) as { sessions: { id: string; title: string }[] };
  const byId = new Map(saved.sessions.map((session) => [session.id, session]));
  assert.equal(byId.size, 200);
  assert.equal(data.writers.length, 8);
  assert.equal(data.visited.length, 20);
  for (const id of [...data.writers, ...data.open, data.salon, data.renamed]) assert.ok(byId.has(id), id);
  for (const { id, title } of data.visited) {
    assert.equal(byId.get(id)?.title, title);
    assert.ok(existsSync(path.join(data.office, 'logs', `${id}.jsonl`)), id);
  }
  // no system notification while the bench runs
  assert.equal(JSON.parse(readFileSync(path.join(data.office, 'settings.json'), 'utf8')).notifications, false);
});
