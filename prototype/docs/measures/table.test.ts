import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { apart, read, screens, server, sizes, tables } from './table.ts';

const run = { summary: { react: { busyTypingP95: 22.2, startMs: 700 }, rune: { busyTypingP95: 17, startMs: null } }, results: [{ side: 'react', loadBefore: 4.1 }, { side: 'rune', loadBefore: 3 }, { side: 'react', loadBefore: 5 }] };

test('a column a screen, a row a figure, the load of every run, and a dash where nothing was taken', () => {
  const text = screens(run);
  assert.match(text, /^\| \| React \| Rune \|$/m);
  assert.match(text, /^\| Typing p95, 8 writing \(ms\) \| 22\.2 \| 17 \|$/m);
  assert.match(text, /^\| Start \(ms\) \| 700 \| - \|$/m);
  assert.match(text, /^\| Load at the start of each run \| 4\.1, 5 \| 3 \|$/m);
});

test('the server on Node and on Bun', () => {
  assert.match(server({ medians: { node: { idleMB: 130.44, delayP95Ms: 3 }, bun: { idleMB: 104, delayP95Ms: 5 } } }), /^\| Memory idle \(MiB\) \| 130\.4 \| 104 \|$/m);
});

test('sizes are added up, in millions of bytes', () => {
  const text = sizes({ parts: { program: 'Program', fonts: 'Fonts' }, bytes: { React: { program: 1_000_000, fonts: 2_600_000 }, Rune: { program: 4_000_000, fonts: null } } });
  assert.match(text, /^\| Fonts \| 2\.6 \| - \|$/m);
  assert.match(text, /^\| \*\*Total\*\* \| 3\.6 \| 4 \|$/m);
});

test('a figure more than a quarter away from the earlier one is named', () => {
  const now = { summary: { react: { busyTypingP95: 30, startMs: 710 } } };
  const before = { summary: { react: { busyTypingP95: 22, startMs: 700 } } };
  assert.deepEqual(apart(now, before), ['React, Typing p95, 8 writing (ms): 30 now, 22 before']);
});

const note = path.join(import.meta.dirname, '../../notes/measures.md');

test('every table of the note is the one made from the JSON files', { skip: !existsSync(note) && 'the note is not written' }, () => {
  const text = readFileSync(note, 'utf8');
  for (const table of tables(read)) assert.ok(text.includes(table), `not in the note:\n${table}`);
});
