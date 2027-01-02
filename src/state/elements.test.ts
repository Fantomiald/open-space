import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { apart, brief, ELEMENT_INTROS, withPicture } from './elements.ts';

const told = (intro: string, data: string) => `${intro}\n\n\`\`\`json\n${data}\n\`\`\``;
const [french, english, screen] = ELEMENT_INTROS;

test('the words before an element are those the server writes', () => {
  const server = readFileSync(new URL('../../server/shared/src/types/page_element.rs', import.meta.url), 'utf8');
  for (const intro of ELEMENT_INTROS) assert.ok(server.includes(`"${intro}"`), intro);
});

test('an element is read apart from what the user wrote', () => {
  const one = withPicture(told(french, '{"tag":"button","attributes":{"id":"pay","class":"a b"}}'), 2);
  const other = told(english, '{"tag":"div","attributes":{"class":"card wide"}}');
  assert.deepEqual(apart(`${one}\n\n${other}\n\nMake it\n\nblue`), { elements: [{ label: 'button#pay', picture: 1 }, { label: 'div.card' }], words: 'Make it\n\nblue' });
  assert.deepEqual(apart(`Make it blue\n\n${one}`), { elements: [{ label: 'button#pay', picture: 1 }], words: 'Make it blue' });
  assert.deepEqual([brief(one), brief(`${one}\n\nBlue`)], ['button#pay', 'Blue']);
});

test('an element of a phone is named by what it says', () => {
  assert.deepEqual(apart(told(screen, '{"type":"Button","label":"Pay"}')).elements, [{ label: 'Pay' }]);
  assert.deepEqual(apart(told(screen, '{"type":"Image"}')).elements, [{ label: 'Image' }]);
});

test('what is no element stays as written', () => {
  for (const text of ['why?', french, told(french, 'not data'), told('Look', '{"tag":"a"}')]) assert.deepEqual(apart(text), { elements: [], words: text });
});
