// Every HTTP address, as whoever may use it sees it: the status, the headers a browser acts on, and the body. What the
// server refuses is in refusals.test.ts.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import type { ModInfo } from '../shared/mods.ts';
import { DEFAULT_TRIGGER } from '../shared/triggers.ts';
import { start, until } from './harness.ts';
import { ask, head, keysOf, session, SPY } from './requests.ts';
import { WINDOWS } from './stand-in.ts';

const LIMIT = { timeout: 90_000 };
const PROJECT = path.dirname(import.meta.dirname);

/** A file of the built page, which the server serves. */
function built(name: string) {
  const file = path.join(PROJECT, 'dist', name);
  assert.ok(existsSync(file), `${file} is missing: run npm run build first`);
  return readFileSync(file);
}

const sha256 = (content: string | Buffer) => createHash('sha256').update(content).digest('hex');
const directives = (csp: unknown) => String(csp).split(';').map((directive) => directive.trim());

const NOSNIFF = { 'x-content-type-options': 'nosniff' };
const HOUR = { 'cache-control': 'public, max-age=3600', ...NOSNIFF };
const KEPT = 'private, max-age=31536000, immutable';
const HTML = 'text/html; charset=utf-8';
const TEXT = 'text/plain; charset=utf-8';
const JSON_TYPE = 'application/json';
const SVG_CSP = "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";
const PAGE_CSP = "sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms; default-src https: data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src https:; frame-ancestors 'self'; base-uri 'none'";
const SKELETON = '<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">'
  + '<style>:root{color-scheme:light}body{margin:0;font:14px system-ui,-apple-system,sans-serif}img{max-width:100%}[hidden]{display:none!important}</style>';
/** before every page: what its sandbox refuses it, kept in memory */
const STORAGE = `<script>${readFileSync(path.join(import.meta.dirname, '../server/src/web/http/page_storage.js'), 'utf8')}</script>`;
const ESCAPE = "<script>addEventListener('keydown',function(e){if(e.key==='Escape')parent.postMessage('open-space:escape','*')})</script>";

test('the page is served under every address that is no file, with what keeps it to itself', LIMIT, async (t) => {
  const server = await start(t);
  const shell = built('index.html');
  for (const target of ['/', '/index.html', '/nothing/here', '/assets', '/upload/more', '/link/more', '/api?x=1']) {
    const answer = await ask(server.port, target);
    const { 'content-security-policy': csp, ...rest } = head(answer) as Record<string, unknown>;
    assert.deepEqual(rest, { status: 200, 'content-type': HTML, 'cache-control': 'no-cache', 'referrer-policy': 'no-referrer', ...NOSNIFF }, target);
    assert.deepEqual(directives(csp), [
      "default-src 'self'", "script-src 'self'", "style-src 'self' 'unsafe-inline'", "img-src 'self' data: blob:",
      "font-src 'self' data:", "media-src 'self' blob: data:", "worker-src 'self' blob:",
      `connect-src 'self' ws://localhost:${server.port} wss://localhost:${server.port} ws://127.0.0.1:${server.port} wss://127.0.0.1:${server.port}`,
      "object-src 'none'", "base-uri 'none'", "frame-ancestors 'none'", `frame-src 'self' http://*.localhost:${server.modsPort}`,
    ], target);
    assert.ok(answer.body.equals(shell), `${target} is the page`);
  }
  // as today: the method is not looked at
  assert.ok((await ask(server.port, '/nothing', { method: 'POST' })).body.equals(shell));
});

test('the files of the page are served by their type, the installed app only to a paired browser', LIMIT, async (t) => {
  const server = await start(t);
  const script = readdirSync(path.join(PROJECT, 'dist', 'assets')).find((name) => name.endsWith('.js'));
  const style = readdirSync(path.join(PROJECT, 'dist', 'assets')).find((name) => name.endsWith('.css'));
  for (const [target, type] of [[`assets/${script}`, 'text/javascript; charset=utf-8'], [`assets/${style}`, 'text/css; charset=utf-8'], ['favicon.svg', 'image/svg+xml'], ['icon-192.png', 'image/png']]) {
    const answer = await ask(server.port, `/${target}`);
    assert.deepEqual(head(answer), { status: 200, 'content-type': type, ...HOUR }, target);
    assert.ok(answer.body.equals(built(target)), target);
  }
  for (const [target, type] of [['sw.js', 'text/javascript; charset=utf-8'], ['manifest.webmanifest', 'application/manifest+json']]) {
    const answer = await ask(server.port, `/${target}`, { headers: { cookie: server.cookie } });
    assert.deepEqual(head(answer), { status: 200, 'content-type': type, 'cache-control': 'no-cache', ...NOSNIFF }, target);
    assert.ok(answer.body.equals(built(target)), target);
  }
});

