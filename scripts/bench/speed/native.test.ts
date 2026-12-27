import assert from 'node:assert/strict';
import { after, describe, test } from 'node:test';
import { throwaway } from '../throwaway.ts';
import { footprintMB, openNative } from './native.ts';

const here = throwaway();
after(() => here.remove());

/** A program that speaks as the native window does with --bench. */
const window = (body: string) => [process.execPath, '-e', `
  const say = (message) => console.log(JSON.stringify(message));
  const lines = require('node:readline').createInterface({ input: process.stdin });
  lines.on('close', () => process.exit(0));
  ${body}`];

const WORKING = window(`
  console.log('a log line that is no JSON');
  say({ event: 'ready', drawnAt: Date.now() + 40 });
  lines.on('line', (line) => {
    const { cmd, key } = JSON.parse(line);
    if (cmd === 'key') say({ key: key === 'a' ? 3 : 4 });
    if (cmd === 'pauses') say({ pauses: [5, 51.5], unwaited: [5, 30], draws: 7 });
  });`);

describe('the native window as a screen', () => {
  test('is ready once drawn, gives every key shown so far and the beats once', async () => {
    const screen = await openNative(here, WORKING, {});
    assert.ok(screen.pid > 0);
    assert.ok(screen.startedMs >= 40 && screen.startedMs < 30_000, `${screen.startedMs}`);
    await screen.press('a');
    await screen.press('b');
    assert.deepEqual(await screen.pauses(), [5, 51.5]);
    // the gaps without what was only waited for: those of the start are left out, as for the whole ones
    assert.deepEqual(screen.unwaited!(), []);
    await screen.pauses();
    assert.deepEqual(screen.unwaited!(), [5, 30]);
    assert.deepEqual(await screen.keys(), [3, 4]);
    assert.deepEqual(await screen.keys(), [3, 4]);
    await screen.close();
  });

  test('writes where the time of each long gap went, those of the start apart', async (t) => {
    const written = t.mock.method(console, 'error', () => {});
    const screen = await openNative(here, window(`
      say({ event: 'ready', drawnAt: Date.now() });
      let asked = 0;
      lines.on('line', () => say({ pauses: [60], draws: 1, long: [{ at: ++asked, gap: 60, wait: 40 }] }));`), {});
    await screen.pauses();
    await screen.pauses();
    assert.deepEqual(written.mock.calls.map((call) => call.arguments[0]), ['long pause {"at":2,"gap":60,"wait":40}']);
    await screen.close();
  });

  test('says why it could not be: an error it gives, or how it stopped', async () => {
    await assert.rejects(openNative(here, window(`say({ error: 'no GPU' });`), {}), /no GPU/);
    await assert.rejects(openNative(here, window(`console.error('it broke'); process.exit(3);`), {}), /stopped \(3\)[\s\S]*it broke/);
  });

  test('that stops in the middle fails the next question instead of answering with less', async () => {
    const screen = await openNative(here, window(`say({ event: 'ready', drawnAt: Date.now() }); lines.on('line', () => process.exit(2));`), {});
    await assert.rejects(screen.pauses(), /stopped \(2\)/);
    await screen.close();
  });

  test('that drew nothing between two questions is not measured: it would look fine', async () => {
    const screen = await openNative(here, window(`say({ event: 'ready', drawnAt: Date.now() }); lines.on('line', () => say({ pauses: [5], draws: 0 }));`), {});
    await screen.pauses();
    await assert.rejects(screen.pauses(), /drew nothing/);
    await screen.close();
  });
});

test('memory is what each process has to itself, as Activity Monitor counts it', () => {
  const top = 'Processes: 3\n\nPID    MEM\n12     180M+\n13     1.5G-\n14     512K\n';
  assert.equal(footprintMB([{ pid: 12 }, { pid: 13 }, { pid: 14 }], top), 1717);
  assert.throws(() => footprintMB([{ pid: 99 }], top), /99/);
});
