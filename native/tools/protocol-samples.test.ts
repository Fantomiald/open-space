// What the native window says (native/core/src/protocol/samples/client.jsonl, which its Rust types read and write back
// as it is) is taken by the server: no message refused, and none of its fields dropped.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { parseClientMessage } from '../../server/messages.ts';

const samples = readFileSync(new URL('../core/src/protocol/samples/client.jsonl', import.meta.url), 'utf8').trim().split('\n')
  // a repository's root is written as this system writes paths: the server takes no other
  .map((line) => line.replaceAll(/"root":"([^"\\]+)"/g, (_, root: string) => `"root":${JSON.stringify(path.normalize(root))}`));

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
