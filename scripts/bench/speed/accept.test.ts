import assert from 'node:assert/strict';
import { test } from 'node:test';
import { accepted } from './accept.ts';

test('reads a line with its reason, case ignored, after a dash, among CRLF text', () => {
  const read = accepted('## Why\r\n\r\n- slower ON purpose: Typing-P50, the field now checks spelling, as asked\r\nthe end\r\n');
  assert.deepEqual([...read.accepted], [['typing-p50', 'the field now checks spelling, as asked']]);
  assert.deepEqual(read.refused, []);
});

test('reads several lines, one figure each', () => {
  const read = accepted('Slower on purpose: memory, a cache\nSlower on purpose: start, it loads more');
  assert.deepEqual([...read.accepted.keys()], ['memory', 'start']);
});

test('refuses a line without a reason', () => {
  for (const line of ['Slower on purpose: memory', 'Slower on purpose: memory,  ']) {
    const read = accepted(line);
    assert.equal(read.accepted.size, 0);
    assert.deepEqual(read.refused, [{ line: line.trim(), why: 'no reason given' }]);
  }
});

test('refuses an unknown figure and names the known ones', () => {
  const read = accepted('Slower on purpose: typing, because');
  assert.equal(read.accepted.size, 0);
  assert.match(read.refused[0]!.why, /unknown figure.*typing-p50, typing-p95.*size/);
});

test('ignores without a word what is inside an HTML comment, closed or not', () => {
  for (const description of ['<!--\nSlower on purpose: memory, an example\n-->', '<!-- Slower on purpose: memory, x --> text', 'a <!--\nSlower on purpose: memory, never closed']) {
    assert.deepEqual(accepted(description), { accepted: new Map(), refused: [] });
  }
});

test('ignores a sentence that only mentions the words', () => {
  assert.deepEqual(accepted('Add "Slower on purpose: memory, why" to accept it'), { accepted: new Map(), refused: [] });
});

test('a comment opening written as code hides nothing: the reviewer reads what follows', () => {
  for (const code of ['`<!--`', '```\n<!--\n```']) {
    const read = accepted(`Drops the ${code} lines.\nSlower on purpose: memory, a \`cache\``);
    assert.deepEqual([...read.accepted], [['memory', 'a `cache`']]);
  }
});