test('the printed link pairs a browser of this computer, and /pair says whether it is paired', LIMIT, async (t) => {
  const server = await start(t);
  const secret = readFileSync(path.join(server.office, 'secret'), 'utf8').trim();
  assert.equal(server.cookie, `poste_session=${secret}`);
  const quiet = { 'cache-control': 'no-store', 'referrer-policy': 'no-referrer' };
  for (const host of [`127.0.0.1:${server.port}`, `localhost:${server.port}`, `LOCALHOST:${server.port}`]) {
    const paired = await ask(server.port, `/pair?secret=${secret}`, { headers: { host } });
    assert.deepEqual(head(paired), { status: 303, location: '/', 'set-cookie': [`poste_session=${secret}; Path=/; Max-Age=34560000; HttpOnly; SameSite=Strict`], ...quiet }, host);
  }
  assert.deepEqual(head(await ask(server.port, '/pair', { headers: { cookie: server.cookie } })), { status: 204, ...quiet });
  assert.deepEqual(head(await ask(server.port, '/pair', { headers: { cookie: `other=1; ${server.cookie}; more=2` } })), { status: 204, ...quiet });
  assert.deepEqual(head(await ask(server.port, '/pair')), { status: 401, ...quiet });
});

test('a file sent from the page is kept once under its own name, and served back by what it is', LIMIT, async (t) => {
  const server = await start(t);
  const own = { cookie: server.cookie, origin: `http://127.0.0.1:${server.port}` };
  async function upload(name: string, content: string) {
    const answer = await ask(server.port, `/upload?name=${encodeURIComponent(name)}`, { method: 'POST', headers: own, body: content });
    assert.deepEqual(head(answer), { status: 200, 'content-type': JSON_TYPE, 'cache-control': 'no-store' }, name);
    return JSON.parse(answer.text) as { id: string; size: number };
  }
  const address = (id: string) => id.split('/').map(encodeURIComponent).join('/');
  const read = (id: string, more = '') => ask(server.port, `/uploads/${address(id)}${more}`, { headers: { cookie: server.cookie } });

  const kept = await upload('my notes.txt', 'one two');
  assert.deepEqual(kept, { id: `${sha256('one two').slice(0, 16)}/my notes.txt`, size: 7 });
  const file = path.join(server.office, 'uploads', kept.id);
  assert.equal(readFileSync(file, 'utf8'), 'one two');
  // Windows has no modes
  if (!WINDOWS) assert.equal(statSync(file).mode & 0o777, 0o600);
  assert.deepEqual(await upload('my notes.txt', 'one two'), kept);

  for (const [name, type, more] of [
    ['a.png', 'image/png', { 'cache-control': KEPT, 'accept-ranges': 'bytes' }],
    ['a.svg', 'image/svg+xml', { 'cache-control': KEPT, 'accept-ranges': 'bytes', 'content-security-policy': SVG_CSP }],
    ['a.pdf', 'application/pdf', { 'cache-control': KEPT, 'accept-ranges': 'bytes' }],
    ['a.mp4', 'video/mp4', { 'cache-control': KEPT, 'accept-ranges': 'bytes' }],
    ['a.md', TEXT, { 'content-security-policy': 'sandbox' }],
  ] as const) {
    const { id } = await upload(name, `the content of ${name}`);
    const answer = await read(id);
    assert.deepEqual(head(answer), { status: 200, 'content-type': type, ...NOSNIFF, ...more }, name);
    assert.equal(answer.text, `the content of ${name}`);
  }
  // a page is shown in its sandbox, and downloaded as it is
  const sent = await upload('a.html', PAGE);
  const shown = await read(sent.id);
  assert.deepEqual(head(shown), { status: 200, 'content-type': HTML, 'cache-control': KEPT, 'content-security-policy': PAGE_CSP, 'referrer-policy': 'no-referrer', ...NOSNIFF });
  assert.equal(shown.text, `${SKELETON}${STORAGE}${PAGE}${ESCAPE}`);
  assert.equal((await read(sent.id, '?download')).text, PAGE);
  assert.deepEqual(head(await read(kept.id, '?download')), { status: 200, 'content-type': 'application/octet-stream', 'cache-control': KEPT, 'accept-ranges': 'bytes', 'content-disposition': "attachment; filename*=UTF-8''my%20notes.txt", ...NOSNIFF });

  // a name is one file name, whatever it says
  for (const [name, stored] of [['../../x.txt', 'x.txt'], ['a\\b\\c.txt', 'c.txt'], ['.env', 'env'], ['..', 'file'], ['', 'file']]) {
    assert.equal((await upload(name, 'named')).id.split('/')[1], stored, name);
  }
});

