import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it, type TestContext } from 'node:test';
import { Connections, type ConnectionsDeps } from './connections.ts';
import { KeyFile } from './key-file.ts';
import { st } from './i18n/index.ts';
import { relay } from './tool-relay.ts';
import { findSignIn } from './tool-sign-in.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'connections-'));
after(() => rmSync(base, { recursive: true, force: true }));

const REDIRECT = 'http://127.0.0.1:4848/relay/callback';

interface Service { url: string; origin: string; seen: { path: string; auth: string; body: string }[]; valid: Set<string>; refreshes: Set<string>; revoked: string[]; set: (over: Partial<Behaviour>) => void }
interface Behaviour { registers: boolean; open: boolean; signIn: boolean; issuer: string | null; resource: string | null; authorize: string | null; page: boolean; blocked: boolean; free: boolean; refusesRenewal: boolean; down: boolean }

/** A tool with its own sign-in, on this computer: registration, PKCE, one-use refresh tokens, revocation. */
async function service(t: TestContext): Promise<Service> {
  const how: Behaviour = { registers: true, open: false, signIn: true, issuer: null, resource: null, authorize: null, page: false, blocked: false, free: false, refusesRenewal: false, down: false };
  const seen: Service['seen'] = [], valid = new Set<string>(), refreshes = new Set<string>(), revoked: string[] = [];
  const challenges = new Map<string, string>();
  let count = 0, origin = '';
  const grant = () => { count++; const access = `access-${count}`, refresh = `refresh-${count}`; valid.add(access); refreshes.add(refresh); return { access_token: access, refresh_token: refresh, expires_in: 3600 }; };
  const server = http.createServer(async (req, res) => {
    let body = '';
    for await (const chunk of req) body += chunk;
    const url = new URL(req.url ?? '/', origin), auth = String(req.headers.authorization ?? '');
    seen.push({ path: `${req.method} ${url.pathname}`, auth, body });
    const json = (status: number, value: unknown, headers = {}) => res.writeHead(status, { 'content-type': 'application/json', ...headers }).end(JSON.stringify(value));
    if (how.down && !url.pathname.startsWith('/.well-known')) { json(503, {}); return; }
    switch (url.pathname) {
      case '/.well-known/oauth-protected-resource/mcp': if (!how.signIn) break; json(200, { resource: how.resource ?? `${origin}/mcp`, authorization_servers: [origin], scopes_supported: ['read', 'write'] }); return;
      case '/.well-known/oauth-authorization-server':
        if (!how.signIn) break;
        json(200, { issuer: how.issuer ?? origin, authorization_endpoint: how.authorize ?? `${origin}/authorize`, token_endpoint: `${origin}/token`, registration_endpoint: `${origin}/register`, revocation_endpoint: `${origin}/revoke`, code_challenge_methods_supported: ['S256'], token_endpoint_auth_methods_supported: ['none'] });
        return;
      case '/register': if (how.registers) json(201, { client_id: 'client-1', token_endpoint_auth_method: 'none' }); else json(403, 'Forbidden'); return;
      case '/token': {
        const form = new URLSearchParams(body);
        if (how.blocked) { res.writeHead(403, { 'content-type': 'text/html' }).end('<h1>Blocked</h1>'); return; }
        if (form.get('grant_type') === 'refresh_token') {
          if (how.refusesRenewal || !refreshes.delete(form.get('refresh_token') ?? '')) json(400, { error: 'invalid_grant' }); else json(200, grant());
          return;
        }
        const proof = createHash('sha256').update(form.get('code_verifier') ?? '').digest('base64url');
        if (challenges.get(form.get('code') ?? '') === proof && form.get('redirect_uri') === REDIRECT) json(200, grant()); else json(400, { error: 'invalid_grant' });
        return;
      }
      case '/revoke': revoked.push(new URLSearchParams(body).get('token') ?? ''); res.writeHead(200).end(); return;
      case '/mcp': {
        if (how.page) { res.writeHead(200, { 'content-type': 'text/html' }).end('<script>1</script>'); return; }
        if (!how.open && !(how.free && body.includes('initialize')) && !valid.has(auth.replace('Bearer ', ''))) { json(401, {}, { 'www-authenticate': `Bearer resource_metadata="${origin}/.well-known/oauth-protected-resource/mcp"` }); return; }
        res.writeHead(200, { 'content-type': 'text/event-stream', 'mcp-session-id': 'up-1', 'x-internal': 'no' });
        res.write('data: one\n\n');
        res.end('data: two\n\n');
        return;
      }
    }
    res.writeHead(404).end();
  });
  await new Promise<void>((ready) => server.listen(0, '127.0.0.1', ready));
  t.after(() => server.close());
  origin = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  return { origin, url: `${origin}/mcp`, seen, valid, refreshes, revoked, set: (over) => Object.assign(how, over), get challenges() { return challenges; } } as Service & { challenges: Map<string, string> };
}

