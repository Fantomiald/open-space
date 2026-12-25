// The apps of the Mac, turned on for a session and used by its agent through the tools it is given: all of it on the
// fake Mac (server/fixtures/fake-computer.mjs), so nothing of this computer is touched and macOS is asked nothing.
// Where the computer is not a Mac of macOS 15 or later, only what a page is told is checked.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import type { ComputerCommand } from '../shared/protocol.ts';
import { type Page, type Server, start, until } from './harness.ts';
import { noted } from './launches.ts';

// macOS 15 is Darwin 24
const MAC = Number.parseInt(os.release(), 10) >= 24 ? 'yes' : 'oldMac';
const SUPPORT = process.platform === 'darwin' ? MAC : 'notMac';
const LIMIT = { timeout: 90_000, skip: SUPPORT !== 'yes' && 'the apps of the Mac need macOS 15 or later' };

interface Action { tool: string; args: string[] | Record<string, unknown> }

/** A server with a session, on a fake Mac of its own. */
async function opened(t: TestContext) {
  const env: NodeJS.ProcessEnv = {};
  let launches!: ReturnType<typeof noted>;
  const server = await start(t, {
    env,
    prepare: ({ home }) => {
      launches = noted(home);
      env.CLAUDE_BIN = launches.bin;
      env.FAKE_COMPUTER = home;
    },
  });
  const page = await server.connect();
  const from = page.send({ t: 'create', options: { cwd: server.work, name: 'Alpha' } });
  const { id } = (await page.wait('session', { session: { name: 'Alpha' } }, from)).session;

  const file = path.join(server.home, 'actions.jsonl');
  const mac = {
    /** what the fake Mac was asked to do */
    actions: () => (existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n').map((line) => JSON.parse(line) as Action) : []),
    /** changes what is on its screen */
    screen: (changes: object) => writeFileSync(path.join(server.home, 'screen.json'), JSON.stringify(changes)),
    /** whether the server started it */
    used: () => existsSync(path.join(server.home, 'driver.json')),
  };
  return { server, page, id, launches, mac };
}

/** Sends what the page asks, and gives where the answers start. */
const command = (page: Page, sessionId: string, action: ComputerCommand) => page.send({ t: 'computer', sessionId, action });

/** The session's state with the Mac's apps, once it is like `shape`. */
async function state(page: Page, sessionId: string, shape: object, from: number) {
  return (await page.wait('computer', { sessionId, computer: shape }, from)).computer!;
}

interface Reply { result: { isError?: true; content: { type: string; text?: string; mimeType?: string }[]; tools?: { name: string }[] } }

/** A call to the MCP server of the session, as its agent makes it. */
async function post(url: string, method: string, params: object = {}, headers: Record<string, string> = {}) {
  const response = await fetch(url, {
    method: 'POST', headers: { 'Content-Type': 'application/json', ...headers }, signal: AbortSignal.timeout(60_000),
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
  });
  return { status: response.status, reply: response.ok ? await response.json() as Reply : null };
}

/** The session with the apps of the Mac on, and the address its agent was given. */
async function turnedOn(t: TestContext) {
  const all = await opened(t);
  const { page, id, launches, mac } = all;
  await state(page, id, { on: true, phase: 'ready' }, command(page, id, 'on'));
  // nothing is done on any screen before this
  await until('the server to start the fake Mac', 20, mac.used);
  // the Mac's apps are used in a turn only: this one stays under way, on a permission nobody answers
  const from = page.send({ t: 'send', sessionId: id, text: 'ask permission' });
  await page.wait('session', { session: { id, state: 'perm' } }, from);
  const url = launches.servers().computer?.url ?? '';
  const call = async (name: string, args: object = {}) => (await post(url, 'tools/call', { name, arguments: args })).reply!.result;
  return { ...all, url, call };
}

/** Calls open_app for TextEdit, and answers the card it brings up. */
async function openTextEdit({ page, id, call }: Awaited<ReturnType<typeof turnedOn>>, answer: 'allow' | 'refuse') {
  const from = page.messages.length;
  const result = call('open_app', { app: 'TextEdit' });
  const { card } = await state(page, id, { card: { reason: 'new' } }, from);
  // macOS is asked nothing on the fake Mac, so the card says the identifier too
  assert.deepEqual([card!.app, card!.once], [{ bundleId: 'com.apple.TextEdit', name: 'TextEdit (com.apple.TextEdit)' }, false]);
  page.send({ t: 'computerAnswer', sessionId: id, cardId: card!.id, answer });
  return result;
}

const view = (server: Server, sessionId: string, cookie: string, signal: AbortSignal) =>
  fetch(`http://127.0.0.1:${server.port}/computer/${sessionId}/view`, { headers: { cookie }, signal });

test('a page is told whether this computer has the apps of the Mac', { timeout: 90_000 }, async (t) => {
  const server = await start(t);
  const page = await server.connect();
  const hello = await page.wait('hello');
  assert.deepEqual([hello.computerSupport, hello.computers], [SUPPORT, {}]);
});

test('the apps of the Mac are turned on and off for a session', LIMIT, async (t) => {
  const { page, id, mac } = await opened(t);
  const on = await state(page, id, { on: true, phase: 'ready' }, command(page, id, 'on'));
  assert.deepEqual([on.missing, on.app, on.card, on.holder, on.hidden], [[], null, null, null, null]);
  await until('the server to start the fake Mac', 20, mac.used);
  const off = await state(page, id, { on: false }, command(page, id, 'off'));
  assert.equal(off.phase, 'off');
  assert.deepEqual(mac.actions(), [], 'turning them on or off does nothing on the Mac');
});

test('a missing permission is said, and asked only when the user clicks', LIMIT, async (t) => {
  const { page, id, mac } = await opened(t);
  mac.screen({ permissions: { screen: false, accessibility: false } });
  const missing = await state(page, id, { on: true, phase: 'missing' }, command(page, id, 'on'));
  assert.deepEqual(missing.missing, ['screen', 'accessibility']);
  assert.deepEqual(mac.actions(), []);
  command(page, id, 'askScreen');
  await until('the permission to be asked', 20, () => mac.actions().some((action) => action.tool === 'permissions'));
  command(page, id, 'openAccessibility');
  const opening = await until('the settings to be opened', 20, () => mac.actions().find((action) => action.tool === 'open'));
  assert.match(String(opening.args), /Accessibility/);
  mac.screen({});
  await state(page, id, { phase: 'ready' }, command(page, id, 'check'));
});

test('the agent is given the tools of the Mac, at an address of its own', LIMIT, async (t) => {
  const { server, page, id, url } = await turnedOn(t);
  const beforeKey = url.slice(0, url.lastIndexOf('/') + 1);
  assert.equal(beforeKey, `http://127.0.0.1:${server.port}/computer/${id}/`);
  const { reply } = await post(url, 'tools/list');
  assert.deepEqual(reply!.result.tools!.map((tool) => tool.name), ['open_app', 'look', 'click', 'set_value', 'type', 'press', 'scroll']);
  // with another key, or from a web page, or once they are off, there is nothing there
  assert.equal((await post(`${url}x`, 'tools/list')).status, 404);
  assert.equal((await post(url, 'tools/list', {}, { origin: `http://127.0.0.1:${server.port}` })).status, 404);
  await state(page, id, { on: false }, command(page, id, 'off'));
  assert.equal((await post(url, 'tools/list')).status, 404);
});

test('an app is opened once the user allows it, seen and clicked in', LIMIT, async (t) => {
  const all = await turnedOn(t);
  const { server, page, id, mac, call } = all;
  const opening = await openTextEdit(all, 'allow');
  assert.equal(opening.isError, undefined, JSON.stringify(opening.content));
  assert.deepEqual(opening.content.map((part) => part.mimeType ?? part.type), ['text', 'image/png']);
  // started hidden, in the background
  const brought = mac.actions().find((action) => action.tool === 'start');
  assert.deepEqual(brought?.args, ['com.apple.TextEdit']);

  // the point is in the pixels of the picture, and the app stays behind
  const clicked = await call('click', { x: 10, y: 10 });
  assert.equal(clicked.isError, undefined, JSON.stringify(clicked.content));
  const clicks = mac.actions().flatMap((action) => (action.tool === 'click' ? [action.args as Record<string, unknown>] : []));
  assert.deepEqual(clicks.map(({ x, y, delivery_mode }) => [x, y, delivery_mode]), [[10, 10, 'background']]);

  assert.equal((await view(server, id, '', AbortSignal.timeout(30_000))).status, 401);
  const stop = new AbortController();
  t.after(() => stop.abort());
  const stream = await view(server, id, server.cookie, AbortSignal.any([stop.signal, AbortSignal.timeout(30_000)]));
  assert.equal(stream.headers.get('content-type'), 'multipart/x-mixed-replace; boundary=frame');
  const reader = stream.body!.getReader();
  let heard = Buffer.alloc(0);
  while (!heard.includes('IEND')) {
    const { value, done } = await reader.read();
    assert.ok(!done, 'the stream ended before a picture');
    heard = Buffer.concat([heard, value]);
  }
  assert.ok(heard.includes(Buffer.from('89504e470d0a1a0a', 'hex')));
  assert.equal((await state(page, id, { app: { bundleId: 'com.apple.TextEdit' } }, 0)).holder, id);
});

test('an app the user refuses is not opened', LIMIT, async (t) => {
  const all = await turnedOn(t);
  const refused = await openTextEdit(all, 'refuse');
  assert.equal(refused.isError, true);
  assert.match(refused.content[0].text!, /TextEdit/);
  assert.deepEqual(all.mac.actions(), []);
});

test('a screen with a password field is not shown to the agent', LIMIT, async (t) => {
  const all = await turnedOn(t);
  const { page, id, mac, call } = all;
  await openTextEdit(all, 'allow');
  mac.screen({ secure: true, front: { pid: 501, bundleId: 'com.apple.TextEdit', name: 'TextEdit' } });
  const from = page.messages.length;
  const look = await call('look');
  assert.equal(look.isError, true, JSON.stringify(look.content));
  assert.deepEqual(look.content.map((part) => part.type), ['text']);
  await state(page, id, { hidden: 'password' }, from);
});

test('Stop ends the call that waits and turns the apps of the Mac off', LIMIT, async (t) => {
  const { page, id, mac, call, url } = await turnedOn(t);
  const from = page.messages.length;
  const waiting = call('open_app', { app: 'TextEdit' });
  await state(page, id, { card: { reason: 'new' } }, from);
  page.send({ t: 'computerStop', sessionId: id });
  assert.equal((await waiting).isError, true);
  const off = await state(page, id, { on: false }, from);
  assert.deepEqual([off.phase, off.card], ['off', null]);
  assert.equal((await post(url, 'tools/list')).status, 404);
  assert.deepEqual(mac.actions(), []);
});
