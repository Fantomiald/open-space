// The terminal of a session: a real shell, typed in, resized and closed, seen by the pages that attach to it.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import type { TerminalTab } from '../shared/terminal.ts';
import { type Page, start, until } from './harness.ts';

const LIMIT = { timeout: 90_000 };
/** for the tests that type into the shell and read its lines */
const POSIX = { ...LIMIT, skip: process.platform === 'win32' && 'types the commands of a POSIX shell: the server has its own tests of a Windows one (server/common/src/terminal/pty.rs)' };
/** the tabs a session may have at once */
const MOST_TABS = 8;

async function opened(t: TestContext) {
  // the shell of the computer's user, which the server runs: the plain one, the same everywhere
  const server = await start(t, { env: { SHELL: '/bin/sh' } });
  const page = await server.connect();
  const from = page.send({ t: 'create', options: { cwd: server.work, name: 'Alpha' } });
  const { id } = (await page.wait('session', { session: { name: 'Alpha' } }, from)).session;
  return { server, page, id };
}

/** Asks for a new tab, and gives the answer. */
async function ask(page: Page, sessionId: string, requestId: string) {
  const from = page.send({ t: 'terminalOpen', sessionId, cols: 80, rows: 24, requestId });
  return page.wait('terminalOpened', { requestId }, from);
}

/** A new tab the page is attached to. */
async function tab(page: Page, sessionId: string) {
  const reply = await ask(page, sessionId, 'first');
  assert.ok('terminalId' in reply, JSON.stringify(reply));
  const from = page.send({ t: 'terminalAttach', terminalId: reply.terminalId });
  await page.wait('terminalOutput', { terminalId: reply.terminalId, replay: true }, from);
  return reply.terminalId;
}

/** What a tab wrote to this page since `from`. */
const written = (page: Page, terminalId: string, from: number) =>
  page.messages.slice(from).flatMap((message) => (message.t === 'terminalOutput' && message.terminalId === terminalId ? [message.data] : [])).join('');

/** Types a command, and gives what of the shell's answer matches `expected`: its prompt may come before it on the line. */
function run(page: Page, terminalId: string, command: string, expected: RegExp) {
  const from = page.send({ t: 'terminalInput', terminalId, data: `${command}\n` });
  return until(`${command}: ${expected}`, 20, () => expected.exec(written(page, terminalId, from)));
}

/** The tabs as last told to this page since `from`, once they are `wanted`. */
function tabs(page: Page, from: number, wanted: (list: TerminalTab[]) => boolean) {
  return until('the list of tabs', 20, () => {
    const last = page.messages.slice(from).findLast((message) => message.t === 'terminalTabs');
    return last && wanted(last.tabs) && last.tabs;
  });
}

async function freePort() {
  for (let port = 21_000 + (process.pid % 9000); ; port++) {
    const tried = createServer().listen(port, '127.0.0.1');
    const free = await Promise.race([once(tried, 'listening').then(() => true), once(tried, 'error').then(() => false)]);
    tried.close();
    if (free) return port;
  }
}

const alive = (pid: number) => {
  try { process.kill(pid, 0); return true; } catch { return false; }
};

test('a new page is told there is a terminal and no tab yet', LIMIT, async (t) => {
  const { server } = await opened(t);
  const page = await server.connect();
  const told = await page.wait('terminalTabs');
  assert.deepEqual([told.available, told.tabs], [true, []]);
});

test('a tab runs the shell in the session’s folder and takes what is typed', POSIX, async (t) => {
  const { server, page, id } = await opened(t);
  const from = page.messages.length;
  const terminalId = await tab(page, id);
  const [shell] = await tabs(page, from, (list) => list.length === 1);
  assert.deepEqual(shell, { id: terminalId, sessionId: id, title: 'sh', shell: 'posix' });
  await run(page, terminalId, 'echo $((6*7))', /42\r$/m);
  const [, folder] = await run(page, terminalId, 'echo at=$PWD', /at=(\/\S+)\r$/m);
  assert.equal(server.stable(folder), '<root>/work/app');
});

test('a resized tab tells its shell the new size', POSIX, async (t) => {
  const { page, id } = await opened(t);
  const terminalId = await tab(page, id);
  await run(page, terminalId, 'stty size', /24 80\r$/m);
  page.send({ t: 'terminalResize', terminalId, cols: 100, rows: 30 });
  await run(page, terminalId, 'stty size', /30 100\r$/m);
});

