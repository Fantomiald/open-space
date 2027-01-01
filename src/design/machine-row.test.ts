import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { it } from 'node:test';

const read = (file: string) => readFileSync(new URL(file, import.meta.url), 'utf8').split('\n');
const ruleOn = (file: string, end: string) => read(file).find((line) => line.includes(`${end} {`)) ?? '';

it('the icon of a machine keeps its place beside a title, at work or asleep', () => {
  assert.match(ruleOn('./session-row.css', '.cp-listed__first > .cp-machine'), /flex: none/);
  assert.match(ruleOn('./redesign-focus.css', '.cp-list__item[data-resting] > .cp-machine'), /flex: none/);
});
