import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';

const css = readFileSync(new URL('./components.css', import.meta.url), 'utf8');
const rule = css.split('\n').find((line) => line.startsWith(':root .cp-app .cp-tag.cp-tag.cp-provider {')) ?? '';

describe('the agent tag of a session', () => {
  it('gives way before the title: it shrinks a thousand times faster, down to its dot and two letters', () => {
    const title = css.split('\n').find((line) => line.includes('.cp-list__line) > :is(.cp-status__name, .cp-list__name) {')) ?? '';
    const shrink = (line: string) => Number(/flex: 0 (\d+) auto/.exec(line)?.[1]);
    assert.ok(shrink(rule) >= 1000 * shrink(title), `${shrink(rule)} vs ${shrink(title)}`);
    assert.match(rule, /min-width: 2\.25rem/);
  });

  it('is a tag: a hairline and no coloured background, its colour on the dot alone', () => {
    assert.match(rule, /border-color: var\(--tint-2\)/);
    assert.match(rule, /background: transparent/);
    assert.match(css, /\.cp-tag\.cp-provider::before \{[^}]*background: var\(--provider\)/);
  });

  it('never sits in the title of the header with its own rule (one behaviour, in the list and the header)', () => {
    assert.doesNotMatch(css, /\.cp-detail__title > \.cp-tag\.cp-provider/);
  });
});
