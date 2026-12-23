import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';

const read = (file: string) => readFileSync(new URL(file, import.meta.url), 'utf8').split('\n');
const ruleOn = (file: string, end: string) => read(file).find((line) => line.includes(`${end} {`)) ?? '';
/** How many classes and attributes a selector weighs; `:not(.x)` weighs its class. */
const weight = (rule: string) => rule.split('{')[0].match(/\.[\w-]+|\[[^[\]]+\]/g)?.length ?? 0;

describe('the machine of a session on the second line of its row', () => {
  const badge = ruleOn('./redesign-focus.css', '.cp-list__meta > .cp-machine');

  it('gives way before the tags, and no rule holding the rest of that line rigid wins over it', () => {
    const rigid = ruleOn('./redesign-launcher.css', '.cp-list__meta > :not(.cp-list__tags)');
    const tags = ruleOn('./redesign-launcher.css', '.cp-list__meta > .cp-list__tags');
    const shrink = (rule: string) => Number(/flex: 0 (\d+) auto/.exec(rule)?.[1]);
    assert.match(rigid, /flex: none/);
    assert.ok(shrink(badge) >= 4 * shrink(tags), `${shrink(badge)} vs ${shrink(tags)}`);
    // redesign-launcher.css is loaded after: a tie would go to it
    assert.ok(weight(badge) > weight(rigid), `${weight(badge)} vs ${weight(rigid)}`);
  });

  it('keeps enough of its name to be told apart', () => {
    assert.match(badge, /min-width: 3\.5rem/);
  });
});

describe('the machine of a sleeping session, on its one line', () => {
  it('gives way long before the title does, down to the start of its name', () => {
    const badge = ruleOn('./redesign-focus.css', '.cp-list__item[data-resting] > .cp-machine');
    assert.match(badge, /flex: 0 100 auto/);
    assert.match(badge, /min-width: 3\.5rem/);
  });
});