test('a page that attaches later gets what was written, then what follows, until it detaches', POSIX, async (t) => {
  const { server, page, id } = await opened(t);
  const terminalId = await tab(page, id);
  await run(page, terminalId, 'echo $((6*7))', /42\r$/m);

  const second = await server.connect();
  assert.deepEqual((await second.wait('terminalTabs')).tabs.map((each) => each.id), [terminalId]);
  let from = second.send({ t: 'terminalAttach', terminalId });
  const replay = await second.wait('terminalOutput', { terminalId, replay: true }, from);
  assert.match(replay.data, /42\r$/m);

  // a message answered after it: the detach is done before the next command is typed
  from = page.send({ t: 'terminalDetach', terminalId });
  page.send({ t: 'log', sessionId: id, after: 0 });
  await page.wait('log', { sessionId: id }, from);
  const deaf = page.messages.length;
  await run(second, terminalId, 'echo $((8*8))', /64\r$/m);
  assert.equal(written(page, terminalId, deaf), '');
});

test('a shell that ends leaves its tab with its exit code', POSIX, async (t) => {
  const { page, id } = await opened(t);
  const terminalId = await tab(page, id);
  const from = page.send({ t: 'terminalInput', terminalId, data: 'exit 7\n' });
  const [ended] = await tabs(page, from, (list) => list[0]?.exitCode !== undefined);
  assert.deepEqual([ended.id, ended.exitCode], [terminalId, 7]);
});

test('a closed tab is gone and its shell is stopped', POSIX, async (t) => {
  const { page, id } = await opened(t);
  const terminalId = await tab(page, id);
  const pid = Number((await run(page, terminalId, 'echo pid=$$', /pid=(\d+)\r$/m))[1]);
  assert.ok(alive(pid));
  const from = page.send({ t: 'terminalClose', terminalId });
  assert.deepEqual(await tabs(page, from, (list) => list.length === 0), []);
  await until('the shell to stop', 10, () => !alive(pid));
});

test('a tab too many, or for no session, is refused with its reason', LIMIT, async (t) => {
  const { page, id } = await opened(t);
  for (let each = 0; each < MOST_TABS; each++) assert.ok('terminalId' in await ask(page, id, `tab-${each}`));
  const over = await ask(page, id, 'one-more');
  assert.ok('error' in over && over.error.includes(String(MOST_TABS)), JSON.stringify(over));
  const nowhere = await ask(page, '00000000-0000-4000-8000-000000000000', 'nowhere');
  assert.ok('error' in nowhere && nowhere.error, JSON.stringify(nowhere));
});

const SERVER = "const { createServer } = require('node:http'); createServer((_, answer) => answer.end('ok')).listen(0, '127.0.0.1', function () { console.log('at ' + this.address().port + ' pid ' + process.pid); });";

test('a project’s command runs in a tab of its own only once asked, and its server is listed, then stopped', POSIX, async (t) => {
  const { server, page, id } = await opened(t);
  const port = await freePort();
  writeFileSync(path.join(server.work, 'package.json'), JSON.stringify({ scripts: { dev: 'node server.cjs', test: 'echo "Error: no test specified" && exit 1' } }));
  writeFileSync(path.join(server.work, 'server.cjs'), SERVER.replace('listen(0', `listen(${port}`));
  const asked = page.send({ t: 'projectCommands', sessionId: id });
  const { commands } = await page.wait('projectCommands', { sessionId: id }, asked);
  assert.deepEqual(commands, [{ name: 'dev', command: 'npm run dev' }]);
  assert.equal(page.messages.some((message) => message.t === 'terminalTabs' && message.tabs.length), false, 'nothing ran by itself');

  const from = page.send({ t: 'terminalOpen', sessionId: id, cols: 80, rows: 24, requestId: 'dev', run: commands[0]! });
  await page.wait('terminalOpened', { requestId: 'dev' }, from);
  const [shown] = await tabs(page, from, (list) => list.length === 1);
  assert.deepEqual([shown!.title, shown!.run], ['dev', 'dev']);
  await page.wait('devServers', { servers: [{ sessionId: id, port, name: 'dev' }] }, from);
  assert.equal(await (await fetch(`http://127.0.0.1:${port}`)).text(), 'ok');

  const stopped = page.send({ t: 'stopServer', sessionId: id, port });
  await page.wait('devServers', { servers: [] }, stopped);
  await assert.rejects(fetch(`http://127.0.0.1:${port}`));
  await tabs(page, stopped, (list) => list[0]?.exitCode !== undefined);
});

test('a server the session did not start is neither shown nor stopped', POSIX, async (t) => {
  const { page, id } = await opened(t);
  const other = createServer((_, answer) => answer.end('mine')).listen(0, '127.0.0.1');
  t.after(() => other.close());
  await once(other, 'listening');
  const { port } = other.address() as AddressInfo;
  const from = page.send({ t: 'stopServer', sessionId: id, port });
  await page.wait('toast', { kind: 'error' }, from);
  assert.equal(await (await fetch(`http://127.0.0.1:${port}`)).text(), 'mine');
});
