import assert from 'node:assert/strict';
import { once } from 'node:events';
import type { AddressInfo } from 'node:net';
import { test } from 'node:test';
import { WebSocketServer } from 'ws';
import { devtools, keyTimes } from './react.ts';

/** A page that has painted the keys in `painted`, as its recorder lists them. */
const page = (painted: number[]) => ({ evaluate: <T>(expression: string) => Promise.resolve((expression === 'window.__keys.length' ? painted.length : painted.splice(0)) as T) });

test('a key painted late is waited for, not left out of the figures', async () => {
  const painted = [10];
  const later = setTimeout(() => painted.push(700, 900), 700);
  assert.deepEqual(await keyTimes(page(painted), 3), [10, 700, 900]);
  clearTimeout(later);
});

test('a key never painted fails the run', async () => {
  await assert.rejects(keyTimes(page([10]), 3, 0.3), /every one of the 3 keys to be painted/);
});

test('what is asked of a Chrome that is gone fails instead of waiting for ever', { timeout: 5000 }, async (t) => {
  const chrome = new WebSocketServer({ port: 0, host: '127.0.0.1' });
  await once(chrome, 'listening');
  t.after(() => chrome.close());
  chrome.on('connection', (socket) => socket.on('message', () => socket.terminate()));
  const call = await devtools(`ws://127.0.0.1:${(chrome.address() as AddressInfo).port}`);
  await assert.rejects(call('Page.enable'), /Chrome closed/);
  await assert.rejects(call('Page.enable'), /Chrome closed/);
});
