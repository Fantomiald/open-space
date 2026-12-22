import assert from 'node:assert/strict';
import { it } from 'node:test';
import { cleanTitle } from './auto-title.ts';

it('keeps a short title only, without its quotes nor its final dot', () => {
  assert.equal(cleanTitle('« Rendu Mermaid du fil »\n'), 'Rendu Mermaid du fil');
  assert.equal(cleanTitle('"KIIN-1371 omnichat improvements."'), 'KIIN-1371 omnichat improvements');
  for (const none of ['-', '', '  ', 'Je n’ai pas assez de contexte pour donner un titre à cette conversation', 'x'.repeat(61)]) assert.equal(cleanTitle(none), null, none);
});
