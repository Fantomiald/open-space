import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { deviceScope } from '../../server/device-scope.ts';
import { SETTINGS_SECTIONS } from './sessions.ts';
import { sectionsShown } from './settings-index.ts';

describe('the settings a linked phone shows', () => {
  it('are General, Usage and About only, whatever the computer allows it', () => {
    const everything = deviceScope({ notes: true, files: true, branches: true, triggers: true, preferences: true });
    assert.deepEqual(sectionsShown(everything, SETTINGS_SECTIONS), ['general', 'usage', 'about']);
  });
});
