import assert from 'node:assert/strict';
import test from 'node:test';
import { diffRows } from './diff.ts';
import { commentKey, composeReview, dropComment, keptFor, putComment, rowTarget, sessionPath, sortedComments, useLineComments, type LineComment } from './line-comments.ts';

const comment = (path: string, line: number, text: string, extra: Partial<LineComment> = {}): LineComment =>
  ({ path, side: 'new', line, code: '', text, ...extra });

test('a removed line is counted on the old side, an added or kept one on the new side, a hunk on none', () => {
  const rows = diffRows('@@ -86,3 +86,4 @@ export\n   if (seen) return;\n-  await handlePayment(event);\n+  await db.insert(event.id);\n+  await handlePayment(event);');
  assert.deepEqual(rows.map(rowTarget), [null, { side: 'new', line: 86 }, { side: 'old', line: 87 }, { side: 'new', line: 87 }, { side: 'new', line: 88 }]);
});

test('a comment on a line replaces the one already there, in its place, and an empty one takes it away', () => {
  const first = putComment([], comment('a.ts', 3, 'one'));
  const both = putComment(first, comment('b.ts', 1, 'two'));
  const edited = putComment(both, comment('a.ts', 3, 'one, edited'));
  assert.deepEqual(edited.map((item) => item.text), ['one, edited', 'two']);
  assert.deepEqual(putComment(edited, comment('a.ts', 3, '   ')).map((item) => item.text), ['two']);
  assert.equal(putComment([], comment('a.ts', 3, '')).length, 0);
});

test('the same number on the old and the new side are two lines', () => {
  const both = putComment(putComment([], comment('a.ts', 5, 'removed', { side: 'old' })), comment('a.ts', 5, 'added'));
  assert.equal(both.length, 2);
  assert.deepEqual(dropComment(both, commentKey(both[0])).map((item) => item.text), ['added']);
});

test('comments read by file, then line', () => {
  const sorted = sortedComments([comment('b.ts', 2, 'b2'), comment('a.ts', 10, 'a10'), comment('a.ts', 9, 'a9'), comment('a.ts', 9, 'a9-old', { side: 'old' })]);
  assert.deepEqual(sorted.map((item) => item.text), ['a9-old', 'a9', 'a10', 'b2']);
});

test('a path is given from the session folder when inside it', () => {
  assert.equal(sessionPath('/work/shop/server/billing.ts', '/work/shop'), 'server/billing.ts');
  assert.equal(sessionPath('/work/shop/server/billing.ts', '/work/shop/'), 'server/billing.ts');
  assert.equal(sessionPath('/work/shopping/a.ts', '/work/shop'), '/work/shopping/a.ts');
});

test('the comments leave as one message, each under its path:line with the line quoted, a removed line said as such', () => {
  const message = composeReview([
    comment('/work/shop/server/retry.ts', 101, "Ajoute un peu d'aléa\npour éviter les rafales.", { code: '  return Math.min(30_000, 1_000 * 2 ** attempt);' }),
    comment('/work/shop/server/billing.ts', 87, 'Pourquoi la retirer ?', { side: 'old', code: '  await handlePayment(event);' }),
    comment('/work/shop/server/billing.ts', 88, 'Même transaction.', { code: '' }),
  ], '/work/shop');
  assert.equal(message, [
    '3 commentaires de relecture sur tes changements, chacun avec son fichier et sa ligne. Prends-les en compte :',
    '1. server/billing.ts:87 (ligne retirée, numéro dans la version d’avant)\n   > await handlePayment(event);\n   Pourquoi la retirer ?',
    '2. server/billing.ts:88\n   Même transaction.',
    "3. server/retry.ts:101\n   > return Math.min(30_000, 1_000 * 2 ** attempt);\n   Ajoute un peu d'aléa\n   pour éviter les rafales.",
  ].join('\n\n'));
});

test('one comment is introduced in the singular', () => {
  assert.match(composeReview([comment('/w/a.ts', 1, 'x')], '/w'), /^Un commentaire de relecture/);
});

test('the comments of a session that is gone are forgotten, and so are empty lists', () => {
  const all = { kept: [comment('a.ts', 1, 'x')], gone: [comment('b.ts', 1, 'y')], empty: [] };
  assert.deepEqual(Object.keys(keptFor(all, ['kept', 'empty'])), ['kept']);
});

test('what is being typed is kept when its field closes on its own, and given up when the user says so', () => {
  const store = () => useLineComments.getState();
  store().type('s', comment('a.ts', 3, 'half a tho'));
  store().keepDraft();
  store().keepDraft();
  assert.deepEqual(store().bySession.s.map((item) => item.text), ['half a tho']);
  assert.equal(store().draft, null);
  store().type('s', comment('a.ts', 3, ' '));
  store().keepDraft();
  assert.deepEqual(store().bySession.s.map((item) => item.text), ['half a tho'], 'an emptied field leaves the comment there');
  store().type('s', comment('b.ts', 1, 'no'));
  store().dropDraft();
  store().keepDraft();
  assert.equal(store().bySession.s.length, 1);
  store().clear('s');
});
