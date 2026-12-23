import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, describe, it } from 'node:test';
import type { MachineSnapshot, MachineState } from '../shared/machines.ts';
import type { LoggedEvent } from '../shared/protocol.ts';
import { CAPABILITIES } from '../shared/capabilities.ts';
import { session, standInMachine, until, type StandIn } from './fixtures/stand-in-machine.ts';
import { st } from './i18n/index.ts';
import { MachineLink, MAX_SESSIONS } from './machine-link.ts';
import type { FromMachine } from './machine-messages.ts';
import { Machines } from './machines.ts';

/** a silent link is dead after 120 ms here, 20 s for real */
const TIMING = { pingMs: 30, deadMs: 120, minRetryMs: 5, maxRetryMs: 40 };

let folder: string, file: string, id: string;
let machine: StandIn;
let machines: Machines;
let link: MachineLink;
let got: FromMachine[];
let states: MachineState[];

beforeEach(async () => {
  folder = mkdtempSync(path.join(os.tmpdir(), 'machine-link-'));
  file = path.join(folder, 'machines.json');
  machine = await standInMachine();
  machine.add(session('s1'));
  machines = new Machines(file);
  ({ id } = await machines.pair({ link: machine.offer(), as: 'laptop', dial: machine.dial, pollMs: 5, onCode: () => { machine.approve(); } }));
  got = [];
  states = [];
});
afterEach(() => {
  link.close();
  machine.close();
  rmSync(folder, { recursive: true, force: true });
});

const snapshots = () => got.filter((message): message is MachineSnapshot => message.t === 'machine');
const own = (sessionId: string) => `${id}_${sessionId}`;
const send = (text: string) => link.send({ t: 'send', sessionId: own('s1'), text });
async function connect() {
  link = new MachineLink({ machines, id, version: '2.6.2', dial: machine.dial, timing: TIMING, onMessage: (message) => got.push(message), onState: (state) => states.push(state) });
  await until(() => link.state === 'online', 'online');
}
/** the link again, on a new connection */
const back = async (connections: number) => until(() => link.state === 'online' && machine.connections > connections && snapshots().length > 1, 'back online');

