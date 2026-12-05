import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { MEMORY_LIMIT, SessionLog } from './session-log.ts';

describe('SessionLog', () => {
  it('reports a write error, then reopens the file on the next append', async () => {
    const base = mkdtempSync(path.join(os.tmpdir(), 'office-log-'));
    const folder = path.join(base, 'logs');
    const errors: Error[] = [];
    const log = new SessionLog(path.join(folder, 's.jsonl'), (error) => errors.push(error));
    log.append(1, { k: 'start', text: 'lost' }); // the folder does not exist yet: the write fails
    await new Promise((resolve) => setTimeout(resolve, 50));
    assert.equal(errors.length, 1);
    mkdirSync(folder);
    log.append(2, { k: 'start', text: 'kept' });
    await log.close();
    const lines = readFileSync(path.join(folder, 's.jsonl'), 'utf8').trim().split('\n').map((line) => JSON.parse(line));
    assert.deepEqual(lines.map((line) => line.ev.text), ['kept']);
    assert.equal(lines[0].seq, 2);
    rmSync(base, { recursive: true, force: true });
  });

  it('loads only the last events of a long file, with the last seq', async () => {
    const base = mkdtempSync(path.join(os.tmpdir(), 'office-log-'));
    const file = path.join(base, 's.jsonl');
    const total = MEMORY_LIMIT * 3 + 17;
    writeFileSync(file, Array.from({ length: total }, (_, index) => JSON.stringify({ seq: index + 1, at: index, ev: { k: 'start', text: `m${index + 1}` } })).join('\n'));
    const log = new SessionLog(file, () => {});
    await log.load();
    const { events, truncated } = log.since(0);
    assert.equal(events.length, MEMORY_LIMIT);
    assert.equal(events[0].seq, total - MEMORY_LIMIT + 1);
    assert.equal(log.lastSeq, total);
    assert.ok(truncated);
    rmSync(base, { recursive: true, force: true });
  });
});
