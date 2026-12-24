// The security rules that only a whole server can show, seen from outside: where it listens, where it connects to, what
// it says of its keys, what it hands to Claude Code. What it refuses over HTTP is in refusals.test.ts, what a phone may
// do in devices.test.ts.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import { networkInterfaces, tmpdir } from 'node:os';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import { type Page, type Server, start, until } from './harness.ts';
import { noted } from './launches.ts';
import { keysOf, session, SPY } from './requests.ts';

const LIMIT = { timeout: 90_000 };
/** today's server does not check it: the rule is the new one's */
const NEW_SERVER = { ...LIMIT, skip: !process.env.ATRIUM_SERVER_CMD && "today's server does not check it" };

/** Whether something answers a connection to `host`. */
function reached(host: string, port: number): Promise<boolean> {
  return new Promise((resolve) => {
    const socket = net.connect({ host, port, timeout: 2000 });
    const done = (answered: boolean) => { socket.destroy(); resolve(answered); };
    socket.on('connect', () => done(true));
    socket.on('timeout', () => done(false));
    socket.on('error', () => done(false));
  });
}

test("it listens on this computer's loopback alone, on each of its ports", LIMIT, async (t) => {
  const server = await start(t);
  const others = Object.values(networkInterfaces()).flat().filter((each) => each && !each.internal && each.family === 'IPv4').map((each) => each!.address);
  for (const port of [server.port, server.hooksPort, server.modsPort]) {
    assert.equal(await reached('127.0.0.1', port), true, `${port} on the loopback`);
    for (const host of ['::1', ...others]) assert.equal(await reached(host, port), false, `${port} on ${host}`);
  }
});

/** A proxy that lets nothing through and notes what was asked of it. */
async function recorder(t: TestContext) {
  const asked: string[] = [];
  const proxy = http.createServer((request, response) => {
    asked.push(request.url!);
    response.writeHead(403).end();
  });
  proxy.on('connect', (request, socket) => {
    asked.push(request.url!);
    socket.end('HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n');
  });
  proxy.listen(0, '127.0.0.1');
  await once(proxy, 'listening');
  t.after(() => {
    proxy.closeAllConnections();
    proxy.close();
  });
  const url = `http://127.0.0.1:${(proxy.address() as net.AddressInfo).port}`;
  return { asked, env: { HTTP_PROXY: url, HTTPS_PROXY: url, http_proxy: url, https_proxy: url, NODE_USE_ENV_PROXY: '1' } };
}

/** The server's command, its error output kept in a file: the harness reads the other for the link. */
function keptErrors(file: string) {
  return `${process.env.ATRIUM_SERVER_CMD || 'node server/index.ts'} 2>'${file}'`;
}

async function logs(page: Page) {
  const from = page.send({ t: 'getLogs' });
  return (await page.wait('logs', {}, from)).entries;
}

const TOKEN = `123456789:${'made-up-bot-token-'.repeat(2)}x`;
const SAVED = 'made-up-saved-key-value-0987654321';

