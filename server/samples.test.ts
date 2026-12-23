// The made up messages of contract/samples are what this server reads: nothing a client line says is lost on the way in.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { parseClientMessage } from './messages.ts';

// the folders in the lines are POSIX ones: on Windows the parser rewrites them
test('every client sample passes parseClientMessage and keeps all it says', { skip: process.platform === 'win32' }, () => {
  const file = path.join(import.meta.dirname, '..', 'contract', 'samples', 'client.jsonl');
  for (const line of readFileSync(file, 'utf8').trim().split('\n')) {
    const sample = JSON.parse(line);
    // the parser may add what a line left out (a default), never drop or change what it holds
    assert.partialDeepStrictEqual(parseClientMessage(sample), sample, line.slice(0, 120));
  }
});
