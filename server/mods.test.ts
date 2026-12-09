import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import type { ModInfo } from '../shared/mods.ts';
import { KeyFile } from './key-file.ts';
import { modKey, Mods } from './mods.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'office-mods-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));
const kitDir = path.join(base, 'kit');
mkdirSync(kitDir);
writeFileSync(path.join(kitDir, 'GUIDE.md'), '# the rules\n');
writeFileSync(path.join(kitDir, 'starter.html'), '<!doctype html><os-loading></os-loading>\n');
mkdirSync(path.join(base, 'Trash'));

async function prepared(name: string, changes: ModInfo[][] = []) {
  const mods = new Mods({ folder: path.join(base, name, 'mods'), kitDir, seenFile: path.join(base, name, 'seen.json'), keys: new KeyFile(path.join(base, name, 'env.json')), trashFile: path.join(base, name, 'trashed.json'), trash: path.join(base, 'Trash'), secret: 'secret', port: 4850, onChange: (list) => changes.push(list), log: () => {} });
  await mods.prepare();
  after(() => mods.stop());
  return mods;
}

describe('mods folder', () => {
  it('writes the settings in mod.json, keeps the variables apart, and a variable given without a value keeps its own', async () => {
    const mods = await prepared('settings');
    const made = mods.create('settings test');
    const manifest = path.join(made.folder, 'mod.json');
    writeFileSync(manifest, JSON.stringify({ name: 'Old', width: 500, env: [{ name: 'TOKEN', label: 'Ton token' }] }));
    await mods.configure(made.id, { name: 'Tickets', description: 'Mes tickets', icon: 'list', refresh: 300, refreshTrigger: '916f9cd5fbc90b8c', env: [{ name: 'TOKEN', value: 'abc' }, { name: 'EMAIL', value: 'me@x.y' }] });
    const written = JSON.parse(readFileSync(manifest, 'utf8'));
    assert.deepEqual(written, { name: 'Tickets', width: 500, env: [{ name: 'TOKEN', label: 'Ton token' }], description: 'Mes tickets', icon: 'list', refresh: 300, refreshTrigger: '916f9cd5fbc90b8c' });
    assert.equal(mods.list().find((mod) => mod.id === made.id)?.refreshTrigger, '916f9cd5fbc90b8c');
    assert.doesNotMatch(readFileSync(manifest, 'utf8'), /abc/, 'no value in the folder its agent reads');
    assert.deepEqual(mods.list().find((mod) => mod.id === made.id)?.envSet, ['EMAIL', 'TOKEN']);
    await mods.configure(made.id, { name: 'Tickets', description: '', icon: 'list', refresh: 0, refreshTrigger: null, env: [{ name: 'TOKEN', value: '' }] });
    assert.deepEqual(mods.envOf(made.id), { TOKEN: 'abc' }, 'kept without a new value, forgotten when left out');
    const again = await prepared('settings');
    assert.deepEqual(again.envOf(made.id), { TOKEN: 'abc' }, 'read back after a restart');
    await again.remove(made.id);
    assert.deepEqual(again.envOf(made.id), { TOKEN: 'abc' }, 'kept while it is in the Trash');
    assert.deepEqual(again.inTrash(), { [made.id]: 'Tickets' });
    rmSync(path.join(base, 'Trash'), { recursive: true, force: true, maxRetries: 10 });
    mkdirSync(path.join(base, 'Trash'));
    await again.checkTrash();
    assert.deepEqual(again.envOf(made.id), {}, 'gone once the Trash is emptied');
    assert.deepEqual(again.inTrash(), {});
  });

  it('keeps the variables of a mod put back from the Trash, and forgets those of mods gone for good', async () => {
    const mods = await prepared('restore');
    const made = mods.create('restore test');
    await mods.configure(made.id, { name: 'Back', description: '', icon: 'list', refresh: 0, refreshTrigger: null, env: [{ name: 'TOKEN', value: 'abc' }] });
    await mods.remove(made.id);
    renameSync(path.join(base, 'Trash', path.basename(made.folder)), made.folder);
    await mods.checkTrash();
    assert.deepEqual(mods.inTrash(), {});
    assert.deepEqual(mods.envOf(made.id), { TOKEN: 'abc' });
    new KeyFile(path.join(base, 'restore', 'env.json')).set('long-gone', [{ name: 'OLD', value: 'old' }]);
    const again = await prepared('restore');
    assert.deepEqual(again.envOf('long-gone'), {}, 'neither here nor in the Trash');
    assert.deepEqual(again.envOf(made.id), { TOKEN: 'abc' });
  });

  it('writes the rules as the folder’s CLAUDE.md, and makes a new mod a draft from the starter', async () => {
    const changes: ModInfo[][] = [];
    const mods = await prepared('new', changes);
    const folder = path.join(base, 'new', 'mods');
    assert.equal(readFileSync(path.join(folder, 'CLAUDE.md'), 'utf8'), '# the rules\n');
    const made = mods.create('Mes ventes du jour');
    assert.equal(made.id, 'mes-ventes-jour');
    assert.equal(made.draft, true);
    assert.equal(made.url, `http://mes-ventes-jour.localhost:4850/mods/${modKey('secret', made.id)}/mes-ventes-jour/`);
    assert.match(readFileSync(path.join(made.folder, 'index.html'), 'utf8'), /os-loading/);
    assert.equal(readFileSync(path.join(made.folder, '.address'), 'utf8').trim(), made.url);
    assert.equal(mods.create('Mes ventes du jour').id, 'mes-ventes-jour-2');
    assert.equal(changes.at(-1)?.length, 2, 'the pages are told');
  });

  it('lists the folders with a manifest, by name', async () => {
    const mods = await prepared('list');
    const folder = path.join(base, 'list', 'mods');
    for (const [id, manifest] of [['zeta', '{"name":"Alpha"}'], ['alpha', '{"name":"Zed"}'], ['broken', '{not json']] as const) {
      mkdirSync(path.join(folder, id));
      writeFileSync(path.join(folder, id, 'mod.json'), manifest);
    }
    mkdirSync(path.join(folder, 'no-manifest'));
    mkdirSync(path.join(folder, 'Not-An-Id'));
    writeFileSync(path.join(folder, 'Not-An-Id', 'mod.json'), '{}');
    assert.deepEqual(mods.list().map((mod) => mod.name), ['Alpha', 'broken', 'Zed']);
  });

  it('serves a mod’s shown files only, never outside its folder', async () => {
    const mods = await prepared('files');
    const made = mods.create('files test');
    writeFileSync(path.join(made.folder, '.env'), 'KEY=1');
    mkdirSync(path.join(made.folder, 'data'));
    writeFileSync(path.join(made.folder, 'data', 'sales.json'), '[]');
    symlinkSync('/etc/hosts', path.join(made.folder, 'hosts'));
    assert.ok(mods.file(made.id, '')?.endsWith('index.html'));
    assert.ok(mods.file(made.id, 'data/sales.json'));
    for (const refused of ['.env', '.address', '../files-test-2/index.html', 'hosts', 'missing.js', 'data']) assert.equal(mods.file(made.id, refused), null, refused);
    assert.equal(mods.file('../x', 'index.html'), null);
  });

  it('has news when its data changes, until the user has it open', async () => {
    const mods = await prepared('seen');
    const made = mods.create('seen test');
    assert.equal(mods.list()[0].unread, false, 'no data yet');
    mkdirSync(path.join(made.folder, 'data'));
    writeFileSync(path.join(made.folder, 'data', 'today.json'), '{}');
    assert.equal(mods.list()[0].unread, true);
    await mods.markSeen(made.id);
    assert.equal(mods.list()[0].unread, false);
    const later = Date.now() / 1000 + 60;
    utimesSync(path.join(made.folder, 'data', 'today.json'), later, later);
    assert.equal(mods.list()[0].unread, true);
    // what was seen is kept across restarts
    await mods.markSeen(made.id);
    const again = await prepared('seen');
    assert.equal(again.list()[0].unread, false);
  });

  it('keeps what a page saves, out of sight: no news, no new version, read back after a restart', async () => {
    const mods = await prepared('store');
    const made = mods.create('store test');
    const version = mods.list()[0].version;
    assert.equal(await mods.stored(made.id, 'items'), null);
    assert.ok(mods.store(made.id, 'items', [{ text: 'pain', done: true }]));
    assert.deepEqual(await mods.stored(made.id, 'items'), [{ text: 'pain', done: true }], 'before it is written');
    mods.stop();
    assert.deepEqual(JSON.parse(readFileSync(path.join(made.folder, '.store', 'items.json'), 'utf8')), [{ text: 'pain', done: true }]);
    assert.equal(mods.list()[0].unread, false);
    assert.equal(mods.list()[0].version, version);
    const again = await prepared('store');
    assert.deepEqual(await again.stored(made.id, 'items'), [{ text: 'pain', done: true }]);
    assert.equal(again.store('gone', 'items', 1), false);
  });
});
