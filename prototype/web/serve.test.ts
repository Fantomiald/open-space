import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { after, before, test } from 'node:test';
import { brotliDecompressSync } from 'node:zlib';
import { serve, upstreamOf } from './serve.ts';

const root = mkdtempSync(path.join(os.tmpdir(), 'atrium-web-'));
const folder = path.join(root, 'page');
mkdirSync(folder);
writeFileSync(path.join(folder, 'index.html'), '<title>page</title>');
writeFileSync(path.join(folder, 'app.wasm'), 'wasm '.repeat(500));
writeFileSync(path.join(root, 'secret.txt'), 'outside the folder');

/** What reached the server behind, one line per request. */
const reached: string[] = [];
const upstream = http.createServer((request, response) => {
  reached.push(`${request.method} ${request.url} ${request.headers.host} ${request.headers.origin ?? '-'}`);
  response.writeHead(303, { 'Set-Cookie': 'poste_session=k; HttpOnly', Location: '/' }).end();
});
upstream.on('upgrade', (request, socket) => {
  reached.push(`UPGRADE ${request.url} ${request.headers.host} ${request.headers.origin} ${request.headers.cookie}`);
  socket.end('HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\nfrom the server');
});

let server: http.Server;
let port = 0;
let behind = 0;

const listening = async (one: net.Server) => {
  await once(one, 'listening');
  return (one.address() as net.AddressInfo).port;
};

before(async () => {
  behind = await listening(upstream.listen(0, '127.0.0.1'));
  server = serve({ folder, upstream: behind, port: 0 });
  port = await listening(server);
});

after(() => {
  server.close();
  server.closeAllConnections();
  upstream.close();
  upstream.closeAllConnections();
  rmSync(root, { recursive: true, force: true });
});

/** The request as written, and all that comes back: nothing tidies the path or adds a header. */
async function raw(head: string[], to = port) {
  const socket = net.connect(to, '127.0.0.1');
  // not ended: a server that reads an end may close before it has answered
  socket.write(`${head.join('\r\n')}\r\n\r\n`);
  const chunks: Buffer[] = [];
  socket.on('data', (chunk: Buffer) => chunks.push(chunk));
  await once(socket, 'close');
  return Buffer.concat(chunks).toString('latin1');
}

const get = (target: string, more: string[] = [], host = `127.0.0.1:${port}`) => raw([`GET ${target} HTTP/1.1`, `Host: ${host}`, 'Connection: close', ...more]);
const status = (answer: string) => Number(answer.split(' ')[1]);

test('the folder is served with the types a browser asks of a page', async () => {
  const page = await get('/');
  assert.equal(status(page), 200);
  assert.match(page, /content-type: text\/html/i);
  assert.match(page, /<title>page<\/title>/);
  assert.match(await get('/app.wasm?v=1'), /content-type: application\/wasm/i);
  assert.equal(status(await get('/missing.js')), 404);
});

test('what is asked compressed comes compressed', async () => {
  const answer = await fetch(`http://127.0.0.1:${port}/app.wasm`, { headers: { 'accept-encoding': 'br' } });
  assert.equal(answer.headers.get('content-encoding'), 'br');
  // fetch decompresses by itself
  assert.equal(await answer.text(), 'wasm '.repeat(500));
  const bytes = Buffer.from((await get('/app.wasm', ['Accept-Encoding: br'])).split('\r\n\r\n')[1] ?? '', 'latin1');
  assert.ok(bytes.length < 200);
  assert.equal(brotliDecompressSync(bytes).toString(), 'wasm '.repeat(500));
});

test('nothing outside the folder is served', async () => {
  for (const target of ['/../secret.txt', '/%2e%2e/secret.txt', '/..%2fsecret.txt', '/%00', '/%']) {
    const answer = await get(target);
    assert.ok(status(answer) >= 400, `${target}: ${answer}`);
    assert.doesNotMatch(answer, /outside the folder/);
  }
});

test('a request under another name is refused, so that no other site can read through it', async () => {
  reached.length = 0;
  assert.equal(status(await get('/pair?secret=a', [], `evil.example:${port}`)), 403);
  assert.equal(status(await get('/', [], '127.0.0.1:1')), 403);
  assert.deepEqual(reached, []);
});

test('the pair link is the server\'s, under its own name', async () => {
  reached.length = 0;
  const answer = await get('/pair?secret=a', [], `localhost:${port}`);
  assert.equal(status(answer), 303);
  assert.match(answer, /set-cookie: poste_session=k/i);
  assert.deepEqual(reached, [`GET /pair?secret=a 127.0.0.1:${behind} -`]);
});

const upgrade = (origin: string | null, target = '/ws') => raw([
  `GET ${target} HTTP/1.1`, `Host: 127.0.0.1:${port}`, 'Connection: Upgrade', 'Upgrade: websocket', 'Cookie: poste_session=k',
  ...(origin === null ? [] : [`Origin: ${origin}`]),
]);

test('the WebSocket of the page goes through, with the cookie the browser holds and no other', async () => {
  reached.length = 0;
  const answer = await upgrade(`http://127.0.0.1:${port}`);
  assert.match(answer, /^HTTP\/1\.1 101/);
  assert.match(answer, /from the server$/);
  assert.deepEqual(reached, [`UPGRADE /ws 127.0.0.1:${behind} http://127.0.0.1:${behind} poste_session=k`]);
});

test('a WebSocket opened by another page is refused before it reaches the server', async () => {
  reached.length = 0;
  for (const origin of ['http://evil.example', `http://localhost:${port}`, `http://127.0.0.1:${behind}`, null]) {
    assert.equal(status(await upgrade(origin)), 403, String(origin));
  }
  assert.equal(status(await upgrade(`http://127.0.0.1:${port}`, '/browser/a/view')), 403);
  assert.deepEqual(reached, []);
});

test('a server that is not there is said, and the next try can find it back', async () => {
  const gone = net.createServer().listen(0, '127.0.0.1');
  const nobody = await listening(gone);
  gone.close();
  const alone = serve({ folder, upstream: nobody, port: 0 });
  const own = await listening(alone);
  const head = [`Host: 127.0.0.1:${own}`];
  assert.equal(status(await raw(['GET /pair?secret=a HTTP/1.1', ...head, 'Connection: close'], own)), 502);
  assert.equal(await raw(['GET /ws HTTP/1.1', ...head, 'Connection: Upgrade', 'Upgrade: websocket', `Origin: http://127.0.0.1:${own}`], own), '');
  alone.close();
});

test('only a throwaway server of this computer is served', () => {
  assert.deepEqual(upstreamOf('http://127.0.0.1:5000/pair?secret=a'), { port: 5000, path: '/pair?secret=a' });
  assert.deepEqual(upstreamOf(' http://localhost:5000/pair?secret=a\n'), { port: 5000, path: '/pair?secret=a' });
  assert.throws(() => upstreamOf('http://127.0.0.1:4848/pair?secret=a'), /4848/);
  for (const wrong of [undefined, '', 'http://example.com:5000/pair?secret=a', 'https://127.0.0.1:5000/pair?secret=a', 'http://127.0.0.1:5000/other?secret=a']) {
    assert.throws(() => upstreamOf(wrong), /ATRIUM_PAIR/, String(wrong));
  }
});
