import assert from 'node:assert/strict';
import { createECDH, createPublicKey, verify } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import type { PermissionPrompt, SessionInfo } from '../shared/protocol.ts';
import { deniable, DESK_ACTIVE_MS, encryptPayload, type PageState, parsePushSubscription, PUSH_DEBOUNCE_MS, PUSH_RETRY_MS, pushEndpoint, pushPayload, pushRecipients, PushSender, readOrCreateVapidKeys, sendPush, vapidJwt, type PushSubscription } from './push.ts';

/** RFC 8291 §5 and Appendix A: the receiver's keys, the sender's private key, the salt, and the message they make. */
const RFC = {
  plaintext: 'When I grow up, I want to be a watermelon',
  uaPublic: 'BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4',
  auth: 'BTBZMqHH6r4Tts7J_aSIgg',
  asPrivate: 'yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw',
  salt: 'DGv6ra1nlYgDCS1FRnbzlw',
  body: 'DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN',
};
const subscription: PushSubscription = { endpoint: 'https://fcm.googleapis.com/fcm/send/abc', p256dh: RFC.uaPublic, auth: RFC.auth };

const folder = mkdtempSync(path.join(os.tmpdir(), 'office-push-'));
after(() => rmSync(folder, { recursive: true, force: true, maxRetries: 10 }));
const keysFile = path.join(folder, 'push-vapid.json');

const ask = (prompt: Partial<PermissionPrompt> = {}): PermissionPrompt => ({ requestId: 'r1', who: 'chef', tool: 'Bash', detail: 'npm test', canAlways: true, ...prompt });
const session = (changes: Partial<SessionInfo> = {}) => ({ id: 's1', name: 'api-refactor', state: 'perm', permissions: [ask()], lastMessage: '', ...changes }) as SessionInfo;

describe('the encryption of a push message', () => {
  it('gives the RFC 8291 example byte for byte', () => {
    const sender = createECDH('prime256v1');
    sender.setPrivateKey(Buffer.from(RFC.asPrivate, 'base64url'));
    const body = encryptPayload(Buffer.from(RFC.plaintext), { p256dh: RFC.uaPublic, auth: RFC.auth }, Buffer.from(RFC.salt, 'base64url'), sender);
    assert.equal(body.toString('base64url'), RFC.body);
  });
});

describe('the VAPID keys', () => {
  it('sign a JWT for the push service’s origin, under 24 h, that their public key verifies', () => {
    const keys = readOrCreateVapidKeys(keysFile);
    const now = 1_800_000_000_000;
    const [header = '', claims = '', signature = ''] = vapidJwt(keys, 'https://fcm.googleapis.com', now).split('.');
    const point = Buffer.from(keys.publicKey, 'base64url');
    const key = createPublicKey({ key: { kty: 'EC', crv: 'P-256', x: point.subarray(1, 33).toString('base64url'), y: point.subarray(33).toString('base64url') }, format: 'jwk' });
    assert.ok(verify('sha256', Buffer.from(`${header}.${claims}`), { key, dsaEncoding: 'ieee-p1363' }, Buffer.from(signature, 'base64url')));
    assert.deepEqual(JSON.parse(Buffer.from(header, 'base64url').toString()), { typ: 'JWT', alg: 'ES256' });
    const { aud, exp, sub } = JSON.parse(Buffer.from(claims, 'base64url').toString()) as { aud: string; exp: number; sub: string };
    assert.equal(aud, 'https://fcm.googleapis.com');
    assert.ok(exp > now / 1000 && exp <= now / 1000 + 24 * 3600);
    assert.match(sub, /^(mailto|https):/);
  });

  it('are made once: the next start reads the same, so the phones’ subscriptions stay good', () => {
    assert.equal(readOrCreateVapidKeys(keysFile).publicKey, readOrCreateVapidKeys(keysFile).publicKey);
  });
});

