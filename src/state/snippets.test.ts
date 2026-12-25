import assert from 'node:assert/strict';
import { it } from 'node:test';
import { snippetsFor } from './snippets.ts';

const saved = [{ id: 'aaaa', name: 'relecture', text: 'Relis' }, { id: 'bbbb', name: 'tests', text: '!npm test' }, { id: 'cccc', name: '', text: 'x' }];

it('offers the prompts by name, a command only where it can run', () => {
  assert.deepEqual(snippetsFor(saved, '/', true, true).map((each) => each.id), ['aaaa', 'bbbb']);
  assert.deepEqual(snippetsFor(saved, '/', false, true).map((each) => each.id), ['aaaa']);
  assert.deepEqual(snippetsFor(saved, '/tes', true, false), []);
  assert.deepEqual(snippetsFor(saved, '/rel', true, true).map((each) => each.id), ['aaaa']);
});