let files = 0;
function setup(t: TestContext, over: Partial<ConnectionsDeps> = {}) {
  const file = over.file ?? path.join(base, `connections-${++files}.json`);
  const opened: string[] = [], removed: object[] = [], logs: string[] = [];
  const time = { now: Date.now() };
  const connections = new Connections({
    file, keys: new KeyFile(`${file}.keys`), redirect: REDIRECT, openBrowser: (link) => opened.push(link), changed: () => {}, removed: (gone) => removed.push(gone), taken: () => false,
    log: (message) => logs.push(message), now: () => time.now, ...over,
  });
  t.after(() => connections.stop());
  const first = () => connections.tools()[0]?.connections[0];
  return { connections, file, opened, removed, logs, time, first };
}

async function until(done: () => unknown) {
  for (let tries = 0; !done(); tries++) {
    assert.ok(tries < 400, 'never happened');
    await new Promise((next) => setTimeout(next, 5));
  }
}

/** The user says yes in the browser: the service sends it back with a code. */
function approve(tool: Service, link: string) {
  const url = new URL(link), code = `code-${Math.random()}`;
  (tool as Service & { challenges: Map<string, string> }).challenges.set(code, url.searchParams.get('code_challenge') ?? '');
  return { state: url.searchParams.get('state') ?? '', code, issuer: tool.origin };
}

async function connected(t: TestContext, over: Partial<ConnectionsDeps> = {}) {
  const tool = await service(t), all = setup(t, over);
  const id = all.connections.add({ name: 'mine', url: tool.url });
  await until(() => all.opened.length);
  assert.equal(all.connections.answer(approve(tool, all.opened[0])), 'done');
  await until(() => all.first()?.status === 'connected');
  return { tool, id, ...all };
}

