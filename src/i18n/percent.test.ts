import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { t } from './index.ts';

describe('a line that already carries a percentage', () => {
  it('writes the percent sign of the value it is given once', () => {
    const line = t.session.context.agentLimit('30 days', t.common.percent(0), 'later');
    assert.equal((line.match(/%/g) ?? []).length, 1, line);
  });
});
