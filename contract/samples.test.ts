// The made up messages of samples/, and that a real server says nothing they do not show.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import type { ServerMessage } from '../shared/protocol.ts';
import { start } from './harness.ts';
import { FILES, jsonl, serverSamples } from './samples.ts';

const LIMIT = { timeout: 90_000 };

test('the sample files are the ones contract/samples.ts gives', () => {
  for (const [file, messages] of Object.entries(FILES)) {
    assert.equal(readFileSync(file, 'utf8'), jsonl(messages), `${file} is out of date: node contract/samples.ts`);
  }
});

/** A message's type, and for an event of a session its kind. */
const kind = (message: ServerMessage) => (message.t === 'ev' ? `ev ${message.ev.k}` : message.t);
/** The fields of a message, those of its event included. */
const fields = (message: ServerMessage) => [...Object.keys(message), ...(message.t === 'ev' ? Object.keys(message.ev).map((key) => `ev.${key}`) : [])];

/** For each kind of message: the fields every sample has, and the fields any of them has. */
function known(samples: ServerMessage[]) {
  const all = new Map<string, { always: Set<string>; ever: Set<string> }>();
  for (const sample of samples) {
    const seen = all.get(kind(sample)) ?? { always: new Set(fields(sample)), ever: new Set<string>() };
    const has = new Set(fields(sample));
    seen.always = new Set([...seen.always].filter((field) => has.has(field)));
    for (const field of fields(sample)) seen.ever.add(field);
    all.set(kind(sample), seen);
  }
  return all;
}

test('what a server says to a page has the fields of its samples, no more and no less', LIMIT, async (t) => {
  const samples = known(serverSamples);
  const server = await start(t);
  const page = await server.connect();
  await page.wait('hello');
  const from = page.send({ t: 'create', options: { cwd: server.work } });
  const { session } = await page.wait('session', {}, from);
  const sent = page.send({ t: 'send', sessionId: session.id, text: 'hello' });
  await page.wait('ev', { sessionId: session.id, ev: { k: 'state', state: 'wait' } }, sent);

  for (const message of page.messages) {
    const sample = samples.get(kind(message));
    assert.ok(sample, `no sample of "${kind(message)}"`);
    const has = new Set(fields(message));
    assert.deepEqual([...sample.always].filter((field) => !has.has(field)), [], `"${kind(message)}" lacks fields every sample has`);
    assert.deepEqual([...has].filter((field) => !sample.ever.has(field)), [], `"${kind(message)}" has fields no sample shows`);
  }
});