test('a part of a file is served on request', LIMIT, async (t) => {
  const name = `${sha256('0123456789')}.mp4`;
  const server = await start(t, {
    prepare: ({ office }) => {
      mkdirSync(path.join(office, 'attachments'));
      writeFileSync(path.join(office, 'attachments', name), '0123456789');
    },
  });
  const part = async (range: string) => ask(server.port, `/attachments/${name}`, { headers: { cookie: server.cookie, range } });
  for (const [range, content, told] of [['bytes=2-4', '234', 'bytes 2-4/10'], ['bytes=7-', '789', 'bytes 7-9/10'], ['bytes=-3', '789', 'bytes 7-9/10'], ['bytes=8-99', '89', 'bytes 8-9/10']]) {
    const answer = await part(range);
    assert.deepEqual([answer.status, answer.headers['content-range'], answer.headers['content-length'], answer.text], [206, told, String(content.length), content], range);
  }
  const past = await part('bytes=10-');
  assert.deepEqual([past.status, past.headers['content-range'], past.text], [416, 'bytes */10', '']);
  // a range it does not know: the whole file
  assert.deepEqual([(await part('bytes=1-2,4-5')).status, (await part('bytes=-')).text], [200, '0123456789']);
});

/** What a session may send or publish, as it is kept. */
const SENT: [string, string, Record<string, string>][] = [
  ['png', 'image/png', {}],
  ['svg', 'image/svg+xml', { 'content-security-policy': SVG_CSP }],
  ['txt', TEXT, { 'content-security-policy': 'sandbox' }],
  ['mp4', 'video/mp4', { 'accept-ranges': 'bytes' }],
  ['mp3', 'audio/mpeg', { 'accept-ranges': 'bytes' }],
  ['zip', 'application/octet-stream', { 'content-disposition': 'attachment' }],
  ['js', 'application/octet-stream', { 'content-disposition': 'attachment' }],
];
const PAGE = '<title>Report</title><p>hello';

test('what a session sent is shown when it is safe to, downloaded otherwise, and a page is sandboxed', LIMIT, async (t) => {
  const named = (content: string, extension: string) => `${sha256(content)}.${extension}`;
  const server = await start(t, {
    prepare: ({ office }) => {
      const folder = path.join(office, 'attachments');
      mkdirSync(folder);
      for (const [extension] of SENT) writeFileSync(path.join(folder, named(`a ${extension}`, extension)), `a ${extension}`);
      writeFileSync(path.join(folder, named(PAGE, 'html')), PAGE);
      writeFileSync(path.join(folder, named('<!DOCTYPE html><p>whole', 'html')), '<!DOCTYPE html><p>whole');
    },
  });
  const get = (target: string) => ask(server.port, `/attachments/${target}`, { headers: { cookie: server.cookie } });
  for (const [extension, type, more] of SENT) {
    const name = named(`a ${extension}`, extension);
    const answer = await get(name);
    const disposition = more['content-disposition'] ? { 'content-disposition': `attachment; filename="${name}"` } : {};
    assert.deepEqual(head(answer), { status: 200, 'content-type': type, 'cache-control': KEPT, ...NOSNIFF, ...more, ...disposition }, extension);
    assert.equal(answer.text, `a ${extension}`);
  }

  const page = await get(named(PAGE, 'html'));
  assert.deepEqual(head(page), { status: 200, 'content-type': HTML, 'cache-control': KEPT, 'content-security-policy': PAGE_CSP, 'referrer-policy': 'no-referrer', ...NOSNIFF });
  assert.equal(page.text, `${SKELETON}${STORAGE}${PAGE}${ESCAPE}`);
  assert.equal((await get(named('<!DOCTYPE html><p>whole', 'html'))).text, `<!DOCTYPE html>${STORAGE}<p>whole${ESCAPE}`);

  // asked under a name of its own, any file is downloaded as it is, the name made safe
  const saved = await get(`${named(PAGE, 'html')}?name=${encodeURIComponent('my "report"/é.html')}`);
  assert.deepEqual(head(saved), { status: 200, 'content-type': 'application/octet-stream', 'cache-control': KEPT, 'content-disposition': 'attachment; filename="my _report___.html"', ...NOSNIFF });
  assert.equal(saved.text, PAGE);
});

