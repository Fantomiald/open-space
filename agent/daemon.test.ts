import assert from 'node:assert/strict';
import { type ChildProcess, spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import { AGENT_PROTOCOL, type DaemonFrame, MAX_FRAME_BYTES } from '../shared/agent-protocol.ts';
import { type Daemon, daemonAnswers, type RetireFrame, type RetireReply, startDaemon } from './daemon.ts';
import { TestHub, until, userLine } from './fixtures/hub.ts';

const claude = { command: process.execPath, args: [path.join(import.meta.dirname, 'fixtures', 'fake-claude.mjs')] };

async function setup(t: TestContext, command = claude): Promise<{ dir: string; work: string; daemon: Daemon }> {
  const dir = mkdtempSync(path.join(tmpdir(), 'agent-daemon-'));
  const work = path.join(dir, 'work');
  mkdirSync(work);
  const daemon = await startDaemon({ dir, claude: command });
  t.after(async () => {
    await daemon.close();
    rmSync(dir, { recursive: true, force: true, maxRetries: 10 });
  });
  return { dir, work, daemon };
}

const hubs: TestHub[] = [];
async function connect(daemon: Daemon) {
  const hub = await TestHub.connect(daemon.socketPath);
  hubs.push(hub);
  return hub;
}
test.afterEach(async () => { await Promise.all(hubs.splice(0).map((hub) => hub.close())); });

const isResult = (sid: string, text?: string) => (frame: DaemonFrame) => frame.t === 'msg' && frame.sid === sid && JSON.parse(frame.line).type === 'result' && (text === undefined || JSON.parse(frame.line).result === text);
const journalLines = (dir: string, sid: string) => readFileSync(path.join(dir, 'sessions', `${sid}.jsonl`), 'utf8').split('\n').filter(Boolean).map((line) => JSON.parse(line) as DaemonFrame);
const metaOf = (dir: string, sid: string) => JSON.parse(readFileSync(path.join(dir, 'sessions', `${sid}.json`), 'utf8'));
const seqs = (frames: DaemonFrame[]) => frames.map((frame) => (frame.t === 'msg' || frame.t === 'exit' ? frame.seq : -1));

test('starts claude in its folder with the extra environment, numbers its lines and journals all but the partial ones', async (t) => {
  const { dir, work, daemon } = await setup(t);
  const hub = await connect(daemon);
  const sid = randomUUID();
  hub.send({ t: 'spawn', sid, args: [], cwd: work, env: { FAKE_MARKER: 'given' }, idleMs: 0 });
  hub.send({ t: 'write', sid, line: userLine('hello'), n: 1 });
  await hub.next(isResult(sid));

  const init = JSON.parse(hub.messages(sid, 'system')[0].line);
  // claude reports its real folder (on macOS the temporary one is under /private)
  assert.equal(realpathSync(init.cwd), realpathSync(work));
  assert.equal(init.marker, 'given');
  const journaled = hub.messages(sid).filter((frame) => frame.seq > 0);
  assert.deepEqual(seqs(journaled), [1, 2, 3]);
  assert.equal(hub.messages(sid, 'stream_event').length, 1);
  assert.deepEqual(hub.messages(sid, 'stream_event').map((frame) => frame.seq), [0]);
  assert.deepEqual(journalLines(dir, sid), journaled);
});

test('a hub coming back gets exactly the lines written while it was away, then the live ones', async (t) => {
  const { dir, work, daemon } = await setup(t);
  const sid = randomUUID();
  const first = await connect(daemon);
  first.send({ t: 'spawn', sid, args: [], cwd: work, env: {}, idleMs: 0 });
  first.send({ t: 'write', sid, line: userLine('hello'), n: 1 });
  const seen = (await first.next(isResult(sid))) as Extract<DaemonFrame, { t: 'msg' }>;
  const signal = path.join(dir, 'go');
  first.send({ t: 'write', sid, line: userLine(`after ${signal}`), n: 2 });
  await first.close();

  writeFileSync(signal, '');
  await until(() => journalLines(dir, sid).some((frame) => frame.t === 'msg' && JSON.parse(frame.line).result === 'later'));
  const second = await connect(daemon);
  const welcome = second.frames[0] as Extract<DaemonFrame, { t: 'welcome' }>;
  assert.deepEqual(welcome.sessions, [{ sid, alive: true, lastSeq: seen.seq + 2, written: 2 }]);
  second.send({ t: 'resume', sid, after: seen.seq });
  await second.next(isResult(sid, 'later'));
  assert.deepEqual(seqs(second.messages(sid)), [seen.seq + 1, seen.seq + 2]);

  second.send({ t: 'write', sid, line: userLine('hello'), n: 3 });
  await second.next(isResult(sid, 'hi'));
  assert.deepEqual(seqs(second.messages(sid).filter((frame) => frame.seq > 0)), [4, 5, 6, 7, 8]);
});

test('a question still open when the hub comes back is asked again, and the answer reaches claude', async (t) => {
  const { work, daemon } = await setup(t);
  const sid = randomUUID();
  const first = await connect(daemon);
  first.send({ t: 'spawn', sid, args: [], cwd: work, env: {}, idleMs: 0 });
  first.send({ t: 'write', sid, line: userLine('ask'), n: 1 });
  const asked = (await first.next((frame) => frame.t === 'msg' && JSON.parse(frame.line).type === 'control_request')) as Extract<DaemonFrame, { t: 'msg' }>;
  first.send({ t: 'ack', sid, seq: asked.seq });
  await first.close();

  const second = await connect(daemon);
  second.send({ t: 'resume', sid, after: asked.seq });
  const again = (await second.next((frame) => frame.t === 'msg' && !!frame.again)) as Extract<DaemonFrame, { t: 'msg' }>;
  assert.equal(again.seq, asked.seq);
  assert.equal(JSON.parse(again.line).request_id, 'perm-1');

  const answer = (behavior: string) => JSON.stringify({ type: 'control_response', response: { subtype: 'success', request_id: 'perm-1', response: { behavior } } });
  second.send({ t: 'write', sid, line: answer('allow'), n: 2 });
  await second.next(isResult(sid, 'done'));
  assert.ok(second.messages(sid, 'assistant').some((frame) => frame.line.includes('answered allow')));

  // a second answer to the same request is refused and never reaches claude
  second.send({ t: 'write', sid, line: answer('deny'), n: 3 });
  await second.next((frame) => frame.t === 'problem' && frame.message.includes('perm-1'));
  second.send({ t: 'write', sid, line: userLine('hello'), n: 4 });
  await second.next(isResult(sid, 'hi'));
  assert.ok(!second.messages(sid, 'assistant').some((frame) => frame.line.includes('answered deny')));

  // answered, it is not asked again
  const third = await connect(daemon);
  third.send({ t: 'resume', sid, after: asked.seq });
  // answered after the resume's own frames
  third.send({ t: 'rpc', id: 1, method: 'resolveDir', params: { path: 'relative', roots: [] } });
  await third.next((frame) => frame.t === 'rpcResult');
  assert.equal(third.frames.filter((frame) => frame.t === 'msg' && frame.again).length, 0);
});

test('a write sent again after a reconnection reaches claude once, and the welcome says the last one it took', async (t) => {
  const { work, daemon } = await setup(t);
  const sid = randomUUID();
  const first = await connect(daemon);
  first.send({ t: 'spawn', sid, args: [], cwd: work, env: {}, idleMs: 0 });
  first.send({ t: 'write', sid, line: userLine('hello'), n: 1 });
  await first.next(isResult(sid, 'hi'));
  await first.close();

  const second = await connect(daemon);
  assert.deepEqual((second.frames[0] as Extract<DaemonFrame, { t: 'welcome' }>).sessions, [{ sid, alive: true, lastSeq: 3, written: 1 }]);
  second.send({ t: 'resume', sid, after: 3 });
  // the hub did not know the first one arrived: both go again
  second.send({ t: 'write', sid, line: userLine('hello'), n: 1 });
  second.send({ t: 'write', sid, line: userLine('many 1'), n: 2 });
  await second.next(isResult(sid, 'many'));
  assert.deepEqual(second.messages(sid, 'result').map((frame) => JSON.parse(frame.line).result), ['many']);
});

test('acknowledged lines leave the journal file and are never sent again', async (t) => {
  const { dir, work, daemon } = await setup(t);
  const sid = randomUUID();
  const hub = await connect(daemon);
  hub.send({ t: 'spawn', sid, args: [], cwd: work, env: {}, idleMs: 0 });
  hub.send({ t: 'write', sid, line: userLine('many 1500'), n: 1 });
  const last = (await hub.next(isResult(sid, 'many'))) as Extract<DaemonFrame, { t: 'msg' }>;
  assert.equal(last.seq, 1501);
  hub.send({ t: 'ack', sid, seq: 1400 });

  const again = await connect(daemon);
  again.send({ t: 'resume', sid, after: 0 });
  await again.next(isResult(sid, 'many'));
  assert.ok(again.frames.some((frame) => frame.t === 'problem'));
  assert.deepEqual(seqs(again.messages(sid)), Array.from({ length: 101 }, (_, index) => 1401 + index));
  assert.deepEqual(seqs(journalLines(dir, sid)), Array.from({ length: 101 }, (_, index) => 1401 + index));
  assert.equal(metaOf(dir, sid).acked, 1400);
});

test('a session at rest is released after idleMs while no hub is attached, never while one is', async (t) => {
  const { dir, work, daemon } = await setup(t);
  const sid = randomUUID();
  const hub = await connect(daemon);
  hub.send({ t: 'spawn', sid, args: [], cwd: work, env: {}, idleMs: 50 });
  hub.send({ t: 'write', sid, line: userLine('hello'), n: 1 });
  await hub.next(isResult(sid));
  // nothing to wait on for what must not happen: ten times idleMs at rest, attached
  await new Promise((resolve) => setTimeout(resolve, 500));
  assert.equal(metaOf(dir, sid).alive, true);
  await hub.close();

  await until(() => metaOf(dir, sid).alive === false);
  const back = await connect(daemon);
  back.send({ t: 'resume', sid, after: 3 });
  const exit = await back.next((frame) => frame.t === 'exit');
  assert.equal(exit.t === 'exit' && exit.released, true);
});

test('a daemon started again says the sessions of the one before are lost, and kills only what surely is theirs', async (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), 'agent-daemon-'));
  const [sid, other] = [randomUUID(), randomUUID()];
  const idle = (...args: string[]): ChildProcess => spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)', ...args], { detached: process.platform !== 'win32', stdio: 'ignore' });
  // the session's own process carries its id; the other pid was taken since by an unrelated process
  const orphan = idle(sid);
  const stranger = idle();
  const orphanGone = new Promise((resolve) => orphan.once('exit', resolve));
  mkdirSync(path.join(dir, 'sessions'), { recursive: true });
  writeFileSync(path.join(dir, 'sessions', `${sid}.json`), JSON.stringify({ alive: true, pid: orphan.pid, lastSeq: 7, acked: 7 }));
  writeFileSync(path.join(dir, 'sessions', `${other}.json`), JSON.stringify({ alive: true, pid: stranger.pid, lastSeq: 2, acked: 2 }));
  const daemon = await startDaemon({ dir, claude });
  t.after(async () => {
    orphan.kill();
    stranger.kill();
    await daemon.close();
    rmSync(dir, { recursive: true, force: true, maxRetries: 10 });
  });

  const hub = await connect(daemon);
  const sessions = (hub.frames[0] as Extract<DaemonFrame, { t: 'welcome' }>).sessions;
  assert.deepEqual(sessions.sort((a, b) => a.lastSeq - b.lastSeq), [{ sid: other, alive: false, lastSeq: 3, written: 0 }, { sid, alive: false, lastSeq: 8, written: 0 }]);
  hub.send({ t: 'resume', sid, after: 7 });
  const exit = await hub.next((frame) => frame.t === 'exit');
  assert.deepEqual(exit, { t: 'exit', sid, seq: 8, code: null, signal: null, stderr: '', lost: true });
  // only Linux says whose a pid is (/proc); elsewhere nothing is killed
  if (process.platform === 'linux') await orphanGone;
  assert.equal(stranger.exitCode, null);
});

