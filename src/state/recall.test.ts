import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { FeedItem } from './feed.ts';
import { recall, sentMessages } from './recall.ts';

const user = (id: number, text: string): FeedItem => ({ id, kind: 'user', at: 0, text, images: [], files: [] });
const at = (text: string, caret = text.length) => ({ text, caret });

test('the messages sent come back the last one first, each once in a row, a command with its "!"', () => {
  const shell = { id: 4, kind: 'shell', at: 0, shellId: 's', command: 'ls', done: true, code: 0, output: '', ms: 1, byUser: false } as FeedItem;
  assert.deepEqual(sentMessages([user(1, 'one'), user(2, 'two'), user(3, 'two'), shell, user(5, '')]), ['!ls', 'two', 'one']);
});

test('up goes back from an empty field, down comes back to it', () => {
  const sent = ['two', 'one'];
  assert.deepEqual(recall(sent, null, at(''), true), { at: 0, text: 'two' });
  assert.deepEqual(recall(sent, 0, at('two'), true), { at: 1, text: 'one' });
  assert.equal(recall(sent, 1, at('one'), true), null, 'there is none before');
  assert.deepEqual(recall(sent, 1, at('one'), false), { at: 0, text: 'two' });
  assert.equal(recall(sent, 0, at('two'), false), 'empty');
});

test('what the user writes or changes is never replaced', () => {
  assert.equal(recall(['two'], null, at('draft'), true), null);
  assert.equal(recall(['two', 'one'], 0, at('two!'), true), null);
  assert.equal(recall(['two'], null, at(''), false), null);
  assert.equal(recall([], null, at(''), true), null);
});

test('in a message of several lines the arrows move the caret until its edge', () => {
  const sent = ['a\nb', 'one'];
  assert.equal(recall(sent, 0, at('a\nb'), true), null);
  assert.deepEqual(recall(sent, 0, at('a\nb', 0), true), { at: 1, text: 'one' });
  assert.equal(recall(sent, 0, at('a\nb', 0), false), null);
  assert.equal(recall(sent, 0, at('a\nb'), false), 'empty');
});