test('a picture sent with a message is kept and served', LIMIT, async (t) => {
  const server = await start(t);
  const page = await server.connect();
  const id = await session(server, page);
  const picture = Buffer.from('not really a picture');
  const from = page.send({ t: 'send', sessionId: id, text: 'look', images: [{ mediaType: 'image/png', data: picture.toString('base64') }] });
  const { ev } = await page.wait('ev', { sessionId: id, ev: { k: 'start' } }, from);
  assert.deepEqual(ev.k === 'start' && ev.images, [`${sha256(picture)}.png`]);
  const answer = await ask(server.port, `/attachments/${sha256(picture)}.png`, { headers: { cookie: server.cookie } });
  assert.deepEqual(head(answer), { status: 200, 'content-type': 'image/png', 'cache-control': KEPT, ...NOSNIFF });
  assert.ok(answer.body.equals(picture));
});

test('a published page loads its own files without a cookie', LIMIT, async (t) => {
  const page = '<title>Board</title><link rel="stylesheet" href="css/a.css"><img src="/_blob/one">';
  const files: Record<string, [string, string]> = { 'css/a.css': ['p{}', 'css'], '_blob/one': ['<svg/>', 'svg'], 'other page.html': ['<a href="/_blob/one">', 'html'] };
  const stored = (content: string, extension: string) => `${sha256(content)}.${extension}`;
  const bundle = JSON.stringify({ page: stored(page, 'html'), files: Object.fromEntries(Object.entries(files).map(([published, [content, extension]]) => [published, stored(content, extension)])) });
  const hash = sha256(bundle);
  const server = await start(t, {
    prepare: ({ office }) => {
      const folder = path.join(office, 'attachments');
      mkdirSync(folder);
      for (const [content, extension] of [[page, 'html'], ...Object.values(files)]) writeFileSync(path.join(folder, stored(content, extension)), content);
      writeFileSync(path.join(folder, `${hash}.bundle`), bundle);
    },
  });
  const get = (rest: string) => ask(server.port, `/pages/${hash}/${rest}`);
  const own = `http://127.0.0.1:${server.port}/pages/${hash}/`;
  const csp = PAGE_CSP.replace('default-src https:', `default-src ${own} https:`).replace('connect-src https:', `connect-src ${own} https:`);
  const asPage = { status: 200, 'content-type': HTML, 'cache-control': KEPT, 'content-security-policy': csp, 'referrer-policy': 'no-referrer', ...NOSNIFF };
  const renamed = page.replace('/_blob/', `/pages/${hash}/_blob/`);
  for (const rest of ['', 'index.html']) {
    const answer = await get(rest);
    assert.deepEqual(head(answer), asPage);
    assert.equal(answer.text, `${SKELETON}${STORAGE}${renamed}${ESCAPE}`);
  }
  // only the page itself has its assets renamed
  assert.equal((await get('other%20page.html')).text, `${SKELETON}${STORAGE}<a href="/_blob/one">${ESCAPE}`);
  const style = await get('css/a.css');
  assert.deepEqual([head(style), style.text], [{ status: 200, 'content-type': 'text/css; charset=utf-8', 'cache-control': KEPT, ...NOSNIFF }, 'p{}']);
  const asset = await get('_blob/one');
  assert.deepEqual([head(asset), asset.text], [{ status: 200, 'content-type': 'image/svg+xml', 'cache-control': KEPT, 'content-security-policy': SVG_CSP, ...NOSNIFF }, '<svg/>']);
  assert.equal((await get('not-published.css')).status, 404);
  assert.equal((await ask(server.port, `/pages/${'0'.repeat(64)}/`)).status, 404);
});

