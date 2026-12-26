import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import type { DeviceScope } from '../../shared/devices.ts';
import '../i18n/index.ts';
import { en } from '../i18n/en/index.ts';
import { fr } from '../i18n/fr/index.ts';
import { SETTINGS_SECTIONS } from './sessions.ts';
import { ROWS, rowShown, sectionsShown, settingEntries, typedNumber } from './settings-index.ts';

// what the server tells a phone it may do, as written down and checked there (server/src/devices/linked/tests/rules.rs)
const { scopes } = JSON.parse(readFileSync(new URL('../../server/fixtures/device-rules.json', import.meta.url), 'utf8')) as { scopes: Record<'everything' | 'full', DeviceScope> };

describe('the settings a linked phone shows', () => {
  it('are General, Appearance (its window style and thread font), Usage and About only, whatever the computer allows it', () => {
    assert.deepEqual(sectionsShown(scopes.everything, SETTINGS_SECTIONS), ['general', 'office', 'usage', 'about']);
  });

  it('are every section with full access, as on the computer, and its notifications row is still shown', () => {
    const full = scopes.full;
    assert.deepEqual(sectionsShown(full, SETTINGS_SECTIONS), sectionsShown(null, SETTINGS_SECTIONS));
    assert.equal(rowShown(full, 'pushPhone'), true);
    assert.equal(rowShown(null, 'pushPhone'), false);
  });
});

describe('the Devices section', () => {
  it('is found by the words of another computer to drive', () => {
    assert.ok(settingEntries(null).some((entry) => entry.section === 'devices' && /ssh|server|vps/i.test(entry.words)));
  });
});

describe('the number of live sessions', () => {
  it('is a row of Sessions, shown where the setting may be changed', () => {
    assert.equal(ROWS.maxLive, 'sessions');
    assert.equal(rowShown(null, 'maxLive'), true);
    const limited = scopes.everything;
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

describe('what a setting says of itself', () => {
  it('fits on one line of the page, in both languages', () => {
    for (const { settings } of [fr, en]) for (const [row, words] of Object.entries(settings.prefs.rows)) {
      const hint: unknown = 'hint' in words ? words.hint : '';
      if (typeof hint === 'string') assert.ok(hint.length <= 100, `${row}: ${hint.length} characters`);
    }
  });
});
