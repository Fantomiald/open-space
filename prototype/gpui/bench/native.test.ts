import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
import path from 'node:path';
import { test, type TestContext } from 'node:test';
import { throwaway } from '../../../scripts/bench/throwaway.ts';
import { openNative, screenLocked } from './native.ts';

// what `atrium-gpui --bench` says and hears, played by a script
const APP = `
  import readline from 'node:readline';
  if (process.env.DIES) { console.error('no server there'); process.exit(3); }
  const say = (message) => console.log(JSON.stringify(message));
  console.log('a line of log, not a message');
  say({ event: 'ready', drawnAt: Date.now() + 40, opened: 'a', rows: 3, width: 1728, height: 1030, scale: 2 });
  let asked = 0;
  readline.createInterface({ input: process.stdin }).on('line', (line) => {
    const { cmd, key } = JSON.parse(line);
    if (cmd === 'key') say(key === '!' ? { error: 'the key "!" is not in the message box' } : { key: 10 + ++asked, queuedMs: asked });
    if (cmd === 'pauses') say({ pauses: { beats: 3, p50Ms: 6, longestMs: 9, over50: 0, over200: 0, draws: 2, rows: 3 } });
  }).on('close', () => process.exit(0));
`;

async function open(t: TestContext, env: object = {}) {
  const here = throwaway();
  t.after(() => here.remove());
  const file = path.join(here.root, 'app.mjs');
  writeFileSync(file, APP);
  return openNative(here, [process.execPath, file], { ...process.env, ...env });
}

test('the start is the time to the frame the app says, and its window is told', async (t) => {
  const screen = await open(t);
  assert.ok(screen.startedMs > 30 && screen.startedMs < 5000, String(screen.startedMs));
  assert.deepEqual(screen.about, { opened: 'a', rows: 3, width: 1728, height: 1030, scale: 2 });
  assert.ok(screen.pid > 0);
  await screen.close();
});

test('every key pressed is waited for, and its time counted', async (t) => {
  const screen = await open(t);
  for (const key of 'abc') screen.press(key);
  assert.deepEqual(await screen.keys(), { samples: 3, p50: 12, p95: 13, max: 13, queuedP95: 3 });
  // counted again from here
  screen.press('d');
  assert.equal((await screen.keys()).samples, 1);
  assert.deepEqual(await screen.pauses(), { beats: 3, p50Ms: 6, longestMs: 9, over50: 0, over200: 0, draws: 2, rows: 3 });
});

test('what the app refuses stops the run, in its words', async (t) => {
  const screen = await open(t);
  screen.press('!');
  await assert.rejects(screen.keys(), /the key "!" is not in the message box/);
});

test('an app that stops is told with what it said', async (t) => {
  await assert.rejects(open(t, { DIES: '1' }), /the native window stopped[\s\S]*no server there/);
});

test('a locked screen is read from ioreg', () => {
  assert.equal(screenLocked('<key>CGSSessionScreenIsLocked</key>\n\t\t\t<true/>'), true);
  assert.equal(screenLocked('<key>CGSSessionScreenIsLocked</key>\n\t\t\t<false/>'), false);
  assert.equal(screenLocked('<key>kCGSSessionOnConsoleKey</key>\n\t\t\t<true/>'), false);
});
