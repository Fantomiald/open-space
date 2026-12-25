import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';

const cut = (css: string) => css
  .replace(/\/\*[\s\S]*?\*\//g, '')
  .split(/[{};]/)
  .flatMap((part) => part.split(','))
  .map((selector) => selector.trim())
  .filter((selector) => /\.cp-app\[data-mode[\s\S]*\.cp-app\[data-mode/.test(selector));

test('no rule is cut in two and glued to the next one', () => {
  for (const file of readdirSync(import.meta.dirname).filter((name) => name.endsWith('.css'))) {
    assert.deepEqual(cut(readFileSync(`${import.meta.dirname}/${file}`, 'utf8')), [], file);
  }
});
