import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { AgreedApps } from './computer-agreed.ts';

const dir = mkdtempSync(path.join(tmpdir(), 'agreed-'));
after(() => rmSync(dir, { recursive: true, force: true }));
const NOTES = { bundleId: 'com.apple.Notes', name: 'Notes' };

describe('the apps agreed to for good', () => {
  it('are still there after a restart, until taken back', () => {
    const file = path.join(dir, 'apps.json');
    new AgreedApps(file, assert.fail).add(NOTES);
    const again = new AgreedApps(file, assert.fail);
    assert.deepEqual(again.list(), [NOTES]);
    again.remove(NOTES.bundleId);
    assert.deepEqual(new AgreedApps(file, assert.fail).list(), []);
  });

  it('are known by their identifier and their name: another app that takes the identifier is not agreed', () => {
    const apps = new AgreedApps(path.join(dir, 'names.json'), assert.fail);
    apps.add(NOTES);
    assert.equal(apps.has(NOTES), true);
    assert.equal(apps.has({ ...NOTES, name: 'Notes / Calculator' }), false);
  });

  it('are none when the file says nothing that can be read', () => {
    const file = path.join(dir, 'broken.json');
    writeFileSync(file, '[{"bundleId":""},3,{"name":"x"}]');
    assert.deepEqual(new AgreedApps(file, assert.fail).list(), []);
  });
});