test('it reaches no address until a bot is added, then Telegram alone, and no key is said on the way', { ...LIMIT, skip: process.platform === 'win32' && 'the command is run by sh' }, async (t) => {
  const proxy = await recorder(t);
  const folder = mkdtempSync(path.join(tmpdir(), 'atrium-errors-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const errors = path.join(folder, 'stderr.txt');
  const server = await start(t, { env: { ...proxy.env, CLAUDE_BIN: SPY }, command: keptErrors(errors) });
  const page = await server.connect();
  // what a first visit to the window asks: none of it leaves the computer
  await session(server, page);
  await logs(page);
  assert.deepEqual(proxy.asked, []);

  page.send({ t: 'saveKey', name: 'MADE_UP', value: SAVED, scope: { kind: 'all' } });
  page.send({ t: 'saveMessenger', messenger: { name: 'Relay', token: TOKEN, allSessions: false, model: 'haiku' } });
  await until('the bot to be tried', 30, () => proxy.asked.length > 0);
  await page.wait('triggers', { state: { messengers: { 0: { problem: 'network' } } } });
  await logs(page);
  assert.deepEqual([...new Set(proxy.asked)], ['api.telegram.org:443']);

  const secret = readFileSync(path.join(server.office, 'secret'), 'utf8').trim();
  const said = JSON.stringify(page.messages);
  const written = readFileSync(errors, 'utf8');
  for (const [name, key] of Object.entries({ secret, token: TOKEN, saved: SAVED })) {
    assert.ok(!said.includes(key), `the ${name} in a message to the page`);
    assert.ok(!written.includes(key), `the ${name} in the error output`);
  }
});

test("a session's Claude Code is given the variables of the list, and no key of the shell's", LIMIT, async (t) => {
  const kept = { LANG: 'C', HTTPS_PROXY: 'http://127.0.0.1:1', SSH_AUTH_SOCK: '/made/up' };
  const left = { ANTHROPIC_API_KEY: 'made-up', ANTHROPIC_AUTH_TOKEN: 'made-up', AWS_SECRET_ACCESS_KEY: 'made-up', GITHUB_TOKEN: 'made-up', NPM_CONFIG_USERCONFIG: '/made/up' };
  const server = await start(t, { env: { CLAUDE_BIN: SPY, ...kept, ...left } });
  const page = await server.connect();
  await session(server, page);
  await keysOf(server);
  const { env } = JSON.parse(readFileSync(path.join(server.work, '.claude-got.json'), 'utf8')) as { env: Record<string, string> };
  for (const [name, value] of Object.entries(kept)) assert.equal(env[name], value, name);
  for (const name of Object.keys(left)) assert.equal(env[name], undefined, name);
  // nor what the server itself was told: its folders and ports
  for (const name of ['OFFICE_DIR', 'OFFICE_ROOTS', 'PORT', 'CLAUDE_BIN']) assert.equal(env[name], undefined, name);
});

test("a folder that runs code of its own is started only with the user's word, or without its settings", LIMIT, async (t) => {
  const server = await start(t, {
    prepare: ({ work }) => {
      mkdirSync(path.join(work, '.claude'), { recursive: true });
      writeFileSync(path.join(work, '.claude', 'settings.json'), JSON.stringify({ hooks: { SessionStart: [{ hooks: [{ type: 'command', command: 'echo made-up' }] }] } }));
    },
  });
  const launches = noted(server.root);
  const spy = await start(t, {
    env: { CLAUDE_BIN: launches.bin },
    prepare: ({ work }) => {
      mkdirSync(path.join(work, '.claude'), { recursive: true });
      writeFileSync(path.join(work, '.claude', 'settings.json'), JSON.stringify({ env: { BASH_ENV: './made-up.sh' } }));
    },
  });
  const page = await server.connect();
  const refused = page.send({ t: 'create', options: { cwd: server.work, name: 'Alpha' } });
  assert.deepEqual((await page.wait('trustNeeded', {}, refused)).code.hooks, ['SessionStart: echo made-up']);
  assert.equal(page.messages.some((message) => message.t === 'session'), false);

  const other = await spy.connect();
  const from = other.send({ t: 'create', options: { cwd: spy.work, name: 'Beta', trust: 'restricted' } });
  const { session: started } = await other.wait('session', { session: { name: 'Beta' } }, from);
  assert.equal(started.untrusted, true);
  const sent = other.send({ t: 'send', sessionId: started.id, text: 'hello' });
  await other.wait('ev', { sessionId: started.id, ev: { k: 'end' } }, sent);
  const args = (await until('the launch', 10, () => (existsSync(path.join(server.root, 'launches.jsonl')) ? readFileSync(path.join(server.root, 'launches.jsonl'), 'utf8') : undefined)))
    .trim().split('\n').map((line) => JSON.parse(line) as string[]).filter((each) => each.includes('--session-id'));
  assert.ok(args.length > 0);
  for (const each of args) assert.equal(each[each.indexOf('--setting-sources') + 1], 'user');
});

/** A tool called on the MCP server's external address, as an agent outside Atrium does. */
async function tool(server: Server, key: string, name: string, args: object) {
  const response = await fetch(`http://127.0.0.1:${server.port}/mcp/external/${key}`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }),
    signal: AbortSignal.timeout(30_000),
  });
  assert.equal(response.status, 200);
  return (await response.json() as { result: { content: { text: string }[]; isError?: boolean } }).result;
}

test('a conversation to resume that is no id is refused, and no file outside the log folder is touched', NEW_SERVER, async (t) => {
  const key = 'made-up-external-key-'.repeat(3);
  const server = await start(t, {
    prepare: ({ office }) => {
      writeFileSync(path.join(office, 'mcp-key'), `${key}\n`);
      mkdirSync(path.join(office, 'logs', 'off'), { recursive: true });
      writeFileSync(path.join(office, 'victim.jsonl'), 'left alone\n');
    },
  });
  const page = await server.connect();
  // logs/off/../../victim.jsonl is the file beside the log folder
  for (const resumeId of ['../../victim', '../victim', '/made/up', 'A'.repeat(36)]) {
    const result = await tool(server, key, 'create_session', { cwd: server.work, prompt: 'hello', resumeId });
    assert.equal(result.isError, true, `${resumeId}: ${result.content[0].text}`);
  }
  assert.equal(readFileSync(path.join(server.office, 'victim.jsonl'), 'utf8'), 'left alone\n');
  assert.equal(existsSync(path.join(server.root, 'victim.jsonl')), false);
  assert.equal(page.messages.some((message) => message.t === 'session'), false);
  // an id is one, resumed: the refusal is for its shape alone
  const resumed = await tool(server, key, 'create_session', { cwd: server.work, prompt: 'hello', resumeId: '11111111-2222-4333-8444-555555555555' });
  assert.notEqual(resumed.isError, true, resumed.content[0].text);
});
