// What the native window says (native/core/src/protocol/samples/client.jsonl, which its Rust types read and write back
// as it is) is taken by the server of the commit the window is ahead on: no message refused, and none of its fields
// dropped.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { pathToFileURL } from 'node:url';
import type { parseClientMessage as Parse } from '../../server/messages.ts';
import { ahead } from './ahead.ts';

const { parseClientMessage } = (await import(pathToFileURL(path.join(ahead(), 'server', 'messages.ts')).href)) as { parseClientMessage: typeof Parse };

const samples = readFileSync(new URL('../core/src/protocol/samples/client.jsonl', import.meta.url), 'utf8').trim().split('\n');

/** The fields of `said` that `read` lacks or changed. */
function lost(said: unknown, read: unknown, at: string): string[] {
  if (said === null || typeof said !== 'object') return said === read ? [] : [at];
  if (read === null || typeof read !== 'object') return [at];
  return Object.entries(said).flatMap(([key, value]) => lost(value, (read as Record<string, unknown>)[key], `${at}.${key}`));
}

test('the server takes every message the native window says, whole', () => {
  const wrong = samples.flatMap((line) => {
    const said = JSON.parse(line) as { t: string };
    const read = parseClientMessage(JSON.parse(line));
    return read ? lost(said, read, said.t) : [`refused: ${line}`];
  });
  assert.deepEqual(wrong, []);
});
