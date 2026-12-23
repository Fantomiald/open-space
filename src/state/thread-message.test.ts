import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { TeamPost } from '../../shared/teams.ts';
import { entryMessage, messageMark, postMessage } from './thread-message.ts';

const nameOf = (id: string) => ({ m1: 'Dev', lead: 'Nora' })[id] ?? id;
const post = (fields: Partial<TeamPost>): TeamPost => ({ id: 4, at: 1, kind: 'say', ...fields });

test('a message of a session and one of a pipeline are told apart by the same mark', () => {
  const said = entryMessage({ id: 7, kind: 'assistant', at: 1, text: 'Done', author: null, agent: null }, 'Atlas');
  assert.deepEqual(said, { id: 7, author: 'Atlas', mine: false, text: 'Done' });
  assert.deepEqual(messageMark(said), { 'data-message': 7, 'data-author': 'Atlas' });
  assert.deepEqual(postMessage(post({ from: 'm1', text: 'Done' }), nameOf, 'Julien'), { id: 4, author: 'Dev', mine: false, text: 'Done' });
});

test('what the user wrote is theirs, work they sent back too, which names who takes it', () => {
  assert.equal(entryMessage({ id: 1, kind: 'user', at: 1, text: 'Go', images: [], files: [] }, 'Atlas')?.mine, true);
  assert.deepEqual(postMessage(post({ kind: 'user', text: 'Go' }), nameOf, 'Julien'), { id: 4, author: 'Julien', mine: true, text: 'Go' });
  assert.deepEqual(postMessage(post({ kind: 'sentBack', members: ['m1'], text: 'again' }), nameOf, 'Julien'), { id: 4, author: 'Julien', mine: true, text: '@Dev again' });
});

test('what nobody said is no message', () => {
  assert.equal(postMessage(post({ kind: 'done', members: ['m1'] }), nameOf, 'Julien'), null);
  assert.equal(postMessage(post({ kind: 'sentBack', members: ['m1'] }), nameOf, 'Julien'), null);
  assert.equal(entryMessage({ id: 1, kind: 'notice', at: 1, text: 'x' }, 'Atlas'), null);
  assert.deepEqual(messageMark(null), {});
});
