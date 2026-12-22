import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { asJson } from './json.ts';
import { fileDiff, MAX_DIFF_LINES, requestDiff } from './diffs.ts';

/** The tool results of fixtures/edit-turn.jsonl (claude -p 2.1.318: an Edit of cart.js, then a Write creating notes.md). */
const results = readFileSync(new URL('./fixtures/edit-turn.jsonl', import.meta.url), 'utf8').split('\n').filter(Boolean)
  .map((line) => asJson(JSON.parse(line))).filter((event) => event.type === 'user').map((event) => asJson(event.tool_use_result));
const [read, edit, write] = results;

describe('the diff of a file the session changed', () => {
  it('takes an Edit’s own patch, its path from the session’s folder', () => {
    assert.deepEqual(fileDiff('Edit', edit, '/Users/me/shop'), {
      path: 'cart.js', created: false, added: 1, removed: 1,
      hunks: [{ oldStart: 1, newStart: 1, lines: [' export function total(items) {', '   let sum = 0;', '-  for (const item of items) sum += item.price;', '+  for (const item of items) sum += item.price * item.quantity;', '   return sum;', ' }', ' '] }],
    });
  });

  it('shows a file a Write created as all added, and keeps a path outside the folder whole', () => {
    const created = fileDiff('Write', write, '/Users/me/elsewhere');
    assert.equal(created?.path, '/Users/me/shop/notes.md');
    assert.equal(created?.created, true);
    assert.deepEqual([created?.added, created?.removed], [3, 0]);
    assert.deepEqual(created?.hunks, [{ oldStart: 0, newStart: 1, lines: [
      '+Le panier calcule le total en multipliant le prix par la quantité.', '+La TVA est fixée à 20 % (VAT = 0.2).', '+La fonction total() parcourt les articles et additionne leurs montants.',
    ] }]);
  });

  it('keeps a long diff short, counting all its lines', () => {
    const lines = Array.from({ length: 2000 }, (_, at) => `+line ${at}`);
    const long = fileDiff('Edit', { filePath: '/a/b.ts', structuredPatch: [{ oldStart: 1, newStart: 1, lines }] }, '/a');
    assert.equal(long?.added, 2000);
    assert.equal(long?.truncated, true);
    assert.equal(long?.hunks.flatMap((hunk) => hunk.lines).length, MAX_DIFF_LINES);
  });

  it('says nothing of another tool, nor of a result without a patch', () => {
    assert.equal(fileDiff('Read', read, '/Users/me/shop'), null);
    assert.equal(fileDiff('Edit', { filePath: '/a/b.ts' }, '/a'), null);
    assert.equal(fileDiff('Edit', { filePath: '/a/b.ts', structuredPatch: [] }, '/a'), null);
  });
});

describe('the diff of a change waiting for permission', () => {
  const folder = mkdtempSync(path.join(tmpdir(), 'request-diff-'));
  const file = path.join(folder, 'notes.md');
  writeFileSync(file, 'one\ntwo\nthree\nfour\nfive\nsix\nseven\n');

  it('shows an Edit at its line in the file, its unchanged lines as context', () => {
    assert.deepEqual(requestDiff('Edit', { file_path: file, old_string: 'five\nsix', new_string: 'five\nSIX' }, folder), {
      path: 'notes.md', created: false, added: 1, removed: 1,
      hunks: [{ oldStart: 5, newStart: 5, lines: [' five', '-six', '+SIX'] }],
    });
  });

  it('shows each edit of a MultiEdit', () => {
    const diff = requestDiff('MultiEdit', { file_path: file, edits: [{ old_string: 'one', new_string: '1' }, { old_string: 'seven', new_string: '7' }] }, folder);
    assert.deepEqual(diff?.hunks, [{ oldStart: 1, newStart: 1, lines: ['-one', '+1'] }, { oldStart: 7, newStart: 7, lines: ['-seven', '+7'] }]);
  });

  it('shows a Write over a file as the lines it changes, and a new file as all added', () => {
    const over = requestDiff('Write', { file_path: file, content: 'one\ntwo\nthree\nfour\nFIVE\nsix\nseven\n' }, folder);
    assert.deepEqual(over?.hunks, [{ oldStart: 2, newStart: 2, lines: [' two', ' three', ' four', '-five', '+FIVE', ' six', ' seven'] }]);
    const created = requestDiff('Write', { file_path: path.join(folder, 'new.md'), content: 'hello\n' }, folder);
    assert.deepEqual([created?.created, created?.hunks], [true, [{ oldStart: 0, newStart: 1, lines: ['+hello'] }]]);
  });

  it('keeps every line, however long, when the whole diff is asked for', () => {
    const lines = Array.from({ length: MAX_DIFF_LINES + 600 }, (_, index) => (index === 500 ? 'y'.repeat(900) : `line ${index}`));
    const input = { file_path: path.join(folder, 'long.txt'), content: lines.join('\n') };
    const whole = requestDiff('Write', input, folder, true);
    assert.deepEqual(whole?.hunks[0].lines, lines.map((line) => `+${line}`));
    assert.equal(whole?.truncated, undefined);
    assert.equal(requestDiff('Write', input, folder)?.truncated, true);
  });

  it('says nothing of a change that changes nothing, nor of another tool', () => {
    assert.equal(requestDiff('Edit', { file_path: file, old_string: 'one', new_string: 'one' }, folder), null);
    assert.equal(requestDiff('Bash', { command: 'ls' }, folder), null);
  });
});
