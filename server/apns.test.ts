import assert from 'node:assert/strict';
import { generateKeyPairSync, verify } from 'node:crypto';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { connect, createServer, type ServerHttp2Session, type ServerHttp2Stream } from 'node:http2';
import type { AddressInfo } from 'node:net';
import { after, describe, it } from 'node:test';
import type { PushPayload } from '../shared/push.ts';
import type { PermissionPrompt, SessionInfo } from '../shared/protocol.ts';
import { APNS_HOSTS, apnsBody, apnsJwt, ApnsTokens, http2Transport, parseApnsRegistration, readApnsConfig, sendApns, type ApnsConfig, type ApnsTransport } from './apns.ts';
import { st } from './i18n/index.ts';
import { Devices } from './devices.ts';
import { parseClientMessage } from './messages.ts';
import { PUSH_DEBOUNCE_MS, PushSender } from './push.ts';

const folder = mkdtempSync(path.join(os.tmpdir(), 'office-apns-'));
after(() => rmSync(folder, { recursive: true, force: true, maxRetries: 10 }));

const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' });
const pem = privateKey.export({ type: 'pkcs8', format: 'pem' }).toString();
const config: ApnsConfig = { keyId: 'ABC123DEFG', teamId: 'TEAM123456', topic: 'app.openspace.mobile', key: privateKey };
const token = 'a'.repeat(64);
const payload: PushPayload = { sessionId: 's1', kind: 'permission', requestId: 'r1', title: 'api-refactor attend', body: 'Bash : npm test', labels: { allow: 'Autoriser', deny: 'Refuser', denied: 'Refusé' } };

describe('the native app\'s registration', () => {
  it('takes a hex token of a plausible length and the sandbox flag, nothing else', () => {
    assert.deepEqual(parseApnsRegistration({ token: token.toUpperCase(), sandbox: false }), { token, sandbox: false });
    assert.equal(parseApnsRegistration({ token: 'zz'.repeat(32), sandbox: false }), null);
    assert.equal(parseApnsRegistration({ token: 'ab', sandbox: false }), null);
    assert.equal(parseApnsRegistration({ token }), null);
    assert.deepEqual(parseClientMessage({ t: 'apnsRegister', token, sandbox: true, extra: 1 }), { t: 'apnsRegister', token, sandbox: true });
    assert.equal(parseClientMessage({ t: 'apnsRegister', token: '../x', sandbox: true }), null);
  });

  it('is kept with the device, dropped when Apple no longer knows it, unless it changed meanwhile', () => {
    const file = path.join(folder, 'devices.json');
    const devices = new Devices({ file });
    const { x, y } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' }).publicKey.export({ format: 'jwk' });
    assert.equal(devices.linkTrusted('iPhone', { kty: 'EC', crv: 'P-256', x: x!, y: y! }, 'tailscale').kind, 'linked');
    const id = devices.list()[0]!.id;
    assert.ok(devices.setApns(id, { token, sandbox: false }));
    assert.equal(devices.pushOn(id), true);
    assert.deepEqual(new Devices({ file }).apnsTargets(), [{ deviceId: id, registration: { token, sandbox: false } }]);
    devices.dropApns(id, 'b'.repeat(64));
    assert.equal(devices.apnsTargets().length, 1);
    devices.dropApns(id, token);
    assert.deepEqual(devices.apnsTargets(), []);
    assert.equal(devices.pushOn(id), false);
  });
});

describe('the APNs settings', () => {
  it('are read from the file, and none when it is missing or wrong', () => {
    const file = path.join(folder, 'apns.json');
    assert.equal(readApnsConfig(file), null);
    writeFileSync(file, JSON.stringify({ keyId: 'ABC123DEFG', teamId: 'TEAM123456', topic: 'app.openspace.mobile', key: pem }));
    assert.equal(readApnsConfig(file)?.topic, 'app.openspace.mobile');
    writeFileSync(file, JSON.stringify({ keyId: 'abc', teamId: 'TEAM123456', topic: 'app.openspace.mobile', key: pem }));
    assert.equal(readApnsConfig(file), null);
    writeFileSync(file, JSON.stringify({ keyId: 'ABC123DEFG', teamId: 'TEAM123456', topic: 'app.openspace.mobile', key: 'not a key' }));
    assert.equal(readApnsConfig(file), null);
  });

  it('sign the provider token Apple checks (ES256, the key id, the team)', () => {
    const jwt = apnsJwt(config, 1_700_000_000);
    const [head, body, signature] = jwt.split('.');
    assert.deepEqual(JSON.parse(Buffer.from(head!, 'base64url').toString()), { alg: 'ES256', kid: 'ABC123DEFG' });
    assert.deepEqual(JSON.parse(Buffer.from(body!, 'base64url').toString()), { iss: 'TEAM123456', iat: 1_700_000_000 });
    assert.ok(verify('sha256', Buffer.from(`${head}.${body}`), { key: publicKey, dsaEncoding: 'ieee-p1363' }, Buffer.from(signature!, 'base64url')));
  });

  it('make the provider token again only once it is 40 minutes old', () => {
    const tokens = new ApnsTokens();
    const first = tokens.token(config, 0);
    assert.equal(tokens.token(config, 39 * 60_000), first);
    assert.notEqual(tokens.token(config, 40 * 60_000), first);
  });
});

