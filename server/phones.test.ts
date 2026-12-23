import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { MAX_SIMULATORS, type SimulatorState } from '../shared/simulator.ts';
import type { Emulators } from './emulators.ts';
import { Phones } from './phones.ts';
import type { Simulators } from './simulators.ts';

const IPHONE = 'AAAAAAAA-0000-0000-0000-000000000001', PIXEL = 'avd:Pixel';
const tick = () => new Promise((resolve) => setImmediate(resolve));

/** An engine that holds devices as the real ones do: a start waits, then gives up when a later one or a stop came. */
function engine(told: (string | null)[]) {
  const live = new Map<string, string>(), turns = new Map<string, number>(), stopped: string[] = [];
  const turn = (id: string) => { turns.set(id, (turns.get(id) ?? 0) + 1); return turns.get(id); };
  const each = {
    support: 'ready', refuses: false,
    has: (id: string) => live.has(id), holding: (id: string) => live.has(id),
    devices: async () => [IPHONE, PIXEL].map((udid) => ({ udid, sessionId: null })),
    states: () => Object.fromEntries([...live].map(([id, udid]) => [id, { udid } as SimulatorState])),
    start: async (id: string, udid: string) => {
      const mine = turn(id);
      await tick();
      if (turns.get(id) !== mine) return;
      if (each.refuses) throw new Error('refused');
      live.set(id, udid);
      told.push(udid);
    },
    ensure: async (id: string) => { await each.start(id, 'its own'); return live.get(id)!; },
    stopOne: async (id: string, quietly = false) => { turn(id); if (!live.delete(id)) return; stopped.push(id); if (!quietly) told.push(null); },
    stopAll: async (id: string) => { for (const held of [...live.keys()]) if (held.split('.')[0] === id) await each.stopOne(held); },
    liveOf: (id: string) => [...live.keys()].filter((held) => held.split('.')[0] === id),
  };
  return { each, live, stopped };
}

function both() {
  const told: (string | null)[] = [], ios = engine(told), android = engine(told);
  return { told, ios, android, phones: new Phones(ios.each as unknown as Simulators, android.each as unknown as Emulators, () => told.push(null)) };
}

describe('the phones of a session, iOS and Android', () => {
  it('take each other’s place without the page ever seeing none, which would call off the launch that waits', async () => {
    const { phones, told, ios, android } = both();
    await phones.start('s1', PIXEL);
    await phones.ensure('s1', 'ios');
    assert.deepEqual([told, [...ios.live.keys()], android.stopped], [[PIXEL, 'its own'], ['s1'], ['s1']]);
  });

  it('are never two under one name, even one asked for while the other starts', async () => {
    const { phones, ios, android } = both();
    await Promise.all([phones.start('s1', PIXEL), phones.start('s1', IPHONE)]);
    assert.deepEqual([[...ios.live], [...android.live]], [[['s1', IPHONE]], []]);
  });

  it('say there is none left when the new one could not start', async () => {
    const { phones, told, ios } = both();
    await phones.start('s1', PIXEL);
    ios.each.refuses = true;
    await assert.rejects(phones.start('s1', IPHONE), /refused/);
    assert.deepEqual([told, phones.states()], [[PIXEL, null], {}]);
  });

  it('leave together with the session’s own, whatever they are', async () => {
    const { phones } = both();
    await phones.start('s1', IPHONE);
    await phones.start('s1.1', PIXEL);
    assert.deepEqual([phones.liveOf('s1'), MAX_SIMULATORS >= 2], [['s1', 's1.1'], true]);
    await phones.stop('s1.1');
    assert.deepEqual(phones.liveOf('s1'), ['s1']);
    await phones.start('s1.1', PIXEL);
    await phones.stop('s1');
    assert.deepEqual(phones.states(), {});
  });
});
