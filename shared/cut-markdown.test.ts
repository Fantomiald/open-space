import assert from 'node:assert/strict';
import { test } from 'node:test';
import { cutMarkdown } from './cut-markdown.ts';

test('cutMarkdown leaves a text within the limit as it is', () => {
  assert.equal(cutMarkdown('short', 100), 'short');
  assert.equal(cutMarkdown('x'.repeat(100), 100), 'x'.repeat(100));
});

test('cutMarkdown stops at the end of a line, says it goes on, and stays within the limit', () => {
  const cut = cutMarkdown(Array.from({ length: 50 }, (_, i) => `line ${i}`).join('\n'), 200);
  assert.ok(cut.length <= 200);
  assert.match(cut, /^line 0\n[\s\S]*\nline \d+\n\n…$/);
  assert.equal(cutMarkdown(cut, 200), cut, 'a text already cut is not cut again');
});

test('cutMarkdown closes the code block it cuts, with its own fence', () => {
  const code = Array.from({ length: 50 }, (_, i) => `const n${i} = ${i};`).join('\n');
  assert.match(cutMarkdown(`Here:\n\n\`\`\`ts\n${code}\n\`\`\`\n\nEnd`, 300), /const n\d+ = \d+;\n```\n\n…$/);
  assert.match(cutMarkdown(`~~~~\n${code}\n~~~~`, 300), /\n~~~~\n\n…$/);
  assert.match(cutMarkdown(`\`\`\`\na\n\`\`\`\n\n${code}`, 300), /const n\d+ = \d+;\n\n…$/);
});

test('cutMarkdown never splits a character in two', () => {
  assert.ok(!/[\ud800-\udbff](?![\udc00-\udfff])/.test(cutMarkdown('😀'.repeat(200), 101)));
  assert.ok(!/[\ud800-\udbff](?![\udc00-\udfff])/.test(cutMarkdown('😀'.repeat(200), 102)));
});
