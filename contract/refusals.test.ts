// What the server refuses over HTTP: another name than its own, another origin, no cookie or a wrong one, a wrong key, a
// path that leaves its folder, a body too large, an address that is none. Each refusal is paired with what is let in
// when nothing else than that is wrong, so that none passes because the address simply answers nothing.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import type { ModInfo } from '../shared/mods.ts';
import { DEFAULT_TRIGGER } from '../shared/triggers.ts';
import { type Server, start } from './harness.ts';
import { type Answer, ask, head, keysOf, raw, session, SPY, upgrade } from './requests.ts';

const LIMIT = { timeout: 90_000 };
const sha256 = (content: string) => createHash('sha256').update(content).digest('hex');

/** What no refused request may ever show. */
const KEPT_IN = 'what is kept in the folder';
const OUTSIDE = 'what lies outside the folder';

const PICTURE = `${sha256(KEPT_IN)}.png`;
const LINKED_OUT = `${sha256('a link')}.png`;
const UPLOADED = `${sha256(KEPT_IN).slice(0, 16)}/kept.txt`;
const WALLPAPER = `${sha256(KEPT_IN).slice(0, 16)}.png`;
const BUNDLE = JSON.stringify({
  page: `${sha256(KEPT_IN)}.html`,
  files: { 'kept.png': PICTURE, 'out.png': LINKED_OUT, 'named.png': '../secret', 'mcp.png': '../mcp-key' },
});
const PAGE = `/pages/${sha256(BUNDLE)}`;

/** A server holding one of everything, with a session, and a way out of each folder for whoever follows links. */
async function full(t: TestContext) {
  const server = await start(t, {
    env: { CLAUDE_BIN: SPY },
    prepare: ({ office, work }) => {
      const outside = path.join(office, 'outside.png');
      writeFileSync(outside, OUTSIDE);
      for (const sub of ['attachments', 'wallpapers', `uploads/${sha256(KEPT_IN).slice(0, 16)}`, 'sounds', 'mods/hello', 'mods/other', 'mobile-updates/assets']) mkdirSync(path.join(office, sub), { recursive: true });
      writeFileSync(path.join(office, 'attachments', PICTURE), KEPT_IN);
      writeFileSync(path.join(office, 'attachments', `${sha256(KEPT_IN)}.html`), KEPT_IN);
      writeFileSync(path.join(office, 'attachments', `${sha256(BUNDLE)}.bundle`), BUNDLE);
      symlinkSync(outside, path.join(office, 'attachments', LINKED_OUT));
      writeFileSync(path.join(office, 'uploads', UPLOADED), KEPT_IN);
      writeFileSync(path.join(office, 'wallpapers', WALLPAPER), KEPT_IN);
      writeFileSync(path.join(office, 'sounds', 'error.wav'), KEPT_IN);
      symlinkSync(outside, path.join(office, 'sounds', 'out.wav'));
      for (const mod of ['hello', 'other']) {
        writeFileSync(path.join(office, 'mods', mod, 'mod.json'), JSON.stringify({ name: mod }));
        writeFileSync(path.join(office, 'mods', mod, 'index.html'), KEPT_IN);
      }
      symlinkSync(outside, path.join(office, 'mods', 'hello', 'out.png'));
      writeFileSync(path.join(work, 'kept.png'), KEPT_IN);
      symlinkSync(outside, path.join(work, 'out.png'));
    },
  });
  const page = await server.connect();
  const id = await session(server, page);
  return { server, page, id };
}

const secretOf = (server: Server) => readFileSync(path.join(server.office, 'secret'), 'utf8').trim();
const ownOf = (server: Server) => ({ cookie: server.cookie, origin: `http://127.0.0.1:${server.port}` });

/** Nothing of a refused answer: no cookie given, nothing of a file or of the secret. */
function silent(server: Server, answer: Answer, what: string) {
  assert.equal(answer.headers['set-cookie'], undefined, what);
  for (const hidden of [KEPT_IN, OUTSIDE, secretOf(server)]) assert.ok(!answer.text.includes(hidden), `${what} shows ${hidden}`);
}

