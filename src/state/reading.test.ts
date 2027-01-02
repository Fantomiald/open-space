import assert from 'node:assert/strict';
import { test } from 'node:test';
import { codeBlock, csvTable, readingOf } from './reading.ts';

test('a file opens as what its name says', () => {
  const opens = { 'a.PDF': 'pdf', 'a.html': 'page', 'a.md': 'markdown', 'a.csv': 'table', 'a.log': 'text', 'a.ts': 'code', 'a.docx': null, 'a.zip': null, a: null };
  for (const [name, kind] of Object.entries(opens)) assert.equal(readingOf(name, 9), kind, name);
  assert.equal(readingOf('a.ts', 6_000_000), null);
});

test('a code cannot leave its block', () => {
  assert.equal(codeBlock('a.ts', 'let a = 1;\n'), '```ts\nlet a = 1;\n```');
  assert.match(codeBlock('a.sh', 'echo\n````\n# out')!, /^`````sh\n[\s\S]*\n`````$/);
  assert.equal(codeBlock('a.ts', 'a'.repeat(400_000)), null);
});

test('a CSV is read with its quotes and its own separator, and never cut', () => {
  assert.equal(csvTable('name;note\r\n"x;1";"say ""hi"""\n'), '| name | note |\n|---|---|\n| x\\;1 | say "hi" |\n');
  assert.equal(csvTable('name,note\na|b,*c*\nd'), '| name | note |\n|---|---|\n| a\\|b | \\*c\\* |\n| d |  |\n');
  assert.equal(csvTable('only words here'), null);
  assert.equal(csvTable('a,b\n'.repeat(600)), null);
});