test("a file of a session's folder is previewed as it is now", LIMIT, async (t) => {
  const server = await start(t, {
    prepare: ({ work }) => {
      mkdirSync(path.join(work, 'pics'));
      writeFileSync(path.join(work, 'pics', 'a b.png'), 'first');
      writeFileSync(path.join(work, 'draw.svg'), '<svg/>');
      writeFileSync(path.join(work, 'notes.txt'), 'text');
    },
  });
  const id = await session(server, await server.connect());
  const get = (file: string) => ask(server.port, `/files/${id}/${file}`, { headers: { cookie: server.cookie } });
  const fresh = { 'cache-control': 'no-cache', 'accept-ranges': 'bytes', ...NOSNIFF };
  const picture = await get('pics/a%20b.png');
  assert.deepEqual([head(picture), picture.text], [{ status: 200, 'content-type': 'image/png', ...fresh }, 'first']);
  writeFileSync(path.join(server.work, 'pics', 'a b.png'), 'second');
  assert.equal((await get('pics/a%20b.png')).text, 'second');
  assert.deepEqual(head(await get('draw.svg')), { status: 200, 'content-type': 'image/svg+xml', 'content-security-policy': SVG_CSP, ...fresh });
  // text is read through the WebSocket, not here
  assert.equal((await get('notes.txt')).status, 404);
  assert.equal((await get('missing.png')).status, 404);
  assert.equal((await ask(server.port, '/files/no-such-session/draw.svg', { headers: { cookie: server.cookie } })).status, 404);
});

test("the server's own sounds are served without a cookie", LIMIT, async (t) => {
  const server = await start(t, {
    prepare: ({ office }) => {
      mkdirSync(path.join(office, 'sounds'));
      writeFileSync(path.join(office, 'sounds', 'error.wav'), 'a sound');
    },
  });
  const answer = await ask(server.port, '/sounds/error.wav');
  assert.deepEqual([head(answer), answer.text], [{ status: 200, 'content-type': 'audio/wav', ...HOUR }, 'a sound']);
  assert.equal((await ask(server.port, '/sounds/none.wav')).status, 404);
});

test("on a Mac the error sound is made at startup from the system's", { ...LIMIT, skip: process.platform !== 'darwin' && 'macOS only' }, async (t) => {
  const server = await start(t);
  // made after the server listens: asked until it is there
  await until('the sound to be made', 30, async () => {
    const answer = await ask(server.port, '/sounds/error.wav');
    return answer.status === 200 && answer.text.startsWith('RIFF');
  });
});

test("a webhook starts its trigger's run, under any name, on its own port too", LIMIT, async (t) => {
  const server = await start(t);
  const page = await server.connect();
  const from = page.send({ t: 'saveTrigger', trigger: { ...DEFAULT_TRIGGER, name: 'Hook', cwd: server.work, prompt: 'take the ticket', kind: 'webhook', cron: '', remote: false } });
  const { state } = await page.wait('triggers', { state: { triggers: [{ name: 'Hook' }] } }, from);
  const [{ id, token }] = state.triggers;
  assert.equal(state.hookBase, `http://127.0.0.1:${server.port}/hooks`);
  const hooks = await page.wait('triggers', { state: { hooksPort: server.hooksPort } });
  assert.equal(hooks.state.hooksPort, server.hooksPort);

  for (const [port, host, ticket] of [[server.port, `127.0.0.1:${server.port}`, 1], [server.port, 'hooks.example.com', 2], [server.hooksPort, 'hooks.example.com', 3]] as const) {
    const sent = page.messages.length;
    const answer = await ask(port, `/hooks/${id}/${token}`, { method: 'POST', headers: { host }, body: `{"ticket":${ticket}}` });
    assert.deepEqual([head(answer), JSON.parse(answer.text)], [{ status: 202, 'content-type': JSON_TYPE, 'cache-control': 'no-store' }, { outcome: 'started' }], host);
    // the run is a session that was given the trigger's words and the body
    await page.wait('session', { session: { trigger: { id } } }, sent);
    const said = await until('the run to answer', 30, () => page.messages.slice(sent).flatMap((message) => (message.t === 'ev' && message.ev.k === 'say' ? [message.ev.text] : [])).find((text) => text.includes(`"ticket": ${ticket}\n`)));
    assert.match(said, /take the ticket/);
  }
  // that port answers webhooks and nothing else
  for (const target of ['/', '/pair', `/pair?secret=${server.cookie.split('=')[1]}`, '/sounds/error.wav']) {
    assert.deepEqual(head(await ask(server.hooksPort, target, { headers: { cookie: server.cookie } })), { status: 404 }, target);
  }
});

