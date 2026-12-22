import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';

const read = (file: string) => readFileSync(new URL(file, import.meta.url), 'utf8');
const css = read('./redesign-settings.css') + read('./redesign-mobile.css');
// the rules that reach the conversations while Settings is open, each on its line
const rules = css.split('\n').filter((line) => line.includes(':has(> .cp-settings)') && line.includes('.cp-main'));
const FALLBACK = '@supports not (content-visibility: hidden) {';

// display: none would take the windows' width and their threads' scroll position
describe('the conversations under Settings', () => {
  it('stay laid out, unseen', () => {
    assert.ok(rules.some((rule) => !rule.startsWith(FALLBACK) && rule.includes('content-visibility: hidden;')));
  });

  // content-visibility makes a layer of its own, painted over Settings: it would take the clicks
  it('go behind Settings, so that it gets the clicks', () => {
    for (const rule of rules.filter((line) => !line.startsWith(FALLBACK))) assert.match(rule, /z-index: -1;/, rule);
  });

  it('leave the page only in a browser without content-visibility', () => {
    const hiding = rules.filter((rule) => rule.includes('display: none'));
    assert.equal(hiding.length, 3);
    for (const rule of hiding) assert.ok(rule.startsWith(FALLBACK), rule);
  });
});
