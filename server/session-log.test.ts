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
    rmSync(base, { recursive: true, force: true, maxRetries: 10 });
  });

  it('knows the last event that went out of memory, appended or loaded', async () => {
    const base = mkdtempSync(path.join(os.tmpdir(), 'office-log-'));
    const file = path.join(base, 's.jsonl');
    const log = new SessionLog(file, () => {});
    assert.equal(log.droppedUpTo, 0);
    for (let index = 0; index < MEMORY_LIMIT + 3; index++) log.append(index, { k: 'start', text: `m${index + 1}` });
    assert.equal(log.droppedUpTo, 3);
    await log.close();
    const again = new SessionLog(file, () => {});
    await again.load();
    assert.equal(again.droppedUpTo, 3);
    rmSync(base, { recursive: true, force: true, maxRetries: 10 });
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
    rmSync(base, { recursive: true, force: true, maxRetries: 10 });
  });

  it('once released keeps only what people said in memory, and reads the rest again from the file when asked', async () => {
    const base = mkdtempSync(path.join(os.tmpdir(), 'office-log-'));
    const file = path.join(base, 's.jsonl');
    const log = new SessionLog(file, () => {});
    log.append(1, { k: 'start', text: 'hello' });
    log.append(2, { k: 'state', state: 'work' });
    log.append(3, { k: 'say', who: 'chef', text: 'done' });
    await log.close();
    log.release();
    log.append(4, { k: 'state', state: 'closed' });
    assert.deepEqual(log.inMemory.map((event) => event.ev.k), ['start', 'say', 'state']);
    assert.equal(log.since(0).truncated, true);
    assert.deepEqual(log.since(3).events.map((event) => event.seq), [4], 'what came after is still in memory');
    const { events, truncated } = await log.read(0);
    assert.deepEqual(events.map((event) => event.seq), [1, 2, 3, 4]);
    assert.equal(truncated, false);
    assert.equal(log.lastSeq, 4);
    await log.close();
    rmSync(base, { recursive: true, force: true, maxRetries: 10 });
  });

  it('once released keeps what a handoff reads: the main agent\'s commands, reads and edits', async () => {
    const base = mkdtempSync(path.join(os.tmpdir(), 'office-log-'));
    const log = new SessionLog(path.join(base, 's.jsonl'), () => {});
    log.append(1, { k: 'start', text: 'fix it' });
    log.append(2, { k: 'act', who: 'chef', id: 'a1', tool: 'Bash', detail: 'npm test' });
    log.append(3, { k: 'act_done', who: 'chef', id: 'a1', ok: true });
    log.append(4, { k: 'act', who: 'chef', id: 'a2', tool: 'Read', detail: 'src/a.ts' });
    log.append(5, { k: 'act', who: 'chef', id: 'a3', tool: 'Edit', detail: 'src/a.ts' });
    log.append(6, { k: 'act', who: 'sub-1', id: 'a4', tool: 'Bash', detail: 'ls' });
    await log.close();
    log.release();
    assert.deepEqual(log.inMemory.map((event) => event.seq), [1, 2, 4, 5]);
    await log.close();
    rmSync(base, { recursive: true, force: true, maxRetries: 10 });
  });

  it('keeps in memory on release what is not written yet', async () => {
    const base = mkdtempSync(path.join(os.tmpdir(), 'office-log-'));
    const log = new SessionLog(path.join(base, 's.jsonl'), () => {});
    log.append(1, { k: 'state', state: 'work' });
    log.release();
    assert.deepEqual(log.inMemory.map((event) => event.seq), [1]);
    assert.deepEqual((await log.read(0)).events.map((event) => event.seq), [1]);
    await log.close();
    rmSync(base, { recursive: true, force: true, maxRetries: 10 });
  });
});
