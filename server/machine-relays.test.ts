import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, describe, it } from 'node:test';
import type { MachineSnapshot } from '../shared/machines.ts';
import type { ClientMessage, ServerMessage } from '../shared/protocol.ts';
import { session, standInMachine, until, type StandIn } from './fixtures/stand-in-machine.ts';
import { st } from './i18n/index.ts';
import { MachineRelays, type PageRelay } from './machine-relays.ts';
import { Machines } from './machines.ts';

/** a silent link is dead after 120 ms here, 20 s for real */
const TIMING = { pingMs: 30, deadMs: 120, minRetryMs: 5, maxRetryMs: 40 };

let folder: string, id: string;
let machine: StandIn;
let machines: Machines;
let relays: MachineRelays;
let changes: number;

/** a page of this computer, with what it was sent */
function page() {
  const got: ServerMessage[] = [];
  const relay: PageRelay = relays.page((message) => got.push(message));
  return {
    got, relay,
    of: <T extends ServerMessage['t']>(t: T) => got.filter((message): message is Extract<ServerMessage, { t: T }> => message.t === t),
    toasts: () => got.flatMap((message) => (message.t === 'toast' ? [message.text] : [])),
    route: (message: ClientMessage & { machine?: string }, phone = false) => relay.route(message, phone),
  };
}
type Page = ReturnType<typeof page>;
/** once the page's own link to the machine said what it has */
const linked = async (...pages: Page[]) => until(() => pages.every((each) => each.of('machine').length), 'the machine told to each page');
const own = (sessionId: string) => `${id}_${sessionId}`;
const state = () => relays.list()[0]?.state;
const online = () => until(() => state() === 'online' && relays.list()[0]!.sessions.length, 'online');
const open = () => new MachineRelays({ machines, version: '2.6.2', as: 'laptop', dial: machine.dial, timing: TIMING, pollMs: 5, onChange: () => { changes++; } });

beforeEach(async () => {
  folder = mkdtempSync(path.join(os.tmpdir(), 'machine-relays-'));
  machine = await standInMachine();
  machine.add(session('s1'));
  machines = new Machines(path.join(folder, 'machines.json'));
  ({ id } = await machines.pair({ link: machine.offer(), as: 'laptop', dial: machine.dial, pollMs: 5, onCode: () => { machine.approve(); } }));
  changes = 0;
  relays = open();
});
afterEach(() => {
  relays.close();
  machine.close();
  rmSync(folder, { recursive: true, force: true });
});

describe('a session an agent of this computer starts on a machine', () => {
  const asked = async () => {
    await until(() => machine.arrived.some((message) => message.t === 'create'), 'create');
    return (machine.arrived.find((message) => message.t === 'create') as Extract<ClientMessage, { t: 'create' }>).options;
  };

  it('is told once the machine says it started, among the others', async () => {
    await online();
    const started = relays.start(id, { cwd: '/srv/app', text: 'Go' }, 2000);
    const { ref, text } = await asked();
    assert.equal(text, 'Go');
    for (const started of [session('other'), session('mine', { ref })]) machine.raw(JSON.stringify({ t: 'session', session: started }));
    assert.equal((await started).id, own('mine'));
  });

  it('gives back why the machine refused it', async () => {
    await online();
    const refused = assert.rejects(relays.start(id, { cwd: '/srv/app' }, 2000), { message: 'Not in there' });
    const { ref } = await asked();
    machine.raw(JSON.stringify({ t: 'toast', kind: 'error', text: 'Not in there', ref }));
    await refused;
  });

  it('says why not: no answer, or a machine that is not there', async () => {
    await online();
    await assert.rejects(relays.start(id, { cwd: '/srv/app' }, 20), { message: st.machines.startUnknown(machines.get(id)!.name) });
    await assert.rejects(relays.start('gone', { cwd: '/srv/app' }));
  });
});