test('a session forgotten while claude still writes leaves the daemon running', async (t) => {
  const { dir, work, daemon } = await setup(t);
  const sid = randomUUID();
  const hub = await connect(daemon);
  hub.send({ t: 'spawn', sid, args: [], cwd: work, env: {}, idleMs: 0 });
  hub.send({ t: 'write', sid, line: userLine('stream'), n: 1 });
  await hub.next((frame) => frame.t === 'msg' && frame.line.includes('more'));
  hub.send({ t: 'forget', sid });

  const next = await connect(daemon);
  assert.deepEqual((next.frames[0] as Extract<DaemonFrame, { t: 'welcome' }>).sessions, []);
  assert.equal(existsSync(path.join(dir, 'sessions', `${sid}.jsonl`)), false);
});

test('a frame that is not JSON, or too long, is said and the connection goes on', async (t) => {
  const { daemon } = await setup(t);
  const hub = await connect(daemon);
  hub.sendRaw('not json\n');
  hub.sendRaw(`${'x'.repeat(MAX_FRAME_BYTES + 1)}\n`);
  hub.send({ t: 'rpc', id: 1, method: 'resolveDir', params: { path: 'relative', roots: [] } });
  await hub.next((frame) => frame.t === 'rpcResult');
  assert.equal(hub.frames.filter((frame) => frame.t === 'problem').length, 2);
});

