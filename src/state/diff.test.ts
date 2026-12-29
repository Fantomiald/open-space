import assert from 'node:assert/strict';
import test from 'node:test';
import { diffRows, splitRows, withoutBlanks } from './diff.ts';

const PATCH = ['@@ -1,5 +1,6 @@', ' a', '-b', '-  c', '+B', '+c', '+d', ' e', '@@ -20,2 +21,2 @@ end', ' x', '-\ty', '+  y'].join('\n');
const said = (patch: string) => withoutBlanks(diffRows(patch)).map((row) => `${row.kind} ${row.before} ${row.after} ${row.text}`);

test('a line that only moved its spaces counts as kept, and a hunk with nothing else goes', () => {
  assert.deepEqual(said(PATCH), ['hunk 1 1 ', 'context 1 1 a', 'remove 2 null b', 'add null 2 B', 'context 3 3 c', 'add null 4 d', 'context 4 5 e']);
});

test('nothing is left of a change of spaces alone', () => {
  assert.deepEqual(said(['@@ -1,2 +1,2 @@', '-if (a) {', '-b }', '+if (a)  {', '+    b }'].join('\n')), []);
});

test('a line moved is still a change, and an empty line added too', () => {
  assert.deepEqual(said(['@@ -1,2 +1,3 @@', '-a', '-b', '+b', '+a', '+'].join('\n')), ['hunk 1 1 ', 'remove 1 null a', 'context 2 1 b', 'add null 2 a', 'add null 3 ']);
});

test('the two columns put a removed line in front of the one that takes its place', () => {
  const rows = diffRows(PATCH);
  const text = (at: number | null) => (at === null ? null : rows[at].text);
  assert.deepEqual(splitRows(rows).map(({ left, right }) => [text(left), text(right)]), [['', ''], ['a', 'a'], ['b', 'B'], ['  c', 'c'], [null, 'd'], ['e', 'e'], ['end', 'end'], ['x', 'x'], ['\ty', '  y']]);
  assert.deepEqual(splitRows(diffRows('@@ -0,0 +1,1 @@\n+a')), [{ left: 0, right: 0 }, { left: null, right: 1 }]);
});
