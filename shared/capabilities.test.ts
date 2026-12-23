import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { CAPABILITIES } from './capabilities.ts';

describe('capabilities', () => {
  it('names each one once, as a name and a version', () => {
    assert.equal(new Set(CAPABILITIES).size, CAPABILITIES.length);
    for (const capability of CAPABILITIES) assert.match(capability, /^[a-z][a-z-]*-[1-9]\d*$/);
  });

  it('says a computer can be linked to it', () => {
    assert.ok(CAPABILITIES.includes('computer-1'));
  });

  it('always lists a protocol version', () => {
    assert.ok(CAPABILITIES.some((capability) => capability.startsWith('protocol-')));
  });
});