test('a line of claude too large to send is said and left out, the session going on', async (t) => {
  const { work, daemon } = await setup(t);
  const sid = randomUUID();
  const hub = await connect(daemon);
  hub.send({ t: 'spawn', sid, args: [], cwd: work, env: {}, idleMs: 0 });
  hub.send({ t: 'write', sid, line: userLine('huge'), n: 1 });
  await hub.next(isResult(sid, 'huge'), 30_000);
  assert.ok(hub.frames.some((frame) => frame.t === 'problem'));
  assert.deepEqual(hub.messages(sid, 'assistant'), []);
  assert.equal(hub.frames.some((frame) => frame.t === 'exit'), false);
});

test('a claude that cannot start ends its session with why', async (t) => {
  const { work, daemon } = await setup(t, { command: path.join(tmpdir(), 'no-such-claude'), args: [] });
  const sid = randomUUID();
  const hub = await connect(daemon);
  hub.send({ t: 'spawn', sid, args: [], cwd: work, env: {}, idleMs: 0 });
  const exit = await hub.next((frame) => frame.t === 'exit');
  assert.equal(exit.t === 'exit' && exit.seq, 1);
  assert.match(exit.t === 'exit' ? exit.stderr : '', /could not start/);
});

test('a second hub replaces the first, which is let go and gets nothing more', async (t) => {
  const { work, daemon } = await setup(t);
  const first = await connect(daemon);
  const second = await connect(daemon);
  await first.closed;
  const sid = randomUUID();
  second.send({ t: 'spawn', sid, args: [], cwd: work, env: {}, idleMs: 0 });
  second.send({ t: 'write', sid, line: userLine('hello'), n: 1 });
  await second.next(isResult(sid));
  assert.deepEqual(first.messages(sid), []);
});