describe('the push services Atrium calls', () => {
  it('are the allowlist’s, over https on their own port, and nothing that looks like them', () => {
    for (const address of ['https://fcm.googleapis.com/fcm/send/x', 'https://updates.push.services.mozilla.com/wpush/v2/x', 'https://web.push.apple.com/QH', 'https://wns2-par02p.notify.windows.com/w/?token=x', 'https://fcm.googleapis.com:443/x']) {
      assert.ok(pushEndpoint(address), address);
    }
    for (const address of [
      'http://fcm.googleapis.com/x', 'https://fcm.googleapis.com:8443/x', 'https://user:pass@fcm.googleapis.com/x', 'https://fcm.googleapis.com.evil.example/x',
      'https://evil.fcm.googleapis.com/x', 'https://push.apple.com/x', 'https://notpush.apple.com/x', 'https://web.push.apple.com.evil.example/x', 'https://fcm.googleapis.com./x',
      'https://127.0.0.1/x', 'https://localhost/x', 'https://fcm.googleapis.com/x#y', `https://fcm.googleapis.com/${'x'.repeat(2100)}`, 'fcm.googleapis.com/x',
    ]) {
      assert.equal(pushEndpoint(address), null, address);
    }
  });

  it('take a subscription only with a key on the curve and a 16-byte secret', () => {
    const keys = { p256dh: RFC.uaPublic, auth: RFC.auth };
    assert.deepEqual(parsePushSubscription({ endpoint: subscription.endpoint, keys }), subscription);
    assert.equal(parsePushSubscription({ endpoint: subscription.endpoint, keys: { ...keys, p256dh: `BA${RFC.uaPublic.slice(2)}` } }), null, 'not a point of P-256');
    assert.equal(parsePushSubscription({ endpoint: subscription.endpoint, keys: { ...keys, auth: 'AAAA' } }), null);
    assert.equal(parsePushSubscription({ endpoint: 'https://example.com/push', keys }), null);
  });

  it('are checked again at send: a stored address outside the allowlist is never called, and no redirect is followed', async () => {
    const keys = readOrCreateVapidKeys(keysFile);
    const calls: RequestInit[] = [];
    const fetcher = async (_url: string, init: RequestInit) => { calls.push(init); return new Response(null, { status: 201 }); };
    const outcome = await sendPush({ ...subscription, endpoint: 'https://attacker.example/x' }, pushPayload(session(), 'permission', 'name'), keys, { urgent: true, now: Date.now() }, fetcher);
    assert.equal(outcome.kind, 'refused');
    assert.equal(calls.length, 0);
    assert.equal((await sendPush(subscription, pushPayload(session(), 'permission', 'name'), keys, { urgent: true, now: Date.now() }, fetcher)).kind, 'sent');
    assert.equal(calls[0]?.redirect, 'manual');
  });
});

describe('who gets a notification', () => {
  const now = 10_000_000;
  it('nobody while a page of this computer is in front and was touched in the last 2 minutes', () => {
    assert.deepEqual(pushRecipients(['a', 'b'], [{ deviceId: null, active: true, inputAt: now - 1000 }], now), []);
    assert.deepEqual(pushRecipients(['a', 'b'], [{ deviceId: null, active: true, inputAt: now - DESK_ACTIVE_MS - 1 }], now), ['a', 'b'], 'in front, but nobody touched it');
    assert.deepEqual(pushRecipients(['a', 'b'], [{ deviceId: null, active: false, inputAt: now }], now), ['a', 'b'], 'touched, then left for another window');
  });

  it('every subscribed device but one that has Atrium in front', () => {
    assert.deepEqual(pushRecipients(['a', 'b'], [{ deviceId: 'a', active: true, inputAt: 0 }, { deviceId: 'b', active: false, inputAt: 0 }], now), ['b']);
  });
});

describe('what a notification says', () => {
  const asking = session({ permissions: [ask({ tool: 'Bash', detail: `npm test ${'x'.repeat(300)}` })] });

  it('discreet: nothing of the session', () => {
    const { title, body } = pushPayload(asking, 'permission', 'discreet');
    assert.ok(!`${title} ${body}`.includes('api-refactor') && !`${title} ${body}`.includes('npm'));
  });

  it('name: which session, not what it does', () => {
    const { title, body } = pushPayload(asking, 'permission', 'name');
    assert.ok(`${title} ${body}`.includes('api-refactor'));
    assert.ok(!`${title} ${body}`.includes('npm'));
  });

  it('full: the tool and a short line of it, bounded', () => {
    const { body } = pushPayload(asking, 'permission', 'full');
    assert.ok(body.includes('Bash') && body.includes('npm test'));
    assert.ok(body.length <= 120);
  });

  it('full: not the input of a tool whose input may hold anything', () => {
    const { body } = pushPayload(session({ permissions: [ask({ tool: 'mcp__notes__save', detail: '{"content": "my diary"}' })] }), 'permission', 'full');
    assert.ok(!body.includes('diary'));
  });

  it('carries the request "Refuser" answers for a permission only, never for a question', () => {
    assert.equal(pushPayload(asking, 'permission', 'discreet').requestId, 'r1');
    const question = session({ permissions: [ask({ questions: [{ question: 'Which?', header: 'Which', options: [], multiSelect: false }] })] });
    assert.equal(pushPayload(question, 'question', 'full').requestId, undefined);
    // a machine's permission is answered in the page only
    assert.equal(pushPayload({ ...asking, machine: 'abcdefgh' }, 'permission', 'full').requestId, undefined);
  });

  it('may be refused only while its request waits and is a yes or no', () => {
    assert.equal(deniable(asking, 'r1'), true);
    assert.equal(deniable(session({ permissions: [] }), 'r1'), false, 'answered meanwhile');
    assert.equal(deniable(session({ permissions: [ask({ questions: [{ question: 'Which?', header: 'Which', options: [], multiSelect: false }] })] }), 'r1'), false);
    assert.equal(deniable(undefined, 'r1'), false);
  });
});

