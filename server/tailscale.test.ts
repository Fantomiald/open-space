import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import path from 'node:path';
import { findTailscale, servesBridge, tailscaleName, tailscaleOwner } from './tailscale.ts';

describe('findTailscale', () => {
  it('runs the program OFFICE_TAILSCALE names, and never the computer\'s own instead', () => {
    assert.equal(findTailscale({ OFFICE_TAILSCALE: import.meta.filename }), import.meta.filename);
    assert.equal(findTailscale({ OFFICE_TAILSCALE: path.join(import.meta.dirname, 'not-there') }), null);
  });
});

describe('tailscaleName', () => {
  it('reads the computer name of a running Tailscale', () => {
    assert.equal(tailscaleName({ BackendState: 'Running', Self: { DNSName: 'juliens-macbook-pro.tail875b6e.ts.net.' } }), 'juliens-macbook-pro.tail875b6e.ts.net');
  });

  it('has none while Tailscale is stopped, signed out or answers oddly', () => {
    assert.equal(tailscaleName({ BackendState: 'Stopped', Self: { DNSName: 'mac.tail1.ts.net.' } }), null);
    assert.equal(tailscaleName({ BackendState: 'NeedsLogin', Self: { DNSName: '' } }), null);
    assert.equal(tailscaleName({ BackendState: 'Running', Self: { DNSName: 'evil.com/x' } }), null);
    assert.equal(tailscaleName(null), null);
  });
});

describe('servesBridge', () => {
  const NAME = 'studio.tail0000aa.ts.net';
  const served = (proxy: string) => ({ TCP: { 443: { HTTPS: true } }, Web: { [`${NAME}:443`]: { Handlers: { '/': { Proxy: proxy } } } } });

  it('finds the bridge still behind the https address', () => {
    assert.equal(servesBridge(served('http://127.0.0.1:4848'), NAME, 4848), true);
  });

  it('sees it gone after a reset, or replaced by another program', () => {
    assert.equal(servesBridge({}, NAME, 4848), false);
    assert.equal(servesBridge(served('http://127.0.0.1:3000'), NAME, 4848), false);
    assert.equal(servesBridge({ Web: { [`${NAME}:443`]: { Handlers: { '/': { Text: 'hello' } } } } }, NAME, 4848), false);
  });
});

describe('tailscaleOwner', () => {
  it('reads the login of the computer\'s own account, and nothing when Tailscale does not say', () => {
    assert.equal(tailscaleOwner({ Self: { UserID: 42 }, User: { 42: { LoginName: 'Me@Example.com' } } }), 'me@example.com');
    assert.equal(tailscaleOwner({ Self: { UserID: 42 }, User: { 7: { LoginName: 'other@example.com' } } }), null);
    assert.equal(tailscaleOwner(null), null);
  });
});