describe('one notification to Apple', () => {
  const transport = (status: number, reason?: string) => {
    const calls: { host: string; path: string; headers: Record<string, string>; body: string }[] = [];
    const send: ApnsTransport = async (host, request) => { calls.push({ host, ...request }); return { status, ...(reason ? { reason } : {}) }; };
    return { send, calls };
  };

  it('goes to the host of the build, time-sensitive with the "Refuser" category for a permission', async () => {
    const { send, calls } = transport(200);
    assert.deepEqual(await sendApns({ token, sandbox: false }, payload, config, 'jwt', 0, send), { kind: 'sent', status: 200 });
    await sendApns({ token, sandbox: true }, { ...payload, kind: 'finished', requestId: undefined }, config, 'jwt', 0, send);
    assert.deepEqual(calls.map((call) => call.host), [APNS_HOSTS.production, APNS_HOSTS.sandbox]);
    assert.equal(calls[0]?.path, `/3/device/${token}`);
    assert.equal(calls[0]?.headers.authorization, 'bearer jwt');
    assert.equal(calls[0]?.headers['apns-topic'], 'app.openspace.mobile');
    assert.equal(calls[0]?.headers['apns-priority'], '10');
    assert.equal(calls[1]?.headers['apns-priority'], '5');
    assert.ok(calls[0]!.headers['apns-collapse-id']!.length <= 64);
    assert.deepEqual(JSON.parse(calls[0]!.body), apnsBody(payload));
    assert.deepEqual(apnsBody(payload).aps, { alert: { title: payload.title, body: payload.body }, sound: 'default', 'thread-id': 's1', category: 'permission', 'interruption-level': 'time-sensitive' });
    assert.equal(JSON.parse(calls[1]!.body).aps.category, undefined);
    assert.deepEqual(apnsBody(payload).body, { sessionId: 's1', kind: 'permission', requestId: 'r1' });
  });

  it('tells a token Apple no longer knows from any other failure', async () => {
    assert.equal((await sendApns({ token, sandbox: false }, payload, config, 'jwt', 0, transport(410).send)).kind, 'gone');
    assert.equal((await sendApns({ token, sandbox: false }, payload, config, 'jwt', 0, transport(400, 'BadDeviceToken').send)).kind, 'gone');
    assert.equal((await sendApns({ token, sandbox: false }, payload, config, 'jwt', 0, transport(403, 'ExpiredProviderToken').send)).kind, 'failed');
    assert.equal((await sendApns({ token, sandbox: false }, payload, config, 'jwt', 0, async () => { throw new Error('offline'); })).kind, 'failed');
  });
});

