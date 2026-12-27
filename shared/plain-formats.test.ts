import assert from 'node:assert/strict';
import test from 'node:test';
import { withoutFormats } from './plain-formats.ts';

test('a section and a callout read as plain text where Snowkite does not draw them', () => {
  assert.equal(withoutFormats('Avant\n\n<details><summary>Le détail</summary>\n\n- un\n\n</details>\n\nAprès'), 'Avant\n\nLe détail\n- un\n\nAprès');
  assert.equal(withoutFormats('> [!WARNING]\n> Sauvegarde avant.\n> Puis lance.'), '> Sauvegarde avant.\n> Puis lance.');
  assert.equal(withoutFormats('coupé <details>\n<summary>Titre</summary>\nle dé'), 'coupé Titre\nle dé');
});

test('code and ordinary text stay as they are', () => {
  for (const text of ['```html\n<details><summary>x</summary>y</details>\n```', '```md\n> [!NOTE]\n> x', 'La balise `</details>` ferme.', '> une citation', 'a [!NOTE] b', '```mermaid\ngraph TD\nA-->B\n```']) assert.equal(withoutFormats(text), text);
});
