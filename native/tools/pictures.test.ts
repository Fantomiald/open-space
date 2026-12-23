import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { layoutOf, namesOf, PLACES, sheetOf } from './pictures.ts';

const run = (...args: string[]) => spawnSync(process.execPath, [path.join(import.meta.dirname, 'pictures.ts'), ...args], { encoding: 'utf8' });
const folders = () => readdirSync(os.tmpdir()).filter((name) => name.startsWith('atrium-bench-')).length;

describe('the pictures of the page and of the window side by side', () => {
  it('knows a session, a page, a settings section and a dialog', () => {
    assert.deepEqual(Object.keys(PLACES), ['conversation', 'pipelines', 'settings', 'new-session']);
  });

  it('lists the places for one that does not exist, and starts nothing', () => {
    const before = folders();
    const done = run('--place', 'nowhere', '--out', path.join(os.tmpdir(), 'never-made'));
    assert.equal(done.status, 2);
    assert.match(done.stderr, /no place "nowhere": conversation, pipelines, settings, new-session/);
    assert.equal(folders(), before);
    // a name every object has is not a place
    assert.equal(run('--place', 'constructor', '--out', 'x').status, 2);
  });

  it('asks for a place and a folder', () => {
    for (const args of [[], ['--place', 'conversation'], ['--out', 'x'], ['--plaec', 'conversation']]) {
      const done = run(...args);
      assert.equal(done.status, 2, args.join(' '));
      assert.match(done.stderr, /usage: node native\/tools\/pictures\.ts --place/);
    }
  });

  it('writes one picture for each width and language', () => {
    assert.deepEqual(namesOf('settings'), ['settings-1440-fr.png', 'settings-1440-en.png', 'settings-900-fr.png', 'settings-900-en.png']);
  });

  it('shows the page the session the window shows: the first one not at rest', () => {
    const sessions = [{ id: 'old', resting: true }, { id: 'first' }, { id: 'second' }];
    assert.deepEqual(layoutOf(sessions), { columns: [['first']], selectedId: 'first' });
    assert.throws(() => layoutOf([{ id: 'old', resting: true }]), /no session/);
  });

  it('puts the page on the left and the window on the right, each with its name', () => {
    const sheet = sheetOf('page.png', 'window.png', 900);
    assert.ok(sheet.indexOf('Page') < sheet.indexOf('Window'));
    assert.match(sheet, /src="page\.png" width="900"/);
    assert.match(sheet, /src="window\.png" width="900"/);
  });
});