/** What a browser holding the cookie is given, and nobody else. */
const behindCookie = (id: string) => [`/attachments/${PICTURE}`, `/uploads/${UPLOADED}`, `/files/${id}/kept.png`, `/wallpapers/${WALLPAPER}`, '/sw.js', '/manifest.webmanifest'];

test('a request under another name than this computer is refused, whatever it holds', LIMIT, async (t) => {
  const { server, id } = await full(t);
  const paths = [
    '/', '/index.html', '/pair', `/pair?secret=${secretOf(server)}`, '/link', '/link/claim', '/device/challenge', '/upload', '/transcribe', ...behindCookie(id), `${PAGE}/kept.png`, '/sounds/error.wav',
    '/mobile-updates/manifest', `/secrets/${id}/x/list`, '/mcp/external/x', `/computer/${id}/view`, `/browser/${id}/view`, '/machines/abc/files',
  ];
  const { port } = server;
  for (const host of ['evil.example', `evil.example:${port}`, `127.0.0.1.evil.example:${port}`, '127.0.0.1', `127.0.0.1:${port + 1}`, `0.0.0.0:${port}`, `[::1]:${port}`, `hello.localhost:${port}`]) {
    for (const target of paths) {
      const answer = await ask(port, target, { headers: { host, ...ownOf(server) } });
      assert.deepEqual([answer.status, answer.text], [403, 'Forbidden host.'], `${host}${target}`);
      silent(server, answer, `${host}${target}`);
    }
    assert.equal((await upgrade(port, '/ws', { ...ownOf(server), host })).status, 403, host);
  }
  assert.equal((await upgrade(port, '/ws', ownOf(server))).status, 101);
  for (const target of behindCookie(id)) assert.equal((await ask(port, target, { headers: ownOf(server) })).status, 200, target);
});

test('a page of another origin, or none, writes nothing and opens no connection', LIMIT, async (t) => {
  const server = await start(t);
  const { port, cookie } = server;
  const folder = path.join(server.office, 'uploads');
  const uploads = () => (existsSync(folder) ? readdirSync(folder) : []);
  for (const origin of [undefined, 'null', 'http://evil.example', `https://127.0.0.1:${port}`, `http://127.0.0.1:${port + 1}`, `http://127.0.0.1:${port}.evil.example`]) {
    const headers = origin === undefined ? { cookie } : { cookie, origin };
    const sent = await ask(port, '/upload?name=x', { method: 'POST', headers, body: 'x' });
    assert.equal(sent.status, 403, `upload from ${origin}`);
    assert.equal((await ask(port, '/transcribe?locale=en', { method: 'POST', headers, body: 'x' })).status, 403, `transcribe from ${origin}`);
    assert.equal((await upgrade(port, '/ws', headers)).status, 403, `ws from ${origin}`);
  }
  assert.deepEqual(uploads(), [], 'nothing was kept');
  for (const origin of [`http://127.0.0.1:${port}`, `http://localhost:${port}`]) {
    assert.equal((await ask(port, '/upload?name=x', { method: 'POST', headers: { cookie, origin }, body: 'x' })).status, 200, origin);
    assert.equal((await upgrade(port, '/ws', { cookie, origin })).status, 101, origin);
  }
  assert.equal(uploads().length, 1);
});

test('an address a key opens is not open to a page, not even its own', LIMIT, async (t) => {
  const { server, page } = await full(t);
  const { mcp, secrets } = await keysOf(server);
  const from = page.send({ t: 'saveTrigger', trigger: { ...DEFAULT_TRIGGER, name: 'Hook', cwd: server.work, prompt: 'x', kind: 'webhook', cron: '', remote: false, enabled: true } });
  const { state } = await page.wait('triggers', { state: { triggers: [{ name: 'Hook' }] } }, from);
  const hook = `/hooks/${state.triggers[0].id}/${state.triggers[0].token}`;
  const initialize = JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'x', version: '1' } } });
  const opened = [[mcp, initialize, 200], [`${secrets}/list`, '', 200], [hook, '{}', 202]] as const;
  for (const [target, body, status] of opened) {
    for (const origin of [`http://127.0.0.1:${server.port}`, 'http://evil.example', 'null']) {
      const refused = await ask(server.port, target, { method: 'POST', headers: { origin, cookie: server.cookie }, body });
      assert.deepEqual([refused.status, refused.text], [404, ''], `${target} from ${origin}`);
    }
    assert.equal((await ask(server.port, target, { method: 'POST', body })).status, status, target);
  }
});

