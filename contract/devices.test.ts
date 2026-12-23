// A phone, linked through a stand-in for Tailscale, and what it may and may not send once linked.
import assert from 'node:assert/strict';
import { generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import { verificationCode } from '../shared/devices.ts';
import type { ClientMessage, ServerMessage } from '../shared/protocol.ts';
import { type Page, type Server, start, until } from './harness.ts';

const LIMIT = { timeout: 90_000 };
const NAME = 'box.tail0000.ts.net';
/** What a phone's browser sends through `tailscale serve`, which keeps the computer's tailnet name as the Host. */
const FROM_PHONE = { host: NAME, origin: `https://${NAME}` };
const FORBIDDEN = 'Not allowed from a linked device.';
const HIDDEN = 'made-up-token-in-a-command';
const COMMAND = process.env.ATRIUM_SERVER_CMD || 'node server/index.ts';
// On a Mac the server cannot even run a real Tailscale, whatever it looks for: this computer's tailnet is never touched.
const GUARDED = process.platform === 'darwin' ? `sandbox-exec -p '(version 1)(allow default)(deny process-exec (regex #"/[Tt]ailscale$"))' ${COMMAND}` : COMMAND;

const json = (file: string) => JSON.parse(readFileSync(file, 'utf8')) as Record<string, unknown>;
const devicesWith = (page: Page, state: object, from = 0) => page.wait('devices', { state }, from).then((message) => message.state);

/** A server that finds the stand-in as its Tailscale, and a page of the computer with a session on its folder. */
async function opened(t: TestContext, settings: object = {}) {
  const server = await start(t, {
    command: GUARDED,
    env: { OFFICE_TAILSCALE: path.join(import.meta.dirname, 'fake-tailscale.ts') },
    prepare: ({ office, work }) => {
      const file = path.join(office, 'settings.json');
      writeFileSync(file, JSON.stringify({ ...json(file), ...settings }));
      writeFileSync(path.join(work, 'notes.txt'), 'one\n');
    },
  });
  const desktop = await server.connect();
  const from = desktop.send({ t: 'create', options: { cwd: server.work, name: 'Alpha' } });
  const { id } = (await desktop.wait('session', { session: { name: 'Alpha' } }, from)).session;
  return { server, desktop, id };
}

async function preferences(desktop: Page, changes: object) {
  const from = desktop.send({ t: 'preferences', preferences: changes });
  await desktop.wait('preferences', {}, from);
}

/** Waits for the computer's page to be told the phone's access is ready. */
const accessReady = (desktop: Page, from = 0) => devicesWith(desktop, { access: { tailscale: { state: 'ready', address: `https://${NAME}` } } }, from);

async function accessOn(desktop: Page) {
  await accessReady(desktop, desktop.send({ t: 'preferences', preferences: { phoneAccess: true } }));
}

interface Answer { status: number; body: Record<string, unknown>; cookies: string[] }

/** A request of the phone, as `tailscale serve` hands it on to the loopback port. */
function post(server: Server, at: string, body: object, headers: Record<string, string> = {}) {
  const text = JSON.stringify(body);
  return new Promise<Answer>((resolve, reject) => {
    const request = http.request({
      host: '127.0.0.1', port: server.port, path: at, method: 'POST', signal: AbortSignal.timeout(30_000),
      headers: { ...FROM_PHONE, 'content-type': 'application/json', 'content-length': Buffer.byteLength(text), ...headers },
    }, (response) => {
      let answer = '';
      response.on('data', (chunk: Buffer) => { answer += chunk.toString(); });
      response.on('end', () => resolve({ status: response.statusCode!, body: (answer.startsWith('{') ? JSON.parse(answer) : {}) as Record<string, unknown>, cookies: response.headers['set-cookie'] ?? [] }));
    });
    request.on('error', reject);
    request.end(text);
  });
}

/** The key pair a phone's browser keeps. */
function phoneKey() {
  const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  return { publicKey: publicKey.export({ format: 'jwk' }), proof: (nonce: string) => `${nonce}.${sign('sha256', Buffer.from(nonce), { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64url')}` };
}

/** The phone scans the QR code the computer shows: its request, and what both screens then show. */
async function scan(server: Server, desktop: Page, name: string) {
  let from = desktop.send({ t: 'deviceOffer', via: 'tailscale', kind: 'mobile' });
  const { pairing } = await devicesWith(desktop, { pairing: { kind: 'mobile' } }, from);
  const offer = /^https:\/\/([^/]+)\/link#([\w-]+)\.([\w-]+)$/.exec(pairing!.url);
  assert.ok(offer, pairing!.url);
  const [, host, offerId, code] = offer;
  assert.equal(host, NAME);
  const key = phoneKey();
  const nonce = randomBytes(16).toString('base64url');
  from = desktop.messages.length;
  const asked = await post(server, '/link', { id: offerId, code, nonce, name, publicKey: key.publicKey });
  assert.equal(asked.status, 200);
  const shown = await devicesWith(desktop, { pairing: { request: { name } } }, from);
  assert.equal(shown.pairing!.request!.code, await verificationCode(code, nonce), 'the computer shows the digits the phone shows');
  const claim = () => post(server, '/link/claim', { requestId: asked.body.requestId, code });
  return { key, claim, requestId: shown.pairing!.request!.id };
}

/** The computer says yes, and its page has it before the phone asks again. */
async function allow(desktop: Page, requestId: string) {
  const from = desktop.send({ t: 'deviceDecide', requestId, allow: true });
  await devicesWith(desktop, { pairing: { request: { approved: true } } }, from);
}

/** The cookie an answer gave the phone, and the flags that keep it where it belongs. */
function deviceCookie({ cookies }: Answer) {
  const cookie = cookies.find((each) => each.startsWith('os_device='));
  assert.ok(cookie, cookies.join());
  for (const flag of ['HttpOnly', 'Secure', 'SameSite=Strict']) assert.ok(cookie.includes(flag), `${flag} in ${cookie}`);
  return cookie.split(';')[0]!;
}

/** The phone's page connecting: the server's nonce, signed with its key, then the WebSocket. */
async function connectPhone(server: Server, cookie: string, key: ReturnType<typeof phoneKey>) {
  const { status, body } = await post(server, '/device/challenge', {}, { cookie });
  assert.equal(status, 200);
  const as = { headers: { ...FROM_PHONE, cookie }, query: `?proof=${key.proof(body.nonce as string)}` };
  return { page: await server.connect(as), as };
}

async function linked(server: Server, desktop: Page) {
  const { key, claim, requestId } = await scan(server, desktop, 'Pocket');
  await allow(desktop, requestId);
  const answer = await claim();
  assert.equal(answer.status, 200);
  const cookie = deviceCookie(answer);
  return { cookie, key, ...await connectPhone(server, cookie, key) };
}

test('the phone access serves the computer under its tailnet name, and stops when switched off', LIMIT, async (t) => {
  const { server, desktop } = await opened(t);
  await accessOn(desktop);
  const served = () => json(path.join(server.home, 'served.json'));
  assert.deepEqual(served(), { 443: `http://127.0.0.1:${server.port}`, 8443: `http://127.0.0.1:${server.modsPort}` });
  const from = desktop.send({ t: 'preferences', preferences: { phoneAccess: false } });
  await devicesWith(desktop, { access: { tailscale: { state: 'off' } } }, from);
  await until('the address to be served no more', 30, () => Object.keys(served()).length === 0);
  assert.equal((await post(server, '/device/challenge', {})).status, 403, 'the tailnet name is refused from now on');
});

test('a phone is linked from the QR code once the computer says yes, and stays linked across a restart', LIMIT, async (t) => {
  const { server, desktop } = await opened(t);
  await accessOn(desktop);
  const { key, claim, requestId } = await scan(server, desktop, 'Pocket');
  assert.equal((await claim()).status, 202, 'nothing before the computer answers');
  await allow(desktop, requestId);
  const answer = await claim();
  assert.equal(answer.status, 200);
  const cookie = deviceCookie(answer);
  const [device] = (await devicesWith(desktop, { devices: { 0: { name: 'Pocket' } } })).devices;
  assert.deepEqual([device.kind, device.via], ['mobile', 'tailscale']);
  const file = path.join(server.office, 'devices.json');
  assert.ok(!readFileSync(file, 'utf8').includes(cookie.split('.')[1]!), 'the token itself is not kept');
  if (process.platform !== 'win32') assert.equal(statSync(file).mode & 0o077, 0, 'nobody else reads the devices');

  const { page, as } = await connectPhone(server, cookie, key);
  assert.deepEqual([(await page.wait('hello')).device?.id, page.messages[0].t], [device.id, 'hello']);
  await assert.rejects(server.connect(as), /403/, 'a proof is good once');
  await assert.rejects(server.connect({ headers: as.headers }), /403/, 'the cookie alone is not enough');
  await assert.rejects(server.connect({ headers: as.headers, query: `?proof=${phoneKey().proof('x'.repeat(43))}` }), /403/);

  await server.restart();
  // the computer's page is told once the phone's address is served again
  await accessReady(await server.connect());
  const after = await connectPhone(server, cookie, key);
  await after.page.wait('hello');
  const back = await server.connect();
  const mark = after.page.messages.length;
  back.send({ t: 'deviceRevoke', id: device.id });
  await assert.rejects(after.page.wait('hello', {}, mark), /closed before/, 'its connection is cut at once');
  assert.equal((await post(server, '/device/challenge', {}, { cookie })).status, 401);
});

test('a phone the computer refuses is not linked, and neither is a wrong code', LIMIT, async (t) => {
  const { server, desktop } = await opened(t);
  await accessOn(desktop);
  const { claim, requestId } = await scan(server, desktop, 'Stranger');
  const from = desktop.send({ t: 'deviceDecide', requestId, allow: false });
  await devicesWith(desktop, { pairing: null, devices: { length: 0 } }, from);
  const answer = await claim();
  assert.deepEqual([answer.status, answer.body.reason, answer.cookies], [403, 'refused', []]);

  const offered = desktop.send({ t: 'deviceOffer', via: 'tailscale', kind: 'mobile' });
  const { pairing } = await devicesWith(desktop, { pairing: { kind: 'mobile' } }, offered);
  const offerId = pairing!.url.split('#')[1]!.split('.')[0];
  const wrong = await post(server, '/link', { id: offerId, code: 'x'.repeat(43), nonce: 'y'.repeat(22), name: 'Stranger', publicKey: phoneKey().publicKey });
  assert.deepEqual([wrong.status, wrong.body.reason], [403, 'refused']);
});

test('without the QR code, only a device of the computer\'s own Tailscale account is linked, and only when trusted', LIMIT, async (t) => {
  const { server, desktop } = await opened(t);
  await accessOn(desktop);
  const link = (login: string) => post(server, '/link/tailscale', { name: 'Tablet', publicKey: phoneKey().publicKey }, { 'tailscale-user-login': login });
  assert.equal((await link('dev@example.com')).status, 403, 'off by default');
  await preferences(desktop, { tailscaleTrust: true });
  assert.equal((await link('other@example.com')).status, 403);
  const answer = await link('dev@example.com');
  assert.equal(answer.status, 200);
  deviceCookie(answer);
  const fresh = await server.connect();
  assert.deepEqual((await devicesWith(fresh, {})).devices.map((device) => [device.name, device.kind]), [['Tablet', 'mobile']]);
});

/** Sends what the phone may not, and checks it is told so. */
async function refused(phone: Page, message: ClientMessage) {
  const from = phone.send(message);
  const toast = await phone.wait('toast', {}, from);
  assert.deepEqual([toast.kind, toast.text], ['error', FORBIDDEN], JSON.stringify(message));
}

test('a phone follows and drives the sessions, and is told nothing of what the computer keeps', LIMIT, async (t) => {
  const agents = [{ id: 'custom', name: 'Mine', command: `TOKEN=${HIDDEN} not-a-program`, on: false, model: '' }];
  const { server, desktop, id } = await opened(t, { agents });
  await accessOn(desktop);
  const { page: phone } = await linked(server, desktop);
  const hello = await phone.wait('hello');
  assert.deepEqual(hello.sessions.map((session) => session.id), [id]);
  assert.deepEqual(Object.keys(hello.claude).sort(), ['found', 'version']);

  let from = phone.send({ t: 'send', sessionId: id, text: 'ask permission' });
  const { ev } = await phone.wait('ev', { sessionId: id, ev: { k: 'ask' } }, from);
  await phone.wait('ev', { sessionId: id, ev: { k: 'state', state: 'perm' } }, from);
  from = phone.send({ t: 'answer', sessionId: id, requestId: (ev as { requestId: string }).requestId, decision: 'allow' });
  await phone.wait('ev', { sessionId: id, ev: { k: 'say', text: 'allowed: echo hello' } }, from);
  from = phone.send({ t: 'rename', sessionId: id, name: 'From the couch' });
  await desktop.wait('session', { session: { id, name: 'From the couch' } });
  from = phone.send({ t: 'create', options: { cwd: server.work, name: 'Beta' } });
  await phone.wait('session', { session: { name: 'Beta' } }, from);
  // the notes are on by default
  from = phone.send({ t: 'notes' });
  await phone.wait('notes', {}, from);

  const never: ServerMessage['t'][] = ['accounts', 'devices', 'places', 'keys', 'terminalTabs', 'forges', 'logs', 'agentRoles', 'modStore'];
  assert.deepEqual(phone.messages.map((message) => message.t).filter((type) => never.includes(type)), []);
  assert.ok(!JSON.stringify(phone.messages).includes(HIDDEN), 'not the command of an added agent');
  assert.ok(JSON.stringify(desktop.messages).includes(HIDDEN));
});

test('what a phone may not send is refused and changes nothing', LIMIT, async (t) => {
  const { server, desktop, id } = await opened(t);
  await accessOn(desktop);
  const { page: phone } = await linked(server, desktop);
  const settings = () => readFileSync(path.join(server.office, 'settings.json'), 'utf8');
  const before = settings();
  const full = { notes: true, files: true, branches: true, triggers: true, preferences: true, full: true };
  const messages: ClientMessage[] = [
    { t: 'preferences', preferences: { timestamps: true } },
    { t: 'preferences', preferences: { devicePermissions: full } },
    { t: 'addAccount', name: 'Phone' },
    { t: 'deviceOffer', via: 'tailscale', kind: 'mobile' },
    { t: 'deviceRevokeAll' },
    { t: 'externalMcp', enabled: true },
    { t: 'createMod', text: 'a mod from the phone' },
    { t: 'listFolder', sessionId: id, folder: '' },
    { t: 'readFile', sessionId: id, path: 'notes.txt' },
    { t: 'writeFile', sessionId: id, path: 'notes.txt', text: 'two\n', version: '0000000000000000' },
    { t: 'fileAction', sessionId: id, action: { kind: 'newFile', folder: '', name: 'planted' } },
    { t: 'shell', sessionId: id, command: 'touch ran' },
    { t: 'branch', sessionId: id, action: 'discard' },
    { t: 'forget', sessionId: id, branch: 'discard' },
    { t: 'create', options: { cwd: server.work, trust: 'folder' } },
  ];
  for (const message of messages) await refused(phone, message);
  assert.equal(settings(), before);
  assert.equal(readFileSync(path.join(server.work, 'notes.txt'), 'utf8'), 'one\n');
  assert.ok(!existsSync(path.join(server.work, 'planted')) && !existsSync(path.join(server.work, 'ran')));
  assert.ok(!existsSync(path.join(server.office, 'mcp-key')));
  const after = await server.connect();
  const hello = await after.wait('hello');
  assert.deepEqual(hello.sessions.map((session) => session.id), [id]);
  assert.deepEqual(hello.mods, []);
  assert.deepEqual((await after.wait('accounts')).accounts.map((account) => account.id), ['']);
  assert.equal((await devicesWith(after, {})).devices.length, 1);
});

test('a permission the computer gives a phone opens that and no more, and never the permissions themselves', LIMIT, async (t) => {
  const { server, desktop, id } = await opened(t);
  await accessOn(desktop);
  const { page: phone, cookie, key } = await linked(server, desktop);
  const permissions = { notes: true, files: true, branches: false, triggers: false, preferences: false, full: false };
  let from = phone.messages.length;
  await preferences(desktop, { devicePermissions: permissions });
  const { scope } = await phone.wait('deviceScope', {}, from);
  assert.ok(scope.messages.includes('readFile') && !scope.messages.includes('writeFile'));
  from = phone.send({ t: 'readFile', sessionId: id, path: 'notes.txt' });
  assert.equal((await phone.wait('file', {}, from)).file.text, 'one\n');
  await refused(phone, { t: 'writeFile', sessionId: id, path: 'notes.txt', text: 'two\n', version: '0000000000000000' });

  // full access: its page starts over, and may do what the computer does
  from = phone.messages.length;
  await preferences(desktop, { devicePermissions: { ...permissions, full: true } });
  await assert.rejects(phone.wait('hello', {}, from), /closed before/);
  const { page: again } = await connectPhone(server, cookie, key);
  from = again.send({ t: 'preferences', preferences: { timestamps: true } });
  await again.wait('preferences', { preferences: { timestamps: true } }, from);
  await refused(again, { t: 'preferences', preferences: { devicePermissions: permissions } });
  await refused(again, { t: 'deviceOffer', via: 'tailscale', kind: 'computer' });
  await refused(again, { t: 'machineRetry', id: 'abcdefgh' });
});
