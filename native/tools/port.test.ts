import assert from 'node:assert/strict';
import { type ChildProcessWithoutNullStreams, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { after, afterEach, before, describe, it } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { dictationEnvironment } from '../../server/app-port.ts';

const port = pathToFileURL(path.join(import.meta.dirname, '..', 'package', 'port.mjs')).href;

// stands for server/index.js: it says what it is told to say, and tells what it heard
const SERVER = `
let slow = false;
process.parentPort.on('message', ({ data }) => {
  if (data.t === 'say') process.parentPort.postMessage(data.message);
  // a server still saving: it holds on after its app has gone
  else if (data.t === 'stay') slow = setInterval(() => {}, 1000);
  else if (data.t !== 'shutdown') process.parentPort.postMessage({ t: 'heard', data });
  else if (!slow) process.exit(0);
  // still saving: a host asked for now is not started
  else process.parentPort.postMessage({ t: 'simulatorHost', id: 9, light: false, on: true });
});
process.parentPort.postMessage({ t: 'ready', link: 'http://127.0.0.1:1/' });
`;

// stands for server/simulator-host.js: its address says which process it is and what it was given
const HOST = `
console.log('host out');
console.error('host err');
const seen = [process.pid, process.env.SERVE_SIM_MAX_BITRATE ?? 'sharp', process.env.A_KEY ?? 'nokey', process.env.HOME ? 'home' : 'nohome'];
process.on('disconnect', () => process.exit(0));
process.send({ address: 'http://127.0.0.1:2/' + seen.join('/') });
`;

interface Said { t: string; data?: { t: string; id: number; light: boolean; address: string | null } }

let root: string;
const running: ChildProcessWithoutNullStreams[] = [];

const alive = (pid: number) => { try { process.kill(pid, 0); return true; } catch { return false; } };
const until = async (done: () => boolean, failure: () => string) => {
  const end = Date.now() + 10_000;
  while (!done()) {
    assert.ok(Date.now() < end, failure());
    await sleep(25);
  }
};
const ends = (pid: number) => until(() => !alive(pid), () => `process ${pid} still runs`);
const pidOf = (address: string | null | undefined) => Number(address?.split('/')[3]);

async function start(folder = 'server') {
  const child = spawn(process.execPath, ['--import', port, path.join(root, folder, 'index.js')], { env: { ...process.env, OPEN_SPACE_APP: 'stdio', A_KEY: 'made-up' } });
  running.push(child);
  const said: Said[] = [];
  let log = '';
  child.stderr.on('data', (chunk: Buffer) => { log += chunk.toString(); });
  createInterface({ input: child.stdout }).on('line', (line) => said.push(JSON.parse(line) as Said));
  const next = async () => {
    await until(() => said.length > 0, () => `the server said nothing:\n${log}`);
    return said.shift() as Said;
  };
  const tell = (message: unknown) => { child.stdin.write(`${JSON.stringify(message)}\n`); };
  const ask = (id: number, on: boolean, light = false) => tell({ t: 'say', message: { t: 'simulatorHost', id, light, on } });
  /** the next answer about a host */
  const answer = async () => {
    const heard = await next();
    assert.equal(heard.data?.t, 'simulatorHost');
    return heard.data as NonNullable<Said['data']>;
  };
  assert.equal((await next()).t, 'ready');
  return { child, said, tell, ask, answer, next, log: () => log };
}

describe('port.mjs and the process that shows the simulators', () => {
  before(() => {
    root = mkdtempSync(path.join(os.tmpdir(), 'atrium-port-'));
    for (const folder of ['server', 'bare']) {
      mkdirSync(path.join(root, folder));
      writeFileSync(path.join(root, folder, 'index.js'), SERVER);
    }
    writeFileSync(path.join(root, 'server', 'simulator-host.js'), HOST);
  });
  afterEach(() => { for (const child of running.splice(0)) child.kill('SIGKILL'); });
  after(() => rmSync(root, { recursive: true, force: true }));

  it('passes the other messages as before', async () => {
    const { tell, next, child } = await start();
    tell({ t: 'update', update: { state: 'ready' } });
    assert.deepEqual(await next(), { t: 'heard', data: { t: 'update', update: { state: 'ready' } } });
    tell({ t: 'say', message: { t: 'notify', title: 'a', body: 'b', sessionId: 'c' } });
    assert.deepEqual(await next(), { t: 'notify', title: 'a', body: 'b', sessionId: 'c' });
    const gone = once(child, 'exit');
    child.stdin.end();
    assert.deepEqual(await gone, [0, null]);
  });

  it('starts it, gives its address without a key of the server, and stops it', async () => {
    const { ask, answer, said, log } = await start();
    ask(1, true);
    const given = await answer();
    assert.deepEqual([given.id, given.light], [1, false]);
    assert.match(given.address ?? '', /\/\d+\/sharp\/nokey\/home$/);
    ask(1, false);
    await ends(pidOf(given.address));
    await sleep(100);
    assert.deepEqual(said, [], 'the app is told nothing, and a host asked to stop is not said gone');
    assert.match(log(), /host out/);
    assert.match(log(), /host err/);
  });

  it('keeps one sharp and one light', async () => {
    const { ask, answer } = await start();
    ask(1, true);
    const first = pidOf((await answer()).address);
    ask(1, true, true);
    const light = await answer();
    assert.match(light.address ?? '', /\/2\/nokey\/home$/);
    assert.equal(light.light, true);
    ask(2, true);
    const second = await answer();
    assert.equal(second.id, 2);
    await ends(first);
    assert.ok(alive(pidOf(second.address)));
    assert.ok(alive(pidOf(light.address)));
  });

  it('says null for one that crashed, and starts a new one when asked', async () => {
    const { ask, answer } = await start();
    ask(1, true);
    const first = pidOf((await answer()).address);
    process.kill(first, 'SIGKILL');
    assert.deepEqual(await answer(), { t: 'simulatorHost', id: 1, light: false, address: null });
    ask(2, true);
    assert.notEqual(pidOf((await answer()).address), first);
  });

  it('says null when there is no such process to start', async () => {
    const { ask, answer } = await start('bare');
    ask(1, true);
    assert.deepEqual(await answer(), { t: 'simulatorHost', id: 1, light: false, address: null });
  });

  const two = async () => {
    const server = await start();
    server.ask(1, true);
    server.ask(1, true, true);
    return { ...server, pids: [pidOf((await server.answer()).address), pidOf((await server.answer()).address)] };
  };

  it('leaves no process behind when stdin closes, even with a server slow to stop, and starts none after', async () => {
    const { tell, answer, child, pids } = await two();
    tell({ t: 'stay' });
    child.stdin.end();
    for (const pid of pids) await ends(pid);
    assert.deepEqual(await answer(), { t: 'simulatorHost', id: 9, light: false, address: null });
    assert.equal(child.exitCode, null);
  });

  it('leaves no process behind when the server leaves by itself', async () => {
    const { tell, pids, child } = await two();
    const gone = once(child, 'exit');
    tell({ t: 'shutdown' });
    assert.deepEqual(await gone, [0, null]);
    for (const pid of pids) await ends(pid);
  });
});

// stands for server/dictation-host.js: its address says which process it is, its model and what it was given
const DICTATION = `
console.log('dictation out');
console.error('dictation err');
process.on('disconnect', () => process.exit(0));
process.send({ address: 'http://127.0.0.1:3/' + process.pid + '/' + process.env.DICTATION_MODEL + '/' + Object.keys(process.env).sort().join(',') });
`;

interface Heard { t: string; id: number; address: string | null }

describe('port.mjs and the process that hears the dictation', () => {
  before(() => {
    root = mkdtempSync(path.join(os.tmpdir(), 'atrium-port-dictation-'));
    for (const folder of ['server', 'bare']) {
      mkdirSync(path.join(root, folder));
      writeFileSync(path.join(root, folder, 'index.js'), SERVER);
    }
    writeFileSync(path.join(root, 'server', 'dictation-host.js'), DICTATION);
    writeFileSync(path.join(root, 'server', 'simulator-host.js'), HOST);
  });
  afterEach(() => { for (const child of running.splice(0)) child.kill('SIGKILL'); });
  after(() => rmSync(root, { recursive: true, force: true }));

  const dictating = async (folder?: string) => {
    const server = await start(folder);
    const dictate = (id: number, on: boolean, model = 'made-up-model') => server.tell({ t: 'say', message: { t: 'dictationHost', id, model, on } });
    const heard = async () => {
      const said = (await server.next()).data as unknown as Heard;
      assert.equal(said.t, 'dictationHost');
      return said;
    };
    return { ...server, dictate, heard };
  };

  it('starts it with its model and what dictationEnvironment keeps, gives its address, and stops it', async () => {
    const { dictate, heard, said, log } = await dictating();
    dictate(1, true);
    const given = await heard();
    assert.equal(given.id, 1);
    const [, , , pid, model, names] = (given.address ?? '').split('/');
    assert.equal(model, 'made-up-model');
    const expected = Object.keys(dictationEnvironment(process.env, 'made-up-model'));
    // what Node's own channel to its child adds, macOS to any process, and Windows' Node to any child (libuv)
    const windows = ['HOMEDRIVE', 'HOMEPATH', 'LOGONSERVER', 'SYSTEMDRIVE', 'USERDOMAIN', 'USERNAME', 'WINDIR'];
    const added = new Set(['NODE_CHANNEL_FD', 'NODE_CHANNEL_SERIALIZATION_MODE', '__CF_USER_TEXT_ENCODING', ...(process.platform === 'win32' ? windows : [])]);
    assert.deepEqual(names.split(',').filter((name) => !added.has(name)), expected.sort());
    dictate(1, false);
    await ends(Number(pid));
    await sleep(100);
    assert.deepEqual(said, [], 'a host asked to stop is not said gone');
    assert.match(log(), /dictation err/);
    assert.doesNotMatch(log(), /dictation out|127\.0\.0\.1:3/, 'its address is in no log');
  });

  it('runs one at a time', async () => {
    const { dictate, heard } = await dictating();
    dictate(1, true);
    const first = pidOf((await heard()).address);
    dictate(2, true, 'another-model');
    const second = await heard();
    assert.equal(second.id, 2);
    assert.match(second.address ?? '', /another-model/);
    await ends(first);
    assert.ok(alive(pidOf(second.address)));
  });

  it('says null for one that crashed or that is not there, and starts a new one when asked', async () => {
    const { dictate, heard } = await dictating();
    dictate(1, true);
    const first = pidOf((await heard()).address);
    process.kill(first, 'SIGKILL');
    assert.deepEqual(await heard(), { t: 'dictationHost', id: 1, address: null });
    dictate(2, true);
    assert.notEqual(pidOf((await heard()).address), first);
    const bare = await dictating('bare');
    bare.dictate(3, true);
    assert.deepEqual(await bare.heard(), { t: 'dictationHost', id: 3, address: null });
  });

  it('is its own: a simulator asked or stopped leaves it, and it goes with the app', async () => {
    const { dictate, heard, ask, answer, child } = await dictating();
    ask(1, true);
    const simulator = pidOf((await answer()).address);
    dictate(1, true);
    const dictation = pidOf((await heard()).address);
    ask(1, false);
    await ends(simulator);
    assert.ok(alive(dictation));
    child.stdin.end();
    await ends(dictation);
  });
});