test('a daemon makes way for newer files only with no session running and no hub attached', async (t) => {
  const { dir, work, daemon } = await setup(t);
  const ask = async (version: string) => {
    const probe = await TestHub.connect(daemon.socketPath, null);
    probe.sendRaw(`${JSON.stringify({ t: 'retireIfIdle', version } satisfies RetireFrame)}\n`);
    await probe.closed;
    return (probe.frames[0] as unknown as RetireReply).ok;
  };
  const running = JSON.parse(readFileSync(path.join(dir, 'run', 'daemon.json'), 'utf8')).version;
  const sid = randomUUID();
  const hub = await connect(daemon);
  hub.send({ t: 'spawn', sid, args: [], cwd: work, env: {}, idleMs: 0 });
  hub.send({ t: 'write', sid, line: userLine('hello'), n: 1 });
  await hub.next(isResult(sid));
  await hub.close();
  assert.equal(await ask('newer'), false);

  const again = await connect(daemon);
  again.send({ t: 'forget', sid });
  await again.close();
  assert.equal(await ask(running), false);
  assert.equal(await ask('newer'), true);
  await daemon.retired;
  assert.equal(await daemonAnswers(daemon.socketPath), false);
});

test('the relay pipes bytes both ways while a hub is attached, and closes a connection at once when none is', async (t) => {
  const { daemon } = await setup(t);
  const refused = net.connect(daemon.relayPort, '127.0.0.1');
  refused.on('error', () => {});
  let got = '';
  refused.on('data', (chunk) => { got += chunk; });
  await new Promise((resolve) => refused.once('close', resolve));
  assert.equal(got, '');

  const hub = await connect(daemon);
  const socket = net.connect(daemon.relayPort, '127.0.0.1');
  const open = await hub.next((frame) => frame.t === 'relayOpen');
  const cid = open.t === 'relayOpen' ? open.cid : -1;
  socket.write('ping');
  const data = await hub.next((frame) => frame.t === 'relayData' && frame.cid === cid);
  assert.equal(data.t === 'relayData' && Buffer.from(data.data, 'base64').toString(), 'ping');

  let received = '';
  socket.on('data', (chunk) => { received += chunk; });
  const ended = new Promise((resolve) => socket.once('end', resolve));
  hub.send({ t: 'relayData', cid, data: Buffer.from('pong').toString('base64') });
  hub.send({ t: 'relayEnd', cid });
  await ended;
  assert.equal(received, 'pong');
  socket.destroy();
});

test('a hub speaking another protocol is told so and let go, its sessions untouched', async (t) => {
  const { daemon } = await setup(t);
  const hub = await TestHub.connect(daemon.socketPath, AGENT_PROTOCOL + 1);
  hubs.push(hub);
  await hub.closed;
  assert.deepEqual(hub.frames.map((frame) => frame.t), ['problem']);
});
