import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, before, describe, it } from 'node:test';
import { hiddenRules } from './claude-process.ts';
import { pathFinder } from './file-mentions.ts';
import { changeFiles, fileAt, listFolder, readSessionFile } from './files.ts';
import { hiddenPaths, inDataDir, isHiddenPath } from './hidden-files.ts';
import { touchesKeyFile } from './workers/acp-session.ts';

describe('Atrium’s own folder, out of the sessions’ reach', () => {
  let home: string, office: string;
  before(() => {
    home = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'hidden-files-')));
    office = path.join(home, '.open-space');
    for (const folder of ['uploads', 'mods/ventes', 'attachments', 'accounts/a1', 'logs']) mkdirSync(path.join(office, folder), { recursive: true });
    for (const file of ['secret', 'apns.json', 'triggers.json', 'accounts/a1/.credentials.json', 'uploads/photo.png', 'mods/ventes/index.html', 'old.json.before-reorg']) writeFileSync(path.join(office, file), 'x');
    mkdirSync(path.join(home, 'project'));
    writeFileSync(path.join(home, 'project', 'README.md'), '# hi');
  });
  after(() => rmSync(home, { recursive: true, force: true, maxRetries: 10 }));

  it('hides every entry of OFFICE_DIR, those written later included, but the folders sessions read', () => {
    const hidden = hiddenPaths(office);
    for (const file of ['secret', 'apns.json', 'triggers.json', 'accounts/a1/.credentials.json', 'logs/s1.jsonl', 'old.json.before-reorg', 'mcp-key', 'devices.json']) {
      assert.equal(isHiddenPath(path.join(office, file), hidden), true, file);
    }
    for (const file of ['uploads/photo.png', 'mods/ventes/index.html', 'attachments/a.png', '../project/README.md']) {
      assert.equal(isHiddenPath(path.join(office, file), hidden), false, file);
    }
  });

  it('turns a hidden folder into a rule for all it holds', () => {
    const rules = hiddenRules(hiddenPaths(office));
    const absolute = `//${office.replace(/^\/+/, '')}`;
    assert.ok(rules.includes(`Read(${absolute}/apns.json)`));
    assert.ok(rules.includes(`Read(${absolute}/accounts/**)`));
    assert.ok(rules.includes(`Edit(${absolute}/triggers.json)`));
    assert.ok(!rules.some((rule) => /\/(?:uploads|mods|attachments)(?:\/|\))/.test(rule)));
  });

  it('sees an agent’s call reaching the APNs key or another account’s credentials', () => {
    const hidden = hiddenPaths(office);
    assert.equal(touchesKeyFile({ kind: 'read', locations: [{ path: path.join(office, 'apns.json') }] }, hidden, '/work'), true);
    assert.equal(touchesKeyFile({ kind: 'execute', rawInput: { command: 'cat ~/.open-space/accounts/a1/.credentials.json' } }, hidden, '/work', home), true);
    assert.equal(touchesKeyFile({ kind: 'read', locations: [{ path: path.join(office, 'uploads', 'photo.png') }] }, hidden, '/work'), false);
  });

  it('knows a path of OFFICE_DIR written in other letters, as the disk of a Mac reads it', () => {
    assert.equal(inDataDir(path.join(office.toUpperCase(), 'SECRET'), office, true), true);
    assert.equal(inDataDir(path.join(office.toUpperCase(), 'UPLOADS', 'photo.png'), office, true), false);
    assert.equal(inDataDir(path.join(office.toUpperCase(), 'SECRET'), office, false), false, 'a disk that tells letters apart');
  });

  it('keeps a device’s file explorer out of OFFICE_DIR when a root holds it', async () => {
    const closed = (real: string) => inDataDir(real, office);
    const names = (await listFolder(home, '', closed))?.map((entry) => entry.name);
    assert.deepEqual(names, ['project']);
    assert.equal(await listFolder(home, '.open-space', closed), null);
    assert.equal((await readSessionFile(home, '.open-space/secret', closed)).unreadable, 'missing');
    assert.equal(fileAt(home, '.open-space/accounts/a1/.credentials.json', closed), null);
    assert.equal(fileAt(home, '.open-space/uploads/photo.png', closed), path.join(office, 'uploads', 'photo.png'), 'the uploads stay readable');
    await assert.rejects(changeFiles(home, { kind: 'delete', path: '.open-space' }, path.join(home, 'Trash'), closed));
    const found = await pathFinder()(home, 'secret', closed);
    assert.deepEqual(found.filter((entry) => entry.path.includes('.open-space/secret')), []);
  });
});
