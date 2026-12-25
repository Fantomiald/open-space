import assert from 'node:assert/strict';
import { resolveInside } from './paths.ts';
import { execFileSync } from 'node:child_process';
import { chmodSync, linkSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, symlinkSync, truncateSync, writeFileSync } from 'node:fs';
import fsPromises from 'node:fs/promises';
import http from 'node:http';
import { syncBuiltinESMExports } from 'node:module';
import { createHash, type webcrypto } from 'node:crypto';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { after, before, describe, it } from 'node:test';
import WebSocket from 'ws';
import { createWebServer } from './http.ts';
import type { McpReply } from './mcp.ts';
import { allowPhone, deviceCookie, loopbackPolicy } from './security.ts';
import { Devices } from './devices.ts';
import { allowable, deniable } from './push.ts';
import type { SessionInfo } from '../shared/protocol.ts';
import { DEFAULT_DEVICE_PERMISSIONS, type DevicePermissions } from '../shared/devices.ts';
import { ModelMissing } from './dictation.ts';
import { VoiceUnavailable } from './voice.ts';

const SECRET = 'test-secret';
const UPDATE_SIGNATURE = Buffer.alloc(256, 7).toString('base64');
const BUNDLE = Buffer.alloc(3_000_001, 'var bundle;é');
const sha256 = (bytes: string | Buffer) => createHash('sha256').update(bytes).digest('hex');
const COOKIE = `poste_session=${SECRET}`;
let base: string;
let server: ReturnType<typeof createWebServer>['server'];
let hooksServer: ReturnType<typeof createWebServer>['hooksServer'];
let port: number;
let hooksPort: number;
let updatesDir: string;
let modsServer: ReturnType<typeof createWebServer>['modsServer'];
let modsPort: number;
let connections = 0;
const CONNECTION = '0123456789abcdef';
const HOOK_ID = 'abcdef1234';
const HOOK_TOKEN = 't'.repeat(43);
const hooked: string[] = [];
const dictated: string[] = [];
const droppedFiles: string[] = [];
const filmed = path.join(mkdtempSync(path.join(os.tmpdir(), 'film-')), 'film.mp4');
writeFileSync(filmed, 'film-bytes');
let externalKey: string | null = null;
/** what the MCP server's answer adds to the echo, set by a test */
let mcpExtra: Partial<McpReply> = {};

/**
 * A raw POST, with the Host and headers given (a tunnel passes its own public name as Host). A number as `body` only
 * declares that Content-Length and sends nothing: a server that refuses it and closes with the body unread resets the
 * socket, and on Windows the reset drops its answer before we read it.
 */
function rawPost(target: string, body: string | number, headers: Record<string, string> = {}, host = `127.0.0.1:${port}`, to = port): Promise<{ status: number; body: string }> {
  return new Promise((resolve, reject) => {
    const socket = net.connect(to, '127.0.0.1');
    let data = '';
    socket.on('data', (chunk) => { data += chunk; });
    socket.on('close', () => resolve({ status: Number(data.slice(9, 12)), body: data.split('\r\n\r\n')[1] ?? '' }));
    socket.on('error', reject);
    const extra = Object.entries(headers).map(([name, value]) => `${name}: ${value}\r\n`).join('');
    const [length, sent] = typeof body === 'number' ? [body, ''] : [Buffer.byteLength(body), body];
    socket.write(`POST ${target} HTTP/1.1\r\nHost: ${host}\r\nContent-Length: ${length}\r\n${extra}Connection: close\r\n\r\n${sent}`);
  });
}

function freePort(): Promise<number> {
  return new Promise((resolve) => {
    const probe = net.createServer().listen(0, '127.0.0.1', () => {
      const { port: free } = probe.address() as net.AddressInfo;
      probe.close(() => resolve(free));
    });
  });
}

/** Sends a raw HTTP request, so the request target reaches the server exactly as written (fetch would normalise it). */
function rawRequest(target: string, host = `127.0.0.1:${port}`, to = port, headers: Record<string, string> = {}): Promise<{ status: number; body: string }> {
  const extra = Object.entries(headers).map(([name, value]) => `${name}: ${value}\r\n`).join('');
  return new Promise((resolve, reject) => {
    const socket = net.connect(to, '127.0.0.1');
    let data = '';
    socket.on('data', (chunk) => { data += chunk; });
    socket.on('close', () => resolve({ status: Number(data.slice(9, 12)), body: data.split('\r\n\r\n')[1] ?? '' }));
    socket.on('error', reject);
    socket.write(`GET ${target} HTTP/1.1\r\nHost: ${host}\r\n${extra}Connection: close\r\n\r\n`);
  });
}

function openSocket(options: { cookie?: string; origin?: string; host?: string } = {}): Promise<'open' | 'rejected'> {
  return new Promise((resolve) => {
    const headers: Record<string, string> = {};
    if (options.host) headers.Host = options.host;
    if (options.cookie) headers.Cookie = options.cookie;
    const socket = new WebSocket(`ws://127.0.0.1:${port}/ws`, { origin: options.origin, headers });
    socket.on('open', () => { socket.close(); resolve('open'); });
    socket.on('error', () => resolve('rejected'));
  });
}

before(async () => {
  base = mkdtempSync(path.join(os.tmpdir(), 'office-http-'));
  const distDir = path.join(base, 'dist');
  mkdirSync(distDir);
  writeFileSync(path.join(distDir, 'index.html'), '<!doctype html><title>shell</title>');
  writeFileSync(path.join(base, 'secret.txt'), 'top secret');
  symlinkSync(path.join(base, 'secret.txt'), path.join(distDir, 'leak.txt'));
  writeFileSync(path.join(distDir, 'logo.svg'), '<svg xmlns="http://www.w3.org/2000/svg"/>');
  const soundsDir = path.join(base, 'sounds');
  mkdirSync(soundsDir);
  writeFileSync(path.join(soundsDir, 'error.wav'), 'RIFF');
  symlinkSync(path.join(base, 'secret.txt'), path.join(soundsDir, 'leak.wav'));
  mkdirSync(path.join(base, 'attachments'));
  writeFileSync(path.join(base, 'attachments', `${'a'.repeat(64)}.png`), 'PNG');
  writeFileSync(path.join(base, 'attachments', `${'b'.repeat(64)}.html`), '<script>alert(1)</script>');
  writeFileSync(path.join(base, 'attachments', `${'f'.repeat(64)}.html`), '<img src="/_blob/0a1b"><img src="img/cover.png">');
  writeFileSync(path.join(base, 'attachments', `${'9'.repeat(64)}.bundle`), JSON.stringify({ page: `${'f'.repeat(64)}.html`, files: { '_blob/0a1b': `${'a'.repeat(64)}.png`, 'img/cover.png': `${'a'.repeat(64)}.png`, 'away.txt': '../secret.txt' } }));
  writeFileSync(path.join(base, 'attachments', `${'d'.repeat(64)}.mp4`), '0123456789');
  writeFileSync(path.join(base, 'attachments', `${'e'.repeat(64)}.md`), '# Énigmes\n<script>alert(1)</script>');
  writeFileSync(path.join(base, 'attachments', `${'c'.repeat(64)}.svg`), '<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>');
  const kitDir = path.join(base, 'mod-kit');
  mkdirSync(kitDir);
  writeFileSync(path.join(kitDir, 'kit.css'), 'body{}');
  const modDir = path.join(base, 'mods', 'ventes');
  mkdirSync(path.join(modDir, 'data'), { recursive: true });
  writeFileSync(path.join(modDir, 'index.html'), '<!doctype html><p>ventes</p>');
  writeFileSync(path.join(modDir, 'data', 'today.json'), '[]');
  updatesDir = path.join(base, 'mobile-updates');
  mkdirSync(path.join(updatesDir, 'updates', 'u-1'), { recursive: true });
  writeFileSync(path.join(updatesDir, 'updates', 'u-1', 'manifest.json'), '{"id":"u-1","runtimeVersion":"rt-1"}');
  writeFileSync(path.join(updatesDir, 'updates', 'u-1', 'signature.txt'), UPDATE_SIGNATURE);
  mkdirSync(path.join(updatesDir, 'runtimes', 'rt-1'), { recursive: true });
  writeFileSync(path.join(updatesDir, 'runtimes', 'rt-1', 'latest.json'), '{"id":"u-1"}');
  mkdirSync(path.join(updatesDir, 'assets'));
  writeFileSync(path.join(updatesDir, 'assets', sha256(BUNDLE)), BUNDLE);
  port = await freePort();
  hooksPort = await freePort();
  modsPort = await freePort();
  const created = createWebServer({
    simulators: { follow: () => () => {}, watch: async (id, res) => { res.writeHead(200).end(`live ${id}`); }, stream: async (id, socket) => { socket.send(`video ${id}`); }, capture: async (id) => { if (id !== 's1') throw new Error('none'); return Buffer.from('png'); }, film: (id) => (id === 's1' ? filmed : null), drop: async (upload, name, bytes) => { droppedFiles.push(`${upload} ${name} ${bytes}`); return name !== 'refused'; } },
    policy: loopbackPolicy([port], SECRET), distDir, soundsDir: path.join(base, 'sounds'), attachmentsDir: path.join(base, 'attachments'), uploadsDir: path.join(base, 'uploads'), dev: false, devPort: 5174,
    onConnection: () => { connections++; }, log: () => {},
    transcribe: async (bytes, locale) => {
      if (bytes.toString() === 'silence') throw new VoiceUnavailable(['yap']);
      return `${bytes.toString()} (${locale})`;
    },
    dictation: {
      status: (canInstall) => ({ state: 'missing', total: 5, canInstall }), warm: () => { dictated.push('warm'); }, install: () => { dictated.push('install'); }, cancelInstall: () => { dictated.push('cancel'); },
      hear: async (speech, rate) => { if (!speech.length) throw new ModelMissing(); return `${speech} at ${rate}`; },
    },
    sessionFile: (sessionId, relative) => (sessionId === 's1' ? resolveInside(distDir, relative) : null),
    hooks: async (id, token, body) => {
      if (id !== HOOK_ID || token !== HOOK_TOKEN) return 'unknown';
      if (body.includes('refuse-me')) return { refused: 'No such account "x". Nothing started.' };
      hooked.push(body);
      return 'started';
    },
    mcp: {
      key: (sessionId) => `key-of-${sessionId}`, known: (sessionId) => sessionId === 's1', external: () => externalKey,
      messenger: (botId) => (botId === 'bot00001' ? 'bot-key' : null),
      handle: async (caller, body) => ({ status: 200, json: { caller, body }, ...mcpExtra }),
    },
    tools: {
      known: (sessionId, connection) => sessionId === 's1' && connection === CONNECTION, key: (sessionId, connection) => `key-of-${sessionId}-${connection}`,
      relay: async (connection, { method, body }, res) => { res.end(`${method} ${connection} ${body}`); },
      answer: ({ state, code }) => (state === 'waited' ? (code ? 'done' : 'refused') : 'unknown'),
    },
    mods: { kitDir, port: modsPort, key: (id) => `key-of-${id}`, file: (id, relative) => (id === 'ventes' ? resolveInside(modDir, relative || 'index.html') : null) },
    mobileUpdatesDir: updatesDir,
  });
  ({ server, hooksServer, modsServer } = created);
  await new Promise<void>((resolve) => server.listen(port, '127.0.0.1', resolve));
  await new Promise<void>((resolve) => hooksServer.listen(hooksPort, '127.0.0.1', resolve));
  await new Promise<void>((resolve) => modsServer.listen(modsPort, '127.0.0.1', resolve));
});

