import assert from 'node:assert/strict';
import { once } from 'node:events';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import readline from 'node:readline';
import { PassThrough } from 'node:stream';
import { describe, it } from 'node:test';
import { AGENT_PROTOCOL, type DaemonFrame, type HubFrame, type MachineFacts } from '../shared/agent-protocol.ts';
import type { Machine, MachineLinkState } from '../shared/machines.ts';
import { st } from './i18n/index.ts';
import { type LinkChannel, type LinkTransport, MachineLink, type MachineLinkOptions, type SessionFrame } from './machine-link.ts';
import type { MachineCommand } from './machines.ts';
import { hostAllowed, loopbackPolicy } from './security.ts';

const SID = '0b6f2c1e-5d4a-4f3b-9c2d-1a2b3c4d5e6f';
const machine: Machine = { id: 'abcdefghij12', name: 'Pi', host: '192.168.1.20', port: 22, user: 'pi', network: 'lan', roots: ['/home/pi'], hostKey: 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAB2MCIm6aEzgxoA5D5QlE3jv1jA2syLQDqPhEMaSnBT' };
const BUNDLE = { version: 'v-hub', files: [{ path: 'agent/agent.ts', data: Buffer.from('// agent').toString('base64') }] };
const facts = (over: Partial<MachineFacts> = {}): MachineFacts => ({
  protocol: AGENT_PROTOCOL, agentVersion: 'v-hub', node: '24.11.0', platform: 'linux', arch: 'arm64', home: '/home/pi',
  claude: { path: '/home/pi/.local/bin/claude', version: '2.1.330' }, relayPort: 41234, ...over,
});

/** One command's pipes, driven by the test as the machine's side. */
function fakeChannel() {
  const stdin = new PassThrough();
  const stdout = new PassThrough();
  const stderr = new PassThrough();
  const listeners: ((code: number | null) => void)[] = [];
  let ended = false;
  const exit = (code: number | null) => {
    if (ended) return;
    ended = true;
    stdout.end();
    setImmediate(() => { for (const listener of listeners) listener(code); });
  };
  const channel: LinkChannel = { stdin, stdout, stderr, kill: () => exit(null), onExit: (listener) => listeners.push(listener) };
  return { channel, stdin, say: (frame: unknown) => stdout.write(`${typeof frame === 'string' ? frame : JSON.stringify(frame)}\n`), exit };
}

interface Daemon {
  transport: LinkTransport;
  commands: MachineCommand[];
  /** what the hub wrote to `install` */
  installed: () => unknown;
  /** the frames the hub sent on the current attach */
  frames: HubFrame[];
  say: (frame: unknown) => void;
  /** ends the current attach, as a dropped connection */
  drop: () => void;
}

/** A machine whose gate answers info, takes install and welcomes each attach (its welcome built by `welcome`). */
function scriptedDaemon(script: { info?: unknown; welcome?: () => DaemonFrame | null } = {}): Daemon {
  const commands: MachineCommand[] = [];
  let installed: unknown = null;
  let attached: ReturnType<typeof fakeChannel> | null = null;
  const frames: HubFrame[] = [];
  const transport: LinkTransport = (command) => {
    commands.push(command);
    const fake = fakeChannel();
    if (command === 'info') setImmediate(() => { fake.say(script.info ?? { installed: true, ...facts() }); fake.exit(0); });
    if (command === 'install') {
      const chunks: Buffer[] = [];
      fake.stdin.on('data', (chunk: Buffer) => chunks.push(chunk));
      fake.stdin.on('end', () => { installed = JSON.parse(Buffer.concat(chunks).toString('utf8')); fake.say('ok'); fake.exit(0); });
    }
    if (command === 'attach') {
      attached = fake;
      frames.length = 0;
      readline.createInterface({ input: fake.stdin }).on('line', (line) => {
        const frame = JSON.parse(line) as HubFrame;
        frames.push(frame);
        if (frame.t === 'hello') {
          const welcome = script.welcome ? script.welcome() : { t: 'welcome', facts: facts(), sessions: [] };
          if (welcome) fake.say(welcome);
        }
      });
    }
    return fake.channel;
  };
  return { transport, commands, installed: () => installed, frames, say: (frame) => attached?.say(frame), drop: () => attached?.exit(255) };
}

const resolved = async () => ({ ok: true as const, ip: '192.168.1.20' });
const never = () => () => {};

function link(daemon: Daemon, options: Partial<MachineLinkOptions> = {}) {
  return new MachineLink({ machine, transport: daemon.transport, bundle: () => BUNDLE, hubPort: 1, resolve: resolved, schedule: never, log: () => {}, ...options });
}

/** The next state of the link matching `wanted`. */
function until(subject: MachineLink, wanted: (state: MachineLinkState) => boolean): Promise<MachineLinkState> {
  if (wanted(subject.state)) return Promise.resolve(subject.state);
  return new Promise((resolve) => {
    const off = subject.onState((state) => { if (wanted(state)) { off(); resolve(state); } });
  });
}
async function settled(done: () => boolean) {
  const deadline = Date.now() + 5000;
  while (!done()) {
    if (Date.now() > deadline) throw new Error('timed out');
    await new Promise((resolve) => setTimeout(resolve, 2));
  }
}
const online = (subject: MachineLink) => until(subject, (state) => state.state === 'online');
const offline = (subject: MachineLink) => until(subject, (state) => state.state === 'offline');

describe('a machine’s link', () => {
  it('installs the hub’s agent when the machine has another, then attaches', async () => {
    const daemon = scriptedDaemon({ info: { installed: true, ...facts({ agentVersion: 'v-old' }) } });
    const subject = link(daemon);
    subject.start();
    await online(subject);
    assert.deepEqual(daemon.commands, ['info', 'install', 'attach']);
    assert.deepEqual(daemon.installed(), BUNDLE);
    assert.deepEqual(daemon.frames[0], { t: 'hello', protocol: AGENT_PROTOCOL });
    subject.stop();
  });

  it('installs nothing when the machine already runs the hub’s agent', async () => {
    const daemon = scriptedDaemon();
    const subject = link(daemon);
    subject.start();
    await online(subject);
    assert.deepEqual(daemon.commands, ['info', 'attach']);
    subject.stop();
  });

  it('says when the machine’s Node is older than the hub’s, and when its daemon still runs older files', async () => {
    const daemon = scriptedDaemon({ welcome: () => ({ t: 'welcome', facts: facts({ node: '24.2.0', agentVersion: 'v-old' }), sessions: [] }) });
    const subject = link(daemon, { nodeVersion: '24.11.1' });
    subject.start();
    assert.deepEqual(await online(subject), { state: 'online', node: '24.2.0', claude: '2.1.330', nodeOutdated: true, agentPending: true });
    subject.stop();
  });

  it('refuses a machine whose Node the agent cannot run on, without installing anything', async () => {
    const daemon = scriptedDaemon({ info: { installed: false, node: 'v20.19.0' } });
    const subject = link(daemon);
    subject.start();
    assert.deepEqual(await offline(subject), { state: 'offline', reason: st.machines.oldNode('v20.19.0', 24) });
    assert.deepEqual(daemon.commands, ['info']);
    subject.stop();
  });

  it('takes no welcome whose relay port is a privileged one (it would become an accepted Host)', async () => {
    const daemon = scriptedDaemon({ welcome: () => ({ t: 'welcome', facts: facts({ relayPort: 80 }), sessions: [] }) });
    const subject = link(daemon, { welcomeTimeoutMs: 50 });
    subject.start();
    assert.deepEqual(await offline(subject), { state: 'offline', reason: st.machines.noWelcome });
    subject.stop();
  });

  it('refuses a daemon of another protocol', async () => {
    const daemon = scriptedDaemon({ welcome: () => ({ t: 'welcome', facts: facts({ protocol: AGENT_PROTOCOL + 1 }), sessions: [] }) });
    const subject = link(daemon);
    subject.start();
    assert.deepEqual(await offline(subject), { state: 'offline', reason: st.machines.protocol(AGENT_PROTOCOL + 1, AGENT_PROTOCOL) });
    subject.stop();
  });

  it('refuses an address that does not pass, and tries again later', async () => {
    const delays: number[] = [];
    const subject = link(scriptedDaemon(), { resolve: async () => ({ ok: false, reason: 'public' }), schedule: (_run, ms) => { delays.push(ms); return () => {}; } });
    subject.start();
    assert.deepEqual(await offline(subject), { state: 'offline', reason: 'public' });
    assert.deepEqual(delays, [2000]);
    subject.stop();
  });

  it('reconnects after each failure, waiting twice as long each time up to a minute, and from 2 s again once it was online', async () => {
    const delays: number[] = [];
    const scheduled: { retry: (() => void) | null } = { retry: null };
    let reachable = false;
    const daemon = scriptedDaemon();
    const subject = link(daemon, {
      resolve: async () => (reachable ? { ok: true, ip: '192.168.1.20' } : { ok: false, reason: 'down' }),
      schedule: (run, ms) => { delays.push(ms); scheduled.retry = run; return () => {}; },
    });
    let failures = 0;
    subject.onState((state) => { if (state.state === 'offline') failures++; });
    subject.start();
    for (let failure = 1; failure <= 7; failure++) {
      await settled(() => failures === failure);
      if (failure < 7) scheduled.retry?.();
    }
    assert.deepEqual(delays, [2000, 4000, 8000, 16000, 32000, 60000, 60000]);
    reachable = true;
    scheduled.retry?.();
    await online(subject);
    daemon.drop();
    await settled(() => failures === 8);
    assert.equal(delays.at(-1), 2000);
    subject.stop();
  });

  it('drops a frame that does not check out, and hands on the good ones', async () => {
    const problems: string[] = [];
    const daemon = scriptedDaemon();
    const subject = link(daemon, { log: (message) => problems.push(message) });
    const got: SessionFrame[] = [];
    subject.listen(SID, (frame) => got.push(frame));
    subject.start();
    await online(subject);
    const good = { t: 'msg', sid: SID, seq: 3, line: '{"type":"assistant"}' } as const;
    daemon.say('not json');
    daemon.say({ ...good, sid: 'not-a-session' });
    daemon.say({ ...good, seq: -1 });
    daemon.say({ ...good, seq: 1.5 });
    daemon.say({ ...good, line: { type: 'assistant' } });
    daemon.say({ t: 'exit', sid: SID, seq: 4, code: 0, signal: 'rm -rf', stderr: '' });
    daemon.say({ t: 'shell', command: 'id' });
    daemon.say(good);
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.deepEqual(got, [good]);
    assert.equal(problems.length, 7);
    subject.stop();
  });

  it('keeps a session’s frames until someone listens for it', async () => {
    const daemon = scriptedDaemon();
    const subject = link(daemon);
    subject.start();
    await online(subject);
    const frame = { t: 'msg', sid: SID, seq: 1, line: '{}' } as const;
    daemon.say(frame);
    await new Promise((resolve) => setTimeout(resolve, 20));
    const got: SessionFrame[] = [];
    subject.listen(SID, (each) => got.push(each));
    assert.deepEqual(got, [frame]);
    subject.stop();
  });

  it('sends nothing and calls nothing while the machine is not connected', async () => {
    const subject = link(scriptedDaemon());
    assert.equal(subject.send({ t: 'ack', sid: SID, seq: 1 }), false);
    await assert.rejects(subject.rpc('listDirs', { path: '/home/pi', roots: ['/home/pi'] }), { message: st.machines.offline });
  });

  it('hands on a call’s answer only when it has the right shape, and gives up on one with no answer', async () => {
    const daemon = scriptedDaemon();
    const subject = link(daemon);
    subject.start();
    await online(subject);
    const answer = (value: unknown) => {
      const call = daemon.frames.findLast((frame) => frame.t === 'rpc');
      if (call?.t === 'rpc') daemon.say({ t: 'rpcResult', id: call.id, ok: true, value });
    };
    const good = subject.rpc('listDirs', { path: '/home/pi', roots: ['/home/pi'] });
    await new Promise((resolve) => setTimeout(resolve, 10));
    answer(['code', 'notes']);
    assert.deepEqual(await good, ['code', 'notes']);
    const odd = subject.rpc('listDirs', { path: '/home/pi', roots: ['/home/pi'] });
    await new Promise((resolve) => setTimeout(resolve, 10));
    answer(['../../etc']);
    await assert.rejects(odd, { message: st.machines.badInfo });
    await assert.rejects(subject.rpc('resolveDir', { path: '/home/pi', roots: ['/home/pi'] }, 30), { message: st.machines.timedOut });
    subject.stop();
  });

  it('pipes a relayed connection to the hub’s own port, whose Host it lets in only while connected', async () => {
    const server = http.createServer((req, res) => res.end(`hello ${req.url}`));
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    const hubPort = (server.address() as AddressInfo).port;
    const policy = loopbackPolicy([hubPort], 'secret');
    const daemon = scriptedDaemon();
    const subject = link(daemon, { hubPort, policy });
    subject.start();
    await online(subject);
    const relayed = { headers: { host: '127.0.0.1:41234' } } as http.IncomingMessage;
    assert.equal(hostAllowed(policy, relayed), true);

    daemon.say({ t: 'relayOpen', cid: 7 });
    daemon.say({ t: 'relayData', cid: 7, data: Buffer.from('GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:41234\r\nConnection: close\r\n\r\n').toString('base64') });
    const deadline = Date.now() + 5000;
    while (!daemon.frames.some((frame) => frame.t === 'relayEnd' && frame.cid === 7) && Date.now() < deadline) await new Promise((resolve) => setTimeout(resolve, 10));
    const response = Buffer.concat(daemon.frames.flatMap((frame) => (frame.t === 'relayData' && frame.cid === 7 ? [Buffer.from(frame.data, 'base64')] : []))).toString();
    assert.match(response, /^HTTP\/1\.1 200/);
    assert.match(response, /hello \/mcp$/);

    subject.stop();
    assert.equal(hostAllowed(policy, relayed), false);
    server.close();
  });
});
