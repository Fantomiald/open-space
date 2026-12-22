import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, before, beforeEach, describe, it } from 'node:test';
import { ADDRESS, standInMachine, type StandIn } from './fixtures/stand-in-machine.ts';
import { st } from './i18n/index.ts';
import { Machines } from './machines.ts';

let folder: string, file: string;
let machine: StandIn;
before(() => { folder = mkdtempSync(path.join(os.tmpdir(), 'machines-')); });
after(() => rmSync(folder, { recursive: true, force: true }));
let count = 0;
beforeEach(async () => {
  file = path.join(folder, `machines-${++count}.json`);
  machine?.close();
  machine = await standInMachine();
});
after(() => machine.close());

/** Pairs with the stand-in, its user saying yes as soon as asked; the digits each side showed. */
async function pair(machines: Machines, allow = true) {
  let here = '', there = '';
  const paired = machines.pair({ link: machine.offer(), as: 'my laptop', dial: machine.dial, pollMs: 5, onCode: (code) => {
    here = code;
    there = machine.approve(allow)?.code ?? '';
  } });
  return { paired: await paired, here, there };
}

describe('pairing with a machine', () => {
  it('shows the same 6 digits on both sides, then keeps its cookie and a key of its own, readable by the user only', async () => {
    const machines = new Machines(file);
    const { paired, here, there } = await pair(machines);
    assert.match(here, /^\d{6}$/);
    assert.equal(here, there);
    assert.equal(paired.name, 'box');
    assert.equal(paired.address, ADDRESS);
    assert.match(paired.id, /^[a-z0-9]{8}$/);
    const [device] = machine.devices.list();
    assert.equal(device?.kind, 'computer');
    assert.equal(device?.name, 'my laptop');
    if (process.platform !== 'win32') assert.equal(statSync(file).mode & 0o777, 0o600);
    assert.deepEqual(new Machines(file).list(), [paired]);
    assert.ok(paired.cookie && paired.key?.d);
  });

  it('says why when the machine says no, has no link waiting, or has no room', async () => {
    const machines = new Machines(file);
    await assert.rejects(pair(machines, false), { message: st.machines.refused });
    const stale = machine.offer();
    machine.devices.cancelOffer();
    await assert.rejects(machines.pair({ link: stale, as: 'l', dial: machine.dial, onCode: () => {} }), { message: st.machines.closed });
    const crowded = () => {
      machine.approve();
      for (let index = 0; index < 5; index++) machine.devices.linkTrusted('phone', { kty: 'EC', crv: 'P-256', x: 'x', y: 'y' }, 'tailscale');
    };
    await assert.rejects(machines.pair({ link: machine.offer(), as: 'l', dial: machine.dial, pollMs: 5, onCode: crowded }), { message: st.machines.noRoom });
    assert.deepEqual(machines.list(), []);
  });

  it('takes one machine at most', async () => {
    const machines = new Machines(file);
    await pair(machines);
    await assert.rejects(pair(machines), { message: st.machines.full });
    assert.equal(machines.list().length, 1);
  });

  it('asks nothing of an address that is not a Tailscale name', async () => {
    const machines = new Machines(file);
    let dialled = 0;
    const dial = () => { dialled++; return machine.dial(); };
    for (const link of [machine.offer().replace('https:', 'http:'), machine.offer().replace('box.example.ts.net', [10, 0, 0, 2].join('.')), machine.offer().replace('box.example.ts.net', 'example.com')]) {
      await assert.rejects(machines.pair({ link, as: 'l', dial, onCode: () => {} }), { message: st.machines.address });
    }
    assert.equal(dialled, 0);
  });

  it('gives up when the user cancels, and says so when nothing answers', async () => {
    const machines = new Machines(file);
    const stop = new AbortController();
    await assert.rejects(machines.pair({ link: machine.offer(), as: 'l', dial: machine.dial, pollMs: 5, signal: stop.signal, onCode: () => stop.abort() }), { name: 'AbortError' });
    const link = machine.offer();
    machine.close();
    await assert.rejects(machines.pair({ link, as: 'l', dial: machine.dial, onCode: () => {} }), { message: st.machines.unreachable(ADDRESS) });
  });
});

describe('the machines kept', () => {
  it('renames, forgets, and drops the key of one that revoked this computer, which leaves room for another', async () => {
    const machines = new Machines(file);
    const { paired } = await pair(machines);
    assert.equal(machines.rename(paired.id, '  The box in the cupboard '), true);
    assert.equal(machines.rename(paired.id, '   '), false);
    assert.equal(machines.get(paired.id)?.name, 'The box in the cupboard');
    machines.revoke(paired.id);
    assert.deepEqual(new Machines(file).list(), [{ id: paired.id, name: 'The box in the cupboard', address: ADDRESS }]);
    assert.doesNotMatch(readFileSync(file, 'utf8'), /cookie|"d"/);
    const { paired: again } = await pair(machines);
    assert.deepEqual(machines.list().map((each) => each.id), [again.id]);
    assert.equal(machines.remove(again.id), true);
    assert.equal(machines.remove(again.id), false);
    assert.deepEqual(new Machines(file).list(), []);
  });

  it('drops an entry whose address or id is not one, and sets an unreadable file aside', () => {
    writeFileSync(file, JSON.stringify({ machines: [{ id: 'abcd1234', name: 'x', address: 'https://example.com' }, { id: '../x', name: 'y', address: ADDRESS }] }));
    assert.deepEqual(new Machines(file).list(), []);
    writeFileSync(file, 'not json');
    const logged = console.error;
    console.error = () => {};
    try { assert.deepEqual(new Machines(file).list(), []); } finally { console.error = logged; }
    assert.throws(() => statSync(file), { code: 'ENOENT' });
  });
});

