import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { DeviceScope } from '../../shared/devices.ts';
import type { Preferences } from '../../shared/protocol.ts';
import { can, canSet, changedSettings } from './scope.ts';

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
});
