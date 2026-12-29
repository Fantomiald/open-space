import assert from 'node:assert/strict';
import test from 'node:test';
import { parseTicket } from './tickets.ts';

test('a ticket has a key and the address of a page', () => {
  assert.deepEqual(parseTicket({ key: 'PROJ-3', title: ' Round ', url: 'https://a.b/PROJ-3', more: 1 }), { key: 'PROJ-3', title: 'Round', url: 'https://a.b/PROJ-3' });
  for (const wrong of [null, 'PROJ-3', {}, { key: '', url: 'https://a.b' }, { key: 'A B', url: 'https://a.b' }, { key: 'A', url: 'javascript:alert(1)' }, { key: 'A'.repeat(41), url: 'https://a.b' }]) assert.equal(parseTicket(wrong), null);
});
