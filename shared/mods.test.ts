import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import { hasNewData, installedFrom, isModId, MOD_ICONS, MOD_SIZE, modIdFor, modPageUrl, readCatalogMod, readManifest } from './mods.ts';

describe('mods', () => {
  it('names a mod by a folder name that cannot leave the mods folder', () => {
    for (const good of ['ventes', 'mes-apps-2', '0']) assert.ok(isModId(good), good);
    for (const bad of ['', '-x', 'Ventes', '../x', 'a/b', '.hidden', 'a'.repeat(41), 42, null]) assert.ok(!isModId(bad), String(bad));
  });

  it('reads a manifest half written, or wrong, as a mod that still shows', () => {
    assert.deepEqual(readManifest(null, 'ventes'), { name: 'ventes', description: '', icon: 'puzzle', logo: null, width: MOD_SIZE.width.initial, height: MOD_SIZE.height.initial, draft: false, refresh: 0, env: [], trigger: null, pipeline: null, refreshTrigger: null, catalog: null, connection: null, files: [] });
    const read = readManifest({ name: '  Mes   apps ', description: 'x'.repeat(500), icon: 'unicorn', width: 5000, height: 10, draft: true }, 'apps');
    assert.equal(read.name, 'Mes apps');
    assert.equal(read.description.length, 120);
    assert.equal(read.icon, 'puzzle', 'an icon it does not know');
    assert.equal(read.width, MOD_SIZE.width.max);
    assert.equal(read.height, MOD_SIZE.height.min);
    assert.equal(read.draft, true);
    assert.equal(readManifest({ icon: 'chart', width: '300' }, 'x').width, MOD_SIZE.width.initial, 'a size as text is not a size');
  });

  it('names each icon once, and the guide of the mods lists them all', () => {
    assert.equal(new Set(MOD_ICONS).size, MOD_ICONS.length);
    const guide = readFileSync(new URL('../public/mod-kit/GUIDE.md', import.meta.url), 'utf8');
    assert.deepEqual(/`icon` \(un parmi `([^`]+)`\)/.exec(guide)?.[1].split(' '), [...MOD_ICONS]);
  });

  it('takes as a logo a shipped one or a PNG of the mod’s folder', () => {
    for (const good of ['github', 'logo.png', 'icons/cv.png']) assert.equal(readManifest({ logo: good }, 'x').logo, good);
    for (const bad of ['rocket', 'constructor', '../x.png', '/x.png', 'icons/../../x.png', '.store/x.png', 'x.svg', 'https://x.y/z.png', 4]) assert.equal(readManifest({ logo: bad }, 'x').logo, null, String(bad));
  });

  it('refreshes only at the paces the settings offer, and asks only for variables with a usable name', () => {
    assert.equal(readManifest({ refresh: 300 }, 'x').refresh, 300);
    assert.equal(readManifest({ refresh: 42 }, 'x').refresh, 0, 'a pace the settings do not offer');
    assert.equal(readManifest({ trigger: 'f0bbff1129e1da16' }, 'x').trigger, 'f0bbff1129e1da16');
    assert.equal(readManifest({ trigger: '../hooks' }, 'x').trigger, null, 'not a trigger id');
    assert.equal(readManifest({ pipeline: 'ca8cbc8d3d224e18' }, 'x').pipeline, 'ca8cbc8d3d224e18');
    assert.equal(readManifest({ pipeline: '../teams' }, 'x').pipeline, null, 'not a pipeline id');
    assert.equal(readManifest({ refreshTrigger: '916f9cd5fbc90b8c' }, 'x').refreshTrigger, '916f9cd5fbc90b8c');
    assert.equal(readManifest({ refreshTrigger: 'x/y' }, 'x').refreshTrigger, null, 'not a trigger id');
    const read = readManifest({ env: [{ name: 'JIRA_TOKEN', label: '  Ton token ' }, { name: 'JIRA_TOKEN' }, { name: 'bad name' }, 'x', { name: 'EMAIL' }] }, 'x');
    assert.deepEqual(read.env, [{ name: 'JIRA_TOKEN', label: 'Ton token' }, { name: 'EMAIL', label: '' }]);
  });

  it('takes the folder of a new mod from the first words asked, free among the others', () => {
    assert.equal(modIdFor('Mes ventes du jour par pays', new Set()), 'mes-ventes-jour');
    assert.equal(modIdFor('Récap détaillé de Claude', new Set(['recap-detaille-claude'])), 'recap-detaille-claude-2');
    assert.equal(modIdFor('!!!', new Set(['mod'])), 'mod-2');
    assert.ok(isModId(modIdFor('a'.repeat(200), new Set())));
  });

  it('remembers the mod of the catalogue it was installed from, and reads the catalogue’s own in every language', () => {
    assert.deepEqual(readManifest({ catalog: { id: 'kanban', version: 2 } }, 'x').catalog, { id: 'kanban', version: 2 });
    for (const wrong of [null, 'kanban', { id: '../x', version: 1 }, { id: 'kanban' }, { id: 'kanban', version: 0 }, { id: 'kanban', version: 1.5 }]) assert.equal(readManifest({ catalog: wrong }, 'x').catalog, null, JSON.stringify(wrong));
    const entry = readCatalogMod({ version: 3, icon: 'list', width: 900, height: 600, refresh: 300, name: { fr: 'Tâches', en: 'Tasks' }, description: { fr: 'Par état', en: 'By state' } }, 'kanban');
    assert.deepEqual(entry, { id: 'kanban', version: 3, icon: 'list', width: 900, height: 600, refresh: 300, connection: null, name: { fr: 'Tâches', en: 'Tasks' }, description: { fr: 'Par état', en: 'By state' }, env: [] });
    assert.equal(readCatalogMod({ version: 1, name: { fr: 'Tâches' } }, 'kanban'), null, 'a name missing in a language');
    assert.equal(readCatalogMod({ name: { fr: 'Tâches', en: 'Tasks' } }, 'kanban'), null, 'no version');
    assert.equal(readCatalogMod({ version: 1, name: { fr: 'Tâches', en: 'Tasks' } }, '../kanban'), null, 'not a folder name');
    if (!entry) return;
    const mods = [{ id: 'mine', catalog: null }, { id: 'kanban-2', catalog: { id: 'kanban', version: 1 } }, { id: 'old', catalog: { id: 'gone', version: 1 } }];
    assert.equal(installedFrom(mods, entry)?.id, 'kanban-2');
  });

  it('has news when its data changed after the user last saw it', () => {
    assert.equal(hasNewData(null, undefined), false);
    assert.equal(hasNewData(10, undefined), true);
    assert.equal(hasNewData(10, 10), false);
    assert.equal(hasNewData(11, 10), true);
  });

  it('keeps the files a mod asks for only when each is named once and its path can be shown as it is', () => {
    const files = (raw: unknown) => readManifest({ files: raw }, 'x').files;
    assert.deepEqual(files([{ name: 'limits', path: '~/team/limits.json', label: '  The limits \u202e of the team ' }, { name: 'drive', path: 'D:\\team\\limits.json' }]), [
      { name: 'limits', path: '~/team/limits.json', label: 'The limits of the team' },
      { name: 'drive', path: 'D:\\team\\limits.json', label: '' },
    ]);
    const good = { name: 'a', path: '/srv/a.json' };
    for (const wrong of [
      'x', null, { path: '/srv/a.json' }, { name: 'a.b', path: '/srv/a.json' }, { name: 'a' }, { name: 'a', path: 4 }, { name: 'a', path: 'team/limits.json' }, { name: 'a', path: '~' },
      { name: 'a', path: '~other/a.json' }, { name: 'a', path: '/srv/a\n.json' }, { name: 'a', path: '/srv/\u202ea.json' }, { name: 'a', path: '/srv/a\u2066.json' }, { name: 'a', path: `/${'a'.repeat(500)}` },
    ]) assert.deepEqual(files([wrong]), [], JSON.stringify(wrong));
    assert.deepEqual(files([good, { name: 'a', path: '/srv/b.json' }]), [{ ...good, label: '' }], 'the first of a name');
    assert.equal(files(Array.from({ length: 12 }, (_, at) => ({ name: `f${at}`, path: '/srv/a.json' }))).length, 10);
    assert.equal(files([{ ...good, label: 'x'.repeat(200) }])[0]!.label.length, 80);
    assert.deepEqual(files('nope'), []);
  });
});

describe('modPageUrl', () => {
  const url = 'http://ventes.localhost:4850/mods/abc/ventes/';
  it('keeps the mod address on the Mac', () => {
    assert.equal(modPageUrl(url, { protocol: 'http:', hostname: '127.0.0.1' }), url);
  });
  it('moves it to the phone mods port through Tailscale', () => {
    assert.equal(modPageUrl(url, { protocol: 'https:', hostname: 'mac.tail1.ts.net' }), 'https://mac.tail1.ts.net:8443/mods/abc/ventes/');
  });

});
