import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { machineAddress, parseOfferLink } from './machines.ts';

const ID = 'aaaaaaaaaaaa';
const CODE = 'c'.repeat(43);

describe('the address of a machine', () => {
  it('is its Tailscale name over https, and nothing else', () => {
    assert.equal(machineAddress('https://box.tail1234.ts.net'), 'https://box.tail1234.ts.net');
    assert.equal(machineAddress('https://BOX.ts.net/'), 'https://box.ts.net');
    for (const refused of [
      'https://box.tail1234.ts.net'.replace('https', 'http'), 'https://100.101.102.103', 'https://[fd7a::1]', 'https://127.0.0.1', 'https://example.com', 'https://ts.net', 'https://box.ts.net.example.com',
      'https://box.ts.net:8443', 'https://user@box.ts.net', 'https://box.ts.net/computer', 'https://box.ts.net?x=1', 'box.ts.net', '', 42, null,
    ]) assert.equal(machineAddress(refused), null, String(refused));
  });

  it('comes with the offer in the link the machine printed', () => {
    assert.deepEqual(parseOfferLink(` https://box.tail1234.ts.net/computer#${ID}.${CODE}\n`), { address: 'https://box.tail1234.ts.net', id: ID, code: CODE });
    for (const refused of [
      `http://box.ts.net/computer#${ID}.${CODE}`, `https://example.com/computer#${ID}.${CODE}`, `https://10.0.0.1/computer#${ID}.${CODE}`,
      `https://box.ts.net/link#${ID}.${CODE}`, `https://box.ts.net/computer#${ID}`, `https://box.ts.net/computer#${ID}.${CODE}.more`, 'https://box.ts.net/computer', 7,
    ]) assert.equal(parseOfferLink(refused), null, String(refused));
  });
});
