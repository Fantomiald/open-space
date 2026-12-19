import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';

const css = readFileSync(new URL('./components.css', import.meta.url), 'utf8');

describe('the agent tag in a session header', () => {
  it('floors at its own content (min-width auto, capped by max-width), never at a fixed width that cuts the name', () => {
    const rule = css.split('\n').find((line) => line.startsWith('.cp-detail__title > .cp-tag.cp-provider'));
    assert.ok(rule);
    assert.match(rule, /min-width: auto/);
    assert.doesNotMatch(rule, /min-width: \d/);
  });
});
