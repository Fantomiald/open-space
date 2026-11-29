import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { cacheName, cacheRule, keepable, ourCaches, staleCaches } from './pwa.ts';

const ORIGIN = 'https://studio.tail0000aa.ts.net';
const get = (path: string, mode = 'cors') => ({ method: 'GET', url: `${ORIGIN}${path}`, mode });

describe('the installed app’s service worker', () => {
  it('leaves to the network whatever carries a session’s data, the pairing, or another site', () => {
    const passed = [
      { method: 'POST', url: `${ORIGIN}/upload`, mode: 'cors' },
      { method: 'POST', url: `${ORIGIN}/device/challenge`, mode: 'cors' },
      { method: 'PUT', url: `${ORIGIN}/assets/index-abc.js`, mode: 'cors' },
      get('/ws'), get('/ws?proof=x'), get('/files/s1/photo.png'), get('/uploads/abc.png'), get('/attachments/abc.png'),
      get('/browser/s1/view'), get('/link'), get('/link/claim'), get('/device/challenge'), get('/pair'), get('/setup'),
      get('/sounds/error.wav'), get('/pages/s1/index.html'), get('/secrets/x'), get('/sw.js'),
      get('/link', 'navigate'), get('/files/s1/photo.png', 'navigate'), get('/attachments/abc.html', 'navigate'), get('/pair?secret=x', 'navigate'),
      { method: 'GET', url: 'https://cdn.example/assets/index-abc.js', mode: 'cors' },
      { method: 'GET', url: 'https://cdn.example/', mode: 'navigate' },
    ];
    for (const request of passed) assert.equal(cacheRule(request, ORIGIN), 'pass', `${request.method} ${request.url} (${request.mode})`);
  });

  it('opens the app from the network first, and keeps the compiled files, the manifest and the icons', () => {
    assert.equal(cacheRule(get('/', 'navigate'), ORIGIN), 'shell');
    assert.equal(cacheRule(get('/?session=s1', 'navigate'), ORIGIN), 'shell');
    assert.equal(cacheRule(get('/assets/index-abc.js'), ORIGIN), 'asset');
    assert.equal(cacheRule(get('/assets/pixelify-sans-latin-500-normal-abc.woff2'), ORIGIN), 'asset');
    for (const path of ['/manifest.webmanifest', '/favicon.svg', '/favicon.svg?v=3', '/icon-192.png', '/icon-512.png', '/icon-maskable-512.png', '/apple-touch-icon.png']) {
      assert.equal(cacheRule(get(path), ORIGIN), 'static', path);
    }
  });

  it('keeps a plain 200 only: never a refusal, a redirect to /link, a part or another site’s answer', () => {
    assert.equal(keepable({ status: 200, type: 'basic', redirected: false }), true);
    const refused = [
      { status: 401, type: 'basic', redirected: false },
      { status: 403, type: 'basic', redirected: false },
      { status: 404, type: 'basic', redirected: false },
      { status: 0, type: 'opaqueredirect', redirected: false },
      { status: 200, type: 'basic', redirected: true },
      { status: 206, type: 'basic', redirected: false },
      { status: 0, type: 'opaque', redirected: false },
      { status: 200, type: 'cors', redirected: false },
    ];
    for (const response of refused) assert.equal(keepable(response), false, JSON.stringify(response));
  });

  it('keeps no page as a compiled file: the server answers a missing /assets/ name with the app’s page and a 200', () => {
    const page = { status: 200, type: 'basic', redirected: false, headers: new Headers({ 'Content-Type': 'text/html; charset=utf-8' }) };
    assert.equal(keepable(page, 'asset'), false);
    assert.equal(keepable(page, 'shell'), true);
    assert.equal(keepable({ ...page, headers: new Headers({ 'Content-Type': 'text/javascript' }) }, 'asset'), true);
  });

  it('drops the caches of older builds and keeps the running one’s, never another of the site’s caches', () => {
    const current = cacheName('1.38.0', 'b2');
    const names = [cacheName('1.37.6', 'a1'), cacheName('1.38.0', 'b1'), current, 'a-mod-cache'];
    assert.deepEqual(staleCaches(names, current), [cacheName('1.37.6', 'a1'), cacheName('1.38.0', 'b1')]);
    assert.deepEqual(ourCaches(names), [cacheName('1.37.6', 'a1'), cacheName('1.38.0', 'b1'), current]);
  });
});
