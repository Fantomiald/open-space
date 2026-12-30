import assert from 'node:assert/strict';
import { it } from 'node:test';
import { withQuotes } from './quotes.ts';

it('puts what was quoted before the message, line by line', () => {
  assert.equal(withQuotes('why?', [{ id: 1, text: 'one\n\ntwo' }], []), '> one\n>\n> two\n\nwhy?');
  assert.equal(withQuotes('why?', [], []), 'why?');
});

it('says which session a message comes from', () => {
  assert.equal(withQuotes('', [{ id: 1, text: 'done', from: 'Paiement' }], []), 'De « Paiement »:\n\n> done');
});

it('keeps a command first, and a new session’s own words, which name it', () => {
  assert.equal(withQuotes('/review', [{ id: 1, text: 'a' }], []), '/review\n\n> a');
  assert.equal(withQuotes('go', [{ id: 1, text: 'a' }], [], true), 'go\n\n> a');
});
