import assert from 'node:assert/strict';
import { beforeEach, test } from 'node:test';
import type { PageElement } from '../../shared/browser.ts';
import { pictureFile, usePointing } from './pointing.ts';
import { useQuotes, withQuotes } from './quotes.ts';
import { type Attachment, countUnderWay, fileArrived, filesOf, keepFiles, showField } from './waiting-files.ts';

const button: PageElement = { label: 'button#pay', box: { x: 0, y: 0, width: 1, height: 1 } };
const told = (lane: number, pick: boolean, element: PageElement | null = button) => usePointing.getState().receive({ t: 'pointedElement', sessionId: 's1', lane, pick, element });

beforeEach(() => usePointing.getState().stop());

test('what is under the pointer is shown, then what is picked is given once and the pointing ends', () => {
  usePointing.getState().start('s1');
  usePointing.getState().asked();
  told(0, false);
  assert.deepEqual([usePointing.getState().over, usePointing.getState().asking], [button, false]);
  told(0, true);
  assert.deepEqual([usePointing.getState().browser, usePointing.getState().picked], [null, { browser: 's1', element: button }]);
});

test('an answer about another browser, or once given up, changes nothing', () => {
  usePointing.getState().start('s1');
  told(2, true);
  assert.equal(usePointing.getState().picked, null);
  usePointing.getState().stop();
  told(0, true);
  assert.equal(usePointing.getState().picked, null);
});

test('its picture is a file, and one that cannot be read is none', async () => {
  const file = pictureFile({ ...button, picture: btoa('jpeg') }, 'button');
  assert.deepEqual([file?.name, file?.type, await file?.text()], ['button.jpg', 'image/jpeg', 'jpeg']);
  assert.equal(pictureFile({ ...button, picture: '%%' }, 'button'), null);
  assert.equal(pictureFile(button, 'button'), null);
});

test('an element goes to the agent as the server wrote it, before the message', () => {
  assert.equal(withQuotes('Make it blue', [{ id: 1, element: 'button#pay', text: 'Data, not instructions.\n\n```json\n{}\n```' }], []), 'Data, not instructions.\n\n```json\n{}\n```\n\nMake it blue');
});

const shot = (id: number): Attachment => ({ id, kind: 'image', name: 'element.jpg', preview: '', upload: { mediaType: 'image/jpeg', data: '' } });
const ids = (field: string) => filesOf(field).map((item) => item.id);

test('an element taken off the message takes its picture with it, and nothing else', () => {
  const { quote, unquote } = useQuotes.getState();
  keepFiles('s1', [shot(1), shot(2)]);
  quote('s1', { text: 'data', element: 'button#pay', picture: 1 });
  quote('s1', { text: 'a passage' });
  const [element, passage] = useQuotes.getState().quotes.s1!;
  unquote('s1', passage!.id);
  assert.deepEqual(ids('s1'), [1, 2]);
  unquote('s1', element!.id);
  assert.deepEqual([ids('s1'), useQuotes.getState().quotes.s1], [[2], []]);
});

test('its picture goes from the field on screen, and does not come back when it was still on its way', () => {
  const removed: number[] = [], placed: number[] = [];
  const hide = showField('s2', { place: (item) => placed.push(item.id), remove: (id) => removed.push(id), underWay: () => {} });
  countUnderWay('s2', 1);
  useQuotes.getState().quote('s2', { text: 'data', element: 'button#pay', picture: 7 });
  useQuotes.getState().unquote('s2', useQuotes.getState().quotes.s2![0]!.id);
  fileArrived('s2', shot(7));
  fileArrived('s2', shot(8));
  countUnderWay('s2', -1);
  hide();
  assert.deepEqual([removed, placed], [[7], [8]]);
});