test('without the cookie, or with another, nothing kept is given', LIMIT, async (t) => {
  const { server, id } = await full(t);
  const { port } = server;
  const secret = secretOf(server);
  const wrong: (string | undefined)[] = [
    undefined, '', 'poste_session=', `poste_session=${'A'.repeat(secret.length)}`, `poste_session=${secret.slice(0, -1)}`, `poste_session=${secret}x`,
    `poste_session_x=${secret}`, `os_device=${secret}`, `os_device=abc.${secret}`, secret,
  ];
  const refused: [string, number, string?][] = [
    ['/pair', 401], ...behindCookie(id).map((target): [string, number] => [target, 401]), ['/machines/abc/files', 401], [`/browser/${id}/view`, 401], [`/computer/${id}/view`, 401],
    ['/upload?name=x', 403, 'POST'], ['/transcribe?locale=en', 403, 'POST'],
  ];
  for (const cookie of wrong) {
    const headers = { origin: `http://127.0.0.1:${port}`, ...(cookie === undefined ? {} : { cookie }) };
    for (const [target, status, method] of refused) {
      const answer = await ask(port, target, { method, headers, body: method ? 'x' : undefined });
      assert.equal(answer.status, status, `${target} with ${cookie}`);
      silent(server, answer, `${target} with ${cookie}`);
    }
    assert.equal((await upgrade(port, '/ws', headers)).status, 403, `ws with ${cookie}`);
  }
  // the machine asked for is none
  assert.equal((await ask(port, '/machines/abc/files', { headers: ownOf(server) })).status, 404);
});

test('a wrong secret or key opens nothing', LIMIT, async (t) => {
  const { server, page, id } = await full(t);
  const { port, modsPort } = server;
  const secret = secretOf(server);
  for (const given of ['', 'x', 'A'.repeat(secret.length), secret.slice(0, -1), `${secret}x`]) {
    const answer = await ask(port, `/pair?secret=${given}`);
    assert.deepEqual([answer.status, answer.text], [403, 'Invalid authorisation link.'], given);
    silent(server, answer, given);
  }

  const { mcp, secrets } = await keysOf(server);
  const changed = (value: string) => `${value.slice(0, -1)}${value.endsWith('0') ? '1' : '0'}`;
  const [, , , secretsKey] = secrets.split('/');
  const [, , , mcpKey] = mcp.split('/');
  const nothing = async (target: string, method: string, at = port, headers = {}) => {
    const answer = await ask(at, target, { method, headers: { cookie: server.cookie, ...headers }, body: method === 'POST' ? '{}' : undefined });
    assert.deepEqual([answer.status, answer.text], [404, ''], target);
  };
  await nothing(`/secrets/${id}/${changed(secretsKey)}/list`, 'POST');
  await nothing(`/secrets/${id}/${mcpKey}/list`, 'POST');
  await nothing(`/secrets/other/${secretsKey}/list`, 'POST');
  await nothing(`${secrets}/list/more`, 'POST');
  await nothing(`/mcp/${id}/${changed(mcpKey)}`, 'POST');
  await nothing(`/mcp/${id}/${secretsKey}`, 'POST');
  await nothing(`/mcp/other/${mcpKey}`, 'POST');
  await nothing(`${mcp}/more`, 'POST');
  // the access for other programs is off, and there is no bot
  await nothing(`/mcp/external/${mcpKey}`, 'POST');
  await nothing(`/mcp/messenger/abc/${mcpKey}`, 'POST');
  await nothing(`/browser/${id}/cdp/${changed(mcpKey)}/json/version`, 'GET');
  await nothing(`/browser/${id}/shared/${changed(mcpKey)}/json/version`, 'GET');
  await nothing(`/computer/${id}/${changed(mcpKey)}`, 'POST');
  assert.equal((await upgrade(port, `/browser/${id}/cdp/wrong/devtools`, {})).status, 403);
  assert.equal((await upgrade(port, `/browser/${id}/shared/wrong/devtools`, {})).status, 403);

  const from = page.send({ t: 'saveTrigger', trigger: { ...DEFAULT_TRIGGER, name: 'Hook', cwd: server.work, prompt: 'x', kind: 'webhook', cron: '', remote: false } });
  const { state } = await page.wait('triggers', { state: { triggers: [{ name: 'Hook' }] } }, from);
  const [trigger] = state.triggers;
  const sessions = async () => (await (await server.connect()).wait('hello')).sessions.length;
  const before = await sessions();
  for (const at of [port, server.hooksPort]) {
    for (const target of [`/hooks/${trigger.id}/${changed(trigger.token)}`, `/hooks/${changed(trigger.id)}/${trigger.token}`, `/hooks/${trigger.id}`, `/hooks/${trigger.id}/${trigger.token}/more`]) {
      await nothing(target, 'POST', at);
    }
  }
  assert.equal(await sessions(), before);

  const { mods } = await (await server.connect()).wait('hello');
  const url = (name: string) => new URL((mods as ModInfo[]).find((mod) => mod.id === name)!.url);
  const [hello, other] = [url('hello'), url('other')];
  const [, , helloKey] = hello.pathname.split('/');
  assert.equal((await ask(modsPort, `${hello.pathname}index.html`, { headers: { host: hello.host } })).text, KEPT_IN);
  for (const [target, host] of [
    [`/mods/${changed(helloKey)}/hello/index.html`, hello.host],
    // one mod's key, or name, does not open another's files
    [`/mods/${helloKey}/other/index.html`, other.host], [`${other.pathname}index.html`, hello.host], [`${hello.pathname}index.html`, other.host],
    [`${hello.pathname}index.html`, `127.0.0.1:${modsPort}`], [`${hello.pathname}index.html`, `hello.localhost:${port}`], [`${hello.pathname}index.html`, 'hello.evil.example'],
    ['/mod-kit/kit.js', `127.0.0.1:${modsPort}`], ['/', hello.host], ['/pair', hello.host],
  ]) {
    await nothing(target, 'GET', modsPort, { host });
  }
});

