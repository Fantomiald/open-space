import assert from 'node:assert/strict';
import path from 'node:path';
import { describe, it } from 'node:test';
import { answersOf, SimulatorSettingsControl } from './simulator-settings.ts';

const UDID = 'AAAAAAAA-0000-0000-0000-000000000000';

function control(live: string | null = UDID) {
  const ran: string[][] = [], inputs: (string | undefined)[] = [], erased: string[] = [];
  const settings = new SimulatorSettingsControl({
    run: async (program, args, options) => {
      ran.push([path.basename(program), ...args]);
      if (options?.input !== undefined) inputs.push(options.input);
      const told: Record<string, string> = { appearance: 'dark\n', increase_contrast: 'disabled\n', content_size: 'large\n' };
      return { code: 0, stdout: Buffer.from(program.endsWith('sqlite3') ? 'kTCCServicePhotos|2\nkTCCServiceAddressBook|0\n' : program.endsWith('plutil') ? '1\n' : told[args.at(-1)!] ?? ''), stderr: '' };
    },
    devices: '/devices', liveDevice: () => live, appOf: () => 'com.exemple.randos', media: (upload) => (upload.endsWith('.png') ? `/uploads/${upload}` : null),
    erase: async (id) => { erased.push(id); }, onState: () => {},
  });
  return { settings, ran, inputs, erased, set: () => ran.filter((each) => each[0] === 'xcrun' && !(each[2] === 'ui' && each.length === 5)).map((each) => each.slice(2).join(' ')) };
}

describe('the settings of a simulator', () => {
  it('are read from the device, the answers of iOS to the app included', async () => {
    const { settings } = control();
    const state = await settings.read('s1');
    assert.deepEqual([state.appearance, state.contrast, state.textSize, state.place], ['dark', false, 'large', null]);
    assert.deepEqual([state.permissions?.photos, state.permissions?.contacts, state.permissions?.location, state.permissions?.microphone], ['granted', 'denied', 'denied', 'ask']);
  });

  it('tell a permission never asked, refused or given', () => {
    assert.equal(answersOf('', '').location, 'ask');
    assert.equal(answersOf('', '4').location, 'granted');
    assert.equal(answersOf('kTCCServicePhotos|3\nkTCCServiceOther|2', '2').photos, 'granted');
  });

  it('are set on the session’s device only, and none without one', async () => {
    const { settings, set, inputs } = control();
    await settings.act('s1', { kind: 'appearance', value: 'light' });
    await settings.act('s1', { kind: 'permission', bundleId: 'com.exemple.randos', permission: 'photos', answer: 'denied' });
    await settings.act('s1', { kind: 'notify', bundleId: 'com.exemple.randos', payload: '{"aps":{}}' });
    await settings.act('s1', { kind: 'media', uploads: ['a.png'] });
    assert.deepEqual(set(), [`ui ${UDID} appearance light`, `privacy ${UDID} revoke photos com.exemple.randos`, `push ${UDID} com.exemple.randos -`, `addmedia ${UDID} /uploads/a.png`]);
    assert.deepEqual(inputs, ['{"aps":{}}']);
    const off = control(null);
    await assert.rejects(off.settings.act('s1', { kind: 'appearance', value: 'dark' }), /no simulator/);
    await assert.rejects(off.settings.act('s1', { kind: 'erase' }), /no simulator/);
    assert.deepEqual([off.ran, off.erased], [[], []]);
  });

  it('are set one after the other, the last one asked told last, and told as they are when one is refused', async () => {
    const told: (string | null)[] = [];
    let shown = 'light', calls = 0;
    const settings = new SimulatorSettingsControl({
      run: async (_program, args) => {
        if (args[3] === 'appearance' && args[4]) {
          const slow = ++calls === 1 ? 40 : 0;
          await new Promise((resolve) => setTimeout(resolve, slow));
          if (calls === 3) return { code: 1, stdout: Buffer.alloc(0), stderr: 'no' };
          shown = args[4];
        }
        return { code: 0, stdout: Buffer.from(args[3] === 'appearance' ? shown : ''), stderr: '' };
      },
      devices: '/', liveDevice: () => UDID, appOf: () => null, media: () => null, erase: async () => {}, onState: (_id, state) => { told.push(state.appearance); },
    });
    await Promise.all([settings.act('s1', { kind: 'appearance', value: 'dark' }), settings.act('s1', { kind: 'appearance', value: 'light' })]);
    assert.deepEqual(told, ['dark', 'light']);
    await assert.rejects(settings.act('s1', { kind: 'appearance', value: 'dark' }), /no/);
    assert.deepEqual(told, ['dark', 'light', 'light']);
  });

  it('remember where the device was put, until it is erased', async () => {
    const { settings, set, erased } = control();
    assert.equal((await settings.act('s1', { kind: 'place', place: '45.18,5.72' })).place, '45.18,5.72');
    assert.equal((await settings.act('s1', { kind: 'place', place: 'City Run' })).place, 'City Run');
    assert.deepEqual(set(), [`location ${UDID} set 45.18,5.72`, `location ${UDID} run City Run`]);
    assert.equal((await settings.act('s1', { kind: 'erase' })).place, null);
    assert.deepEqual(erased, ['s1']);
  });

  it('refuse a link to a file, a file that is no picture and what is no notification', async () => {
    const { settings, set } = control();
    for (const action of [{ kind: 'open', url: 'file:///etc/passwd' }, { kind: 'media', uploads: ['a.png', 'b.sh'] }, { kind: 'notify', bundleId: 'a', payload: '[]' }, { kind: 'place', place: 'x' }] as const) await assert.rejects(settings.act('s1', action as never), Error, action.kind);
    assert.deepEqual(set(), []);
  });
});
