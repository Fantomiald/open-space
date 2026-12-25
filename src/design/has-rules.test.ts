import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';

const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');

// A `:has()` followed by a bare element or a shared class restyles every match in the page at each insertion (docs/DESIGN.md).
describe('rules that state what they read on the element they style', () => {
  it('finds the fold button of a section by its own class and attribute', () => {
    for (const css of [read('./components.css'), read('./redesign-focus.css')]) {
      assert.match(css, /\.cp-list__title > \.cp-list__fold\[data-section\] \{ padding-inline-end:/);
      assert.doesNotMatch(css, /\.cp-list__title:has\(/);
    }
    assert.match(read('../command/SessionList.tsx'), /className="cp-list__fold" data-section=\{/);
  });

  it('looks for the time of a message inside its own name line', () => {
    assert.match(read('./components.css'), /\.cp-feed__item\[data-kind='user'\] > \.cp-feed__who:not\(:has\(> \.cp-feed__time\)\) \{ display: none; \}/);
  });

  it('keeps the buttons of a message free of it: every message has them', () => {
    assert.doesNotMatch(read('./messages.css'), /:has\(/);
  });

  it('places the check of a model without a hint from an attribute of its button', () => {
    assert.match(read('./redesign-launcher.css'), /\.cp-tune__model:not\(\[data-hint\]\) > \.cp-icon \{/);
    assert.match(read('../command/TuneMenu.tsx'), /className="cp-tune__model" data-hint=\{/);
  });
});