test("a phone's pairing has no door under this computer's names", LIMIT, async (t) => {
  const server = await start(t);
  const key = { kty: 'EC', crv: 'P-256', x: 'A'.repeat(43), y: 'A'.repeat(43) };
  const body = JSON.stringify({ name: 'Phone', publicKey: key, secret: 'x', requestId: 'x', code: 'x', proof: 'x', sessionId: 'x', subscription: null });
  for (const target of ['/link', '/link/computer', '/link/claim', '/link/tailscale', '/device/challenge', '/device/deny', '/device/allow', '/device/push', '/device/other']) {
    const headers = { ...ownOf(server), 'content-type': 'application/json', 'tailscale-user-login': 'someone@example.com' };
    const answer = await ask(server.port, target, { method: 'POST', headers, body });
    assert.deepEqual([head(answer), answer.text], [{ status: 404 }, ''], target);
  }
  assert.ok(!existsSync(path.join(server.office, 'devices.json')));
});

test('a path never leaves its folder', LIMIT, async (t) => {
  const { server, id } = await full(t);
  const { port } = server;
  const get = (target: string) => ask(port, target, { headers: ownOf(server) });
  // what each folder does hold is given, so that a refusal below is the path's
  for (const target of [`/attachments/${PICTURE}`, `/uploads/${UPLOADED}`, `/files/${id}/kept.png`, `${PAGE}/kept.png`, '/sounds/error.wav']) {
    assert.equal((await get(target)).text, KEPT_IN, target);
  }
  const up = ['..%2f', '..%2F..%2F', '..%2F..%2F..%2F', '%2e%2e%2f', '..%5c', '%252e%252e%252f'];
  const starts = ['/attachments/', '/uploads/', '/wallpapers/', `/uploads/${sha256(KEPT_IN).slice(0, 16)}/`, `/files/${id}/`, `${PAGE}/`, '/sounds/', '/mobile-updates/assets/'];
  for (const folder of starts) {
    for (const way of up) {
      for (const file of ['secret', 'outside.png', 'mcp-key']) {
        const answer = await get(`${folder}${way}${file}`);
        assert.equal(answer.status, 404, `${folder}${way}${file}`);
        silent(server, answer, `${folder}${way}${file}`);
      }
    }
  }
  // a link leading out, or a bundle naming a file that is none of its own
  for (const target of [`/attachments/${LINKED_OUT}`, `/files/${id}/out.png`, `${PAGE}/out.png`, `${PAGE}/named.png`, `${PAGE}/mcp.png`, '/sounds/out.wav', `/files/${id}/%2Fetc%2Fhosts.png`, `/uploads/${sha256(KEPT_IN).slice(0, 16)}/..`]) {
    const answer = await get(target);
    assert.equal(answer.status, 404, target);
    silent(server, answer, target);
  }
  // the page's own folder: an address that leaves it is one more address of the app, the page itself
  const shell = (await get('/')).text;
  for (const target of ['/..%2Fpackage.json', '/assets/..%2F..%2Fpackage.json', '/%2e%2e%2fpackage.json', '/..%2F..%2F..%2F..%2F..%2F..%2Fetc%2Fhosts']) {
    assert.deepEqual([(await get(target)).status, (await get(target)).text], [200, shell], target);
  }
  // dot segments written plainly are resolved first: the address they end at is what is asked
  const climbed = await get('/attachments/../../secret');
  assert.deepEqual([climbed.status, climbed.text], [200, shell]);

  const { mods } = await (await server.connect()).wait('hello');
  const url = new URL((mods as ModInfo[]).find((mod) => mod.id === 'hello')!.url);
  for (const target of [`${url.pathname}out.png`, `${url.pathname}..%2F..%2Fsecret`, `${url.pathname}..%2Fother%2Findex.html`, '/mod-kit/..%2Findex.html', '/mod-kit/..%2F..%2Fpackage.json']) {
    const answer = await ask(server.modsPort, target, { headers: { host: url.host } });
    assert.deepEqual([answer.status, answer.text], [404, ''], target);
  }
});

