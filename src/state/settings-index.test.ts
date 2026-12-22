import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { deviceScope } from '../../server/device-scope.ts';
import { SETTINGS_SECTIONS } from './sessions.ts';
import { rowShown, sectionsShown, settingEntries } from './settings-index.ts';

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
