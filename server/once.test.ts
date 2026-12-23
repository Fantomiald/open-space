import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Once } from './once.ts';

const mid = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;

function deferred() {
  let resolve!: () => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<void>((done, fail) => { resolve = done; reject = fail; });
  return { promise, resolve, reject };
}

function machine() {
  const once = new Once();
  const ran: unknown[] = [];
  const took: string[] = [];
  const receive = (deviceId: string, raw: { mid?: unknown }, handle: () => unknown = () => ran.push(raw.mid)) =>
    once.apply(deviceId, raw, handle, (id) => took.push(id));
  return { ran, took, receive };
}

test('the same mid twice runs once and is answered took twice', async () => {
  const { ran, took, receive } = machine();
  await receive('laptop', { mid: mid(1) });
  await receive('laptop', { mid: mid(1) });
  assert.deepEqual(ran, [mid(1)]);
  assert.deepEqual(took, [mid(1), mid(1)]);
});

test('took waits for the message to be handled, failed included', async () => {
  const { took, receive } = machine();
  const handling = deferred();
  const received = receive('laptop', { mid: mid(1) }, () => handling.promise);
  assert.deepEqual(took, []);
  handling.reject(new Error('boom'));
  await assert.rejects(received, /boom/);
  assert.deepEqual(took, [mid(1)]);
});

test('a message resent while the first is still handled does not run it again', async () => {
  const { ran, took, receive } = machine();
  const handling = deferred();
  const first = receive('laptop', { mid: mid(1) }, () => handling.promise);
  await receive('laptop', { mid: mid(1) });
  assert.deepEqual(ran, []);
  assert.deepEqual(took, [mid(1)]);
  handling.resolve();
  await first;
});

test('another device may use the same mid', async () => {
  const { ran, receive } = machine();
  await receive('laptop', { mid: mid(1) });
  await receive('desktop', { mid: mid(1) });
  assert.equal(ran.length, 2);
});

test('the 1,001st mid forgets the first, and only it', async () => {
  const { ran, receive } = machine();
  for (let n = 1; n <= 1001; n++) await receive('laptop', { mid: mid(n) });
  await receive('laptop', { mid: mid(2) });
  assert.equal(ran.length, 1001);
  await receive('laptop', { mid: mid(1) });
  assert.equal(ran.length, 1002);
});

test('a mid that is no UUID is ignored: the message is handled as one without', async () => {
  const { ran, took, receive } = machine();
  for (const bad of ['1', `${mid(1)}x`, 12, null, undefined, 'a'.repeat(10_000)]) {
    await receive('laptop', { mid: bad });
    await receive('laptop', { mid: bad });
  }
  assert.equal(ran.length, 12);
  assert.deepEqual(took, []);
});
