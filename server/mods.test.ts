import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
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

const catalogDir = path.join(base, 'catalog');
function shipped(id: string, version: number, page: string) {
  mkdirSync(path.join(catalogDir, id, 'icons'), { recursive: true });
  writeFileSync(path.join(catalogDir, id, 'mod.json'), JSON.stringify({ version, icon: 'list', width: 900, height: 600, refresh: 300, name: { fr: 'Tâches', en: 'Tasks' }, description: { fr: 'Par état', en: 'By state' } }));
  writeFileSync(path.join(catalogDir, id, 'index.html'), page);
  writeFileSync(path.join(catalogDir, id, 'icons', 'a.svg'), '<svg/>');
  writeFileSync(path.join(catalogDir, id, 'preview.fr.webp'), 'picture');
}
shipped('kanban', 1, '<!doctype html>one');
mkdirSync(path.join(catalogDir, 'broken'));
writeFileSync(path.join(catalogDir, 'broken', 'mod.json'), '{');

async function prepared(name: string, changes: ModInfo[][] = []) {
  const mods = new Mods({ folder: path.join(base, name, 'mods'), kitDir, catalogDir, seenFile: path.join(base, name, 'seen.json'), keys: new KeyFile(path.join(base, name, 'env.json')), trashFile: path.join(base, name, 'trashed.json'), trash: path.join(base, 'Trash'), secret: 'secret', port: 4850, onChange: (list) => changes.push(list), log: () => {} });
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

  it('wears the logo chosen in its settings, a picture kept as a file of its folder', async () => {
    const mods = await prepared('logos');
    const made = mods.create('logo test');
    const settings = { name: 'Logo', description: '', icon: 'list' as const, refresh: 0, refreshTrigger: null, env: [] };
    const picture = `data:image/png;base64,${Buffer.from('a png').toString('base64')}`;
    const written = () => JSON.parse(readFileSync(path.join(made.folder, 'mod.json'), 'utf8')).logo;
    const shown = () => mods.list().find((mod) => mod.id === made.id)?.logo;
    await mods.configure(made.id, { ...settings, logo: 'github' });
    assert.deepEqual([written(), shown()], ['github', 'github']);
    await mods.configure(made.id, { ...settings, logo: picture });
    assert.deepEqual([written(), shown()], ['logo.png', picture]);
    await mods.configure(made.id, settings);
    assert.deepEqual([written(), shown()], ['logo.png', picture], 'left out: unchanged');
    mkdirSync(path.join(made.folder, 'icons'));
    writeFileSync(path.join(made.folder, 'icons', 'own.png'), 'own');
    writeFileSync(path.join(made.folder, 'mod.json'), JSON.stringify({ name: 'Logo', logo: 'icons/own.png' }));
    await mods.configure(made.id, { ...settings, logo: shown() });
    assert.equal(written(), 'icons/own.png', 'the picture it had: its file stays');
    await mods.configure(made.id, { ...settings, logo: null });
    assert.deepEqual([written(), shown()], [undefined, null]);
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
    assert.equal(made.making?.request, 'Mes ventes du jour');
    assert.equal(made.making?.written, false);
    writeFileSync(path.join(made.folder, 'index.html'), '<p>12</p>');
    assert.equal(mods.list()[0].making?.written, true, 'its page is no longer the starter');
    writeFileSync(path.join(made.folder, 'mod.json'), '{"name":"Ventes"}');
    const ready = mods.list()[0];
    assert.equal(ready.making, undefined);
    assert.equal(typeof ready.madeIn, 'number');
    writeFileSync(path.join(made.folder, 'mod.json'), '{"name":"Ventes","refresh":60}');
    assert.equal(mods.list()[0].madeIn, ready.madeIn, 'its settings do not change how long it took');
    assert.equal(mods.create('Mes ventes du jour').id, 'mes-ventes-jour-2');
    assert.equal(changes.at(-1)?.length, 2, 'the pages are told');
  });

  it('installs a mod of the catalogue once, in the language asked, and updates its page without touching what the user set or saved', async () => {
    const changes: ModInfo[][] = [];
    const mods = await prepared('catalog', changes);
    assert.deepEqual(mods.catalog().map((entry) => entry.id), ['kanban'], 'one that does not read is left out');
    assert.equal(mods.install('nope', 'en'), null);
    assert.equal(mods.install('../kanban', 'en'), null);
    const made = mods.install('kanban', 'en');
    assert.ok(made);
    assert.deepEqual([made.id, made.name, made.description, made.draft, made.refresh, made.catalog], ['kanban', 'Tasks', 'By state', false, 300, { id: 'kanban', version: 1 }]);
    assert.equal(readFileSync(path.join(made.folder, 'index.html'), 'utf8'), '<!doctype html>one');
    assert.equal(readFileSync(path.join(made.folder, 'icons', 'a.svg'), 'utf8'), '<svg/>');
    assert.equal(existsSync(path.join(made.folder, 'preview.fr.webp')), false, 'the picture the Mods page shows stays in the catalogue');
    assert.equal(readFileSync(path.join(made.folder, '.address'), 'utf8').trim(), made.url);
    assert.equal(mods.install('kanban', 'fr')?.id, made.id, 'already installed: the same one');
    assert.equal(changes.at(-1)?.length, 1);
    const second = mods.install('kanban', 'en', { called: 'Nova' }), third = mods.install('kanban', 'en', { called: '' });
    assert.deepEqual([second?.id, second?.name, third?.id, third?.name], ['kanban-2', 'Tasks Nova', 'kanban-3', 'Tasks 3'], 'one more, for another account');
    for (const extra of [second, third]) if (extra) rmSync(extra.folder, { recursive: true });
    assert.equal(mods.update(made.id, 'en'), false, 'nothing newer');

    await mods.configure(made.id, { name: 'Mon tableau', description: '', icon: 'star', refresh: 0, refreshTrigger: null, env: [] });
    mods.store(made.id, 'tasks', [1]);
    mods.stop();
    shipped('kanban', 2, '<!doctype html>two');
    assert.equal(mods.update(made.id, 'en'), true);
    const updated = mods.list()[0];
    assert.deepEqual([updated?.name, updated?.icon, updated?.catalog], ['Mon tableau', 'star', { id: 'kanban', version: 2 }]);
    assert.equal(readFileSync(path.join(made.folder, 'index.html'), 'utf8'), '<!doctype html>two');
    assert.deepEqual(await mods.stored(made.id, 'tasks'), [1]);
    shipped('kanban', 1, '<!doctype html>one');

    const own = mods.create('Mes ventes');
    assert.equal(mods.update(own.id, 'en'), false, 'not from the catalogue');
    mkdirSync(path.join(base, 'catalog-taken', 'mods', 'kanban'), { recursive: true });
    assert.equal((await prepared('catalog-taken')).install('kanban', 'fr')?.id, 'kanban-2', 'a folder of that name is left alone');
  });

  it('updates by itself a mod of the catalogue left as it was installed, never one whose page was edited', async () => {
    const mods = await prepared('untouched');
    const kept = mods.install('kanban', 'en'), edited = mods.install('kanban', 'en', { called: 'Mine' });
    assert.ok(kept && edited);
    await mods.configure(kept.id, { name: 'Mon tableau', description: '', icon: 'star', refresh: 0, refreshTrigger: null, env: [] });
    writeFileSync(path.join(edited.folder, 'index.html'), 'my own page');
    shipped('kanban', 2, '<!doctype html>two');
    mods.updateUntouched('en');
    shipped('kanban', 1, '<!doctype html>one');
    assert.equal(readFileSync(path.join(kept.folder, 'index.html'), 'utf8'), '<!doctype html>two');
    assert.equal(readFileSync(path.join(edited.folder, 'index.html'), 'utf8'), 'my own page');
    const versionOf = (id: string) => mods.list().find((mod) => mod.id === id)?.catalog?.version;
    assert.deepEqual([versionOf(kept.id), versionOf(edited.id), mods.list().find((mod) => mod.id === kept.id)?.name], [2, 1, 'Mon tableau']);
  });

  it('is no longer new once opened, even without data', async () => {
    const mods = await prepared('opened');
    const made = mods.create('sans data');
    assert.equal(mods.list()[0].opened, false);
    await mods.markSeen(made.id);
    assert.equal(mods.list()[0].opened, true);
  });

  it('leaves no empty folder behind when a mod cannot be copied', { skip: process.platform === 'win32' }, async () => {
    const mods = await prepared('half-installed');
    const page = path.join(catalogDir, 'unreadable', 'index.html');
    mkdirSync(path.dirname(page), { recursive: true });
    writeFileSync(path.join(catalogDir, 'unreadable', 'mod.json'), readFileSync(path.join(catalogDir, 'kanban', 'mod.json')));
    writeFileSync(page, 'page', { mode: 0o000 });
    try {
      assert.throws(() => mods.install('unreadable', 'fr'));
      assert.equal(existsSync(path.join(base, 'half-installed', 'mods', 'unreadable')), false);
    } finally { rmSync(path.dirname(page), { recursive: true, force: true }); }
  });

  it('connects a mod to its service with the keys it asks for, and forgets them', async () => {
    const mods = await prepared('connected');
    const folder = path.join(base, 'connected', 'mods');
    const make = (id: string, manifest: object) => { mkdirSync(path.join(folder, id)); writeFileSync(path.join(folder, id, 'mod.json'), JSON.stringify(manifest)); };
    make('tickets', { connection: 'jira', env: [{ name: 'SITE', plain: true }, { name: 'TOKEN' }] });
    make('plain', {});
    const connected = (from: Mods, id: string) => from.list().find((mod) => mod.id === id)?.connected;
    assert.deepEqual(['tickets', 'plain'].map((id) => connected(mods, id)), [false, false]);

    mods.connect('tickets', [{ name: 'SITE', value: 'acme' }, { name: 'OTHER', value: 'x' }]);
    assert.equal(connected(mods, 'tickets'), false, 'one key is missing');
    assert.deepEqual(mods.envOf('tickets'), { SITE: 'acme' }, 'only what it asks for');
    mods.connect('tickets', [{ name: 'TOKEN', value: 'abc' }]);
    assert.equal(connected(mods, 'tickets'), true);
    mods.connect('plain', []);
    assert.equal(connected(mods, 'plain'), false, 'nothing to connect without a service');

    mods.disconnect('tickets');
    assert.deepEqual([connected(mods, 'tickets'), mods.envOf('tickets')], [false, {}]);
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