describe('the pages of this computer and a machine', () => {
  it('gives each page its own link: the events go to both, a terminal to the page that shows it', async () => {
    const one = page(), two = page();
    await linked(one, two);
    assert.deepEqual((one.of('machine')[0] as MachineSnapshot).sessions.map((each) => each.id), [own('s1')]);
    machine.emit('s1', 'hi');
    await until(() => one.of('ev').length && two.of('ev').length);
    assert.equal(one.of('ev')[0]!.sessionId, own('s1'));
    assert.equal(one.route({ t: 'terminalAttach', terminalId: own('t1') }), true);
    await until(() => machine.arrived.some((message) => message.t === 'terminalAttach'));
    await new Promise((resolve) => setTimeout(resolve, 20));
    machine.print('t1', 'secret of page one');
    await until(() => one.of('terminalOutput').length);
    assert.equal(one.of('terminalOutput')[0]!.terminalId, own('t1'));
    assert.equal(two.of('terminalOutput').length, 0);
  });

  it('tells a page that its own link dropped, and gives back what was typed and could not leave', async () => {
    const one = page();
    await linked(one);
    machine.close();
    await until(() => one.of('machineCut').length, 'the cut told to the page');
    one.route({ t: 'send', sessionId: own('s1'), text: 'kept' });
    one.route({ t: 'aside', sessionId: own('s1'), question: 'why?' });
    assert.deepEqual(one.of('toast').map((toast) => toast.back), [[{ sessionId: own('s1'), text: 'kept' }], [{ sessionId: own('s1'), text: '/btw why?' }]]);
  });

  it('a page closed right after a message on a link that no longer answers does not lose it, nor sends it twice', async () => {
    const one = page();
    await linked(one);
    await online();
    machine.swallow(true, true);
    one.route({ t: 'send', sessionId: own('s1'), text: 'as the page closes' });
    one.relay.close();
    await until(() => state() === 'offline', 'offline');
    machine.swallow(false, false);
    await online();
    await until(() => machine.applied.length);
    await new Promise((resolve) => setTimeout(resolve, 50));
    assert.deepEqual(machine.applied, ['as the page closes']);
  });

  it('passes on what names the machine, under its own ids, and leaves the rest to this computer', async () => {
    const one = page();
    await linked(one);
    assert.equal(one.route({ t: 'send', sessionId: own('s1'), text: 'over there' }), true);
    await until(() => machine.applied.includes('over there'));
    assert.equal(one.route({ t: 'directories', machine: id }), true);
    await until(() => machine.arrived.some((message) => message.t === 'directories'));
    assert.equal(one.route({ t: 'send', sessionId: '9b2c4e1a-0000-4000-8000-000000000000', text: 'here' }), false);
    assert.equal(one.route({ t: 'directories' }), false);
    assert.deepEqual(one.toasts(), []);
  });

  it('never leaves to this computer what names a machine: not linked, or not done there', async () => {
    const one = page();
    await linked(one);
    const before = machine.arrived.length;
    assert.equal(one.route({ t: 'openTerminal', sessionId: own('s1') }), true);
    assert.equal(one.route({ t: 'send', sessionId: 'abcdefgh_s1', text: 'nowhere' }), true);
    assert.deepEqual(one.toasts(), [st.machines.notThere('box'), st.machines.gone]);
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.equal(machine.arrived.length, before);
  });

  it('says the machine is away, without a word for what the page sends on its own', async () => {
    const one = page();
    await linked(one);
    machine.close();
    await until(() => state() === 'offline', 'offline');
    // until the page's own link saw it too
    await until(() => { assert.equal(one.route({ t: 'send', sessionId: own('s1'), text: 'lost?' }), true); return one.toasts().length; }, 'refused');
    for (const quiet of [{ t: 'seen', sessionId: own('s1'), seq: 1 }, { t: 'log', sessionId: own('s1'), after: 0 }, { t: 'terminalDetach', terminalId: own('t1') }] as const) assert.equal(one.route(quiet), true);
    assert.equal(one.route({ t: 'terminalOpen', sessionId: own('s1'), requestId: 'r1', cols: 80, rows: 24 }), true);
    assert.deepEqual(one.toasts(), [st.machines.offline('box')]);
    assert.deepEqual(one.of('terminalOpened'), [{ t: 'terminalOpened', requestId: 'r1', error: st.machines.offline('box'), machine: id }]);
    assert.deepEqual(relays.list()[0]!.sessions.map((each) => each.id), [own('s1')], 'the last sessions known stay');
  });

  it('names the session asked for on what refuses it', async () => {
    const one = page();
    await linked(one);
    one.route({ t: 'create', options: { cwd: '/home/lina/work', ref: 'asked-1' }, machine: 'abcdefgh' });
    machine.close();
    await until(() => state() === 'offline', 'offline');
    await until(() => { one.route({ t: 'create', options: { cwd: '/home/lina/work', ref: 'asked-2' }, machine: id }); return one.of('toast').length > 1; }, 'refused');
    assert.deepEqual(one.of('toast').slice(0, 2), [
      { t: 'toast', kind: 'error', text: st.machines.gone, ref: 'asked-1' },
      { t: 'toast', kind: 'error', text: st.machines.offline('box'), ref: 'asked-2' },
    ]);
  });

  it('holds a phone to what it may start before the machine’s own limits', async () => {
    const phone = page();
    await linked(phone);
    await online();
    assert.equal(phone.route({ t: 'create', options: { cwd: '/home/lina/work', provider: 'codex' }, machine: id }, true), true);
    await until(() => machine.arrived.some((message) => message.t === 'create'));
    assert.equal((machine.arrived.find((message) => message.t === 'create') as unknown as { options: { provider: string } }).options.provider, 'claude');
    phone.route({ t: 'create', options: { cwd: '/home/lina/work', account: 'paid' }, machine: id }, true);
    phone.route({ t: 'switchProvider', sessionId: own('s1'), to: 'codex' }, true);
    assert.deepEqual(phone.toasts(), [st.devices.forbidden, st.devices.forbidden]);
    assert.equal(machine.arrived.filter((message) => message.t === 'create' || message.t === 'switchProvider').length, 1);
  });

  it('keeps the sessions of the machine as they change', async () => {
    await online();
    machine.raw(JSON.stringify({ t: 'session', session: session('s2') }));
    await until(() => relays.list()[0]!.sessions.length === 2);
    machine.raw(JSON.stringify({ t: 'forgotten', sessionId: 's1' }));
    await until(() => relays.list()[0]!.sessions.length === 1);
    assert.equal(relays.list()[0]!.sessions[0]!.id, own('s2'));
  });

  it('closes a page’s link with it', async () => {
    await online();
    const one = page();
    await linked(one);
    const connections = machine.connections;
    one.relay.close();
    machine.cut();
    await until(() => machine.connections === connections + 1 && state() === 'online', 'the standing link back');
    await new Promise((resolve) => setTimeout(resolve, 60));
    assert.equal(machine.connections, connections + 1);
  });
});