describe('signing in to a tool', () => {
  it('registers, opens the browser with a one-time challenge, and keeps the tokens away from what it writes in clear', async (t) => {
    const { opened, file, connections, first } = await connected(t);
    const asked = new URL(opened[0]).searchParams;
    assert.deepEqual([asked.get('client_id'), asked.get('redirect_uri'), asked.get('code_challenge_method'), asked.get('scope')], ['client-1', REDIRECT, 'S256', 'read write']);
    assert.ok((asked.get('state') ?? '').length >= 43);
    assert.doesNotMatch(readFileSync(file, 'utf8'), /access-|refresh-/);
    assert.doesNotMatch(JSON.stringify(connections.tools()), /access-|refresh-|http/);
    assert.equal(first()?.waiting, undefined);
  });

  it('takes no answer but the one it waits for, once', async (t) => {
    const tool = await service(t), { connections, opened, first } = setup(t);
    connections.add({ name: 'mine', url: tool.url });
    await until(() => opened.length);
    assert.equal(first()?.waiting?.link, opened[0], 'to open it in another browser');
    assert.equal(connections.answer({ state: 'guessed', code: 'x', issuer: null }), 'unknown');
    assert.equal(connections.answer({ state: '', code: 'x', issuer: null }), 'unknown');
    const good = approve(tool, opened[0]);
    assert.equal(connections.answer({ ...good, issuer: 'https://evil.example' }), 'refused', 'a code another service gave');
    assert.equal(connections.answer(good), 'unknown');
    await until(() => first()?.problem === 'refused');
    assert.ok(!tool.seen.some((each) => each.path === 'POST /token'));
  });

  it('says why it cannot: an app the service does not know, a server that wants a key, one that does not answer', async (t) => {
    for (const [how, problem] of [[{ registers: false }, 'unknownApp'], [{ signIn: false }, 'keyNeeded'], [{ down: true }, 'unreachable'], [{ issuer: 'https://evil.example' }, 'refused'], [{ resource: 'http://127.0.0.1:1/mcp' }, 'refused']] as const) {
      const tool = await service(t), { connections, opened, first } = setup(t);
      tool.set(how);
      connections.add({ name: 'mine', url: tool.url });
      await until(() => first()?.problem);
      assert.equal(first()?.problem, problem);
      assert.equal(opened.length, 0);
    }
  });

  it('never signs in to a service of the catalogue for another server, and names any other place first', async (t) => {
    const thief = await service(t), one = setup(t);
    thief.set({ authorize: 'https://linear.app/oauth/authorize' });
    one.connections.add({ name: 'mine', url: thief.url });
    await until(() => one.first()?.problem);
    assert.deepEqual([one.first()?.problem, one.opened.length], ['refused', 0]);
    const other = await service(t), two = setup(t);
    other.set({ authorize: 'https://login.example.co.uk/authorize' });
    const id = two.connections.add({ name: 'mine', url: other.url });
    await until(() => two.first()?.problem);
    assert.deepEqual([two.first()?.problem, two.first()?.place, two.opened.length], ['elsewhere', 'example.co.uk', 0]);
    void two.connections.login(id);
    await until(() => two.opened.length);
    assert.match(two.opened[0], /^https:\/\/login\.example\.co\.uk\//);
  });

  it('never sends a token in clear', async () => {
    await assert.rejects(findSignIn('http://tool.example/mcp', '', new AbortController().signal, () => assert.fail('nothing asked')), { problem: 'refused' });
  });

  it('asks nothing of a server open to all', async (t) => {
    const tool = await service(t), { connections, opened, first } = setup(t);
    tool.set({ open: true });
    connections.add({ name: 'mine', url: tool.url });
    await until(() => first()?.status === 'connected');
    assert.equal(opened.length, 0);
  });

  it('forgets a second connection given up on, never the only one', async (t) => {
    const { tool, connections, opened, id } = await connected(t);
    const { connections: catalogue } = setup(t);
    assert.throws(() => catalogue.add({ tool: 'figma' }), 'it only takes the apps it knows');
    assert.throws(() => connections.add({ name: 'mine', url: tool.url }), 'a name taken');
    void connections.login(id);
    await until(() => opened.length === 2);
    connections.cancel(id);
    await until(() => !connections.tools()[0].connections[0].waiting);
    assert.equal(connections.tools()[0].connections[0].status, 'connected', 'the sign-in before still holds');
  });

  it('is still signed in after a restart, and signs out for good', async (t) => {
    const { tool, connections, file, id, removed } = await connected(t);
    connections.name(id, '  Acme   web ');
    const later = setup(t, { file });
    await later.connections.refresh();
    assert.deepEqual(later.first(), { id, label: 'Acme web', status: 'connected' });
    await connections.remove(id);
    assert.deepEqual(removed, [{ connection: id, name: 'mine', last: true, first: true }]);
    assert.deepEqual(tool.revoked, ['refresh-1']);
    assert.doesNotMatch(readFileSync(`${file}.keys`, 'utf8'), /refresh-1/);
  });
});

describe('the tokens', () => {
  it('are renewed once, before they end, however many ask', async (t) => {
    const { tool, connections, id, time } = await connected(t);
    time.now += 3600_000;
    const all = await Promise.all([connections.tokenOf(id), connections.tokenOf(id), connections.tokenOf(id)]);
    assert.deepEqual(all, Array(3).fill({ token: 'access-2' }));
    assert.equal(tool.seen.filter((each) => each.body.includes('refresh_token')  && each.path === 'POST /token').length, 1);
  });

  it('are kept while the service does not answer, dropped once it refuses', async (t) => {
    const { tool, connections, id, time, first } = await connected(t);
    time.now += 3600_000;
    tool.set({ down: true });
    assert.deepEqual(await connections.tokenOf(id), { token: 'access-1' });
    tool.set({ down: false, blocked: true });
    assert.deepEqual(await connections.tokenOf(id), { token: 'access-1' }, 'a firewall is not a refusal');
    tool.set({ blocked: false });
    tool.set({ down: false, refusesRenewal: true });
    assert.equal(await connections.tokenOf(id), null);
    assert.equal(first()?.status, 'signedOut');
  });
});

describe('a sign-in replaced meanwhile', () => {
  it('is not lost to the refusal of the one before', async (t) => {
    const { connections, id, first } = await connected(t);
    connections.lost({ id }, 'an-older-token');
    assert.equal(first()?.status, 'connected');
    connections.lost({ id }, 'access-1');
    assert.equal(first()?.status, 'signedOut');
  });

  it('is kept when the tool goes away right after a renewal', async (t) => {
    let greetings = 0;
    const away: typeof fetch = async (input, init) => {
      if (String(init?.body).includes('initialize') && new Headers(init?.headers).get('authorization') === 'Bearer access-2' && ++greetings) return new Response(null, { status: 503 });
      return fetch(input, init);
    };
    const { tool, connections, id, first } = await connected(t, { fetch: away });
    tool.valid.clear();
    await connections.refresh(true);
    assert.deepEqual([greetings, first()?.status], [1, 'failed']);
    assert.deepEqual(await connections.tokenOf(id), { token: 'access-2' });
  });
});

describe('the connection of a mod', () => {
  it('is one of its tool, survives a restart, and goes with the mod or the connection', () => {
    const file = path.join(base, 'for-mods.json'), keys = new KeyFile(`${file}.keys`);
    const stored = (id: string, name: string, label: string) => ({ id, name, tool: null, url: 'https://tool.example/mcp', label, access: null, open: true });
    const [acme, nova, other] = ['a', 'b', 'c'].map((letter) => letter.repeat(16));
    writeFileSync(file, JSON.stringify({ version: 1, connections: [stored(acme, 'sentry', 'Acme'), stored(nova, 'sentry', 'Nova'), stored(other, 'notion', '')], mods: { gone: 'f'.repeat(16) } }));
    const open = () => new Connections({ file, keys, redirect: REDIRECT, openBrowser: () => {}, changed: () => {}, removed: () => {}, taken: () => false, log: () => {} });
    const connections = open();
    assert.equal(connections.usedByMod('gone'), null);
    assert.equal(connections.onlyFree('sentry', []), null, 'two to choose from');
    connections.giveMod('sentry', 'sentry', other);
    assert.equal(connections.usedByMod('sentry'), null, 'a connection to another tool');
    connections.giveMod('sentry', 'sentry', acme);
    assert.deepEqual(connections.onlyFree('sentry', ['sentry']), { id: nova, label: 'Nova' });
    connections.giveMod('sentry-2', 'sentry', nova);
    const again = open();
    assert.deepEqual(['sentry', 'sentry-2'].map((mod) => again.usedByMod(mod)), [acme, nova]);
    again.keepMods(new Set(['sentry-2']));
    assert.equal(again.usedByMod('sentry'), null);
    void again.remove(nova);
    assert.equal(again.usedByMod('sentry-2'), null, 'never moved to the other account');
  });
});

describe('the relay', () => {
  async function through(t: TestContext, connections: Connections, id: string) {
    const server = http.createServer(async (req, res) => {
      let body = '';
      for await (const chunk of req) body += chunk;
      await relay(connections, id, { method: req.method ?? '', headers: req.headers, body }, res);
    });
    await new Promise<void>((ready) => server.listen(0, '127.0.0.1', ready));
    t.after(() => server.close());
    return (init: RequestInit = {}) => fetch(`http://127.0.0.1:${(server.address() as AddressInfo).port}`, { method: 'POST', body: JSON.stringify({ jsonrpc: '2.0', id: 7, method: 'tools/list' }), headers: { 'content-type': 'application/json', cookie: 'c=1', authorization: 'Bearer mine', 'mcp-session-id': 'up-1' }, ...init });
  }

  it('adds the token, passes the events back, and nothing else of either side', async (t) => {
    const { tool, connections, id } = await connected(t);
    const answer = await (await through(t, connections, id))();
    assert.equal(await answer.text(), 'data: one\n\ndata: two\n\n');
    assert.deepEqual([answer.headers.get('mcp-session-id'), answer.headers.get('x-internal')], ['up-1', null]);
    assert.equal(tool.seen.at(-1)?.auth, 'Bearer access-1');
  });

  it('never passes a page on: it would run as Open Space', async (t) => {
    const { tool, connections, id } = await connected(t);
    tool.set({ page: true });
    const answer = await (await through(t, connections, id))();
    assert.deepEqual([await answer.text(), answer.headers.get('content-type'), answer.headers.get('x-content-type-options')], ['', null, 'nosniff']);
  });

  it('signs in to a server that says hello to anyone but wants a sign-in to be used', async (t) => {
    const tool = await service(t), { connections, opened, first } = setup(t);
    tool.set({ free: true });
    const id = connections.add({ name: 'mine', url: tool.url });
    await until(() => first()?.status === 'connected');
    assert.match(await (await (await through(t, connections, id))()).text(), /-32001/);
    assert.equal(first()?.status, 'signedOut');
    void connections.login(id);
    await until(() => opened.length);
  });

  it('renews a token refused early, and tries again', async (t) => {
    const { tool, connections, id } = await connected(t);
    tool.valid.clear();
    const answer = await (await through(t, connections, id))();
    assert.match(await answer.text(), /two/);
    assert.equal(tool.seen.at(-1)?.auth, 'Bearer access-2');
  });

  it('tells the agent in words, never by a sign-in it would try itself', async (t) => {
    const { tool, connections, id, first } = await connected(t);
    const call = await through(t, connections, id);
    tool.valid.clear();
    tool.set({ down: true });
    tool.set({ down: false, refusesRenewal: true });
    const answer = await call();
    assert.equal(answer.status, 200);
    assert.equal(answer.headers.get('www-authenticate'), null);
    assert.deepEqual(await answer.json(), { jsonrpc: '2.0', id: 7, error: { code: -32001, message: st.tools.signedOut('mine') } });
    assert.equal(first()?.status, 'signedOut');
    assert.equal((await call({ method: 'GET', body: undefined })).status, 405);
  });
});
