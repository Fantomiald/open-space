import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { deviceScope } from '../../server/device-scope.ts';
import { SETTINGS_SECTIONS } from './sessions.ts';
import { ROWS, rowShown, sectionsShown, settingEntries, typedNumber } from './settings-index.ts';

describe('the settings a linked phone shows', () => {
  it('are General, Appearance (its window style and thread font), Usage and About only, whatever the computer allows it', () => {
    const everything = deviceScope({ notes: true, files: true, branches: true, triggers: true, preferences: true, full: false });
    assert.deepEqual(sectionsShown(everything, SETTINGS_SECTIONS), ['general', 'office', 'usage', 'about']);
  });

  it('are every section with full access, as on the computer but Machines, and its notifications row is still shown', () => {
    const full = deviceScope({ notes: false, files: false, branches: false, triggers: false, preferences: false, full: true });
    assert.deepEqual(sectionsShown(full, SETTINGS_SECTIONS), sectionsShown(null, SETTINGS_SECTIONS).filter((section) => section !== 'machines'));
    assert.equal(rowShown(full, 'pushPhone'), true);
    assert.equal(rowShown(null, 'pushPhone'), false);
  });
});

describe('the Machines section', () => {
  it('is on a browser of this computer, found by the search there, and on no phone: the server takes these messages from none', () => {
    const full = deviceScope({ notes: false, files: false, branches: false, triggers: false, preferences: false, full: true });
    const found = (scope: Parameters<typeof settingEntries>[0]) => settingEntries(scope).some((entry) => entry.section === 'machines' && /ssh|server|vps/i.test(entry.words));
    assert.ok(sectionsShown(null, SETTINGS_SECTIONS).includes('machines'));
    assert.equal(found(null), true);
    assert.equal(sectionsShown(full, SETTINGS_SECTIONS).includes('machines'), false);
    assert.equal(found(full), false);
  });
});

describe('the number of live sessions', () => {
  it('is a row of Sessions, shown where the setting may be changed', () => {
    assert.equal(ROWS.maxLive, 'sessions');
    assert.equal(rowShown(null, 'maxLive'), true);
    const limited = deviceScope({ notes: true, files: true, branches: true, triggers: true, preferences: true, full: false });
    assert.equal(rowShown(limited, 'maxLive'), false);
  });
});

describe('what a number field keeps of what is typed', () => {
  const kept = (text: string, before?: number, current = before) => typedNumber(text, { min: 3, max: 40, fallback: 12, before, current });

  it('is the number typed when it is a whole one within bounds', () => {
    assert.deepEqual(['3', '20', '40'].map((text) => kept(text, 12)), [3, 20, 40]);
  });
  it('is the value before the typing for anything else, so the 4 of 41 is taken back', () => {
    for (const text of ['', '2', '41', '3.5', '-5', '1e1', 'x']) assert.equal(kept(text, 20, 4), 20, text);
  });
  it('stays absent when nothing was set and nothing was kept meanwhile, else goes back to the default', () => {
    assert.equal(kept('2'), undefined);
    assert.equal(kept('41', undefined, 4), 12);
  });
});