describe('the machines themselves', () => {
  it('renames one, and says so', async () => {
    await online();
    const before = changes;
    relays.rename(id, 'Office');
    assert.equal(relays.list()[0]!.name, 'Office');
    assert.equal(changes, before + 1);
  });

  it('tries again at once when asked', async () => {
    relays.close();
    relays = new MachineRelays({ machines, version: '2.6.2', as: 'laptop', dial: machine.dial, timing: { ...TIMING, minRetryMs: 60_000, maxRetryMs: 60_000 }, onChange: () => {} });
    await online();
    machine.cut();
    await until(() => state() === 'offline', 'offline');
    relays.retry(id);
    await online();
    assert.equal(state(), 'online');
  });

  it('removes one: it forgets this computer, and every link to it closes', async () => {
    await online();
    const one = page();
    await linked(one);
    relays.remove(id);
    assert.deepEqual(relays.list(), []);
    await until(() => !machine.devices.list().length, 'unlinked there');
    const connections = machine.connections;
    await new Promise((resolve) => setTimeout(resolve, 80));
    assert.equal(machine.connections, connections);
    assert.equal(one.route({ t: 'send', sessionId: own('s1'), text: 'gone' }), true);
    assert.deepEqual(one.toasts(), [st.machines.gone]);
  });

  it('links one: the digits to compare, then the machine, on the pages already open', async () => {
    await online();
    relays.remove(id);
    await until(() => !machine.devices.list().length, 'unlinked there');
    const one = page();
    const linking = () => (relays.message() as Extract<ServerMessage, { t: 'machines' }>).linking;
    const done = relays.link(machine.offer());
    await until(() => linking()?.code, 'the digits');
    assert.match(linking()!.code!, /^\d{6}$/);
    machine.approve();
    await done;
    assert.equal(linking(), null);
    await linked(one);
    assert.equal(relays.list().length, 1);
  });

  it('says why a link was not made, and nothing once given up', async () => {
    relays.remove(id);
    const linking = () => (relays.message() as Extract<ServerMessage, { t: 'machines' }>).linking;
    await relays.link('https://example.com');
    assert.deepEqual(linking(), { error: st.machines.address });
    const done = relays.link(machine.offer());
    relays.cancel();
    await done;
    assert.equal(linking(), null);
    assert.deepEqual(relays.list(), []);
  });
});
