import { test, type TestContext } from 'node:test';
import assert from 'node:assert/strict';
import { once } from 'node:events';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import type { AppMessage } from '../shared/app-port.ts';
import { serverThere, startServer, type ServerHandlers } from './server.ts';

/** The program's stand-in: a line of JavaScript, run by this Node. */
function start(t: TestContext, code: string, env: NodeJS.ProcessEnv = {}) {
  const messages: AppMessage[] = [];
  const lines: string[] = [];
  let seen = () => {};
  const exits: string[] = [];
  let ended = (_why: string) => {};
  const exit = new Promise<string>((resolve) => { ended = resolve; });
  const handlers: ServerHandlers = {
    message: (message) => { messages.push(message); seen(); },
    log: (line) => { lines.push(line); seen(); },
    exit: (why) => { exits.push(why); ended(why); },
  };
  const child = startServer(process.execPath, ['-e', code], { env: { ...process.env, ...env }, cwd: process.cwd() }, handlers);
  t.after(() => child.kill());
  /** resolves once `enough` of what the program said holds */
  const until = (enough: () => boolean) => new Promise<void>((resolve) => { seen = () => { if (enough()) resolve(); }; seen(); });
  return { child, messages, lines, exit, exits, until };
}

/** Says back each line it is sent, as the text of a notification; ends when its stdin does. */
const ECHO = `
require('readline').createInterface({ input: process.stdin }).on('line', (line) => {
  console.log(JSON.stringify({ t: 'notify', title: 'heard', body: line, sessionId: 's' }));
});
process.stdin.on('end', () => process.exit(0));
`;

test('tells the program to talk on its stdin and stdout, one message a line', async (t) => {
  const server = start(t, `process.stdout.write('{"t":"ready",'); setTimeout(() => process.stdout.write('"link":"' + process.env.OPEN_SPACE_APP + '"}\\n{"t":"check"}\\n'), 20); process.stdin.resume();`);
  await server.until(() => server.messages.length === 2);
  assert.deepEqual(server.messages, [{ t: 'ready', link: 'stdio' }, { t: 'check' }]);
});

test('sends the app’s news as a line', async (t) => {
  const server = start(t, ECHO);
  server.child.post({ t: 'opened', id: 3, texts: ['two\nlines', null] });
  await server.until(() => server.messages.length === 1);
  assert.deepEqual(server.messages[0], { t: 'notify', title: 'heard', body: '{"t":"opened","id":3,"texts":["two\\nlines",null]}', sessionId: 's' });
});

test('keeps what the program prints apart from its messages for the log, and says nothing of a line it cannot read', async (t) => {
  const server = start(t, `console.error('a line of the log'); console.log('not json, maybe a secret'); console.log('7'); console.log('null'); console.log('{"t":"check"}');`);
  assert.equal(await server.exit, 'exit 0');
  await server.until(() => server.messages.length === 1 && server.lines.length === 1);
  assert.deepEqual(server.messages, [{ t: 'check' }]);
  assert.deepEqual(server.lines, ['a line of the log']);
});

test('a program that stops says how, once, and what is sent after is dropped without an error', async (t) => {
  const server = start(t, 'process.exit(3)');
  assert.equal(await server.exit, 'exit 3');
  server.child.post({ t: 'shutdown' });
  server.child.stop();
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual(server.exits, ['exit 3']);
});

test('a program killed says its signal', { skip: process.platform === 'win32' }, async (t) => {
  const server = start(t, 'process.kill(process.pid, "SIGKILL")');
  assert.equal(await server.exit, 'SIGKILL');
});

test('a program that is not there ends at once instead of being waited for', async () => {
  const why = await new Promise<string>((resolve) => {
    startServer('/nowhere/atrium-server', [], { env: {}, cwd: process.cwd() }, { message: () => {}, log: () => {}, exit: resolve });
  });
  assert.match(why, /ENOENT/);
});

test('stop asks the program to end and lets it close', async (t) => {
  // SIGTERM, or on Windows the shutdown message: kill() would end it before it saves
  const server = start(t, `
    const bye = () => { console.error('saved'); process.exit(0); };
    process.on('SIGTERM', bye);
    process.stdin.on('data', (data) => { if (String(data).includes('"shutdown"')) bye(); });
    console.log('{"t":"check"}');
  `);
  await server.until(() => server.messages.length === 1);
  server.child.stop();
  assert.equal(await server.exit, 'exit 0');
  await server.until(() => server.lines.includes('saved'));
});

test('a server that is stopping is waited out, not attached to', async (t) => {
  let asked = 0;
  const server = http.createServer((_, response) => {
    asked += 1;
    response.writeHead(503).end();
    // it ends a moment later, as one does once its sessions are saved
    if (asked === 2) server.close();
    server.closeAllConnections();
  });
  await once(server.listen(0, '127.0.0.1'), 'listening');
  t.after(() => server.close());
  const address = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  assert.equal(await serverThere(address), false);
  assert.equal(asked, 2);
});

test('a server that answers is there, whatever it answers', async (t) => {
  const server = http.createServer((_, response) => response.writeHead(403).end());
  await once(server.listen(0, '127.0.0.1'), 'listening');
  t.after(() => server.close());
  assert.equal(await serverThere(`http://127.0.0.1:${(server.address() as AddressInfo).port}`), true);
});
