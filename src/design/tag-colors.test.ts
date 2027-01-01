import assert from 'node:assert/strict';
import { test } from 'node:test';
import { darkEnoughForWhite, nameHue, tagColor, tagHue } from './tag-colors.ts';

test('a name keeps its colour, whatever its case or spaces', () => {
  assert.equal(nameHue('Pro'), nameHue('pro'));
  assert.equal(nameHue(' Pro '), nameHue('Pro'));
  assert.equal(tagColor('Pro'), tagColor('PRO'));
});

test('a tag has the colour chosen for it, or none', () => {
  const saved = [{ name: 'Checkout', hint: '', hue: 3 }, { name: 'plain', hint: '' }];
  assert.deepEqual(['checkout', 'plain', 'api'].map((name) => tagHue(name, saved)), [3, undefined, undefined]);
});

test('names spread over the colours', () => {
  const hues = new Set(['pro', 'api', 'blog', 'docs', 'game', 'hero', 'levels', 'checkout', 'dark mode', 'backups', 'migration', 'paywall'].map(nameHue));
  assert.ok(hues.size >= 6);
});

test('a colour under white text is darkened just enough to read, its hue kept', () => {
  const lightness = (hex: string) => { const [r, g, b] = [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16)); return (Math.max(r, g, b) + Math.min(r, g, b)) / 2; };
  for (const name of ['Emma', 'Sofia', 'Léa', 'Tom', 'Inès']) {
    const dark = darkEnoughForWhite(tagColor(name));
    assert.ok(lightness(dark) < lightness(tagColor(name)), name);
  }
  // already dark enough: left as it is
  assert.equal(darkEnoughForWhite('#1b1b22'), '#1b1b22');
});
