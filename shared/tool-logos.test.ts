import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import { isLogoPicture, knownLogo, logoOf, TOOL_LOGOS } from './tool-logos.ts';

const PICTURE = 'data:image/png;base64,iVBORw0KGgo=';

describe('the logos of the tools', () => {
  it('recognises a server by its address or its name', () => {
    assert.equal(knownLogo('rc', 'https://mcp.revenuecat.ai/mcp'), 'revenuecat');
    assert.equal(knownLogo('growthbook'), 'growthbook');
    assert.equal(knownLogo('appium-mcp'), 'appium');
    assert.equal(knownLogo('google-analytics'), 'googleanalytics');
    assert.equal(knownLogo('constructor', 'not an address'), null);
    assert.equal(knownLogo('my-db', 'http://127.0.0.1:3000/mcp'), null);
  });

  it('shows the picture chosen before the one recognised', () => {
    const own = { name: 'rc', tool: null, logo: 'revenuecat' };
    assert.equal(logoOf(own, undefined), 'revenuecat');
    assert.equal(logoOf(own, { rc: PICTURE }), PICTURE);
    assert.equal(logoOf({ name: 'constructor', tool: null }, {}), null);
    assert.equal(logoOf({ name: 'linear', tool: 'linear' }, { linear: PICTURE }), 'linear');
  });

  it('takes nothing but a small PNG', () => {
    assert.ok(isLogoPicture(PICTURE));
    for (const bad of ['https://example.com/a.png', 'data:image/svg+xml;base64,AAAA', `${PICTURE}"); x`, `data:image/png;base64,${'A'.repeat(60_000)}`, null]) assert.ok(!isLogoPicture(bad));
  });

  it('ships each one, without a script nor an outside address', () => {
    for (const id of Object.keys(TOOL_LOGOS)) {
      const file = `public/tools/${id}.svg`;
      assert.ok(existsSync(file), id);
      assert.doesNotMatch(readFileSync(file, 'utf8'), /<script|\son\w+=|href="(?!#)/i, id);
    }
  });
});
