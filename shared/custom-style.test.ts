import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { parseCustomStyle } from './custom-style.ts';

const base = { bg: '#000000', surface: '#111111', border: '#222222', text: '#EEEEEE', muted: '#888888', accent: '#ff0000' };

describe('parseCustomStyle', () => {
  it('keeps the six colors and the known extra ones, drops the rest', () => {
    assert.deepEqual(parseCustomStyle(base), { ...base, text: '#eeeeee' });
    assert.deepEqual(parseCustomStyle({ ...base, more: { floor: '#0A0A0A', nope: '#123456', head: 'red' } })?.more, { floor: '#0a0a0a' });
    assert.equal(parseCustomStyle({ ...base, more: { head: 'red' } })?.more, undefined);
    assert.equal(parseCustomStyle({ ...base, bg: 'red' }), null);
  });
});
