import assert from 'node:assert/strict';
import { test } from 'node:test';
import { FOUND_LIMIT, foundStatus, searchPattern } from './terminal-search.ts';

const found = (text: string, query: string) => [...text.matchAll(new RegExp(searchPattern(query), 'gi'))].map((match) => match[0]);

test('capitals and accents are ignored both ways', () => {
  assert.deepEqual(found('Échec, echec, ÉCHEC', 'échec'), ['Échec', 'echec', 'ÉCHEC']);
  assert.deepEqual(found('un cafe\u0301 noir', 'café'), ['cafe\u0301']);
});

test('what is typed is looked for as it is, never as a pattern', () => {
  for (const query of ['a.b', '[1/2]', '$ npm run dev', 'x*(y)+?', '\\d', 'a-b|c', '^{1}']) {
    assert.deepEqual(found(`before ${query} after`, query), [query]);
    assert.deepEqual(found('axb 1 2 7', query), []);
  }
});

test('the place is said, or only how many there are when there are too many to have one', () => {
  const words = { none: 'none', position: (index: number, count: number) => `${index} of ${count}` };
  assert.equal(foundStatus({ index: -1, count: 0 }, words), 'none');
  assert.equal(foundStatus({ index: 1, count: 3 }, words), '2 of 3');
  assert.equal(foundStatus({ index: -1, count: FOUND_LIMIT }, words), '1000+');
});
