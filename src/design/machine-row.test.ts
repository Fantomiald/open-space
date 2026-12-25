import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';

const read = (file: string) => readFileSync(new URL(file, import.meta.url), 'utf8').split('\n');
const ruleOn = (file: string, end: string) => read(file).find((line) => line.includes(`${end} {`)) ?? '';
describe('the machine of a session beside its title', () => {
  it('gives way before the title does', () => {
    const badge = ruleOn('./session-list.css', '.cp-list__line:first-child > :is(.cp-machine, .cp-branch-mark)');
    assert.match(badge, /flex: 0 4 auto/);
    assert.match(badge, /max-width: 5rem/);
  });
});

describe('the machine of a sleeping session, on its one line', () => {
  it('gives way long before the title does, down to the start of its name', () => {
    const badge = ruleOn('./redesign-focus.css', '.cp-list__item[data-resting] > .cp-machine');
    assert.match(badge, /flex: 0 100 auto/);
    assert.match(badge, /min-width: 3\.5rem/);
  });
});