describe('the notifier to the native app', () => {
  const ask: PermissionPrompt = { requestId: 'r1', who: 'chef', tool: 'Bash', detail: 'npm test', canAlways: true };
  const session = { id: 's1', name: 'api-refactor', state: 'perm', permissions: [ask], lastMessage: '' } as unknown as SessionInfo;

  function notifier(apns: ApnsConfig | null, active = false) {
    let calls = 0;
    let dropped: string[] = [];
    let called: () => void = () => {};
    const push = new PushSender({
      keys: () => { throw new Error('no web push here'); },
      targets: () => [],
      pages: () => (active ? [{ deviceId: 'd1', active: true, inputAt: 0 }] : []),
      session: () => session,
      detail: () => 'full',
      drop: () => {},
      log: () => {},
      apns: {
        config: () => apns,
        targets: () => [{ deviceId: 'd1', registration: { token, sandbox: false } }],
        drop: (deviceId, gone) => { dropped = [...dropped, `${deviceId} ${gone}`]; },
        transport: async () => { calls += 1; called(); return { status: 410 }; },
      },
    });
    return { push, calls: () => calls, dropped: () => dropped, sent: () => new Promise<void>((resolve) => { called = resolve; }) };
  }

  it('sends nothing to Apple without the settings, nor to a phone that has the app in front', (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const without = notifier(null);
    without.push.attention('permission', session);
    t.mock.timers.tick(PUSH_DEBOUNCE_MS);
    assert.equal(without.calls(), 0);
    const inFront = notifier(config, true);
    inFront.push.attention('permission', session);
    t.mock.timers.tick(PUSH_DEBOUNCE_MS);
    assert.equal(inFront.calls(), 0);
  });

  it('tells the native app nothing of a finished turn', (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const { push, calls } = notifier(config);
    push.attention('finished', { ...session, state: 'wait', permissions: [] } as SessionInfo);
    t.mock.timers.tick(PUSH_DEBOUNCE_MS);
    assert.equal(calls(), 0);
  });

  it('sends to the registered phone and drops a token Apple no longer knows', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const { push, calls, dropped, sent } = notifier(config);
    const done = sent();
    push.attention('permission', session);
    t.mock.timers.tick(PUSH_DEBOUNCE_MS);
    await done;
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(calls(), 1);
    assert.deepEqual(dropped(), [`d1 ${token}`]);
  });
});

describe('the native app after a change or a failure', () => {
  it('makes the provider token again at once for another key', () => {
    const tokens = new ApnsTokens();
    const first = tokens.token(config, 1_800_000_000_000);
    const other = { ...config, keyId: 'ZYX987WVUT', key: generateKeyPairSync('ec', { namedCurve: 'prime256v1' }).privateKey };
    const second = tokens.token(other, 1_800_000_060_000);
    assert.notEqual(second, first);
    assert.equal(JSON.parse(Buffer.from(second.split('.')[0]!, 'base64url').toString()).kid, 'ZYX987WVUT');
  });

  it('keeps every token when Apple says they are for another app: the bundle id is wrong, not the phones', async () => {
    const refused: ApnsTransport = async () => ({ status: 400, reason: 'DeviceTokenNotForTopic' });
    assert.equal((await sendApns({ token, sandbox: false }, { title: 't', body: 'b', sessionId: 's1', kind: 'permission', labels: { allow: 'a', deny: 'd', denied: 'x' } }, config, 'jwt', 0, refused)).kind, 'failed');
  });

  it('opens a new connection after a request that got no answer', async () => {
    const server = createServer();
    let connections = 0;
    let streams = 0;
    const open = new Set<ServerHttp2Session>();
    server.on('session', (session: ServerHttp2Session) => { connections += 1; open.add(session); });
    server.on('stream', (stream: ServerHttp2Stream) => {
      streams += 1;
      if (streams === 1) return;
      stream.respond({ ':status': 200 });
      stream.end();
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    const { port } = server.address() as AddressInfo;
    const send = http2Transport(() => connect(`http://127.0.0.1:${port}`), 1000);
    try {
      await assert.rejects(send(APNS_HOSTS.production, { path: `/3/device/${token}`, headers: {}, body: '{}' }), /timeout/);
      assert.deepEqual(await send(APNS_HOSTS.production, { path: `/3/device/${token}`, headers: {}, body: '{}' }), { status: 200 });
      assert.equal(connections, 2);
    } finally {
      for (const session of open) session.destroy();
      await new Promise((resolve) => server.close(resolve));
    }
  });

  it('tells the phones a pipeline notice at the detail level of the settings', async () => {
    const bodies: { aps: { alert: { title: string; body: string } } }[] = [];
    const notices = (detail: 'discreet' | 'name' | 'full') => new PushSender({
      keys: () => { throw new Error('no web push here'); }, targets: () => [], pages: () => [], session: () => undefined, detail: () => detail, drop: () => {}, log: () => {},
      apns: {
        config: () => config, targets: () => [{ deviceId: 'd1', registration: { token, sandbox: false } }], drop: () => {},
        transport: async (_host, request) => { bodies.push(JSON.parse(request.body)); return { status: 200 }; },
      },
    });
    for (const detail of ['discreet', 'name', 'full'] as const) notices(detail).notice('Release', 'Tester: KO, the logs say why', 's1', 'error', 'Tester: KO');
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(bodies.map((body) => [body.aps.alert.title, body.aps.alert.body]), [['Atrium', st.push.discreet], ['Release', 'Tester: KO'], ['Release', 'Tester: KO, the logs say why']]);
  });
});
