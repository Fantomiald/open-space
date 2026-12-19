import assert from 'node:assert/strict';
import { it } from 'node:test';
import { createRereader, createUsageRefresher } from './reread.ts';

const tick = () => new Promise((resolve) => setImmediate(resolve));

it('reads at once, and once more after the one under way when asked meanwhile', async () => {
  let reads = 0;
  let release = () => {};
  const reread = createRereader(() => { reads++; return new Promise<void>((resolve) => { release = resolve; }); });
  reread();
  reread();
  reread();
  assert.equal(reads, 1);
  release();
  await tick();
  assert.equal(reads, 2);
  release();
  await tick();
  assert.equal(reads, 2);
  reread();
  assert.equal(reads, 3);
});

it('keeps going after a read that failed', async () => {
  let reads = 0;
  const reread = createRereader(async () => { reads++; throw new Error('no file'); });
  reread();
  await tick();
  reread();
  assert.equal(reads, 2);
});

it('reads Codex again when a turn on Codex ends, and ignores Claude and agents with no reader', async () => {
  let reads = 0;
  const refresh = createUsageRefresher({ codex: async () => { reads++; } });
  refresh(undefined);
  refresh('gemini');
  assert.equal(reads, 0);
  refresh('codex');
  await tick();
  assert.equal(reads, 1);
});
