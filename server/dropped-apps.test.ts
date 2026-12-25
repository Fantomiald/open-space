import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { describe, it } from 'node:test';
import { DroppedApps, droppedPath } from './dropped-apps.ts';

const ID = '11111111-2222-3333-4444-555555555555';

describe('an app dropped on the simulator', () => {
  it('takes files under one .app only, never above nor elsewhere', () => {
    assert.deepEqual(droppedPath('Randos.app/Frameworks/x.dylib'), ['Randos.app', 'Frameworks', 'x.dylib']);
    for (const bad of ['', 'Randos.app', 'x/Info.plist', '/etc/passwd', '../Randos.app/x', 'Randos.app/../../x', 'Randos.app//x', 'Randos.app/./x', 'Randos.app/a\\b', 'Randos.app/a\0b', '..app/../x']) assert.equal(droppedPath(bad), null, bad);
  });

  it('puts it back together, then removes it', async () => {
    const apps = new DroppedApps();
    assert.equal(await apps.add('../../etc', 'Randos.app/Info.plist', Buffer.from('x')), false);
    assert.equal(await apps.add(ID, 'Randos.app/fr.lproj/a.strings', Buffer.from('a')), true);
    assert.equal(await apps.path(ID), null, 'without its Info.plist it is not whole');
    assert.equal(await apps.add(ID, 'Randos.app/Info.plist', Buffer.from('plist')), true);
    const app = await apps.path(ID);
    assert.ok(app?.endsWith('Randos.app'));
    assert.equal(readFileSync(path.join(app!, 'fr.lproj', 'a.strings'), 'utf8'), 'a');
    await apps.drop(ID);
    assert.equal(existsSync(app!), false);
    assert.equal(await apps.path(ID), null);
  });
});