describe('the link to a machine', () => {
  it('proves it is this computer, then tells the machine’s sessions under its ids', async () => {
    await connect();
    assert.deepEqual(states, ['online']);
    assert.equal(link.version, '2.6.2');
    assert.deepEqual(snapshots()[0]!.sessions.map((each) => each.id), [own('s1')]);
    assert.ok(snapshots()[0]!.hello.device.scope.messages.includes('send'));
    machine.emit('s1', 'hello');
    await until(() => got.some((message) => message.t === 'ev'));
    assert.deepEqual(got.at(-1), { t: 'ev', sessionId: own('s1'), seq: 1, at: 1, ev: { k: 'say', who: 'chef', text: 'hello' } });
  });

  it('reads a hello that arrives in one piece with the answer that opens the socket', async () => {
    machine.lump(15);
    await connect();
    assert.equal(snapshots().length, 1);
  });

  it('cut while 200 events are written, then back: the log after the last seen gives each once', async () => {
    await connect();
    const seen: LoggedEvent[] = [];
    const take = () => {
      for (const message of got) {
        let events: readonly LoggedEvent[] = [];
        if (message.t === 'ev') events = [message];
        else if (message.t === 'log') events = message.events;
        for (const each of events) if (!seen.some((other) => other.seq === each.seq)) seen.push(each);
      }
    };
    for (let index = 0; index < 100; index++) machine.emit('s1', `event ${index}`);
    await until(() => got.filter((message) => message.t === 'ev').length === 100);
    take();
    const before = machine.connections;
    machine.cut();
    await until(() => link.state === 'offline', 'offline');
    for (let index = 100; index < 200; index++) machine.emit('s1', `event ${index}`);
    await back(before);
    assert.equal(link.send({ t: 'log', sessionId: own('s1'), after: Math.max(...seen.map((each) => each.seq)) }), true);
    await until(() => got.some((message) => message.t === 'log'));
    take();
    assert.deepEqual(seen.map((each) => each.seq).sort((a, b) => a - b), Array.from({ length: 200 }, (_, index) => index + 1));
  });

  it('a message a silent link swallowed arrives once, in order, before anything newer', async () => {
    await connect();
    const before = machine.connections;
    machine.swallow(true, true);
    assert.equal(send('first'), true);
    assert.equal(send('second'), true);
    await until(() => link.state === 'offline', 'found dead');
    machine.swallow(false, false);
    await back(before);
    assert.equal(send('third'), true);
    await until(() => machine.applied.length === 3);
    assert.deepEqual(machine.applied, ['first', 'second', 'third']);
  });

  it('a message the machine got but never said so is not applied twice', async () => {
    await connect();
    const before = machine.connections;
    machine.swallow(false, true);
    send('once');
    await until(() => machine.applied.length === 1);
    await until(() => link.state === 'offline', 'found dead');
    machine.swallow(false, false);
    await back(before);
    await until(() => machine.arrived.filter((each) => each.t === 'send').length === 2, 'sent again');
    send('after');
    await until(() => machine.applied.length === 2);
    assert.deepEqual(machine.applied, ['once', 'after']);
  });

  it('once taken, a message is not sent again', async () => {
    await connect();
    send('taken');
    await until(() => machine.applied.length === 1);
    await new Promise((resolve) => setTimeout(resolve, 20));
    const before = machine.connections;
    machine.cut();
    await back(before);
    assert.equal(machine.arrived.filter((each) => each.t === 'send').length, 1);
  });

  it('gives a mid to what acts, none to reads nor to keystrokes, which are never sent again', async () => {
    await connect();
    link.send({ t: 'log', sessionId: own('s1'), after: 0 });
    link.send({ t: 'terminalInput', terminalId: `${id}_t1`, data: 'ls' });
    link.send({ t: 'interrupt', sessionId: own('s1') });
    await until(() => machine.arrived.length === 3);
    assert.deepEqual(machine.arrived.map((each) => [each.t, typeof each.mid]), [['log', 'undefined'], ['terminalInput', 'undefined'], ['interrupt', 'string']]);
  });

  it('the machine restarted meanwhile: nothing is sent again, and it is said', async () => {
    await connect();
    machine.swallow(true, true);
    send('lost');
    const before = machine.connections;
    machine.restart();
    machine.swallow(false, false);
    await back(before);
    await until(() => got.some((message) => message.t === 'toast'));
    send('next');
    await until(() => machine.applied.length === 1);
    assert.deepEqual(machine.applied, ['next']);
    assert.deepEqual(got.filter((message) => message.t === 'toast'), [{ t: 'toast', kind: 'error', text: st.machines.notArrived('box'), machine: id, back: [{ sessionId: own('s1'), text: 'lost' }] }]);
  });

  it('a session asked for and lost with the run of the machine is named, for the page that waits for it', async () => {
    await connect();
    machine.swallow(true, true);
    link.send({ t: 'create', options: { cwd: '/home/lina/work', ref: 'asked-1' } });
    send('lost too');
    const before = machine.connections;
    machine.restart();
    machine.swallow(false, false);
    await back(before);
    await until(() => got.some((message) => message.t === 'toast'));
    assert.deepEqual(got.filter((message) => message.t === 'toast'), [{ t: 'toast', kind: 'error', text: st.machines.notArrived('box'), machine: id, ref: 'asked-1', back: [{ sessionId: own('s1'), text: 'lost too' }] }]);
  });

  it('back too long after, does not act on what was asked before, and says so', async () => {
    link = new MachineLink({ machines, id, version: '2.6.2', dial: machine.dial, timing: { ...TIMING, staleMs: 1 }, onMessage: (message) => got.push(message) });
    await until(() => link.state === 'online', 'online');
    const before = machine.connections;
    machine.swallow(true, true);
    send('of last night');
    await until(() => link.state === 'offline', 'found dead');
    machine.swallow(false, false);
    await back(before);
    await until(() => got.some((message) => message.t === 'toast'));
    send('of this morning');
    await until(() => machine.applied.length === 1);
    assert.deepEqual(machine.applied, ['of this morning']);
  });

  it('hears of a bounded number of sessions, those known still kept up to date', async () => {
    link = new MachineLink({ machines, id, version: '2.6.2', dial: machine.dial, timing: { ...TIMING, pingMs: 1000, deadMs: 10_000 }, onMessage: (message) => got.push(message) });
    await until(() => link.state === 'online', 'online');
    const heard = () => got.flatMap((message) => (message.t === 'session' ? [message.session] : []));
    for (let from = 0; from < MAX_SESSIONS + 50; from += 150) {
      for (let index = from; index < from + 150; index++) machine.raw(JSON.stringify({ t: 'session', session: session(`n${index}`) }));
      machine.raw(JSON.stringify({ t: 'session', session: session('s1', { title: `after ${from}` }) }));
      await until(() => heard().at(-1)?.title === `after ${from}`);
    }
    assert.equal(new Set(heard().map((each) => each.id)).size, MAX_SESSIONS);
  });

  it('while the machine is away, takes nothing: the page keeps the text', async () => {
    await connect();
    machine.close();
    await until(() => link.state === 'offline');
    assert.equal(send('kept by the page'), false);
  });

  it('takes nothing for another machine or out of a computer’s scope', async () => {
    await connect();
    assert.equal(link.send({ t: 'send', sessionId: 's1', text: 'a laptop session' }), false);
    assert.equal(link.send({ t: 'preferences', preferences: {} }), false);
  });

  it('revoked: says so, deletes the key and stops trying', async () => {
    await connect();
    machine.devices.revokeAll();
    machine.cut();
    await until(() => link.state === 'revoked', 'revoked');
    assert.doesNotMatch(readFileSync(file, 'utf8'), /cookie|"d"/);
    const before = machine.connections;
    await new Promise((resolve) => setTimeout(resolve, 100));
    link.retry();
    assert.equal(machine.connections, before);
    assert.equal(send('x'), false);
  });

  it('says which side is behind when the machine does not speak its language, and shows none of its sessions', async () => {
    for (const [version, expected] of [['2.5.0', 'older'], ['2.10.0', 'newer']] as const) {
      machine.speaks(version, CAPABILITIES.filter((each) => each !== 'computer-1'));
      link?.close();
      link = new MachineLink({ machines, id, version: '2.6.2', dial: machine.dial, timing: TIMING, onMessage: (message) => got.push(message) });
      await until(() => link.state === expected, expected);
      assert.equal(link.version, version);
      assert.equal(send('x'), false);
    }
    assert.deepEqual(got, []);
    machine.speaks('2.10.0', CAPABILITIES);
    await until(() => link.state === 'online', 'updated, then online');
  });

  it('a hostile machine changes nothing of this computer and throws nothing', async () => {
    await connect();
    const thrown: unknown[] = [];
    const caught = (error: unknown) => thrown.push(error);
    process.on('uncaughtException', caught);
    try {
      machine.raw(JSON.stringify({ t: 'session', session: session('a-laptop-session') }));
      machine.raw(JSON.stringify({ t: 'devices', state: {} }));
      machine.raw(JSON.stringify({ t: 'session', session: { ...session('s1'), id: undefined } }));
      machine.raw(JSON.stringify({ t: 'hello', sessions: [] }));
      machine.raw('not json');
      machine.raw('null');
      machine.raw(`{"t":"toast","kind":"info","text":"last"}`);
      await until(() => got.some((message) => message.t === 'toast'));
      assert.deepEqual(got.slice(1).map((message) => (message.t === 'session' ? message.session.id : message.t)), [own('a-laptop-session'), 'toast']);
      const before = machine.connections;
      machine.raw(JSON.stringify({ t: 'toast', kind: 'info', text: 'x'.repeat(40_000_000) }));
      await back(before);
      assert.equal(got.filter((message) => message.t === 'toast').length, 1);
      assert.deepEqual(thrown, []);
    } finally {
      process.off('uncaughtException', caught);
    }
  });

  it('backs off while nothing answers, tries at once when asked, and stops once closed', async () => {
    await connect();
    link.close();
    let dialled = 0;
    const dial = () => { dialled++; return machine.dial(); };
    link = new MachineLink({ machines, id, version: '2.6.2', dial, timing: { ...TIMING, minRetryMs: 10_000, maxRetryMs: 10_000 }, onMessage: () => {} });
    machine.cut();
    await until(() => link.state === 'online' || link.state === 'offline');
    machine.cut();
    await until(() => link.state === 'offline');
    const waiting = dialled;
    link.retry();
    await until(() => link.state === 'online', 'retried at once');
    assert.ok(dialled > waiting);
    link.close();
    const closedAt = dialled;
    machine.cut();
    await new Promise((resolve) => setTimeout(resolve, 60));
    assert.equal(dialled, closedAt);
    assert.equal(send('x'), false);
  });
});