test('a body too large is refused and nothing is made of it', LIMIT, async (t) => {
  const { server, page } = await full(t);
  const { port } = server;
  const { mcp, secrets } = await keysOf(server);
  const from = page.send({ t: 'saveTrigger', trigger: { ...DEFAULT_TRIGGER, name: 'Hook', cwd: server.work, prompt: 'x', kind: 'webhook', cron: '', remote: false } });
  const { state } = await page.wait('triggers', { state: { triggers: [{ name: 'Hook' }] } }, from);
  const hook = `/hooks/${state.triggers[0].id}/${state.triggers[0].token}`;
  const kept = () => [readdirSync(path.join(server.office, 'uploads')), readdirSync(path.join(server.office, 'attachments'))];
  const before = kept();

  const own = ownOf(server);
  // said too big: answered without a byte of it being sent
  for (const [target, most] of [['/upload?name=x', 200 * 1024 * 1024], ['/transcribe?locale=en', 25 * 1024 * 1024], [hook, 64 * 1024]] as const) {
    // a webhook comes from no page
    const answer = await ask(port, target, { method: 'POST', headers: { ...(target === hook ? {} : own), 'content-length': String(most + 1) } });
    assert.equal(answer.status, 413, target);
  }
  // an upload says its size first
  assert.equal((await ask(port, '/upload?name=x', { method: 'POST', headers: { ...own, 'transfer-encoding': 'chunked' }, body: 'x' })).status, 413);
  // not said: counted as it comes
  for (const [target, most, at] of [[hook, 64 * 1024, port], [hook, 64 * 1024, server.hooksPort], [mcp, 256 * 1024, port], [`${secrets}/list`, 128 * 1024, port]] as const) {
    const answer = await ask(at, target, { method: 'POST', headers: { 'transfer-encoding': 'chunked' }, body: 'x'.repeat(most + 1) });
    assert.equal(answer.status, 413, `${target} on ${at}`);
  }
  assert.deepEqual(kept(), before);
  const after = await (await server.connect()).wait('hello');
  assert.equal(after.sessions.length, 1, 'no run started');
  // at the limit, the same are taken
  assert.equal((await ask(port, hook, { method: 'POST', body: 'x'.repeat(64 * 1024) })).status, 202);
  assert.equal((await ask(port, `${secrets}/list`, { method: 'POST', body: 'x'.repeat(128 * 1024) })).status, 200);
});