test("a mod's page is served on its own port, under its own name, without a cookie", LIMIT, async (t) => {
  const server = await start(t, {
    prepare: ({ office }) => {
      const own = path.join(office, 'mods', 'hello');
      mkdirSync(own, { recursive: true });
      writeFileSync(path.join(own, 'mod.json'), JSON.stringify({ name: 'Hello' }));
      writeFileSync(path.join(own, 'index.html'), '<p>hello');
      writeFileSync(path.join(own, 'app.js'), 'let a;');
      writeFileSync(path.join(own, 'a b.svg'), '<svg/>');
    },
  });
  const { mods } = await (await server.connect()).wait('hello');
  const url = new URL((mods as ModInfo[])[0].url);
  assert.equal(url.host, `hello.localhost:${server.modsPort}`);
  assert.match(url.pathname, /^\/mods\/[0-9a-f]{32}\/hello\/$/);
  const get = (target: string, method = 'GET') => ask(server.modsPort, target, { method, headers: { host: url.host } });

  const csp = `sandbox allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox allow-forms allow-presentation; default-src 'self' https: data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src 'self' https:; frame-ancestors http://localhost:${server.port} http://127.0.0.1:${server.port}; base-uri 'none'`;
  const index = await get(`${url.pathname}index.html`);
  assert.deepEqual([head(index), index.text], [{ status: 200, 'content-type': HTML, 'cache-control': 'no-store', 'content-security-policy': csp, 'referrer-policy': 'strict-origin', ...NOSNIFF }, '<p>hello']);
  const script = await get(`${url.pathname}app.js`);
  assert.deepEqual([head(script), script.text], [{ status: 200, 'content-type': 'text/javascript; charset=utf-8', 'cache-control': 'no-store', ...NOSNIFF }, 'let a;']);
  assert.deepEqual(head(await get(`${url.pathname}a%20b.svg`)), { status: 200, 'content-type': 'image/svg+xml', 'cache-control': 'no-store', 'content-security-policy': SVG_CSP, ...NOSNIFF });
  assert.equal((await get(`${url.pathname}app.js`, 'HEAD')).status, 200);
  const kit = await get('/mod-kit/kit.js');
  assert.deepEqual(head(kit), { status: 200, 'content-type': 'text/javascript; charset=utf-8', 'cache-control': 'no-cache', ...NOSNIFF });
  assert.ok(kit.body.equals(built('mod-kit/kit.js')));
  assert.equal((await get(`${url.pathname}none.js`)).status, 404);
});

