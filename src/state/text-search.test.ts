import assert from 'node:assert/strict';
import test from 'node:test';
import type { ClientMessage } from '../../shared/protocol.ts';
import { useSessions } from './sessions.ts';
import { askText, byFile, heardText, useTextResults } from './text-search.ts';

const place = (path: string, line: number) => ({ path, line, text: 'total', start: 0, length: 5 });

test('only the answer to the latest search is kept', () => {
  const sent: ClientMessage[] = [];
  useSessions.setState({ send: (message) => { sent.push(message); return true; } });
  askText('s1', 'tot');
  askText('s1', 'total');
  const [first, second] = sent.map((message) => (message.t === 'searchText' ? message.id : -1));
  heardText({ t: 'textFound', id: second, sessionId: 's1', query: 'total', matches: [place('a.ts', 1)], more: false });
  heardText({ t: 'textFound', id: first, sessionId: 's1', query: 'tot', matches: [], more: false });
  assert.equal(useTextResults.getState().latest?.query, 'total');
});

test('the places are grouped by file in the order they came', () => {
  assert.deepEqual(byFile([place('a.ts', 1), place('a.ts', 9), place('b.ts', 2)]).map((file) => [file.path, file.places.map((each) => each.line)]), [['a.ts', [1, 9]], ['b.ts', [2]]]);
});
