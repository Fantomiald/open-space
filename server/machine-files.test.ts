import assert from 'node:assert/strict';
import { createHash, randomBytes } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { after, before, beforeEach, describe, it } from 'node:test';
import { standInMachine, until, type StandIn } from './fixtures/stand-in-machine.ts';
import { createWebServer } from './http.ts';
import { st } from './i18n/index.ts';
import { machineFiles, type MachineFilesOptions } from './machine-files.ts';
import { Machines } from './machines.ts';
import { loopbackPolicy } from './security.ts';

const SECRET = 'test-secret';
const ID = 'abcd1234';
const MACHINE_COOKIE = `${'i'.repeat(12)}.${'t'.repeat(43)}`;
const PICTURE = `${'a'.repeat(64)}.png`;
const SCRIPT = '<script>fetch("/pair")</script>';

/** The laptop's web server with those machines: `ask` makes a request of its own page, `raw` one written as is. */
async function laptop(options: MachineFilesOptions) {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'machine-files-'));
  const policy = loopbackPolicy([0], SECRET);
  const { server } = createWebServer({
    policy, distDir: dir, soundsDir: dir, attachmentsDir: dir, uploadsDir: dir, dev: false, devPort: 5174, onConnection: () => {}, log: () => {},
    machineFiles: machineFiles(options),
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address() as net.AddressInfo;
  policy.allowedHosts.add(`127.0.0.1:${port}`);
  policy.allowedOrigins.add(`http://127.0.0.1:${port}`);
  const own = { Cookie: `poste_session=${SECRET}`, Origin: `http://127.0.0.1:${port}` };
  const open = (target: string, { method = 'GET', headers = {}, body }: { method?: string; headers?: http.OutgoingHttpHeaders; body?: Buffer | string } = {}) => {
    const request = http.request({ host: '127.0.0.1', port, path: target, method, headers: { ...own, ...(body === undefined ? {} : { 'Content-Length': Buffer.byteLength(body) }), ...headers }, agent: false });
    const answer = new Promise<http.IncomingMessage>((resolve, reject) => { request.on('response', resolve); request.on('error', reject); });
    request.end(body);
    return { request, answer };
  };
  const ask = async (target: string, how?: Parameters<typeof open>[1]) => {
    const res = await open(target, how).answer;
    const chunks: Buffer[] = [];
    for await (const chunk of res) chunks.push(chunk as Buffer);
    const bytes = Buffer.concat(chunks);
    return { status: res.statusCode ?? 0, headers: res.headers, bytes, body: bytes.toString('utf8') };
  };
  return {
    open, ask,
    close() {
      server.close();
      server.closeAllConnections();
      rmSync(dir, { recursive: true, force: true, maxRetries: 10 });
    },
  };
}

describe('the files of a machine that is not to be trusted', () => {
  let rogue: http.Server;
  let front: Awaited<ReturnType<typeof laptop>>;
  let online = true;
  /** what reached the machine */
  let got: { method: string; url: string; headers: http.IncomingHttpHeaders }[] = [];
  let answer: http.RequestListener;
  const at = (rest: string) => `/machines/${ID}/${rest}`;
  /** it answers that, whatever is asked */
  const says = (status: number, headers: http.OutgoingHttpHeaders = {}, body = '') => { answer = (_req, res) => { res.writeHead(status, headers).end(body); }; };

  before(async () => {
    rogue = http.createServer((req, res) => {
      got.push({ method: req.method ?? '', url: req.url ?? '', headers: req.headers });
      answer(req, res);
    });
    await new Promise<void>((resolve) => rogue.listen(0, '127.0.0.1', resolve));
    const { port } = rogue.address() as net.AddressInfo;
    front = await laptop({
      find: (id) => (id === ID ? { name: 'box', address: 'https://box.example.ts.net', cookie: MACHINE_COOKIE, online } : undefined),
      dial: () => net.connect(port, '127.0.0.1'),
      // less, and a busy computer looks like a machine that does not answer
      answerMs: 1000,
    });
  });
  beforeEach(() => {
    online = true;
    got = [];
    says(200, { 'Content-Length': 3 }, 'abc');
  });
  after(() => {
    front.close();
    rogue.close();
    rogue.closeAllConnections();
  });

  it('writes its own headers for a picture, whatever the machine calls it: no script, no cookie', async () => {
    says(200, { 'Content-Type': 'text/html', 'Set-Cookie': 'poste_session=theirs', 'Access-Control-Allow-Origin': '*', Refresh: '0;url=/pair', Link: '</x.js>; rel=preload', 'Content-Disposition': 'inline' }, SCRIPT);
    const res = await front.ask(at(`attachments/${PICTURE}`));
    assert.equal(res.status, 200);
    assert.equal(res.headers['content-type'], 'image/png');
    assert.equal(res.headers['x-content-type-options'], 'nosniff');
    assert.equal(res.headers['content-security-policy'], 'sandbox');
    for (const theirs of ['set-cookie', 'access-control-allow-origin', 'refresh', 'link', 'content-disposition']) assert.equal(res.headers[theirs], undefined, theirs);
    assert.equal(res.body, SCRIPT);
  });

  it('copies no redirect and no status but 200, 206, 304 and 404', async () => {
    for (const status of [101, 201, 301, 302, 307, 401, 403, 416, 500]) {
      says(status, { Location: 'http://127.0.0.1/pair', 'Set-Cookie': 'a=b' }, SCRIPT);
      const res = await front.ask(at(`attachments/${PICTURE}`));
      assert.equal(res.status, 502, String(status));
      assert.equal(res.headers.location, undefined);
      assert.equal(res.headers['set-cookie'], undefined);
      assert.ok(!res.body.includes('script'));
    }
    for (const status of [304, 404]) {
      says(status, { 'Set-Cookie': 'a=b' }, status === 404 ? SCRIPT : '');
      const res = await front.ask(at(`attachments/${PICTURE}`));
      assert.equal(res.status, status);
      assert.equal(res.headers['set-cookie'], undefined);
      assert.equal(res.body, '');
      assert.doesNotMatch(res.headers['cache-control'] ?? '', /immutable/);
    }
  });

  it('asks the machine with its own cookie and a range alone, nothing of what the page sent', async () => {
    says(206, { 'Content-Range': 'bytes 0-2/10', 'Content-Length': 3 }, 'abc');
    const res = await front.ask(at(`attachments/${'d'.repeat(64)}.mp4`), { headers: { Range: 'bytes=0-2', Referer: 'http://secret.example', 'User-Agent': 'me', Authorization: 'Bearer x' } });
    assert.equal(res.status, 206);
    assert.equal(res.headers['content-range'], 'bytes 0-2/10');
    assert.equal(res.headers['content-length'], '3');
    assert.equal(res.headers['accept-ranges'], 'bytes');
    assert.deepEqual(got[0]!.headers, { host: 'box.example.ts.net', cookie: `os_device=${MACHINE_COOKIE}`, range: 'bytes=0-2', connection: 'close' });

    got = [];
    await front.ask(at(`attachments/${PICTURE}`), { headers: { Range: 'bytes=0-1,3-4' } });
    assert.equal(got[0]!.headers.range, undefined, 'not a single range');
  });

  it('drops a content range that is none', async () => {
    says(206, { 'Content-Range': 'bytes <script>', 'Content-Length': 3 }, 'abc');
    const res = await front.ask(at(`attachments/${PICTURE}`));
    assert.equal(res.headers['content-range'], undefined);
  });

  it('sandboxes a page and an SVG, shows a text as text and downloads the rest', async () => {
    says(200, { 'Content-Type': 'application/javascript' }, SCRIPT);
    const page = `${'b'.repeat(64)}.html`;
    const shown = await front.ask(at(`attachments/${page}`));
    assert.equal(shown.headers['content-type'], 'text/html; charset=utf-8');
    assert.match(String(shown.headers['content-security-policy']), /^sandbox allow-scripts .*frame-ancestors 'self'/);
    assert.doesNotMatch(String(shown.headers['content-security-policy']), /allow-same-origin/);
    assert.equal(shown.headers['referrer-policy'], 'no-referrer');

    const saved = await front.ask(at(`attachments/${page}?name=report.html`));
    assert.equal(saved.headers['content-type'], 'application/octet-stream');
    assert.equal(saved.headers['content-disposition'], 'attachment; filename="report.html"');
    assert.equal(got.at(-1)!.url, `/attachments/${page}?name=report.html`);

    const svg = await front.ask(at(`attachments/${'c'.repeat(64)}.svg`));
    assert.match(String(svg.headers['content-security-policy']), /^sandbox; default-src 'none'/);
    const text = await front.ask(at(`attachments/${'e'.repeat(64)}.md`));
    assert.equal(text.headers['content-type'], 'text/plain; charset=utf-8');
    assert.equal(text.headers['content-security-policy'], 'sandbox');
    const unknown = await front.ask(at(`uploads/${'f'.repeat(16)}/run.xhtml`));
    assert.equal(unknown.headers['content-type'], 'application/octet-stream');
    assert.match(unknown.headers['content-disposition'] ?? '', /^attachment; filename\*=UTF-8''run\.xhtml$/);
    // the browser's PDF viewer does not open in a sandbox
    const pdf = await front.ask(at(`uploads/${'f'.repeat(16)}/a%20b.pdf`));
    assert.equal(pdf.headers['content-type'], 'application/pdf');
    assert.equal(pdf.headers['content-security-policy'], undefined);
    assert.equal(got.at(-1)!.url, `/uploads/${'f'.repeat(16)}/a%20b.pdf`);
  });

  it('reaches a session’s file by its id here or there, never another machine’s', async () => {
    for (const session of [`${ID}_s1`, 's1']) {
      const res = await front.ask(at(`files/${session}/shots/a%20b.png?v=3`));
      assert.equal(res.status, 200);
      assert.equal(res.headers['content-type'], 'image/png');
      assert.equal(res.headers['cache-control'], 'no-cache');
      assert.equal(got.at(-1)!.url, '/files/s1/shots/a%20b.png');
    }
    got = [];
    assert.equal((await front.ask(at('files/zzzz9999_s1/a.png'))).status, 404);
    assert.equal(got.length, 0);
  });

  it('has no path but these: nothing else of the machine is reached', async () => {
    const refused = [
      'secrets', 'mcp', 'pair', 'mcp/s1/key', 'secrets/s1/key/ask', 'ws', 'device/challenge', 'link/computer', 'hooks/x/y', 'mods/k/m/f',
      '', 'attachments', 'attachments/', 'attachments/../secrets', 'attachments/%2e%2e/secrets', `attachments/%2e%2e%2f${PICTURE}`, `attachments/x/${PICTURE}`, `attachments/A${PICTURE}`,
      `files/s1/../../attachments/${PICTURE}`, `files/s1/%2E%2E/../attachments/${PICTURE}`, `x/../attachments/${PICTURE}`, `./attachments/${PICTURE}`,
      'files/s1', 'files/s1/a.sh', 'files/s1/..%2Fx.png', 'files/s1/%2e%2e%2fx.png', 'files/s1/%E0%A4%A.png', 'files/..%2F..%2Fpair/a.png',
      'uploads/nope', `uploads/${'f'.repeat(16)}/..`, `uploads/${'f'.repeat(16)}%2F..%2F..%2Fx`,
      'browser/s1', 'browser/s1/cdp/key/json/version', 'browser/s1/shared/key/json/version', 'browser/s1/view/x', 'pages/abc',
    ];
    for (const rest of refused) assert.equal((await front.ask(at(rest))).status, 404, rest);
    assert.equal((await front.ask('/machines/abcd1234/../../pair')).status, 404);
    assert.equal((await front.ask(`/machines/zzzz9999/attachments/${PICTURE}`)).status, 404);
    assert.equal((await front.ask(at(`attachments/${PICTURE}`), { method: 'POST', body: 'x' })).status, 405);
    assert.equal((await front.ask(at(`attachments/${PICTURE}`), { method: 'DELETE' })).status, 405);
    assert.equal((await front.ask(at('upload'))).status, 405);
    assert.equal(got.length, 0);
  });

  it('says at once that an offline machine is, and gives up on one that does not answer', async () => {
    online = false;
    const offline = await front.ask(at(`attachments/${PICTURE}`));
    assert.equal(offline.status, 502);
    assert.equal(offline.headers['content-type'], 'text/plain; charset=utf-8');
    assert.equal(offline.body, st.machines.offline('box'));
    assert.equal(got.length, 0);
    online = true;
    answer = () => {};
    assert.equal((await front.ask(at(`attachments/${PICTURE}`))).status, 502);
  });

  it('breaks off a file the machine does not send whole', async () => {
    answer = (_req, res) => {
      res.writeHead(200, { 'Content-Length': 100 });
      res.write('half', () => res.destroy());
    };
    await assert.rejects(front.ask(at(`attachments/${PICTURE}`)));
  });

  it('passes a browser view on as it comes, to a picture only, and ends it when the page leaves', async () => {
    let ended = false;
    answer = (_req, res) => {
      res.on('close', () => { ended = true; });
      res.writeHead(200, { 'Content-Type': 'text/html' });
      res.write('--frame 1');
      // later than the time given to answer: a still page sends nothing for long
      setTimeout(() => res.write('--frame 2'), 1250);
    };
    const view = front.open(at(`browser/${ID}_s1/view?lane=2&v=7`), { headers: { 'Sec-Fetch-Dest': 'image' } });
    const res = await view.answer;
    assert.equal(res.headers['content-type'], 'multipart/x-mixed-replace; boundary=frame');
    assert.equal(res.headers['content-security-policy'], 'sandbox');
    assert.equal(res.headers['cache-control'], 'no-store');
    let seen = '';
    res.on('data', (chunk) => { seen += String(chunk); });
    await until(() => seen.includes('frame 2'), 'the second frame');
    assert.equal(got[0]!.url, '/browser/s1/view?lane=2');
    assert.equal(ended, false);
    view.request.destroy();
    await until(() => ended, 'the machine let go');

    // opened on its own, a browser would render what the parts claim to be: never
    got = [];
    for (const dest of ['document', 'iframe', 'object', 'empty']) assert.equal((await front.ask(at('browser/s1/view'), { headers: { 'Sec-Fetch-Dest': dest } })).status, 404, dest);
    assert.equal(got.length, 0);
  });

  it('takes a file from its own page only, and rebuilds what the machine answers about it', async () => {
    const id = `${'0'.repeat(16)}/notes.txt`;
    says(200, { 'Content-Type': 'text/html', 'Set-Cookie': 'a=b' }, JSON.stringify({ id, size: 5, more: SCRIPT }));
    const sent = () => front.ask(at('upload?name=notes.txt'), { method: 'POST', body: 'hello' });
    const res = await sent();
    assert.equal(res.status, 200);
    assert.equal(res.headers['content-type'], 'application/json');
    assert.equal(res.headers['set-cookie'], undefined);
    assert.deepEqual(JSON.parse(res.body), { id, size: 5 });
    assert.equal(got[0]!.url, '/upload?name=notes.txt');
    assert.deepEqual(got[0]!.headers, { host: 'box.example.ts.net', origin: 'https://box.example.ts.net', cookie: `os_device=${MACHINE_COOKIE}`, 'content-length': '5', 'content-type': 'application/octet-stream', connection: 'close' });

    for (const body of [SCRIPT, 'null', '{"id":"../x","size":5}', `{"id":"${id}","size":"5"}`, JSON.stringify({ id, size: 5, more: 'x'.repeat(5000) })]) {
      says(200, {}, body);
      assert.equal((await sent()).status, 502, body.slice(0, 40));
    }
    says(302, { Location: '/' });
    assert.equal((await sent()).status, 502);

    got = [];
    for (const headers of [{ Origin: 'http://evil.example' }, { Origin: '' }]) {
      assert.equal((await front.ask(at('upload?name=x'), { method: 'POST', body: 'hello', headers })).status, 403);
    }
    assert.equal((await front.ask(at('upload?name=x'), { method: 'POST', headers: { 'Content-Length': 300 * 1024 * 1024 } })).status, 413);
    online = false;
    assert.equal((await sent()).status, 502);
    assert.equal(got.length, 0);
  });
});

describe('the files of a linked machine', () => {
  let folder: string;
  let machine: StandIn;
  let front: Awaited<ReturnType<typeof laptop>>;
  let id: string;

  before(async () => {
    folder = mkdtempSync(path.join(os.tmpdir(), 'machine-files-pair-'));
    machine = await standInMachine();
    const machines = new Machines(path.join(folder, 'machines.json'));
    ({ id } = await machines.pair({ link: machine.offer(), as: 'laptop', dial: machine.dial, pollMs: 5, onCode: () => { machine.approve(); } }));
    front = await laptop({ find: (wanted) => { const found = machines.get(wanted); return found && { ...found, online: true }; }, dial: machine.dial });
    mkdirSync(path.join(machine.folder, 'shots'));
    writeFileSync(path.join(machine.folder, 'shots', 'screen.png'), 'PNG');
    writeFileSync(path.join(machine.folder, `${'d'.repeat(64)}.mp4`), '0123456789');
  });
  after(() => {
    front.close();
    machine.close();
    rmSync(folder, { recursive: true, force: true });
  });

  it('plays a video by ranges, and reads a file of a session’s folder', async () => {
    const part = await front.ask(`/machines/${id}/attachments/${'d'.repeat(64)}.mp4`, { headers: { Range: 'bytes=2-5' } });
    assert.equal(part.status, 206);
    assert.equal(part.headers['content-type'], 'video/mp4');
    assert.equal(part.headers['content-range'], 'bytes 2-5/10');
    assert.equal(part.body, '2345');
    const shot = await front.ask(`/machines/${id}/files/${id}_s1/shots/screen.png`);
    assert.equal(shot.status, 200);
    assert.equal(shot.body, 'PNG');
  });

  it('sends a 25 MB file whole, and gives it back', async () => {
    const bytes = randomBytes(25 * 1024 * 1024);
    const sent = await front.ask(`/machines/${id}/upload?name=big%20one.bin`, { method: 'POST', body: bytes });
    assert.equal(sent.status, 200);
    const { id: file, size } = JSON.parse(sent.body) as { id: string; size: number };
    assert.equal(size, bytes.length);
    assert.equal(file, `${createHash('sha256').update(bytes).digest('hex').slice(0, 16)}/big one.bin`);
    assert.ok(readFileSync(path.join(machine.folder, file)).equals(bytes));
    const back = await front.ask(`/machines/${id}/uploads/${file.split('/').map(encodeURIComponent).join('/')}?download`);
    assert.equal(back.status, 200);
    assert.ok(back.bytes.equals(bytes));
  });
});
