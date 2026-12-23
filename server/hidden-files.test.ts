import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, before, describe, it } from 'node:test';
import { hiddenRules } from './claude-process.ts';
import { pathFinder } from './file-mentions.ts';
import { changeFiles, fileAt, listFolder, readSessionFile } from './files.ts';
import { closedToExplorer, hiddenPaths, inDataDir, isHiddenPath, keyPaths } from './hidden-files.ts';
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
    for (const file of ['secret', 'apns.json', 'triggers.json', 'accounts/a1/.credentials.json', 'logs/s1.jsonl', 'old.json.before-reorg', 'mcp-key', 'devices.json', 'machines.json', 'simulator-launches.json']) {
      assert.equal(isHiddenPath(path.join(office, file), hidden), true, file);
    }
    for (const file of ['uploads/photo.png', 'mods/ventes/index.html', 'attachments/a.png', '../project/README.md']) {
      assert.equal(isHiddenPath(path.join(office, file), hidden), false, file);
    }
  });

  it('lets a session publish an update of the mobile app, which a device’s file explorer still does not show', () => {
    const file = path.join(office, 'mobile-updates', 'runtimes', 'r1', 'latest.json');
    mkdirSync(path.join(office, 'mobile-updates'));
    const hidden = hiddenPaths(office);
    rmSync(path.join(office, 'mobile-updates'), { recursive: true });
    assert.equal(isHiddenPath(file, hidden), false);
    assert.ok(!hiddenRules(hidden).some((rule) => rule.includes('/mobile-updates')));
    assert.equal(inDataDir(file, office), true);
  });

  it('turns a hidden folder into a rule for all it holds', () => {
    const rules = hiddenRules(hiddenPaths(office));
    const absolute = `//${office.replace(/\\/g, '/').replace(/^([A-Z]):/, (_, drive: string) => drive.toLowerCase()).replace(/^\/+/, '')}`;
    assert.ok(rules.includes(`Read(${absolute}/apns.json)`));
    assert.ok(rules.includes(`Read(${absolute}/logs/**)`));
    for (const file of ['.credentials.json*', '.claude.json*', 'backups/.claude.json*']) for (const tool of ['Read', 'Edit']) assert.ok(rules.includes(`${tool}(${absolute}/accounts/*/${file})`), `${tool} ${file}`);
    assert.ok(rules.includes(`Edit(${absolute}/triggers.json)`));
    assert.ok(!rules.some((rule) => /\/(?:uploads|mods|attachments)(?:\/|\))/.test(rule)));
  });

  it('writes the drive of a Windows path as Claude Code reads it, its letter alone', () => {
    assert.deepEqual(hiddenRules(['C:\\Users\\ada\\.open-space\\secret', 'C:\\Users\\ada\\.open-space\\logs\\']), [
      'Read(//c/Users/ada/.open-space/secret)', 'Edit(//c/Users/ada/.open-space/secret)', 'Read(//c/Users/ada/.open-space/logs/**)', 'Edit(//c/Users/ada/.open-space/logs/**)',
    ]);
  });

  it('leaves a session on an added account its memory, plans, skills and kept results, never who is signed in there', () => {
    const hidden = hiddenPaths(office);
    const rules = hiddenRules(hidden);
    for (const account of ['a1', 'added-later']) {
      for (const file of ['projects/p/memory/MEMORY.md', 'projects/p/s/tool-results/r.txt', 'plans/plan.md', 'skills/kit/ref.md', 'CLAUDE.md']) {
        assert.equal(isHiddenPath(path.join(office, 'accounts', account, file), hidden), false, `${account}/${file}`);
      }
      for (const file of ['.credentials.json', '.claude.json', '.claude.json.backup', 'backups/.claude.json.backup.1', '.CREDENTIALS.json']) {
        assert.equal(isHiddenPath(path.join(office, 'accounts', account, file), hidden), true, `${account}/${file}`);
      }
    }
    assert.ok(!rules.some((rule) => /\/accounts\/(?:\*\*|\*\/\*\*)?\)/.test(rule)), 'no rule for a whole account');
    assert.equal(inDataDir(path.join(office, 'accounts', 'a1', 'CLAUDE.md'), office), true, 'the file explorer still shows none of it');
  });

  it('sees an agent’s call reaching the APNs key or another account’s credentials', () => {
    const hidden = hiddenPaths(office);
    assert.equal(touchesKeyFile({ kind: 'read', locations: [{ path: path.join(office, 'apns.json') }] }, hidden, '/work'), true);
    assert.equal(touchesKeyFile({ kind: 'execute', rawInput: { command: 'cat ~/.open-space/accounts/a1/.credentials.json' } }, hidden, '/work', home), true);
    assert.equal(touchesKeyFile({ kind: 'read', locations: [{ path: path.join(office, 'uploads', 'photo.png') }] }, hidden, '/work'), false);
  });

  it('lets an agent run os-secret, read the sessions and the logs, and still stops it at a key file', () => {
    const keys = keyPaths(office);
    const touches = (command: string) => touchesKeyFile({ kind: 'execute', rawInput: { command } }, keys, '/work', home);
    for (const command of ['~/.open-space/bin/os-secret ask NAME', 'cat ~/.open-space/sessions.json', 'tail ~/.open-space/logs/s1.jsonl', 'ls ~/.open-space']) assert.equal(touches(command), false, command);
    for (const file of ['secret', 'mcp-key', 'settings.json', 'settings.json.corrupt-1', 'apns.json', 'triggers.json', 'vault-keys.json', 'machines.json', 'machines.json.corrupt-1', 'accounts/a1/.credentials.json', 'accounts/a1/.claude.json.backup']) assert.equal(touches(`cat ~/.open-space/${file}`), true, file);
  });

  it('shows the computer’s explorer OFFICE_DIR without its keys, and a device none of it', async () => {
    const keys = keyPaths(office);
    const names = async (fromDevice: boolean) => (await listFolder(office, '', closedToExplorer(office, keys, fromDevice)))?.map((entry) => entry.name) ?? null;
    assert.deepEqual(await names(false), ['accounts', 'attachments', 'logs', 'mods', 'uploads', 'old.json.before-reorg']);
    assert.equal(await names(true), null);
    const desk = closedToExplorer(office, keys, false);
    assert.equal(fileAt(office, 'accounts/a1/.credentials.json', desk), null);
    assert.equal((await readSessionFile(office, 'secret', desk)).unreadable, 'missing');
  });

  it('knows a path of OFFICE_DIR written in other letters, as the disk of a Mac reads it', () => {
    assert.equal(inDataDir(path.join(office.toUpperCase(), 'SECRET'), office, true), true);
    assert.equal(inDataDir(path.join(office.toUpperCase(), 'UPLOADS', 'photo.png'), office, true), false);
  });

  it('tells letters apart on a disk that does', { skip: process.platform === 'win32' }, () => {
    assert.equal(inDataDir(path.join(office.toUpperCase(), 'SECRET'), office, false), false);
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