test('the page that links a phone is served to anyone, with a policy of its own', LIMIT, async (t) => {
  const server = await start(t);
  const answer = await ask(server.port, '/link?reason=old');
  assert.deepEqual(head(answer), {
    status: 200, 'content-type': HTML, 'cache-control': 'no-cache', 'referrer-policy': 'no-referrer', 'x-frame-options': 'DENY', ...NOSNIFF,
    'content-security-policy': "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  });
  assert.ok(answer.body.equals(built('link.html')));
  assert.equal((await ask(server.port, '/link', { method: 'HEAD' })).status, 200);
});

test("the mobile app's updates are served as published, without a cookie", LIMIT, async (t) => {
  const asset = 'the bundle';
  const manifest = '{"id":"u1","runtimeVersion":"1.0.0","assets":[]}';
  // what the base64 of an RSA signature looks like
  const signedAs = `${'A'.repeat(342)}==`;
  const server = await start(t, {
    prepare: ({ office }) => {
      const folder = path.join(office, 'mobile-updates');
      for (const sub of ['runtimes/1.0.0', 'updates/u1', 'assets']) mkdirSync(path.join(folder, sub), { recursive: true });
      writeFileSync(path.join(folder, 'runtimes', '1.0.0', 'latest.json'), '{"id":"u1"}');
      writeFileSync(path.join(folder, 'updates', 'u1', 'manifest.json'), manifest);
      writeFileSync(path.join(folder, 'updates', 'u1', 'signature.txt'), `${signedAs}\n`);
      writeFileSync(path.join(folder, 'assets', sha256(asset)), asset);
    },
  });
  const get = (headers: Record<string, string>) => ask(server.port, '/mobile-updates/manifest', { headers: { 'expo-platform': 'ios', 'expo-runtime-version': '1.0.0', ...headers } });
  const protocol = { 'expo-protocol-version': '1', 'expo-sfv-version': '0' };
  const expo = (answer: { headers: Record<string, unknown> }) => ({ 'expo-protocol-version': answer.headers['expo-protocol-version'], 'expo-sfv-version': answer.headers['expo-sfv-version'] });

  for (const [signature, signed] of [['sig', `expo-signature: sig="${signedAs}", keyid="main"\r\n`], [undefined, '']] as const) {
    const answer = await get(signature ? { 'expo-expect-signature': signature } : {});
    const boundary = /^multipart\/mixed; boundary=(.+)$/.exec(String(answer.headers['content-type']))![1];
    assert.deepEqual([answer.status, expo(answer), answer.headers['cache-control']], [200, protocol, 'private, max-age=0']);
    assert.equal(answer.text, `--${boundary}\r\ncontent-type: application/json; charset=utf-8\r\ncontent-disposition: form-data; name="manifest"\r\n${signed}\r\n${manifest}\r\n--${boundary}--\r\n`);
  }
  const nothingNew: Record<string, string>[] = [{ 'expo-current-update-id': 'u1' },{ 'expo-platform': 'android' }, { 'expo-runtime-version': '2.0.0' }, { 'expo-runtime-version': '..' }];
  for (const headers of nothingNew) {
    const answer = await get(headers);
    assert.deepEqual([answer.status, expo(answer), answer.text], [204, protocol, ''], JSON.stringify(headers));
  }
  const file = await ask(server.port, `/mobile-updates/assets/${sha256(asset)}`);
  assert.deepEqual([head(file), file.text], [{ status: 200, 'content-type': 'application/octet-stream', 'cache-control': 'public, max-age=31536000, immutable', ...NOSNIFF }, asset]);
  assert.equal((await ask(server.port, `/mobile-updates/assets/${'0'.repeat(64)}`)).status, 404);
  assert.equal((await ask(server.port, '/mobile-updates/other')).status, 404);
});

test('a session asks for its keys at the address it was given, without a cookie', LIMIT, async (t) => {
  const server = await start(t, { env: { CLAUDE_BIN: SPY } });
  await session(server, await server.connect());
  const { secrets } = await keysOf(server);
  const answer = await ask(server.port, `${secrets}/list`, { method: 'POST', body: '' });
  assert.deepEqual([head(answer), answer.text], [{ status: 200, 'content-type': TEXT, 'cache-control': 'no-store' }, 'No key yet.']);
});

// where the server looks for the two tools: a computer that has both cannot be made to miss one
const VOICE_FOLDERS = [path.dirname(process.execPath), '/usr/bin', '/bin', '/opt/homebrew/bin', '/usr/local/bin'];
const missing = ['ffmpeg', 'yap'].filter((tool) => !VOICE_FOLDERS.some((folder) => existsSync(path.join(folder, tool))));

test('a recording sent where its tools are missing is answered with their names', { ...LIMIT, skip: !missing.length && 'ffmpeg and yap are both installed' }, async (t) => {
  const server = await start(t);
  const answer = await ask(server.port, '/transcribe?locale=fr-FR', { method: 'POST', headers: { cookie: server.cookie, origin: `http://127.0.0.1:${server.port}` }, body: 'sound' });
  assert.deepEqual([head(answer), JSON.parse(answer.text)], [{ status: 503, 'content-type': JSON_TYPE, 'cache-control': 'no-store' }, { missing }]);
});