test('a message of the connection above its limit ends it', LIMIT, async (t) => {
  const server = await start(t);
  const page = await server.connect();
  await page.wait('hello');
  page.send({ t: 'send', sessionId: 'x', text: 'x'.repeat(32_000_001) });
  await assert.rejects(page.wait('toast'), /the connection closed/);
  // the server goes on
  await (await server.connect()).wait('hello');
});

test('an address that is none is refused, and the server goes on', LIMIT, async (t) => {
  const { server, id } = await full(t);
  const { port } = server;
  const own = ownOf(server);
  for (const target of ['//evil.example/x', '//', '/\\evil.example', 'http://evil.example/', `http://127.0.0.1:${port}/pair`, '*']) {
    const answer = await ask(port, target, { headers: own });
    assert.deepEqual([answer.status, answer.text], [400, 'Bad request.'], target);
  }
  // an escape that is none
  for (const [target, status] of [['/%', 400], ['/%E0%A4%A', 400], [`${PAGE}/%`, 400], ['/uploads/%', 404], [`/files/${id}/%`, 404], ['/attachments/%', 404], ['/sounds/%00', 404]] as const) {
    assert.equal((await ask(port, target, { headers: own })).status, status, target);
  }
  const { mods } = await (await server.connect()).wait('hello');
  const url = new URL((mods as ModInfo[])[0].url);
  assert.equal((await ask(server.modsPort, `${url.pathname}%`, { headers: { host: url.host } })).status, 400);
  assert.equal((await ask(server.modsPort, '//evil.example', { headers: { host: url.host } })).status, 404);
  assert.equal((await ask(server.hooksPort, '//hooks/x/y', { method: 'POST' })).status, 404);
  // a connection upgraded anywhere but /ws
  for (const target of ['/', '/ws/', '/other', '//ws']) assert.equal((await upgrade(port, target, own)).status, 403, target);
  // not HTTP at all: the connection is closed without an answer
  for (const at of [port, server.hooksPort, server.modsPort]) {
    assert.doesNotMatch(await raw(at, 'NOT A REQUEST\r\n\r\n'), / [23]\d\d /, String(at));
  }
  assert.equal((await ask(port, '/pair', { headers: own })).status, 204);
});

test('a method an address does not take is refused', LIMIT, async (t) => {
  const { server, page } = await full(t);
  const { port } = server;
  const own = ownOf(server);
  const { mcp, secrets } = await keysOf(server);
  const from = page.send({ t: 'saveTrigger', trigger: { ...DEFAULT_TRIGGER, name: 'Hook', cwd: server.work, prompt: 'x', kind: 'webhook', cron: '', remote: false } });
  const { state } = await page.wait('triggers', { state: { triggers: [{ name: 'Hook' }] } }, from);
  const hook = `/hooks/${state.triggers[0].id}/${state.triggers[0].token}`;
  for (const method of ['GET', 'PUT', 'DELETE']) {
    for (const target of ['/upload', '/transcribe', mcp]) {
      assert.deepEqual(head(await ask(port, target, { method, headers: target === mcp ? {} : own })), { status: 405, allow: 'POST' }, `${method} ${target}`);
    }
    for (const target of [hook, `${secrets}/list`]) assert.equal((await ask(port, target, { method })).status, 404, `${method} ${target}`);
  }
  assert.equal((await ask(port, '/mobile-updates/manifest', { method: 'POST' })).status, 404);
  const { mods } = await (await server.connect()).wait('hello');
  const url = new URL((mods as ModInfo[])[0].url);
  assert.equal((await ask(server.modsPort, `${url.pathname}index.html`, { method: 'POST', headers: { host: url.host } })).status, 404);
  assert.equal((await (await server.connect()).wait('hello')).sessions.length, 1, 'no run started');
});