after(() => {
  server.close();
  server.closeAllConnections();
  hooksServer.close();
  modsServer.close();
  rmSync(base, { recursive: true, force: true, maxRetries: 10 });
});

describe('HTTP requests', () => {
  it('serves the app shell with a restrictive CSP', async () => {
    const res = await fetch(`http://127.0.0.1:${port}/`);
    assert.equal(res.status, 200);
    assert.match(res.headers.get('content-security-policy') ?? '', /script-src 'self'/);
  });

  // The "//" request target used to throw inside the async handler and terminate the process.
  for (const target of ['//', '/\\', '//evil.example/x']) {
    it(`answers 400 to the target ${JSON.stringify(target)} and stays alive`, async () => {
      const { status } = await rawRequest(target);
      assert.equal(status, 400);
      assert.equal((await fetch(`http://127.0.0.1:${port}/`)).status, 200);
    });
  }

  it('answers 400 to a malformed percent-encoding', async () => {
    const { status } = await rawRequest('/%E0%A4%A');
    assert.equal(status, 400);
    assert.equal((await fetch(`http://127.0.0.1:${port}/`)).status, 200);
  });

  it('serves the mobile app\'s updates without a cookie: its signed manifest and its assets, under our names only', async () => {
    const asked = { 'expo-platform': 'ios', 'expo-runtime-version': 'rt-1', 'expo-protocol-version': '1', 'expo-expect-signature': 'sig, keyid="main", alg="rsa-v1_5-sha256"' };
    const manifest = await fetch(`http://127.0.0.1:${port}/mobile-updates/manifest`, { headers: asked });
    assert.equal(manifest.status, 200);
    assert.match(manifest.headers.get('content-type') ?? '', /^multipart\/mixed; boundary=/);
    const body = await manifest.text();
    assert.ok(body.includes(`expo-signature: sig="${UPDATE_SIGNATURE}", keyid="main"`));
    assert.ok(body.includes('\r\n\r\n{"id":"u-1","runtimeVersion":"rt-1"}\r\n--'));
    assert.equal((await fetch(`http://127.0.0.1:${port}/mobile-updates/manifest`, { headers: { ...asked, 'expo-current-update-id': 'u-1' } })).status, 204);
    assert.equal((await fetch(`http://127.0.0.1:${port}/mobile-updates/manifest`, { headers: { ...asked, 'expo-runtime-version': 'other' } })).status, 204);
    assert.equal((await fetch(`http://127.0.0.1:${port}/mobile-updates/manifest`, { headers: { ...asked, 'expo-platform': 'android' } })).status, 204);
    const asset = await fetch(`http://127.0.0.1:${port}/mobile-updates/assets/${sha256(BUNDLE)}`);
    assert.equal(asset.status, 200);
    assert.equal(asset.headers.get('content-length'), String(BUNDLE.length));
    assert.ok(BUNDLE.equals(Buffer.from(await asset.arrayBuffer())), 'byte for byte');
    const head = await fetch(`http://127.0.0.1:${port}/mobile-updates/assets/${sha256(BUNDLE)}`, { method: 'HEAD' });
    assert.equal(head.headers.get('content-length'), String(BUNDLE.length));
    assert.equal((await fetch(`http://127.0.0.1:${port}/mobile-updates/assets/${'0'.repeat(64)}`)).status, 404);
    assert.equal((await fetch(`http://127.0.0.1:${port}/mobile-updates/other`)).status, 404);
    assert.equal((await rawRequest('/mobile-updates/manifest', 'rebind.attacker.example')).status, 403);
  });

  describe('the updates folder, once a session wrote in it', { skip: process.platform === 'win32' && 'links and pipes need POSIX' }, () => {
    const at = (...parts: string[]) => path.join(updatesDir, ...parts);
    const asset = (hex: string) => fetch(`http://127.0.0.1:${port}/mobile-updates/assets/${hex}`, { signal: AbortSignal.timeout(2000) });
    const manifest = () => fetch(`http://127.0.0.1:${port}/mobile-updates/manifest`, { headers: { 'expo-platform': 'ios', 'expo-runtime-version': 'rt-1', 'expo-expect-signature': 'sig' }, signal: AbortSignal.timeout(2000) });
    const replaced = async (file: string, put: () => void, check: () => Promise<void>) => {
      renameSync(file, `${file}.kept`);
      try { put(); await check(); } finally { rmSync(file, { recursive: true, force: true }); renameSync(`${file}.kept`, file); }
    };

    it('gives no key through a hard link, as an asset, a manifest or a signature', async () => {
      const secret = path.join(base, 'secret.txt');
      linkSync(secret, at('assets', 'b'.repeat(64)));
      assert.equal((await asset('b'.repeat(64))).status, 404);
      for (const name of ['manifest.json', 'signature.txt']) {
        const file = at('updates', 'u-1', name);
        await replaced(file, () => linkSync(secret, file), async () => assert.equal((await manifest()).status, 204, name));
      }
      assert.equal((await manifest()).status, 200);
    });

    it('follows no linked folder, the updates folder itself included', async () => {
      for (const folder of [at('assets'), at('updates'), at('updates', 'u-1'), at('runtimes'), at('runtimes', 'rt-1'), updatesDir]) {
        await replaced(folder, () => symlinkSync(`${folder}.kept`, folder), async () => {
          if (folder === at('assets') || folder === updatesDir) assert.equal((await asset(sha256(BUNDLE))).status, 404, folder);
          if (folder !== at('assets')) assert.equal((await manifest()).status, 204, folder);
        });
      }
    });

    it('stays up and gives nothing when a link or a pipe takes the place of a file already checked', async () => {
      const file = at('assets', sha256(BUNDLE));
      const original = fsPromises.realpath;
      const elsewhere = path.join(base, 'elsewhere');
      writeFileSync(elsewhere, BUNDLE);
      for (const swap of [() => symlinkSync(elsewhere, file), () => execFileSync('mkfifo', [file])]) {
        await replaced(file, () => writeFileSync(file, BUNDLE), async () => {
          let swapped = false;
          Object.assign(fsPromises, { realpath: async (asked: string) => {
            const real = await original(asked);
            if (!swapped && real.endsWith(sha256(BUNDLE))) { swapped = true; rmSync(file); swap(); }
            return real;
          } });
          syncBuiltinESMExports();
          try {
            assert.equal((await asset(sha256(BUNDLE))).status, 404);
            assert.ok(swapped);
          } finally {
            Object.assign(fsPromises, { realpath: original });
            syncBuiltinESMExports();
          }
        });
      }
      assert.equal((await asset(sha256(BUNDLE))).status, 200);
    });

    it('answers 404 for a file it cannot read, and cuts an asset rewritten while it is sent', async () => {
      const file = at('assets', sha256(BUNDLE));
      await replaced(file, () => { writeFileSync(file, BUNDLE); chmodSync(file, 0); }, async () => {
        if (process.getuid?.() !== 0) assert.equal((await asset(sha256(BUNDLE))).status, 404);
      });
      await replaced(file, () => symlinkSync(file, file), async () => assert.equal((await asset(sha256(BUNDLE))).status, 404));
      const large = Buffer.alloc(40_000_000, 'large');
      writeFileSync(at('assets', sha256(large)), large);
      const res = await new Promise<http.IncomingMessage>((resolve, reject) => { http.get(`http://127.0.0.1:${port}/mobile-updates/assets/${sha256(large)}`, resolve).on('error', reject); });
      assert.equal(res.statusCode, 200);
      truncateSync(at('assets', sha256(large)), 0);
      await assert.rejects(async () => { for await (const _ of res); }, { code: 'ECONNRESET' });
      assert.equal((await asset(sha256(BUNDLE))).status, 200);
    });

    it('neither waits on a named pipe nor reads a manifest too big', async () => {
      const pipe = at('assets', 'c'.repeat(64));
      execFileSync('mkfifo', [pipe]);
      assert.equal((await asset('c'.repeat(64))).status, 404);
      const file = at('updates', 'u-1', 'manifest.json');
      await replaced(file, () => writeFileSync(file, `{"id":"u-1","runtimeVersion":"rt-1"}${' '.repeat(2_000_000)}`), async () => assert.equal((await manifest()).status, 204));
    });
  });

  it('refuses a foreign Host header (DNS rebinding)', async () => {
    assert.equal((await rawRequest('/', 'rebind.attacker.example')).status, 403);
    assert.equal((await rawRequest('/', 'localhost:1')).status, 403);
  });

  it('serves the sounds made at startup, nothing outside their folder', async () => {
    const sound = await fetch(`http://127.0.0.1:${port}/sounds/error.wav`);
    assert.equal(sound.status, 200);
    assert.equal(sound.headers.get('content-type'), 'audio/wav');
    assert.equal((await fetch(`http://127.0.0.1:${port}/sounds/missing.wav`)).status, 404);
    assert.equal((await fetch(`http://127.0.0.1:${port}/sounds/leak.wav`)).status, 404);
  });

  it('serves the pictures, PDFs, videos and sounds of a session’s folder to its explorer, and nothing else', async () => {
    const file = (at: string) => fetch(`http://127.0.0.1:${port}/files/${at}`, { headers: { Cookie: COOKIE } });
    assert.equal((await fetch(`http://127.0.0.1:${port}/files/s1/logo.svg`)).status, 401);
    const res = await file('s1/logo.svg');
    assert.equal(res.status, 200);
    assert.equal(res.headers.get('content-type'), 'image/svg+xml');
    assert.match(res.headers.get('content-security-policy') ?? '', /sandbox/);
    for (const refused of ['s1/index.html', 's2/logo.svg', 's1/..%2Fsecret.txt', 's1/leak.txt', 's1/%E0%A4%A']) assert.equal((await file(refused)).status, 404, refused);
  });

  it('serves the pictures sent with messages to a paired browser only, by their exact name', async () => {
    const picture = `http://127.0.0.1:${port}/attachments/${'a'.repeat(64)}.png`;
    assert.equal((await fetch(picture)).status, 401);
    const res = await fetch(picture, { headers: { Cookie: COOKIE } });
    assert.equal(res.status, 200);
    assert.equal(res.headers.get('content-type'), 'image/png');
    assert.equal((await fetch(`http://127.0.0.1:${port}/attachments/secret.png`, { headers: { Cookie: COOKIE } })).status, 404);
  });

  it('only downloads a file a session sent that is not a picture, under its own name: an HTML page never runs in the page', async () => {
    const res = await fetch(`http://127.0.0.1:${port}/attachments/${'b'.repeat(64)}.html?name=${encodeURIComponent('rapport final.html')}`, { headers: { Cookie: COOKIE } });
    assert.equal(res.status, 200);
    assert.equal(res.headers.get('content-type'), 'application/octet-stream');
    assert.equal(res.headers.get('content-disposition'), 'attachment; filename="rapport final.html"');
  });

  it('shows a published page asked without a name in a sandbox of its own origin, framed by Atrium only', async () => {
    const res = await fetch(`http://127.0.0.1:${port}/attachments/${'b'.repeat(64)}.html`, { headers: { Cookie: COOKIE } });
    assert.equal(res.headers.get('content-type'), 'text/html; charset=utf-8');
    const csp = res.headers.get('content-security-policy') ?? '';
    assert.match(csp, /^sandbox allow-scripts /);
    assert.doesNotMatch(csp, /allow-same-origin/);
    assert.match(csp, /frame-ancestors 'self'/);
    assert.match(await res.text(), /^<!doctype html>.*<script>alert\(1\)<\/script><script>addEventListener\('keydown'.*'open-space:escape'.*<\/script>$/s, 'wrapped like claude.ai does, Escape passed on to Atrium');
  });

  it('serves a published page with its files under its bundle, without the cookie its sandbox cannot send', async () => {
    const site = `http://127.0.0.1:${port}/pages/${'9'.repeat(64)}/`;
    const res = await fetch(site);
    assert.equal(res.status, 200);
    const csp = res.headers.get('content-security-policy') ?? '';
    assert.match(csp, /^sandbox allow-scripts /);
    assert.match(csp, new RegExp(`default-src ${site} https:`), 'it may load its own files, nothing else of Atrium');
    assert.match(await res.text(), new RegExp(`<img src="/pages/${'9'.repeat(64)}/_blob/0a1b"><img src="img/cover.png"><script>.*open-space:escape.*</script>$`), 'an asset is found under the bundle');
    for (const file of ['_blob/0a1b', 'img/cover.png']) assert.equal(await (await fetch(`${site}${file}`)).text(), 'PNG');
    assert.equal((await fetch(`${site}away.txt`)).status, 404, 'only a stored file');
    assert.equal((await fetch(`${site}missing.png`)).status, 404);
    assert.equal((await fetch(`http://127.0.0.1:${port}/pages/${'8'.repeat(64)}/`)).status, 404, 'no such bundle');
  });

  it('plays a video by ranges, as a browser asks for it', async () => {
    const video = `http://127.0.0.1:${port}/attachments/${'d'.repeat(64)}.mp4`;
    const whole = await fetch(video, { headers: { Cookie: COOKIE } });
    assert.deepEqual([whole.status, whole.headers.get('content-type'), whole.headers.get('accept-ranges'), await whole.text()], [200, 'video/mp4', 'bytes', '0123456789']);
    const part = await fetch(video, { headers: { Cookie: COOKIE, Range: 'bytes=2-5' } });
    assert.deepEqual([part.status, part.headers.get('content-range'), await part.text()], [206, 'bytes 2-5/10', '2345']);
    const end = await fetch(video, { headers: { Cookie: COOKIE, Range: 'bytes=-3' } });
    assert.equal(await end.text(), '789');
    assert.equal((await fetch(video, { headers: { Cookie: COOKIE, Range: 'bytes=20-' } })).status, 416);
    assert.equal((await fetch(video)).status, 401);
  });

  it('shows an SVG as a picture that can run nothing, even opened on its own', async () => {
    const res = await fetch(`http://127.0.0.1:${port}/attachments/${'c'.repeat(64)}.svg`, { headers: { Cookie: COOKIE } });
    assert.equal(res.headers.get('content-type'), 'image/svg+xml');
    assert.match(res.headers.get('content-security-policy') ?? '', /^sandbox; default-src 'none'/);
  });

  it('shows a text file as plain text that can run nothing, and downloads it when asked under its name', async () => {
    const text = `http://127.0.0.1:${port}/attachments/${'e'.repeat(64)}.md`;
    const res = await fetch(text, { headers: { Cookie: COOKIE } });
    assert.deepEqual([res.headers.get('content-type'), res.headers.get('content-security-policy'), await res.text()], ['text/plain; charset=utf-8', 'sandbox', '# Énigmes\n<script>alert(1)</script>']);
    const named = await fetch(`${text}?name=enigmes.md`, { headers: { Cookie: COOKIE } });
    assert.equal(named.headers.get('content-disposition'), 'attachment; filename="enigmes.md"');
    assert.equal((await fetch(text)).status, 401);
  });

  it('keeps a file sent from Atrium’s own page with the cookie, under its name, and refuses it from anywhere else', async () => {
    const send = (headers: Record<string, string>) => fetch(`http://127.0.0.1:${port}/upload?name=${encodeURIComponent('../../rapport final.zip')}`, { method: 'POST', body: 'PK zip', headers });
    const own = { Cookie: COOKIE, Origin: `http://127.0.0.1:${port}` };
    assert.equal((await send({ Cookie: COOKIE, Origin: 'https://evil.example' })).status, 403);
    assert.equal((await send({ Origin: own.Origin })).status, 403, 'no cookie');
    const res = await send(own);
    assert.equal(res.status, 200);
    const { id, size } = await res.json() as { id: string; size: number };
    assert.match(id, /^[0-9a-f]{16}\/rapport final\.zip$/);
    assert.equal(size, 6);
    assert.equal(readFileSync(path.join(base, 'uploads', id), 'utf8'), 'PK zip');
    assert.equal((await fetch(`http://127.0.0.1:${port}/upload`, { headers: own })).status, 405);
  });

  it('makes a recording from Atrium’s own page into text, and says which tool is missing', async () => {
    const own = { Cookie: COOKIE, Origin: `http://127.0.0.1:${port}` };
    const send = (body: string, headers: Record<string, string>, locale = 'fr-FR') => fetch(`http://127.0.0.1:${port}/transcribe?locale=${locale}`, { method: 'POST', body, headers });
    assert.equal((await send('bonjour', { Cookie: COOKIE, Origin: 'https://evil.example' })).status, 403);
    assert.equal((await send('bonjour', { Origin: own.Origin })).status, 403, 'no cookie');
    assert.equal((await send('bonjour', own, '../x')).status, 400);
    const heard = await send('bonjour', own);
    assert.equal(heard.status, 200);
    assert.deepEqual(await heard.json(), { text: 'bonjour (fr-FR)' });
    const silent = await send('silence', own);
    assert.equal(silent.status, 503);
    assert.deepEqual(await silent.json(), { missing: ['yap'] });
    assert.equal((await fetch(`http://127.0.0.1:${port}/transcribe?locale=fr-FR`, { headers: own })).status, 405);
  });

  it('hears what is dictated and installs its model, only from Atrium’s own page', async () => {
    const at = `http://127.0.0.1:${port}`;
    const own = { Cookie: COOKIE, Origin: at };
    const say = (body: string) => fetch(`${at}/transcribe`, { method: 'POST', body, headers: { ...own, 'Content-Type': 'audio/l16;rate=16000' } });
    assert.deepEqual(await (await say('ab')).json(), { text: 'ab at 16000' });
    const missing = await say('');
    assert.deepEqual([missing.status, await missing.json()], [503, { model: 'missing' }]);
    const status = await fetch(`${at}/dictation/model`, { headers: { Cookie: COOKIE } });
    assert.deepEqual(await status.json(), { state: 'missing', total: 5, canInstall: true });
    assert.equal((await fetch(`${at}/dictation/model`)).status, 403, 'no cookie');
    assert.equal((await fetch(`${at}/dictation/model`, { method: 'POST', headers: { Cookie: COOKIE, Origin: 'https://evil.example' } })).status, 403);
    assert.deepEqual(dictated, []);
    for (const [method, route] of [['POST', 'model'], ['DELETE', 'model'], ['POST', 'warm']]) assert.equal((await fetch(`${at}/dictation/${route}`, { method, headers: own })).status, 200);
    assert.deepEqual(dictated, ['install', 'cancel', 'warm']);
    assert.equal((await fetch(`${at}/dictation/other`, { headers: own })).status, 404);
  });

  it('gives back a file sent to the browser holding the cookie: a video by ranges, an unknown kind downloaded', async () => {
    const own = { Cookie: COOKIE, Origin: `http://127.0.0.1:${port}` };
    const sent = async (name: string, body: string) => ((await (await fetch(`http://127.0.0.1:${port}/upload?name=${encodeURIComponent(name)}`, { method: 'POST', body, headers: own })).json()) as { id: string }).id;
    const at = (id: string) => `http://127.0.0.1:${port}/uploads/${id.split('/').map(encodeURIComponent).join('/')}`;
    const video = at(await sent('clip final.MOV', '0123456789'));
    assert.equal((await fetch(video)).status, 401);
    const part = await fetch(video, { headers: { Cookie: COOKIE, Range: 'bytes=2-5' } });
    assert.equal(part.status, 206);
    assert.equal(part.headers.get('content-type'), 'video/quicktime');
    assert.equal(await part.text(), '2345');
    const archive = await fetch(at(await sent('notes.zip', 'PK')), { headers: { Cookie: COOKIE } });
    assert.equal(archive.headers.get('content-type'), 'application/octet-stream');
    assert.match(archive.headers.get('content-disposition') ?? '', /^attachment; filename\*=UTF-8''notes\.zip$/);
    assert.equal((await fetch(`http://127.0.0.1:${port}/uploads/${'0'.repeat(16)}/missing.pdf`, { headers: { Cookie: COOKIE } })).status, 404);
    assert.equal((await fetch(`http://127.0.0.1:${port}/uploads/..%2F..%2Fsecret.txt`, { headers: { Cookie: COOKIE } })).status, 404);
  });

  it('does not follow a symlink out of dist/', async () => {
    const res = await fetch(`http://127.0.0.1:${port}/leak.txt`);
    assert.doesNotMatch(await res.text(), /top secret/);
  });
});

describe('mods', () => {
  const ventes = () => `ventes.localhost:${modsPort}`;
  // Windows does not resolve the subdomains of localhost: the request goes to 127.0.0.1 under the mod's name
  const fetchMod = (target: string) => new Promise<{ status: number; headers: http.IncomingHttpHeaders; body: string }>((resolve, reject) => {
    http.get({ host: '127.0.0.1', port: modsPort, path: target, headers: { Host: ventes() } }, (res) => {
      let body = '';
      res.on('data', (chunk) => { body += chunk; });
      res.on('end', () => resolve({ status: res.statusCode ?? 0, headers: res.headers, body }));
    }).on('error', reject);
  });

  it('serves a mod’s page under its own name to the key in its address only, sandboxed in that origin, framed by Atrium only', async () => {
    const page = await fetchMod('/mods/key-of-ventes/ventes/');
    assert.equal(page.status, 200);
    assert.match(page.body, /ventes/);
    const csp = String(page.headers['content-security-policy'] ?? '');
    assert.match(csp, /^sandbox allow-scripts allow-same-origin /);
    assert.match(csp, new RegExp(`frame-ancestors http://localhost:${port} http://127\\.0\\.0\\.1:${port};`));
    assert.equal(page.headers['referrer-policy'], 'strict-origin');
    assert.equal((await fetchMod('/mods/key-of-ventes/ventes/data/today.json')).status, 200);
    for (const refused of ['/mods/wrong/ventes/', '/mods/key-of-other/other/', '/mods/key-of-ventes/ventes/missing.js', '/mods/key-of-ventes/../secret.txt']) {
      assert.doesNotMatch((await rawRequest(refused, ventes(), modsPort)).body, /top secret|ventes/, refused);
    }
  });

  it('serves a mod under its own name and on the mods port only', async () => {
    for (const [host, to] of [[`other.localhost:${modsPort}`, modsPort], [`127.0.0.1:${modsPort}`, modsPort], [`localhost:${modsPort}`, modsPort], [`ventes.localhost:${port}`, port], [`127.0.0.1:${port}`, port]] as const) {
      assert.doesNotMatch((await rawRequest('/mods/key-of-ventes/ventes/', host, to)).body, /<p>ventes/, host);
    }
  });

  it('serves the kit to every mod, and lets Atrium’s page frame the mods', async () => {
    const kit = await fetchMod('/mod-kit/kit.css');
    assert.equal(kit.status, 200);
    assert.equal((await rawRequest('/mod-kit/../secret.txt', ventes(), modsPort)).status, 404);
    assert.match((await fetch(`http://127.0.0.1:${port}/`)).headers.get('content-security-policy') ?? '', new RegExp(`frame-src 'self' http://\\*\\.localhost:${modsPort}`));
  });
});

describe('pairing a browser', () => {
  it('sets the session cookie and goes back to the app with the right secret', async () => {
    const res = await fetch(`http://127.0.0.1:${port}/pair?secret=${SECRET}`, { redirect: 'manual' });
    assert.equal(res.status, 303);
    assert.equal(res.headers.get('location'), '/');
    assert.match(res.headers.get('set-cookie') ?? '', /^poste_session=test-secret; .*HttpOnly; SameSite=Strict/);
  });

  it('refuses a wrong secret without setting anything', async () => {
    const res = await fetch(`http://127.0.0.1:${port}/pair?secret=nope`, { redirect: 'manual' });
    assert.equal(res.status, 403);
    assert.equal(res.headers.get('set-cookie'), null);
  });

  it('tells the page whether this browser is authorised', async () => {
    assert.equal((await fetch(`http://127.0.0.1:${port}/pair`)).status, 401);
    assert.equal((await fetch(`http://127.0.0.1:${port}/pair`, { headers: { Cookie: COOKIE } })).status, 204);
  });
});

describe('WebSocket upgrade', () => {
  const origin = () => `http://127.0.0.1:${port}`;

  it('shows a session’s simulator to a page with the cookie only', async () => {
    for (const kind of ['view', 'shot', 'film']) assert.equal((await fetch(`${origin()}/simulator/s1/${kind}`)).status, 401, kind);
    const get = (target: string) => fetch(origin() + target, { headers: { Cookie: COOKIE } });
    assert.equal(await (await get('/simulator/s1/view')).text(), 'live s1');
    assert.equal((await get('/simulator/s1/shot')).headers.get('content-type'), 'image/png');
    assert.equal(await (await get('/simulator/s1.2/view')).text(), 'live s1.2', 'a device beside the session’s own');
    const film = await fetch(`${origin()}/simulator/s1/film`, { headers: { Cookie: COOKIE, Range: 'bytes=2-4' } });
    assert.deepEqual([film.status, film.headers.get('content-type'), await film.text()], [206, 'video/mp4', 'lm-']);
    for (const target of ['/simulator/s2/film', '/simulator/s2/shot', '/simulator/s1/exec', '/simulator/s1']) assert.equal((await get(target)).status, 404, target);
  });

  it('shows its video by a WebSocket, to the same pages, from the app origin', async () => {
    const watch = (headers: Record<string, string>, from?: string, target = 's1.1/live') => new Promise<string>((resolve) => {
      const socket = new WebSocket(`ws://127.0.0.1:${port}/simulator/${target}`, { origin: from, headers });
      socket.on('message', (data: Buffer) => { socket.close(); resolve(data.toString()); });
      socket.on('error', () => resolve('rejected'));
    });
    assert.equal(await watch({ Cookie: COOKIE }, origin()), 'video s1.1');
    assert.equal(await watch({}, origin()), 'rejected');
    assert.equal(await watch({ Cookie: COOKIE }, 'https://evil.example'), 'rejected');
    assert.equal(await watch({ Cookie: COOKIE }, origin(), 's1/view'), 'rejected');
  });

  it('takes the files of an app from Open Space’s own page only', async () => {
    const url = `${origin()}/simulator-app?upload=u1&name=Randos.app/Info.plist`;
    const post = (headers: Record<string, string>, target = url, method = 'POST') => fetch(target, { method, headers, ...(method === 'POST' ? { body: 'plist' } : {}) });
    droppedFiles.length = 0;
    assert.ok([401, 404].includes((await post({ Origin: origin() })).status));
    assert.equal((await post({ Cookie: COOKIE, Origin: 'https://evil.example' })).status, 403);
    assert.equal((await post({ Cookie: COOKIE, Origin: origin() }, url, 'GET')).status, 404);
    assert.deepEqual(droppedFiles, []);
    assert.equal((await post({ Cookie: COOKIE, Origin: origin() })).status, 204);
    assert.deepEqual(droppedFiles, ['u1 Randos.app/Info.plist plist']);
    assert.equal((await post({ Cookie: COOKIE, Origin: origin() }, `${origin()}/simulator-app?upload=u1&name=refused`)).status, 400);
  });

  it('accepts the session cookie from the app origin', async () => {
    assert.equal(await openSocket({ cookie: COOKIE, origin: origin() }), 'open');
    assert.equal(connections, 1);
  });

  it('rejects a missing or wrong cookie', async () => {
    assert.equal(await openSocket({ origin: origin() }), 'rejected');
    assert.equal(await openSocket({ cookie: 'poste_session=nope', origin: origin() }), 'rejected');
  });

  it('rejects a foreign or missing Origin even with the right cookie', async () => {
    assert.equal(await openSocket({ cookie: COOKIE, origin: 'http://evil.example' }), 'rejected');
    assert.equal(await openSocket({ cookie: COOKIE }), 'rejected');
  });

  it('rejects a foreign Host even with the right cookie and Origin', async () => {
    assert.equal(await openSocket({ cookie: COOKIE, origin: origin(), host: 'rebind.attacker.example' }), 'rejected');
  });

  it('survives an upgrade request with a pathological target', async () => {
    await new Promise<void>((resolve) => {
      const socket = net.connect(port, '127.0.0.1');
      socket.on('close', () => resolve());
      socket.resume();
      socket.write(`GET // HTTP/1.1\r\nHost: 127.0.0.1:${port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n`);
    });
    assert.equal((await fetch(`http://127.0.0.1:${port}/`)).status, 200);
  });
});

describe('a phone linked under the Tailscale name', () => {
  const NAME = 'studio.tail0000aa.ts.net';
  const ORIGIN = `https://${NAME}`;
  const devices = new Devices({ file: null });
  let phonePort: number;
  let phoneServer: ReturnType<typeof createWebServer>['server'];
  let phoneBase: string;
  const explorers: boolean[] = [];
  /** what Settings > Devices lets phones do, changed by a test as the desktop would */
  let permissions: DevicePermissions = { ...DEFAULT_DEVICE_PERMISSIONS };
  /** the sessions "Refuser" may answer (index.ts denyFromDevice), and the requests it denied */
  const asking = new Map<string, SessionInfo>();
  const denied: string[] = [];
  const resubscribed: string[] = [];
  const allowed: string[] = [];

  /** A request as `tailscale serve` hands it over: the phone's name as Host. */
  function request(method: string, target: string, headers: Record<string, string> = {}, body = ''): Promise<{ status: number; body: string; cookies: string[]; location?: string }> {
    return new Promise((resolve, reject) => {
      const sent = http.request({ host: '127.0.0.1', port: phonePort, path: target, method, headers: { Host: NAME, ...headers, ...(body ? { 'Content-Length': Buffer.byteLength(body) } : {}) } }, (res) => {
        let data = '';
        res.on('data', (chunk) => { data += chunk; });
        res.on('end', () => resolve({ status: res.statusCode ?? 0, body: data, cookies: res.headers['set-cookie'] ?? [], location: res.headers.location }));
      });
      sent.on('error', reject);
      sent.end(body);
    });
  }
  const postJson = (target: string, json: unknown, cookie = '') => request('POST', target, { Origin: ORIGIN, 'Content-Type': 'application/json', ...(cookie ? { Cookie: cookie } : {}) }, JSON.stringify(json));
  const socket = (cookie: string, proof?: string) => new Promise<'open' | 'rejected'>((resolve) => {
    const ws = new WebSocket(`ws://127.0.0.1:${phonePort}/ws${proof ? `?proof=${proof}` : ''}`, { origin: ORIGIN, headers: { Host: NAME, Cookie: cookie } });
    ws.on('open', () => { ws.close(); resolve('open'); });
    ws.on('error', () => resolve('rejected'));
  });
  const { subtle } = globalThis.crypto;
  let keys: webcrypto.CryptoKeyPair;
  let cookie = '';
  /** what the page does before each WebSocket: a nonce asked with the cookie, signed with the key its browser keeps */
  const proof = async () => {
    const { nonce } = JSON.parse((await postJson('/device/challenge', {}, cookie)).body) as { nonce: string };
    return `${nonce}.${Buffer.from(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, keys.privateKey, new TextEncoder().encode(nonce))).toString('base64url')}`;
  };

  const watchers = new Map<string, () => void>();

  before(async () => {
    phoneBase = mkdtempSync(path.join(os.tmpdir(), 'office-phone-'));
    mkdirSync(path.join(phoneBase, 'dist'));
    writeFileSync(path.join(phoneBase, 'dist', 'index.html'), '<!doctype html><title>shell</title>');
    writeFileSync(path.join(phoneBase, 'dist', 'photo.png'), 'png');
    writeFileSync(path.join(phoneBase, 'dist', 'sw.js'), 'self.addEventListener("fetch", () => {});');
    writeFileSync(path.join(phoneBase, 'dist', 'manifest.webmanifest'), '{"name":"Atrium"}');
    const policy = loopbackPolicy([0], SECRET);
    allowPhone(policy, NAME);
    phonePort = await freePort();
    phoneServer = createWebServer({
      policy, distDir: path.join(phoneBase, 'dist'), soundsDir: phoneBase, attachmentsDir: phoneBase, uploadsDir: phoneBase, dev: false, devPort: 5174, onConnection: () => {}, log: () => {},
      sessionFile: (sessionId, relative, fromDevice) => { explorers.push(fromDevice); return sessionId === 's1' ? resolveInside(path.join(phoneBase, 'dist'), relative) : null; },
      devicePermissions: () => permissions,
      // tells what it was told of the caller (the files themselves: machine-files.test.ts)
      machineFiles: (_req, res, _url, may) => { res.end(JSON.stringify(may)); },
      simulators: { follow: (deviceId, cut) => { watchers.set(deviceId, cut); return () => { watchers.delete(deviceId); }; }, watch: async () => {}, stream: async (id, socket) => { socket.send(`video ${id}`); }, capture: async () => Buffer.from('png'), film: () => filmed, drop: async () => false },
      mcp: { key: (sessionId) => `key-of-${sessionId}`, known: (sessionId) => sessionId === 's1', external: () => 'k'.repeat(43), messenger: () => null, handle: async (caller) => ({ status: 200, json: { caller } }) },
      devices: {
        authenticate: (value, via) => devices.authenticate(value, via)?.id ?? null, challenge: (id) => devices.challenge(id), proofValid: (id, given) => devices.proofValid(id, given),
        offerOpen: (via, kind) => devices.offerOpen(via, kind), link: (input, via, kind) => devices.link(input, via, kind), claim: (requestId, code, via) => devices.claim(requestId, code, via),
        deny: (deviceId, sessionId, requestId) => {
          if (!deniable(asking.get(sessionId), requestId)) return false;
          denied.push(`${deviceId} ${sessionId} ${requestId}`);
          asking.delete(sessionId);
          return true;
        },
        allow: (deviceId, sessionId, requestId) => {
          if (!allowable(asking.get(sessionId), requestId)) return false;
          allowed.push(`${deviceId} ${sessionId} ${requestId}`);
          asking.delete(sessionId);
          return true;
        },
        resubscribe: (deviceId) => { resubscribed.push(deviceId); },
        trusted: (login) => login.toLowerCase() === 'me@example.com',
        linkTrusted: (name, publicKey, via) => devices.linkTrusted(name, publicKey, via),
        computer: (deviceId) => devices.list().some((device) => device.id === deviceId && device.kind === 'computer'),
      },
    }).server;
    await new Promise<void>((resolve) => phoneServer.listen(phonePort, '127.0.0.1', resolve));
  });

  after(() => {
    phoneServer.close();
    phoneServer.closeAllConnections();
    rmSync(phoneBase, { recursive: true, force: true, maxRetries: 10 });
  });

  it('links a device of the computer\'s own Tailscale account at once, and nobody else\'s', async () => {
    const pair = await subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']);
    const { kty, crv, x, y } = await subtle.exportKey('jwk', pair.publicKey);
    const body = JSON.stringify({ name: 'iPhone', publicKey: { kty, crv, x, y } });
    const asking = (login?: string) => request('POST', '/link/tailscale', { Origin: ORIGIN, 'Content-Type': 'application/json', ...(login ? { 'Tailscale-User-Login': login } : {}) }, body);
    assert.equal((await asking()).status, 403);
    assert.equal((await asking('friend@example.com')).status, 403);
    const linked = await asking('Me@example.com');
    assert.equal(linked.status, 200);
    assert.ok(linked.cookies.some((each) => each.startsWith('os_device=')));
  });

  it('links through /link once the desktop says yes, and lets its WebSocket in with a fresh proof only', async () => {
    keys = await subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']);
    const { kty, crv, x, y } = await subtle.exportKey('jwk', keys.publicKey);
    const offer = devices.createOffer('tailscale')!;
    const asked = await postJson('/link', { id: offer.id, code: offer.code, nonce: 'n'.repeat(22), name: 'iPhone', publicKey: { kty, crv, x, y } });
    assert.equal(asked.status, 200);
    const { requestId } = JSON.parse(asked.body) as { requestId: string };
    assert.equal((await postJson('/link/claim', { requestId, code: offer.code })).status, 202);
    devices.decide(requestId, true);
    const claimed = await postJson('/link/claim', { requestId, code: offer.code });
    assert.equal(claimed.status, 200);
    const set = claimed.cookies.find((each) => each.startsWith('os_device='))!;
    assert.match(set, /HttpOnly; Secure; SameSite=Strict/);
    cookie = set.split(';')[0]!;

    assert.equal(await socket(cookie), 'rejected');
    const fresh = await proof();
    assert.equal(await socket(cookie, fresh), 'open');
    assert.equal(await socket(cookie, fresh), 'rejected');
  });

  it('shows a simulator to a linked device with a fresh proof only, until it is unlinked', async () => {
    const watch = async (query: string) => {
      const viewer = new WebSocket(`ws://127.0.0.1:${phonePort}/simulator/s1/live${query}`, { headers: { Host: NAME, Origin: ORIGIN, Cookie: cookie } });
      return new Promise<WebSocket | null>((resolve) => { viewer.once('open', () => resolve(viewer)); viewer.once('error', () => resolve(null)); });
    };
    assert.equal(await watch(''), null);
    const viewer = await watch(`?proof=${encodeURIComponent(await proof())}`);
    assert.ok(viewer);
    const closed = new Promise((resolve) => { viewer.once('close', resolve); });
    assert.equal(watchers.size, 1);
    for (const cut of watchers.values()) cut();
    await closed;
  });

  it('shows a session’s files to a linked phone only while the desktop lets phones read them', async () => {
    const photo = () => request('GET', '/files/s1/photo.png', { Cookie: cookie });
    permissions = { ...permissions, files: false };
    assert.equal((await photo()).status, 404);
    permissions = { ...permissions, files: true };
    assert.equal((await photo()).status, 200);
    permissions = { ...permissions, files: false };
    assert.equal((await photo()).status, 404, 'switched off again: the next request is refused');
    assert.equal((await request('GET', '/simulator/s1/film', { Cookie: cookie })).status, 404, 'a film is no picture to watch');
    permissions = { ...permissions, full: true };
    assert.equal((await request('GET', '/simulator/s1/film', { Cookie: cookie })).status, 200, 'with full access, as the computer');
    assert.equal((await photo()).status, 200, 'full access reads them too');
    assert.deepEqual(explorers, [true, false], 'its explorer is the computer’s with full access only');
    permissions = { ...permissions, full: false };
  });

  it('asks who is there before the files of a machine, and gives a phone its files under the files permission only', async () => {
    const target = '/machines/abcd1234/files/s1/photo.png';
    assert.equal((await request('GET', target)).status, 401);
    const told = async (headers: Record<string, string> = {}) => JSON.parse((await request('GET', target, { Cookie: cookie, ...headers })).body) as unknown;
    permissions = { ...permissions, files: false, full: false };
    assert.deepEqual(await told(), { files: false, ownPage: false });
    assert.deepEqual(await told({ Origin: ORIGIN }), { files: false, ownPage: true });
    assert.deepEqual(await told({ Origin: 'https://evil.example' }), { files: false, ownPage: false });
    for (const granted of [{ files: true }, { full: true }]) {
      permissions = { ...DEFAULT_DEVICE_PERMISSIONS, ...granted };
      assert.deepEqual(await told(), { files: true, ownPage: false });
    }
    permissions = { ...DEFAULT_DEVICE_PERMISSIONS };
  });

  it('denies a permission from a notification with the device’s cookie and a fresh proof only, and never allows', async () => {
    asking.set('s1', { id: 's1', permissions: [{ requestId: 'r1', who: 'chef', tool: 'Bash', detail: 'rm -rf build', canAlways: true }] } as unknown as SessionInfo);
    asking.set('s2', { id: 's2', permissions: [{ requestId: 'q1', who: 'chef', tool: 'AskUserQuestion', detail: 'Which?', canAlways: false, questions: [{ question: 'Which?', header: 'Which', options: [], multiSelect: false }] }] } as unknown as SessionInfo);
    const deny = async (body: Record<string, unknown>, from = cookie) => (await postJson('/device/deny', body, from)).status;
    const request = { sessionId: 's1', requestId: 'r1' };

    assert.equal(await deny({ ...request, proof: await proof() }, ''), 401, 'no cookie: nothing said of the session');
    assert.equal(await deny(request), 401, 'no proof');
    const used = await proof();
    assert.equal(await deny({ sessionId: 's9', requestId: 'r9', proof: used }), 409);
    assert.equal(await deny({ ...request, proof: used }), 401, 'a proof used once already');
    assert.equal(await deny({ ...request, proof: `${(await proof()).split('.')[0]}.${'A'.repeat(86)}` }), 401, 'not signed by its key');
    assert.equal(await deny({ ...request, proof: await proof(), decision: 'allow' }), 400, 'it takes no decision: it can only deny');
    assert.equal(await deny({ sessionId: 's2', requestId: 'q1', proof: await proof() }), 409, 'a question is not refused this way');
    assert.deepEqual(denied, []);

    // another linked phone signs with its own key: its proof is no good for this cookie
    const otherKeys = await subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']);
    const { kty, crv, x, y } = await subtle.exportKey('jwk', otherKeys.publicKey);
    const offer = devices.createOffer('tailscale')!;
    const { requestId } = JSON.parse((await postJson('/link', { id: offer.id, code: offer.code, nonce: 'm'.repeat(22), name: 'Pixel', publicKey: { kty, crv, x, y } })).body) as { requestId: string };
    devices.decide(requestId, true);
    const other = (await postJson('/link/claim', { requestId, code: offer.code })).cookies.find((each) => each.startsWith('os_device='))!.split(';')[0]!;
    const { nonce } = JSON.parse((await postJson('/device/challenge', {}, other)).body) as { nonce: string };
    const otherProof = `${nonce}.${Buffer.from(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, otherKeys.privateKey, new TextEncoder().encode(nonce))).toString('base64url')}`;
    assert.equal(await deny({ ...request, proof: otherProof }), 401, 'the other phone’s proof under this cookie');

    assert.equal(await deny({ ...request, proof: await proof() }), 204);
    assert.equal(denied.length, 1);
    assert.match(denied[0]!, / s1 r1$/);
    assert.equal(await deny({ ...request, proof: await proof() }), 409, 'already answered');
  });

  it('allows a permission from the Live Activity with the device’s cookie and a fresh proof only, once, never one asking for keys', async () => {
    asking.set('s3', { id: 's3', permissions: [{ requestId: 'r3', who: 'chef', tool: 'Bash', detail: 'npm test', canAlways: true }] } as unknown as SessionInfo);
    asking.set('s4', { id: 's4', permissions: [{ requestId: 'k4', who: 'chef', tool: 'Bash', detail: 'deploy', canAlways: false, secrets: ['API_KEY'] }] } as unknown as SessionInfo);
    asking.set('s5', { id: 's5', permissions: [{ requestId: 'q5', who: 'chef', tool: 'AskUserQuestion', detail: 'Which?', canAlways: false, questions: [{ question: 'Which?', header: 'Which', options: [], multiSelect: false }] }] } as unknown as SessionInfo);
    const allow = async (body: Record<string, unknown>, from = cookie) => (await postJson('/device/allow', body, from)).status;
    const request = { sessionId: 's3', requestId: 'r3' };

    assert.equal(await allow({ ...request, proof: await proof() }, ''), 401, 'no cookie');
    assert.equal(await allow(request), 401, 'no proof');
    const used = await proof();
    assert.equal(await allow({ sessionId: 's9', requestId: 'r9', proof: used }), 409);
    assert.equal(await allow({ ...request, proof: used }), 401, 'a proof used once already');
    assert.equal(await allow({ ...request, proof: `${(await proof()).split('.')[0]}.${'A'.repeat(86)}` }), 401, 'not signed by its key');
    assert.equal(await allow({ ...request, proof: await proof(), decision: 'always' }), 400, 'never always');
    assert.equal(await allow({ sessionId: 's4', requestId: 'k4', proof: await proof() }), 409, 'keys are answered on the computer');
    assert.equal(await allow({ sessionId: 's5', requestId: 'q5', proof: await proof() }), 409, 'a question is not answered this way');
    assert.deepEqual(allowed, []);

    assert.equal(await allow({ ...request, proof: await proof() }), 204);
    assert.equal(allowed.length, 1);
    assert.match(allowed[0]!, / s3 r3$/);
    assert.equal(await allow({ ...request, proof: await proof() }), 409, 'already answered');
    assert.deepEqual(denied.filter((each) => each.includes(' s3 ')), [], 'never taken for a refusal');
  });

  it('hands the installed app its worker and manifest with the device cookie only, always asked again', async () => {
    for (const [target, type] of [['/sw.js', 'text/javascript'], ['/manifest.webmanifest', 'application/manifest+json']] as const) {
      assert.equal((await request('GET', target)).status, 401, `${target} without a cookie`);
      const linked = await new Promise<http.IncomingMessage>((resolve, reject) => {
        http.get({ host: '127.0.0.1', port: phonePort, path: target, headers: { Host: NAME, Cookie: cookie } }, (res) => { res.resume(); resolve(res); }).on('error', reject);
      });
      assert.equal(linked.statusCode, 200, target);
      assert.equal(linked.headers['content-type']?.split(';')[0], type, target);
      assert.equal(linked.headers['cache-control'], 'no-cache', target);
    }
  });

  it('never answers the MCP server under the phone\'s name, even with a good key', async () => {
    assert.equal((await request('POST', `/mcp/external/${'k'.repeat(43)}`, { 'Content-Type': 'application/json' }, '{}')).status, 404);
    assert.equal((await request('POST', '/mcp/s1/key-of-s1', { 'Content-Type': 'application/json' }, '{}')).status, 404);
  });

  it('shuts a revoked device out', async () => {
    const before = await proof();
    devices.revokeAll();
    assert.equal(await socket(cookie, before), 'rejected');
    assert.equal((await postJson('/device/challenge', {}, cookie)).status, 401);
  });

  it('refuses the master cookie and its /pair link there, and sends a phone linked the old way to /link', async () => {
    const master = `poste_session=${SECRET}`;
    assert.equal(await socket(master), 'rejected');
    assert.equal((await request('GET', `/pair?secret=${SECRET}`)).status, 403);
    const page = await request('GET', '/', { Cookie: master });
    assert.equal(page.status, 303);
    assert.equal(page.location, '/link?reason=old');
    assert.match(page.cookies[0] ?? '', /^poste_session=; .*Max-Age=0/);
  });

  it('answers /link with no offer open at once, and counts none of it against the next offer', async () => {
    const phone = await subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']);
    const { kty, crv, x, y } = await subtle.exportKey('jwk', phone.publicKey);
    const ask = (id: string, code: string) => postJson('/link', { id, code, nonce: 'n'.repeat(22), name: 'iPhone', publicKey: { kty, crv, x, y } });
    for (let i = 0; i < 10; i++) assert.equal((await ask('A'.repeat(12), 'B'.repeat(43))).status, 404);
    const offer = devices.createOffer('tailscale')!;
    assert.equal((await ask(offer.id, offer.code)).status, 200);
  });

  it('opens a computer offer on /link/computer alone, and a phone offer everywhere but there', async () => {
    devices.revokeAll();
    const computer = await subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']);
    const { kty, crv, x, y } = await subtle.exportKey('jwk', computer.publicKey);
    const body = (offer: { id: string; code: string }) => ({ id: offer.id, code: offer.code, nonce: 'c'.repeat(22), name: 'Laptop', publicKey: { kty, crv, x, y } });
    const trusted = (json: unknown) => request('POST', '/link/tailscale', { Origin: ORIGIN, 'Content-Type': 'application/json', 'Tailscale-User-Login': 'me@example.com' }, JSON.stringify(json));

    const offer = devices.createOffer('tailscale', 'computer')!;
    assert.equal((await postJson('/link', body(offer))).status, 404);
    // Tailscale trust takes no offer at all: the one of a computer is refused there, and links nobody
    assert.equal((await trusted(body(offer))).status, 400);
    assert.equal(devices.list().length, 0);
    assert.equal((await request('GET', '/link/computer')).status, 404);
    const asked = await postJson('/link/computer', body(offer));
    assert.equal(asked.status, 200);
    const { requestId } = JSON.parse(asked.body) as { requestId: string };
    devices.decide(requestId, true);
    assert.equal((await postJson('/link/claim', { requestId, code: offer.code })).status, 200);
    assert.deepEqual(devices.list().map((device) => device.kind), ['computer']);

    const phone = devices.createOffer('tailscale')!;
    assert.equal((await postJson('/link/computer', body(phone))).status, 404);
    assert.equal((await postJson('/link', body(phone))).status, 200);

    // and Tailscale trust only ever links a phone, whatever offer is open
    devices.createOffer('tailscale', 'computer');
    assert.equal((await trusted({ name: 'iPad', publicKey: { kty, crv, x, y } })).status, 200);
    assert.deepEqual(devices.list().map((device) => device.kind), ['computer', 'mobile']);
  });

  it('lets a linked computer read a session’s files whatever the phones may do, and none of the phones’ endpoints', async () => {
    devices.revokeAll();
    keys = await subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']);
    const { kty, crv, x, y } = await subtle.exportKey('jwk', keys.publicKey);
    const offer = devices.createOffer('tailscale', 'computer')!;
    const { requestId } = JSON.parse((await postJson('/link/computer', { id: offer.id, code: offer.code, nonce: 'l'.repeat(22), name: 'Laptop', publicKey: { kty, crv, x, y } })).body) as { requestId: string };
    devices.decide(requestId, true);
    cookie = (await postJson('/link/claim', { requestId, code: offer.code })).cookies.find((each) => each.startsWith('os_device='))!.split(';')[0]!;
    assert.equal(await socket(cookie, await proof()), 'open');

    explorers.length = 0;
    const photo = () => request('GET', '/files/s1/photo.png', { Cookie: cookie });
    for (const full of [false, true]) {
      permissions = { ...permissions, files: false, full };
      assert.equal((await photo()).status, 200);
    }
    assert.deepEqual(explorers, [true, true], 'never Atrium’s own files, the phones’ full access or not');
    // the simulators are seen at this computer and on its phones only
    for (const kind of ['view', 'shot', 'film']) assert.equal((await request('GET', `/simulator/s1/${kind}`, { Cookie: cookie })).status, 404, kind);
    const live = new WebSocket(`ws://127.0.0.1:${phonePort}/simulator/s1/live?proof=${encodeURIComponent(await proof())}`, { headers: { Host: NAME, Origin: ORIGIN, Cookie: cookie } });
    assert.equal(await new Promise((resolve) => { live.once('open', () => resolve('open')); live.once('error', () => resolve('rejected')); }), 'rejected');
    // no chains: a linked computer reaches none of this computer's machines
    assert.equal((await request('GET', '/machines/abcd1234/files/s1/photo.png', { Cookie: cookie })).status, 404);

    asking.set('s1', { id: 's1', permissions: [{ requestId: 'r1', who: 'chef', tool: 'Bash', detail: 'npm test', canAlways: true }] } as unknown as SessionInfo);
    const before = [denied.length, allowed.length];
    for (const target of ['/device/deny', '/device/allow']) {
      assert.equal((await postJson(target, { sessionId: 's1', requestId: 'r1', proof: await proof() }, cookie)).status, 403, target);
    }
    assert.equal((await postJson('/device/push', { subscription: null, proof: await proof() }, cookie)).status, 403);
    assert.deepEqual([denied.length, allowed.length, resubscribed.length], [...before, 0]);
    assert.equal((await postJson('/transcribe?locale=fr-FR', {}, cookie)).status, 403);
    permissions = { ...DEFAULT_DEVICE_PERMISSIONS };
  });
});

describe('the shared browser’s endpoints', () => {
  let sharedPort: number;
  let sharedServer: ReturnType<typeof createWebServer>['server'];
  const connected: { owner: string; upstream: string }[] = [];
  const key = (sessionId: string) => `shared-${sessionId}`;
  const ownKey = (sessionId: string) => `key-${sessionId}`;

  before(async () => {
    sharedPort = await freePort();
    sharedServer = createWebServer({
      policy: loopbackPolicy([sharedPort], SECRET), distDir: path.join(base, 'dist'), soundsDir: path.join(base, 'sounds'), attachmentsDir: path.join(base, 'attachments'), uploadsDir: path.join(base, 'uploads'), dev: false, devPort: 5174,
      onConnection: () => {}, log: () => {},
      browser: {
        watch: async () => {}, version: async () => ({ Browser: 'Chrome' }), key: ownKey, known: (sessionId) => sessionId === 's1',
        socket: async () => 'ws://127.0.0.1:2/devtools/browser/own',
        connect: (client, upstream, sessionId, lane) => { connected.push({ owner: `${sessionId}.${lane}`, upstream }); client.close(); },
        shared: {
          key,
          version: async () => ({ Browser: 'Chrome', webSocketDebuggerUrl: 'ws://127.0.0.1:1/devtools/browser/x' }),
          socket: async () => 'ws://127.0.0.1:1/devtools/browser/x',
          connect: (client, upstream, owner) => { connected.push({ owner, upstream }); client.close(); },
        },
      },
    }).server;
    await new Promise<void>((resolve) => sharedServer.listen(sharedPort, '127.0.0.1', resolve));
  });

  after(() => { sharedServer.close(); sharedServer.closeAllConnections(); });

  const version = (at: string, headers: Record<string, string> = {}) => fetch(`http://127.0.0.1:${sharedPort}/browser/s1/shared/${at}/json/version`, { headers });

  it('sends each owner’s Playwright to a WebSocket of Atrium', async () => {
    const own = await (await version(key('s1'))).json() as Record<string, unknown>;
    assert.equal(own.webSocketDebuggerUrl, `ws://127.0.0.1:${sharedPort}/browser/s1/shared/${key('s1')}/devtools`);
    assert.equal(own.Browser, 'Chrome');
    const tester = await (await version(`${key('s1')}/lane/2`)).json() as Record<string, unknown>;
    assert.equal(tester.webSocketDebuggerUrl, `ws://127.0.0.1:${sharedPort}/browser/s1/shared/${key('s1')}/lane/2/devtools`);
  });

  it('answers nobody without the session’s key, nor a page', async () => {
    assert.equal((await version(key('s2'))).status, 404);
    // the key of the session's own browser, which a restricted session has too, does not open the shared one
    assert.equal((await version(ownKey('s1'))).status, 404);
    assert.equal((await version(key('s1'), { Origin: 'http://evil.example' })).status, 404);
  });

  it('opens the lanes of testers that exist only, so that no key reaches the shared Chrome past its filter', async () => {
    const own = (lane: number) => fetch(`http://127.0.0.1:${sharedPort}/browser/s1/cdp/${ownKey('s1')}/lane/${lane}/json/version`);
    assert.equal((await own(4)).status, 200);
    assert.equal((await own(5)).status, 404);
    assert.equal((await own(99)).status, 404);
    assert.equal((await version(`${key('s1')}/lane/5`)).status, 404);
  });

  it('relays an owner with its key, and refuses one without', async () => {
    const open = (at: string, origin?: string) => new Promise<'open' | 'rejected'>((resolve) => {
      const socket = new WebSocket(`ws://127.0.0.1:${sharedPort}/browser/s1/shared/${at}/devtools`, origin ? { origin } : {});
      socket.on('open', () => resolve('open'));
      socket.on('error', () => resolve('rejected'));
    });
    assert.equal(await open(`${key('s1')}/lane/2`), 'open');
    assert.equal(await open('wrong'), 'rejected');
    assert.equal(await open(`${key('s1')}/lane/99`), 'rejected');
    assert.equal(await open(key('s1'), 'http://evil.example'), 'rejected');
    assert.deepEqual(connected, [{ owner: 's1.2', upstream: 'ws://127.0.0.1:1/devtools/browser/x' }]);
  });

  it('relays a session’s Playwright to its own browser too, so that its mouse shows in the view', async () => {
    connected.length = 0;
    const answer = await (await fetch(`http://127.0.0.1:${sharedPort}/browser/s1/cdp/${ownKey('s1')}/lane/1/json/version`)).json() as Record<string, unknown>;
    assert.equal(answer.webSocketDebuggerUrl, `ws://127.0.0.1:${sharedPort}/browser/s1/cdp/${ownKey('s1')}/lane/1/devtools`);
    const open = (at: string) => new Promise<'open' | 'rejected'>((resolve) => {
      const socket = new WebSocket(`ws://127.0.0.1:${sharedPort}/browser/s1/cdp/${at}/devtools`);
      socket.on('open', () => resolve('open'));
      socket.on('error', () => resolve('rejected'));
    });
    assert.equal(await open(`${ownKey('s1')}/lane/1`), 'open');
    assert.equal(await open(key('s1')), 'rejected');
    assert.deepEqual(connected, [{ owner: 's1.1', upstream: 'ws://127.0.0.1:2/devtools/browser/own' }]);
  });
});

describe('the triggers\' webhooks and the open-space MCP server', () => {
  it('lets a webhook in under any Host with its token, and nothing else', async () => {
    const ok = await rawPost(`/hooks/${HOOK_ID}/${HOOK_TOKEN}`, '{"issue":"PROJ-1"}', {}, 'tunnel.example.com');
    assert.equal(ok.status, 202);
    assert.deepEqual(hooked, ['{"issue":"PROJ-1"}']);
    assert.equal((await rawPost(`/hooks/${HOOK_ID}/${'u'.repeat(43)}`, '{}', {}, 'tunnel.example.com')).status, 404);
    assert.equal((await rawPost(`/hooks/${HOOK_ID}/${HOOK_TOKEN}`, '{}', { Origin: 'https://evil.example' })).status, 404, 'never from a page');
    assert.equal((await rawRequest(`/hooks/${HOOK_ID}/${HOOK_TOKEN}`)).status, 404, 'POST only');
    assert.equal((await rawPost(`/hooks/${HOOK_ID}/${HOOK_TOKEN}`, 70_000)).status, 413, 'refused on its declared length');
    assert.equal(hooked.length, 1);
    // everything else still needs our Host
    assert.equal((await rawRequest('/', 'tunnel.example.com')).status, 403);
  });

  it('answers 400 with the reason when a call\'s launch choices are refused, and starts nothing', async () => {
    const before = hooked.length;
    const refused = await rawPost(`/hooks/${HOOK_ID}/${HOOK_TOKEN}`, '{"members":"refuse-me"}');
    assert.equal(refused.status, 400);
    assert.match(refused.body, /"error":"No such account \\"x\\"\. Nothing started\."/);
    assert.equal(hooked.length, before);
  });

  it('lets a session in to its tools with its key, never a page nor another name', async () => {
    const at = `/relay/s1/${CONNECTION}/key-of-s1-${CONNECTION}`;
    assert.equal((await rawPost(at, '{}')).body, `POST ${CONNECTION} {}`);
    assert.equal((await rawPost(at, '{}', { Origin: `http://127.0.0.1:${port}` })).status, 404);
    assert.equal((await rawPost(at, '{}', { 'Sec-Fetch-Mode': 'navigate' })).status, 404, 'an address opened in a browser');
    assert.equal((await rawPost(at, '{}', {}, 'tunnel.example.com')).status, 403);
    assert.equal((await rawPost(`${at}/more`, '{}')).status, 404);
    assert.equal((await rawPost(`/relay/s1/${CONNECTION}/key-of-s2-${CONNECTION}`, '{}')).status, 404);
    assert.equal((await rawPost(`/relay/s2/${CONNECTION}/key-of-s2-${CONNECTION}`, '{}')).status, 404, 'a tool this session does not have');
  });

  it('takes the browser back from a sign-in, and shows nothing it was given', async () => {
    assert.equal((await rawRequest('/relay/callback?state=waited&code=abc', `127.0.0.1:${port}`)).status, 200);
    assert.equal((await rawRequest('/relay/callback?state=waited&error=denied', `127.0.0.1:${port}`)).status, 400);
    assert.equal((await rawRequest('/relay/callback?state=%3Cscript%3E&code=x', `127.0.0.1:${port}`)).status, 400);
    assert.equal((await rawRequest('/relay/callback?state=waited&code=abc', 'tunnel.example.com')).status, 403);
  });

  it('opens a port with the webhooks alone, for a tunnel', async () => {
    const tunnel = 'hooks.example.com';
    assert.equal((await rawPost(`/hooks/${HOOK_ID}/${HOOK_TOKEN}`, '{"issue":"PROJ-2"}', {}, tunnel, hooksPort)).status, 202);
    assert.equal(hooked.at(-1), '{"issue":"PROJ-2"}');
    assert.equal((await rawPost(`/hooks/${HOOK_ID}/${'u'.repeat(43)}`, '{}', {}, tunnel, hooksPort)).status, 404);
    assert.equal((await rawRequest('/', `127.0.0.1:${hooksPort}`, hooksPort)).status, 404, 'not the page');
    assert.equal((await rawPost('/mcp/s1/key-of-s1', '{}', {}, `127.0.0.1:${hooksPort}`, hooksPort)).status, 404, 'not the MCP server');
  });

  it('answers a session with its key, the external program once its access is on, and never a page', async () => {
    const ok = await rawPost('/mcp/s1/key-of-s1', '{"jsonrpc":"2.0"}', { 'Content-Type': 'application/json' });
    assert.equal(ok.status, 200);
    assert.deepEqual(JSON.parse(ok.body), { caller: { session: 's1' }, body: '{"jsonrpc":"2.0"}' });
    assert.equal((await rawPost('/mcp/s1/key-of-s2', '{}')).status, 404);
    assert.equal((await rawPost('/mcp/s2/key-of-s2', '{}')).status, 404, 'an unknown session');
    assert.equal((await rawPost('/mcp/s1/key-of-s1', '{}', { Origin: `http://127.0.0.1:${port}` })).status, 404);
    assert.equal((await rawPost('/mcp/s1/key-of-s1', '{}', {}, 'tunnel.example.com')).status, 403, 'our Host only');
    assert.equal((await rawPost('/mcp/external/anything', '{}')).status, 404, 'off by default');
    externalKey = 'k'.repeat(43);
    const external = await rawPost(`/mcp/external/${externalKey}`, '{}');
    assert.deepEqual(JSON.parse(external.body).caller, { external: true });
    assert.equal((await rawPost(`/mcp/external/${'j'.repeat(43)}`, '{}')).status, 404);
    externalKey = null;
    assert.equal((await rawPost(`/mcp/external/${'k'.repeat(43)}`, '{}')).status, 404, 'revoked');
    assert.deepEqual(JSON.parse((await rawPost('/mcp/messenger/bot00001/bot-key', '{}')).body).caller, { messenger: 'bot00001' });
    assert.equal((await rawPost('/mcp/messenger/bot00001/wrong', '{}')).status, 404);
    assert.equal((await rawPost('/mcp/messenger/bot00002/bot-key', '{}')).status, 404, 'an unknown bot');
  });

  it('tells the MCP server once its answer is sent', async () => {
    const sent = new Promise<void>((resolve) => { mcpExtra = { sent: () => resolve() }; });
    try {
      assert.equal((await rawPost('/mcp/s1/key-of-s1', '{}')).status, 200);
      await sent;
    } finally { mcpExtra = {}; }
  });

  it('answers as an event stream when the MCP server notifies first: the notification at once, the answer once ready', async () => {
    let release = () => {};
    let sent = false;
    mcpExtra = { notification: { jsonrpc: '2.0', method: 'notifications/tools/list_changed' }, ready: new Promise<void>((resolve) => { release = resolve; }), sent: () => { sent = true; } };
    try {
      const response = await fetch(`http://127.0.0.1:${port}/mcp/s1/key-of-s1`, { method: 'POST', body: '{}' });
      assert.equal(response.status, 200);
      assert.equal(response.headers.get('content-type'), 'text/event-stream');
      const reader = response.body!.pipeThrough(new TextDecoderStream()).getReader();
      const first = await reader.read();
      assert.equal(first.value, 'event: message\ndata: {"jsonrpc":"2.0","method":"notifications/tools/list_changed"}\n\n');
      assert.equal(sent, false);
      release();
      let rest = '';
      for (let chunk = await reader.read(); !chunk.done; chunk = await reader.read()) rest += chunk.value;
      assert.equal(rest, `event: message\ndata: ${JSON.stringify({ caller: { session: 's1' }, body: '{}' })}\n\n`);
      assert.ok(sent);
    } finally { mcpExtra = {}; }
  });
});

describe('the log of a request that failed', () => {
  it('keeps the first segment of its address, never the keys after it', async () => {
    const KEY = 'z'.repeat(43);
    const logged: string[] = [];
    const logBase = mkdtempSync(path.join(os.tmpdir(), 'office-http-log-'));
    const [logPort, logModsPort] = [await freePort(), await freePort()];
    const failing = createWebServer({
      policy: loopbackPolicy([logPort], SECRET), distDir: logBase, soundsDir: logBase, attachmentsDir: logBase, uploadsDir: logBase, dev: false, devPort: 5174,
      onConnection: () => {}, log: (message) => { logged.push(message); },
      secrets: { key: () => KEY, known: () => true, answer: async () => { throw new Error('broken'); } },
      mods: { kitDir: logBase, port: logModsPort, key: () => KEY, file: () => { throw new Error('broken'); } },
    });
    await new Promise<void>((resolve) => failing.server.listen(logPort, '127.0.0.1', resolve));
    await new Promise<void>((resolve) => failing.modsServer.listen(logModsPort, '127.0.0.1', resolve));
    try {
      assert.equal((await rawPost(`/secrets/s1/${KEY}/value`, 'name=TOKEN', {}, `127.0.0.1:${logPort}`, logPort)).status, 500);
      assert.equal((await rawRequest(`/mods/${KEY}/ventes/index.html`, `ventes.localhost:${logModsPort}`, logModsPort)).status, 500);
      assert.deepEqual(logged, ['request failed: POST /secrets/…', 'mod request failed: /mods/…']);
    } finally {
      failing.server.close();
      failing.modsServer.close();
      rmSync(logBase, { recursive: true, force: true, maxRetries: 10 });
    }
  });
});

describe('the computer server’s addresses', () => {
  let computerPort: number;
  let computerServer: ReturnType<typeof createWebServer>['server'];
  const calls: [string, string][] = [];
  const watched: string[] = [];
  const watchers: (string | null)[] = [];
  const key = (sessionId: string) => `computer-${sessionId}`;

  before(async () => {
    computerPort = await freePort();
    const policy = loopbackPolicy([computerPort], SECRET);
    allowPhone(policy, 'box.example.ts.net');
    computerServer = createWebServer({
      policy, distDir: path.join(base, 'dist'), soundsDir: path.join(base, 'sounds'), attachmentsDir: path.join(base, 'attachments'), uploadsDir: path.join(base, 'uploads'), dev: false, devPort: 5174,
      onConnection: () => {}, log: () => {},
      computer: {
        key,
        on: (sessionId) => sessionId === 's1',
        handle: async (sessionId, body) => { calls.push([sessionId, body]); return body === 'note' ? { status: 202, json: null } : { status: 200, json: { ok: true } }; },
        watch: (sessionId, res, deviceId) => { watched.push(sessionId); watchers.push(deviceId); res.writeHead(200).end(); },
        icon: async (sessionId, bundleId) => (sessionId === 's1' && bundleId === 'com.apple.Notes' ? Buffer.from('png') : null),
      },
      devices: { authenticate: (value: string) => ({ 'phone-cookie': 'phone', 'laptop-cookie': 'laptop' })[value] ?? null, computer: (deviceId: string) => deviceId === 'laptop' } as unknown as NonNullable<Parameters<typeof createWebServer>[0]['devices']>,
    }).server;
    await new Promise<void>((resolve) => computerServer.listen(computerPort, '127.0.0.1', resolve));
  });

  after(() => { computerServer.close(); computerServer.closeAllConnections(); });

  const post = (target: string, body = '{}', headers: Record<string, string> = {}, host = `127.0.0.1:${computerPort}`) => rawPost(target, body, headers, host, computerPort);

  it('answers a session that has it on, with its key', async () => {
    assert.deepEqual(await post(`/computer/s1/${key('s1')}`, 'call'), { status: 200, body: '{"ok":true}' });
    assert.equal((await post(`/computer/s1/${key('s1')}`, 'note')).status, 202);
    assert.deepEqual(calls, [['s1', 'call'], ['s1', 'note']]);
  });

  it('does not exist for a wrong key, a session that has it off, a page or a phone’s name', async () => {
    calls.length = 0;
    assert.equal((await post(`/computer/s1/${key('s2')}`)).status, 404);
    assert.equal((await post(`/computer/s2/${key('s2')}`)).status, 404);
    assert.equal((await post(`/computer/s1/${key('s1')}/more`)).status, 404);
    assert.equal((await post(`/computer/s1/${key('s1')}`, '{}', { Origin: `http://127.0.0.1:${computerPort}` })).status, 404);
    assert.equal((await post(`/computer/s1/${key('s1')}`, '{}', {}, 'box.example.ts.net')).status, 404);
    assert.equal((await rawRequest(`/computer/s1/${key('s1')}`, `127.0.0.1:${computerPort}`, computerPort)).status, 405);
    assert.deepEqual(calls, []);
  });

  it('shows the picture to a page holding the cookie only', async () => {
    const view = (headers: Record<string, string>) => fetch(`http://127.0.0.1:${computerPort}/computer/s1/view`, { headers });
    assert.equal((await view({})).status, 401);
    assert.deepEqual(watched, []);
    assert.equal((await view({ Cookie: COOKIE })).status, 200);
    assert.deepEqual(watched, ['s1']);
    // which linked device it is, so that revoking it cuts its stream
    const phone = await rawRequest('/computer/s1/view', 'box.example.ts.net', computerPort, { Cookie: deviceCookie('phone-cookie').split(';')[0] });
    assert.equal(phone.status, 200);
    assert.deepEqual(watchers, [null, 'phone']);
  });

  it('shows neither the picture nor the app to another computer linked here', async () => {
    watched.length = 0;
    for (const target of ['/computer/s1/view', '/computer/s1/icon?app=com.apple.Notes']) {
      const laptop = await rawRequest(target, 'box.example.ts.net', computerPort, { Cookie: deviceCookie('laptop-cookie').split(';')[0] });
      assert.equal(laptop.status, 404, target);
    }
    assert.deepEqual(watched, []);
  });
});
