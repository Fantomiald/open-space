import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { DeviceScope } from '../../shared/devices.ts';
import type { Preferences } from '../../shared/protocol.ts';
import { can, canSet, changedSettings, isDevice, isLimited } from './scope.ts';

const phone: DeviceScope = { messages: ['send', 'preferences'], preferences: ['theme', 'reduceMotion'] };
const before = { theme: 'office', reduceMotion: false, phoneAccess: true, roots: ['/w'] } as unknown as Preferences;

describe('what the page may ask of the server', () => {
  it('everything on a browser of this computer (no scope)', () => {
    assert.equal(can(null, 'writeFile'), true);
    assert.equal(canSet(null, 'phoneAccess'), true);
  });

  it('on a phone, only the messages and the settings its scope lists', () => {
    assert.equal(can(phone, 'send'), true);
    assert.equal(can(phone, 'writeFile'), false);
    assert.equal(canSet(phone, 'theme'), true);
    assert.equal(canSet(phone, 'phoneAccess'), false);
    assert.equal(canSet({ ...phone, messages: ['send'] }, 'theme'), false, 'no setting without the preferences message');
  });

  it('a phone sends back only the settings it changed and may change, never its copy of the others', () => {
    const after = { ...before, theme: 'space', roots: ['/other'] } as Preferences;
    assert.deepEqual(changedSettings(phone, before, after), { theme: 'space' });
  });

  it('with full access, everything but the devices’ permissions, and the page is still a device’s', () => {
    const full: DeviceScope = { ...phone, full: true };
    assert.equal(can(full, 'writeFile'), true);
    assert.equal(canSet(full, 'phoneAccess'), true);
    assert.equal(canSet(full, 'devicePermissions'), false);
    assert.equal(isDevice(full), true);
    assert.equal(isLimited(full), false);
    assert.equal(isLimited(phone), true);
    const after = { ...before, theme: 'space', devicePermissions: { full: false } } as unknown as Preferences;
    assert.deepEqual(changedSettings(full, before, after), { theme: 'space' });
  });

  it('on this computer, only what the draft changed: a setting changed elsewhere since the draft was taken is not sent back', () => {
    const draft = { ...before, shortcuts: { newSession: 'mod+n' } } as unknown as Preferences;
    const after = { ...draft, reduceMotion: true } as Preferences;
    assert.deepEqual(changedSettings(null, draft, after), { reduceMotion: true });
  });
});

describe('on a session of a machine', () => {
  const machine: DeviceScope = { messages: ['send', 'shell'], preferences: [] };

  it('only what both the page and the machine allow', () => {
    assert.equal(can(null, 'shell', machine), true);
    assert.equal(can(null, 'saveKey', machine), false);
    assert.equal(can(phone, 'send', machine), true);
    assert.equal(can(phone, 'shell', machine), false, 'the phone’s own scope applies first');
    assert.equal(can({ ...phone, full: true }, 'saveKey', machine), false);
    assert.equal(can(phone, 'writeFile', null), false, 'a session of this computer: the page’s scope alone');
  });
});
