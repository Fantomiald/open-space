import assert from 'node:assert/strict';
import type { AddressInfo } from 'node:net';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { WebSocket, WebSocketServer } from 'ws';
import { asJson } from './json.ts';
import { type CdpMessage, cookiesToClear, isKept, readSites, relaySharedCdp, SharedCdpFilter, SharedTabs, writeSites } from './shared-browser.ts';

describe('the tabs of the shared browser', () => {
  it('gives a tab created through an owner to that owner', () => {
    const tabs = new SharedTabs();
    const url = tabs.expect('s1');
    assert.match(url, /^about:blank#os-[0-9a-f]{16}$/);
    assert.equal(tabs.claim({ targetId: 't1', type: 'page', url }), 's1');
    assert.equal(tabs.ownerOf('t1'), 's1');
  });

  it('gives a popup to the owner of its opener', () => {
    const tabs = new SharedTabs();
    tabs.claim({ targetId: 't1', type: 'page', url: tabs.expect('s1.2') });
    assert.equal(tabs.claim({ targetId: 't2', type: 'page', url: '', openerId: 't1' }), 's1.2');
  });

  it('owns nothing else', () => {
    const tabs = new SharedTabs();
    tabs.expect('s1');
    assert.equal(tabs.claim({ targetId: 't3', type: 'page', url: 'about:blank' }), undefined);
    assert.equal(tabs.claim({ targetId: 'w', type: 'service_worker', url: 'https://x' }), undefined);
    assert.equal(tabs.ownerOf('t3'), undefined);
  });

  it('lists a session’s tabs, testers included', () => {
    const tabs = new SharedTabs();
    tabs.claim({ targetId: 'a', type: 'page', url: tabs.expect('s1') });
    tabs.claim({ targetId: 'b', type: 'page', url: tabs.expect('s1.2') });
    tabs.claim({ targetId: 'c', type: 'page', url: tabs.expect('s10') });
    assert.deepEqual(tabs.tabsOfSession('s1').sort(), ['a', 'b']);
  });

  it('forgets an owner’s tabs and the sites they visited, Google’s kept', () => {
    const tabs = new SharedTabs();
    tabs.claim({ targetId: 't1', type: 'page', url: tabs.expect('s1') });
    tabs.visit('t1', 'https://staging.example.org/login');
    tabs.visit('t1', 'https://tagmanager.google.com/#/home');
    assert.equal(tabs.visit('t1', 'chrome://settings'), undefined);
    // the site's origin, port included: its storage belongs to the origin, not to the host
    assert.equal(tabs.visit('t1', 'https://staging.example.org/dashboard'), 'https://staging.example.org');
    assert.equal(tabs.visit('t1', 'http://localhost:5173/login'), 'http://localhost:5173');
    assert.deepEqual(tabs.release('s1'), { tabs: ['t1'], origins: ['https://staging.example.org', 'http://localhost:5173'] });
    assert.equal(tabs.ownerOf('t1'), undefined);
    assert.deepEqual(tabs.release('s1'), { tabs: [], origins: [] });
  });
});

describe('the sites kept', () => {
  it('keeps Google’s sites and nothing that only looks like them', () => {
    assert.equal(isKept('google.com'), true);
    assert.equal(isKept('accounts.google.com'), true);
    assert.equal(isKept('.google.com'), true);
    assert.equal(isKept('google.com.evil.example'), false);
    assert.equal(isKept('notgoogle.com'), false);
    // a Google sign-in sets its cookies on YouTube and on the local Google too
    assert.equal(isKept('.youtube.com'), true);
    assert.equal(isKept('accounts.youtube.com'), true);
    assert.equal(isKept('.google.fr'), true);
    assert.equal(isKept('www.google.co.uk'), true);
    assert.equal(isKept('google.fr.evil.example'), false);
    assert.equal(isKept('notyoutube.com'), false);
  });

  it('clears the cookies of the sites visited, or every one but the kept at launch', () => {
    const cookie = (domain: string) => ({ name: 'n', domain, path: '/' });
    const cookies = [cookie('.example.org'), cookie('staging.example.org'), cookie('.google.com'), cookie('other.example')];
    assert.deepEqual(cookiesToClear(cookies, ['https://staging.example.org']), [cookie('.example.org'), cookie('staging.example.org')]);
    assert.deepEqual(cookiesToClear([cookie('127.0.0.1')], ['http://127.0.0.1:8766']), [cookie('127.0.0.1')]);
    assert.deepEqual(cookiesToClear(cookies), [cookie('.example.org'), cookie('staging.example.org'), cookie('other.example')]);
  });

  it('keeps the sites the user added, with their subdomains, and Google’s whatever the list holds', () => {
    const added = ['example.org'];
    assert.equal(isKept('example.org', added), true);
    assert.equal(isKept('.example.org', added), true);
    assert.equal(isKept('sso.example.org', added), true);
    assert.equal(isKept('SSO.Example.org', added), true);
    assert.equal(isKept('example.org.evil.example', added), false);
    assert.equal(isKept('notexample.org', added), false);
    assert.equal(isKept('sso.example.org'), false, 'a site is not kept until the user adds it');
    assert.equal(isKept('accounts.google.com', added), true);
    assert.equal(isKept('.youtube.com', []), true, 'an empty list still keeps Google');
    assert.equal(isKept('www.google.co.uk', []), true);
  });

  it('keeps the cookies of a site the user added, and still clears the others', () => {
    const cookie = (domain: string) => ({ name: 'n', domain, path: '/' });
    const cookies = [cookie('sso.example.org'), cookie('.example.org'), cookie('staging.example.com'), cookie('.google.com')];
    // at launch: every cookie but the kept ones
    assert.deepEqual(cookiesToClear(cookies, undefined, ['example.org']), [cookie('staging.example.com')]);
    // an owner gone: the sites it visited, a kept one aside
    assert.deepEqual(cookiesToClear(cookies, ['https://sso.example.org', 'https://staging.example.com'], ['example.org']), [cookie('staging.example.com')]);
    assert.deepEqual(cookiesToClear(cookies, ['https://sso.example.org']), [cookie('sso.example.org'), cookie('.example.org')], 'unlisted, its login goes');
  });

  it('reads the user’s list each time: a site added later is no longer recorded for clearing', () => {
    let added: string[] = [];
    const tabs = new SharedTabs(() => added);
    tabs.claim({ targetId: 't1', type: 'page', url: tabs.expect('s1') });
    assert.equal(tabs.visit('t1', 'https://sso.example.org/oauth2/start'), 'https://sso.example.org');
    added = ['example.org'];
    assert.equal(tabs.kept('sso.example.org'), true);
    assert.equal(tabs.visit('t1', 'https://app.example.org/'), undefined);
    assert.equal(tabs.visitAs('s1', 'https://sso.example.org/'), undefined);
    assert.equal(tabs.visit('t1', 'https://staging.example.com/'), 'https://staging.example.com');
  });
});

const attached = (sessionId: string, targetId: string, url: string, extra: Record<string, unknown> = {}): CdpMessage => ({
  method: 'Target.attachedToTarget', params: { sessionId, targetInfo: { targetId, type: 'page', url, ...extra }, waitingForDebugger: true },
});
/** The address the filter gave a new tab of its owner (what Chrome then reports for that tab). */
const created = (filter: SharedCdpFilter, id = 1) => String(asJson(filter.fromClient({ id, method: 'Target.createTarget', params: { url: 'about:blank' } }).upstream?.params).url);

describe('the shared browser seen by one owner', () => {
  it('rewrites a new tab so that it comes back to its owner', () => {
    const filter = new SharedCdpFilter('s1', new SharedTabs());
    const url = created(filter);
    assert.match(url, /#os-/);
    // in a window of its own: a background tab of a shared window gets no animation frame, so Playwright could not click in it
    assert.equal(asJson(filter.fromClient({ id: 2, method: 'Target.createTarget', params: { url: 'about:blank' } }).upstream?.params).newWindow, true);
    const event = attached('S', 't', url);
    assert.deepEqual(filter.fromUpstream(event), { client: event, upstream: [] });
  });

  it('hides another owner’s tab and lets it go', () => {
    const tabs = new SharedTabs();
    const mine = new SharedCdpFilter('s1', tabs), theirs = new SharedCdpFilter('s2', tabs);
    const result = mine.fromUpstream(attached('S', 't', created(theirs)));
    assert.equal(result.client, undefined);
    assert.deepEqual(result.upstream.map((message) => [message.method, message.sessionId ?? (message.params as CdpMessage).sessionId]), [
      ['Runtime.runIfWaitingForDebugger', 'S'], ['Target.detachFromTarget', 'S'],
    ]);
    assert.ok(result.upstream.every((message) => Number(message.id) >= 1_000_000_000));
    assert.deepEqual(mine.fromUpstream({ id: Number(result.upstream[0].id), result: {} }), { upstream: [] });
    assert.equal(mine.fromUpstream({ method: 'Page.frameNavigated', sessionId: 'S', params: {} }).client, undefined);
    assert.equal(mine.fromUpstream({ method: 'Target.detachedFromTarget', params: { sessionId: 'S' } }).client, undefined);
  });

  it('passes an owned tab to a new connection', () => {
    const tabs = new SharedTabs();
    const url = created(new SharedCdpFilter('s1', tabs));
    tabs.claim({ targetId: 't', type: 'page', url });
    const again = new SharedCdpFilter('s1', tabs);
    assert.ok(again.fromUpstream({ ...attached('S2', 't', 'https://tagmanager.google.com/'), params: { sessionId: 'S2', targetInfo: { targetId: 't', type: 'page', url: 'https://tagmanager.google.com/' }, waitingForDebugger: false } }).client);
  });

  it('gives each of two owners creating at once only its own tab', () => {
    const tabs = new SharedTabs();
    const a = new SharedCdpFilter('s1', tabs), b = new SharedCdpFilter('s2', tabs);
    const urlA = created(a), urlB = created(b);
    for (const filter of [a, b]) {
      const seen = [attached('SA', 'ta', urlA), attached('SB', 'tb', urlB)].filter((event) => filter.fromUpstream(event).client);
      assert.deepEqual(seen.map((event) => ((event.params as CdpMessage).targetInfo as CdpMessage).targetId), [filter === a ? 'ta' : 'tb']);
    }
  });

  it('keeps popups and frames with their tab', () => {
    const filter = new SharedCdpFilter('s1', new SharedTabs());
    filter.fromUpstream(attached('S', 't', created(filter)));
    assert.ok(filter.fromUpstream(attached('P', 'popup', '', { openerId: 't' })).client);
    const frame: CdpMessage = { method: 'Target.attachedToTarget', sessionId: 'S', params: { sessionId: 'F', targetInfo: { targetId: 'f', type: 'iframe', url: 'https://checkout.example/' } } };
    assert.ok(filter.fromUpstream(frame).client);
    assert.ok(filter.fromUpstream({ method: 'Runtime.consoleAPICalled', sessionId: 'F', params: {} }).client);
    assert.ok(filter.fromClient({ id: 9, method: 'Runtime.evaluate', sessionId: 'F', params: {} }).upstream);
  });

  it('holds a session it attached to itself', () => {
    const tabs = new SharedTabs();
    const filter = new SharedCdpFilter('s1', tabs);
    tabs.claim({ targetId: 't', type: 'page', url: created(filter) });
    assert.ok(filter.fromClient({ id: 5, method: 'Target.attachToTarget', params: { targetId: 't', flatten: true } }).upstream);
    filter.fromUpstream({ id: 5, result: { sessionId: 'X' } });
    assert.ok(filter.fromClient({ id: 6, method: 'Page.enable', sessionId: 'X', params: {} }).upstream);
  });

  it('refuses what reaches beyond the owner', () => {
    const filter = new SharedCdpFilter('s1', new SharedTabs());
    const refused = (message: CdpMessage) => {
      const result = filter.fromClient(message);
      return !result.upstream && !!(result.client?.error as CdpMessage | undefined)?.message;
    };
    assert.ok(refused({ id: 1, method: 'Runtime.evaluate', sessionId: 'unknown', params: {} }));
    assert.ok(refused({ id: 2, method: 'Target.closeTarget', params: { targetId: 'other' } }));
    assert.ok(refused({ id: 3, method: 'Target.attachToTarget', params: { targetId: 'other', flatten: true } }));
    assert.ok(refused({ id: 4, method: 'Target.createTarget', params: { url: 'https://example.com' } }));
    for (const method of ['Storage.getCookies', 'Storage.clearCookies', 'Network.getAllCookies', 'Network.clearBrowserCookies', 'Storage.clearDataForOrigin']) {
      assert.ok(refused({ id: 6, method, params: {} }), method);
    }
    assert.deepEqual(filter.fromClient({ id: 7, method: 'Browser.close', params: {} }), { client: { id: 7, result: {} }, close: true });
  });

  it('holds a session on the browser itself to the same rules (Playwright’s newCDPSession)', () => {
    const tabs = new SharedTabs();
    const filter = new SharedCdpFilter('s1', tabs), other = new SharedCdpFilter('s2', tabs);
    assert.ok(filter.fromClient({ id: 1, method: 'Target.attachToBrowserTarget', params: {} }).upstream);
    // Chrome tells of the session before it answers, as a target of type "browser": it must not be let go of
    const told: CdpMessage = { method: 'Target.attachedToTarget', params: { sessionId: 'B', targetInfo: { targetId: 'br', type: 'browser', url: '' }, waitingForDebugger: false } };
    assert.deepEqual(filter.fromUpstream(told), { client: told, upstream: [] });
    filter.fromUpstream({ id: 1, result: { sessionId: 'B' } });
    const onBrowser = (message: CdpMessage) => filter.fromClient({ ...message, sessionId: 'B' });
    // an answer goes back on the session it was asked on, or Playwright takes it for another
    assert.equal(onBrowser({ id: 2, method: 'Target.closeTarget', params: { targetId: 'other' } }).client?.sessionId, 'B');
    assert.ok(onBrowser({ id: 2, method: 'Target.closeTarget', params: { targetId: 'other' } }).client?.error);
    assert.ok(onBrowser({ id: 3, method: 'Storage.getCookies', params: {} }).client?.error);
    assert.match(String(asJson(onBrowser({ id: 4, method: 'Target.createTarget', params: { url: 'about:blank' } }).upstream?.params).url), /#os-/);
    assert.deepEqual(onBrowser({ id: 5, method: 'Browser.close', params: {} }), { client: { id: 5, result: {}, sessionId: 'B' }, close: true });
    const theirs = filter.fromUpstream({ ...attached('S', 't', created(other)), sessionId: 'B' });
    assert.equal(theirs.client, undefined);
    // let go of on the session it was attached on: Chrome knows no such session at the root
    assert.equal(theirs.upstream[1].sessionId, 'B');
    assert.ok(onBrowser({ id: 6, method: 'Target.detachFromTarget', params: { sessionId: 'B' } }).upstream);
  });

  it('holds a page session to the browser’s rules too: Target and Browser reach the whole browser from there', () => {
    const tabs = new SharedTabs();
    const filter = new SharedCdpFilter('s1', tabs), other = new SharedCdpFilter('s2', tabs);
    filter.fromUpstream(attached('S', 't', created(filter)));
    tabs.claim({ targetId: 'o', type: 'page', url: created(other) });
    const onPage = (message: CdpMessage) => filter.fromClient({ ...message, sessionId: 'S' });
    const refusedOnPage = (message: CdpMessage) => { const result = onPage(message); return !result.upstream && result.client?.sessionId === 'S' && !!result.client.error; };
    assert.ok(refusedOnPage({ id: 1, method: 'Target.attachToTarget', params: { targetId: 'o', flatten: true } }));
    assert.ok(refusedOnPage({ id: 2, method: 'Target.closeTarget', params: { targetId: 'o' } }));
    assert.deepEqual(onPage({ id: 3, method: 'Browser.close', params: {} }), { client: { id: 3, result: {}, sessionId: 'S' }, close: true });
    assert.match(String(asJson(onPage({ id: 4, method: 'Target.createTarget', params: { url: 'about:blank' } }).upstream?.params).url), /#os-/);
    assert.ok(onPage({ id: 5, method: 'Target.getTargets', params: {} }).upstream);
    const owned = { targetId: 't', type: 'page', url: 'x' }, theirs = { targetId: 'o', type: 'page', url: 'y' };
    assert.deepEqual(filter.fromUpstream({ id: 5, sessionId: 'S', result: { targetInfos: [owned, theirs] } }).client, { id: 5, sessionId: 'S', result: { targetInfos: [owned] } });
    // another owner's tab attached through the page session: let go of there, never shown
    const nested = filter.fromUpstream({ method: 'Target.attachedToTarget', sessionId: 'S', params: { sessionId: 'X', targetInfo: theirs, waitingForDebugger: true } });
    assert.equal(nested.client, undefined);
    assert.deepEqual(nested.upstream.map((message) => [message.method, message.sessionId]), [['Runtime.runIfWaitingForDebugger', 'X'], ['Target.detachFromTarget', 'S']]);
    assert.ok(filter.fromClient({ id: 6, method: 'Runtime.evaluate', sessionId: 'X', params: {} }).client?.error);
    assert.equal(filter.fromUpstream({ method: 'Target.targetCreated', sessionId: 'S', params: { targetInfo: theirs } }).client, undefined);
    for (const method of ['Browser.crash', 'Browser.crashGpuProcess']) assert.ok(filter.fromClient({ id: 7, method, params: {} }).client?.error, method);
  });

  it('refuses reading or changing the kept accounts’ cookies', () => {
    const filter = new SharedCdpFilter('s1', new SharedTabs());
    filter.fromUpstream(attached('S', 't', created(filter)));
    const refused = (message: CdpMessage) => !filter.fromClient(message).upstream;
    assert.ok(refused({ id: 1, method: 'Network.getCookies', sessionId: 'S', params: { urls: ['https://accounts.google.com'] } }));
    assert.ok(refused({ id: 2, method: 'Storage.clearDataForStorageKey', params: { storageKey: 'https://accounts.google.com/', storageTypes: 'all' } }));
    assert.ok(refused({ id: 3, method: 'Network.deleteCookies', sessionId: 'S', params: { name: 'SID', domain: '.google.com' } }));
    assert.ok(refused({ id: 4, method: 'Storage.setCookies', params: { cookies: [{ name: 'SID', value: '', domain: '.google.com', path: '/' }] } }));
    assert.ok(refused({ id: 5, method: 'Network.setCookie', sessionId: 'S', params: { name: 'SID', value: '', url: 'https://accounts.google.com/' } }));
    assert.ok(!refused({ id: 6, method: 'Storage.setCookies', params: { cookies: [{ name: 'qa', value: '1', domain: '127.0.0.1', path: '/' }] } }));
    assert.ok(!refused({ id: 7, method: 'Network.deleteCookies', sessionId: 'S', params: { name: 'qa', url: 'http://127.0.0.1:8766/' } }));
  });

  it('reaches the storage of the sites its own tabs visited only, never a kept site’s nor another owner’s', () => {
    const tabs = new SharedTabs();
    const filter = new SharedCdpFilter('s1', tabs);
    const url = created(filter);
    filter.fromUpstream(attached('S', 't', url));
    tabs.visit('t', 'https://shop.example/cart');
    tabs.visit('t', 'https://accounts.google.com/');
    tabs.visitAs('s2', 'https://bank.example/');
    const refused = (message: CdpMessage) => !filter.fromClient(message).upstream;
    assert.ok(!refused({ id: 1, method: 'DOMStorage.getDOMStorageItems', sessionId: 'S', params: { storageId: { securityOrigin: 'https://shop.example', isLocalStorage: true } } }));
    assert.ok(!refused({ id: 2, method: 'IndexedDB.requestDatabaseNames', sessionId: 'S', params: { storageKey: 'https://shop.example/' } }));
    assert.ok(!refused({ id: 3, method: 'DOMStorage.enable', sessionId: 'S', params: {} }), 'naming no site');
    assert.ok(refused({ id: 4, method: 'DOMStorage.getDOMStorageItems', sessionId: 'S', params: { storageId: { storageKey: 'https://accounts.google.com/', isLocalStorage: true } } }), 'a kept site');
    assert.ok(refused({ id: 5, method: 'IndexedDB.requestData', sessionId: 'S', params: { securityOrigin: 'https://bank.example', databaseName: 'db', objectStoreName: 'o', indexName: '', skipCount: 0, pageSize: 10 } }), 'another owner’s site');
    assert.ok(refused({ id: 6, method: 'CacheStorage.requestEntries', sessionId: 'S', params: { cacheId: 'https://bank.example/|v1', skipCount: 0, pageSize: 10 } }));
    assert.ok(refused({ id: 7, method: 'Storage.getUsageAndQuota', params: { origin: 'https://www.youtube.com' } }));
    assert.ok(refused({ id: 8, method: 'Storage.getStorageKey', params: { storageKey: 'chrome-extension://abc/' } }), 'no web origin');
    assert.ok(refused({ id: 9, method: 'Storage.getSharedStorageEntries', params: { ownerOrigin: 'https://bank.example' } }), 'named in another field');
    assert.ok(refused({ id: 10, method: 'Storage.runBounceTrackingMitigations', params: {} }), 'naming no site, and not one of those that reach none');
    assert.ok(!refused({ id: 11, method: 'Storage.getStorageKey', sessionId: 'S', params: { frameId: 'f' } }), 'its own frame’s key');
  });

  it('attaches only in flat mode, where every message goes through the filter', () => {
    const filter = new SharedCdpFilter('s1', new SharedTabs());
    filter.fromUpstream(attached('S', 't', created(filter)));
    const refused = (message: CdpMessage) => !filter.fromClient(message).upstream;
    assert.ok(refused({ id: 1, method: 'Target.sendMessageToTarget', params: { sessionId: 'S', message: '{"id":1,"method":"Storage.getCookies"}' } }));
    assert.ok(refused({ id: 2, method: 'Target.setAutoAttach', params: { autoAttach: true, waitForDebuggerOnStart: false, flatten: false } }));
    assert.ok(!refused({ id: 3, method: 'Target.setAutoAttach', params: { autoAttach: true, waitForDebuggerOnStart: false, flatten: true } }));
  });

  it('passes the network events on without the cookies they carry', () => {
    const filter = new SharedCdpFilter('s1', new SharedTabs());
    filter.fromUpstream(attached('S', 't', created(filter)));
    const sent = filter.fromUpstream({
      method: 'Network.requestWillBeSentExtraInfo', sessionId: 'S',
      params: { requestId: 'r1', headers: { Cookie: 'SID=secret', Accept: '*/*' }, associatedCookies: [{ blockedReasons: [], cookie: { name: 'SID', value: 'secret', domain: '.google.com' } }] },
    }).client;
    assert.deepEqual(sent?.params, { requestId: 'r1', headers: { Accept: '*/*' }, associatedCookies: [] });
    const answered = filter.fromUpstream({
      method: 'Network.responseReceivedExtraInfo', sessionId: 'S',
      params: { requestId: 'r1', headers: { 'set-cookie': 'SID=secret; HttpOnly', 'content-type': 'text/html' }, headersText: 'HTTP/1.1 200 OK\r\nSet-Cookie: SID=secret\r\nContent-Type: text/html\r\n', blockedCookies: [] },
    }).client;
    assert.ok(!JSON.stringify(answered).includes('secret'));
    assert.equal(asJson(answered?.params).headersText, 'HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n');
    const paused = filter.fromUpstream({ method: 'Fetch.requestPaused', sessionId: 'S', params: { requestId: 'f1', request: { url: 'https://a.example/', headers: { cookie: 'a=1' } }, responseHeaders: [{ name: 'Set-Cookie', value: 'b=2' }, { name: 'Content-Length', value: '0' }] } }).client;
    assert.deepEqual(asJson(paused?.params).responseHeaders, [{ name: 'Content-Length', value: '0' }]);
    assert.deepEqual(asJson(asJson(paused?.params).request).headers, {});
    const other = { method: 'Page.frameNavigated', sessionId: 'S', params: { frame: { id: 'f' } } };
    assert.equal(filter.fromUpstream(other).client, other);
  });

  it('refuses changing the cookies of a site the user keeps, as Google’s', () => {
    const filter = new SharedCdpFilter('s1', new SharedTabs(() => ['example.org']));
    filter.fromUpstream(attached('S', 't', created(filter)));
    const refused = (message: CdpMessage) => !filter.fromClient(message).upstream;
    assert.ok(refused({ id: 1, method: 'Network.setCookie', sessionId: 'S', params: { name: '_oauth2_proxy', value: 'x', url: 'https://sso.example.org/' } }));
    assert.ok(refused({ id: 2, method: 'Network.deleteCookies', sessionId: 'S', params: { name: '_oauth2_proxy', domain: '.example.org' } }));
    assert.ok(refused({ id: 3, method: 'Storage.setCookies', params: { cookies: [{ name: 'SID', value: '', domain: '.google.com', path: '/' }] } }));
    assert.ok(!refused({ id: 4, method: 'Storage.setCookies', params: { cookies: [{ name: 'qa', value: '1', domain: 'staging.example.com', path: '/' }] } }));
  });

  it('keeps the owners apart where Chrome has one setting for all, and lets no tab crash the browser', () => {
    const filter = new SharedCdpFilter('s1', new SharedTabs());
    filter.fromUpstream(attached('S', 't', created(filter)));
    const refused = (message: CdpMessage) => !filter.fromClient(message).upstream;
    // a context of its own has none of the logins, and would be another owner's to dispose of
    for (const method of ['Target.createBrowserContext', 'Target.disposeBrowserContext', 'Browser.grantPermissions', 'Browser.resetPermissions', 'Browser.setPermission']) {
      assert.ok(refused({ id: 1, method, params: {} }), method);
    }
    assert.ok(refused({ id: 2, method: 'Page.crash', sessionId: 'S', params: {} }));
    for (const url of ['chrome://inducebrowsercrashforrealz', 'chrome://settings', 'file:///etc/hosts', 'devtools://devtools/bundled/inspector.html']) {
      assert.ok(refused({ id: 3, method: 'Page.navigate', sessionId: 'S', params: { url } }), url);
    }
    assert.ok(!refused({ id: 4, method: 'Page.navigate', sessionId: 'S', params: { url: 'https://tagmanager.google.com/' } }));
    // every owner's Playwright sets the one download folder at connect: answered here, downloads stay refused
    assert.deepEqual(filter.fromClient({ id: 5, method: 'Browser.setDownloadBehavior', params: { behavior: 'allowAndName', downloadPath: '/tmp/a', eventsEnabled: true } }), { client: { id: 5, result: {} } });
    assert.deepEqual(filter.fromClient({ id: 6, method: 'Page.setDownloadBehavior', sessionId: 'S', params: { behavior: 'allow', downloadPath: '/tmp/a' } }), { client: { id: 6, result: {}, sessionId: 'S' } });
  });

  it('lists only the owner’s targets', () => {
    const tabs = new SharedTabs();
    const filter = new SharedCdpFilter('s1', tabs);
    const owned = { targetId: 't', type: 'page', url: created(filter) };
    const other = { targetId: 'o', type: 'page', url: 'https://example.com/' };
    assert.ok(filter.fromClient({ id: 7, method: 'Target.getTargets', params: {} }).upstream);
    assert.deepEqual(filter.fromUpstream({ id: 7, result: { targetInfos: [owned, other] } }).client, { id: 7, result: { targetInfos: [owned] } });
  });
});

/** A fake Chrome, and Open Space's end of a relay to it that a test client connects to. */
async function relayed(onCommand: (chrome: WebSocket, message: CdpMessage) => void) {
  const chrome = new WebSocketServer({ port: 0, host: '127.0.0.1' });
  chrome.on('connection', (socket) => socket.on('message', (data) => onCommand(socket, JSON.parse(String(data)))));
  await new Promise((resolve) => chrome.once('listening', resolve));
  const relay = new WebSocketServer({ port: 0, host: '127.0.0.1' });
  relay.on('connection', (socket) => relaySharedCdp(socket, `ws://127.0.0.1:${(chrome.address() as AddressInfo).port}`, 's1', new SharedTabs()));
  await new Promise((resolve) => relay.once('listening', resolve));
  const client = new WebSocket(`ws://127.0.0.1:${(relay.address() as AddressInfo).port}`);
  const received: CdpMessage[] = [];
  client.on('message', (data) => received.push(JSON.parse(String(data))));
  await new Promise((resolve) => client.once('open', resolve));
  const stop = () => { client.close(); relay.close(); chrome.close(); };
  return { chrome, client, received, stop };
}
const until = async (check: () => boolean) => { for (let tries = 0; tries < 100 && !check(); tries++) await new Promise((resolve) => setTimeout(resolve, 10)); };

describe('the relay to the shared browser', () => {
  it('relays an owned tab', async () => {
    const { client, received, stop } = await relayed((chrome, message) => {
      if (message.method !== 'Target.createTarget') return;
      const url = asJson(message.params).url;
      chrome.send(JSON.stringify(attached('S', 't', String(url))));
      chrome.send(JSON.stringify({ id: message.id, result: { targetId: 't' } }));
    });
    client.send(JSON.stringify({ id: 1, method: 'Target.createTarget', params: { url: 'about:blank' } }));
    await until(() => received.length === 2);
    assert.match(String(asJson(asJson(received[0].params).targetInfo).url), /#os-/);
    assert.deepEqual(received[1], { id: 1, result: { targetId: 't' } });
    stop();
  });

  it('relays nothing for a client gone while the shared Chrome started', async () => {
    const chrome = new WebSocketServer({ port: 0, host: '127.0.0.1' });
    await new Promise((resolve) => chrome.once('listening', resolve));
    const relay = new WebSocketServer({ port: 0, host: '127.0.0.1' });
    const accepted = new Promise<WebSocket>((resolve) => relay.once('connection', resolve));
    await new Promise((resolve) => relay.once('listening', resolve));
    const client = new WebSocket(`ws://127.0.0.1:${(relay.address() as AddressInfo).port}`);
    const socket = await accepted;
    await new Promise((resolve) => client.once('open', resolve));
    const gone = new Promise((resolve) => socket.once('close', resolve));
    client.close();
    await gone;
    assert.equal(relaySharedCdp(socket, `ws://127.0.0.1:${(chrome.address() as AddressInfo).port}`, 's1', new SharedTabs()), false);
    await new Promise((resolve) => setTimeout(resolve, 50));
    assert.equal(chrome.clients.size, 0, 'no connection to Chrome left open');
    relay.close();
    chrome.close();
  });

  it('closes the client when Chrome goes', async () => {
    const { chrome, client, stop } = await relayed(() => {});
    const closed = new Promise((resolve) => client.once('close', resolve));
    await until(() => chrome.clients.size === 1);
    for (const socket of chrome.clients) socket.terminate();
    await closed;
    stop();
  });
});

describe('the sites left to clear', () => {
  it('outlive Atrium: kept in a file, read back whole, nothing from a missing or broken one', async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'open-space-sites-'));
    const file = path.join(folder, 'sites.json');
    assert.deepEqual(await readSites(file), []);
    await writeSites(file, ['staging.example.org', 'app.example.com']);
    assert.deepEqual(await readSites(file), ['staging.example.org', 'app.example.com']);
    writeFileSync(file, '{not json');
    assert.deepEqual(await readSites(file), []);
    rmSync(folder, { recursive: true, force: true, maxRetries: 10 });
  });
});