describe('sending to the subscribed phones', () => {
  function sender(status: number) {
    let calls: RequestInit[] = [];
    let called = () => {};
    let dropped = (_gone: string) => {};
    const push = new PushSender({
      keys: () => readOrCreateVapidKeys(keysFile),
      targets: () => [{ deviceId: 'd1', subscription }],
      pages: () => [],
      session: () => session(),
      detail: () => 'name',
      drop: (deviceId, endpoint) => dropped(`${deviceId} ${endpoint}`),
      log: () => {},
      fetcher: async (_url, init) => { calls = [...calls, init]; called(); return new Response(null, { status }); },
    });
    return { push, calls: () => calls, sent: () => new Promise<void>((resolve) => { called = resolve; }), dropped: () => new Promise<string>((resolve) => { dropped = resolve; }) };
  }

  it('makes one notification of a burst of one session’s events, the last one', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const { push, calls, sent } = sender(201);
    const done = sent();
    push.attention('finished', session());
    push.attention('permission', session());
    t.mock.timers.tick(PUSH_DEBOUNCE_MS);
    await done;
    assert.equal(calls().length, 1);
    assert.equal(new Headers(calls()[0]?.headers).get('Urgency'), 'high', 'the permission, not the end of the turn');
  });

  it('sends Claude’s limit question once, urgent, opening its first session', async () => {
    const { push, calls, sent } = sender(201);
    const done = sent();
    push.limitQuestion({ id: 'q1', account: '', direction: 'away', resetsAt: null, sessions: ['s1', 's2'] }, { title: 'Claude a atteint sa limite', body: '2 sessions arrêtées.' });
    await done;
    assert.equal(calls().length, 1);
    assert.equal(new Headers(calls()[0]?.headers).get('Urgency'), 'high');
  });

  it('drops a subscription its push service no longer knows', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const { push, dropped } = sender(410);
    const gone = dropped();
    push.attention('permission', session());
    t.mock.timers.tick(PUSH_DEBOUNCE_MS);
    assert.equal(await gone, `d1 ${subscription.endpoint}`);
  });
});

describe('a notification that did not reach a phone', () => {
  function phones(statuses: number[], pages: PageState[] = [], answer: string | null = null) {
    const calls: string[] = [];
    const dropped: string[] = [];
    let current = session();
    const shown = { pages };
    const push = new PushSender({
      keys: () => readOrCreateVapidKeys(keysFile),
      targets: () => [{ deviceId: 'd1', subscription }],
      pages: () => shown.pages,
      session: () => current,
      detail: () => 'name',
      drop: (deviceId) => dropped.push(deviceId),
      log: () => {},
      fetcher: async (_url, init) => { calls.push(String(new Headers(init.headers).get('Urgency'))); return new Response(answer, { status: statuses[calls.length - 1] ?? 201 }); },
    });
    return { push, calls, dropped, shown, waitsNoMore: () => { current = session({ state: 'wait', permissions: [] }); } };
  }
  const settled = () => new Promise((resolve) => setImmediate(resolve));

  it('drops a subscription its push service refuses for another key (403), never for a wrong clock or no given cause', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const droppedAfter = async (answer: string | null) => {
      const { push, dropped } = phones([403, 403, 403, 403], [], answer);
      push.attention('permission', session());
      t.mock.timers.tick(PUSH_DEBOUNCE_MS);
      for (let turn = 0; turn < 6; turn += 1) await settled();
      return dropped;
    };
    for (const answer of ['{"reason":"VapidPkHashMismatch"}', 'the VAPID credentials in the authorization header do not correspond to the credentials used to create the subscriptions.']) assert.deepEqual(await droppedAfter(answer), ['d1'], answer);
    for (const answer of ['{"reason":"BadJwtToken"}', '{"reason":"ExpiredJwtToken"}', null]) assert.deepEqual(await droppedAfter(answer), [], String(answer));
  });

  it('sends a permission again while it waits, after a failure', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const { push, calls, waitsNoMore } = phones([503, 503, 201]);
    push.attention('permission', session());
    t.mock.timers.tick(PUSH_DEBOUNCE_MS);
    await settled();
    await settled();
    assert.equal(calls.length, 1);
    t.mock.timers.tick(PUSH_RETRY_MS[0]!);
    await settled();
    await settled();
    assert.equal(calls.length, 2);
    waitsNoMore();
    t.mock.timers.tick(PUSH_RETRY_MS[1]!);
    await settled();
    assert.equal(calls.length, 2, 'answered meanwhile: not sent again');
  });

  it('goes to a phone that had Atrium in front once that page is gone, if it still waits', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const { push, calls, shown } = phones([], [{ deviceId: 'd1', active: true, inputAt: 0 }]);
    push.attention('permission', session());
    t.mock.timers.tick(PUSH_DEBOUNCE_MS);
    await settled();
    assert.equal(calls.length, 0);
    push.pageMoved('d1', true, true);
    await settled();
    assert.equal(calls.length, 0, 'still in front');
    shown.pages = [{ deviceId: 'd1', active: false, inputAt: 0 }];
    push.pageMoved('d1', true, false);
    await settled();
    await settled();
    assert.equal(calls.length, 1);
    shown.pages = [];
    push.pageMoved('d1', false, false);
    push.pageGone('d1');
    await settled();
    assert.equal(calls.length, 1, 'once');
  });

});
