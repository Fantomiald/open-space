import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { bytesOf } from './ship-size.ts';

test('the bytes of files and of all a folder holds, links not followed', { skip: process.platform === 'win32' }, (t) => {
  const root = mkdtempSync(path.join(os.tmpdir(), 'ship-size-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(path.join(root, 'app', 'deep'), { recursive: true });
  writeFileSync(path.join(root, 'app', 'deep', 'program'), Buffer.alloc(1000));
  writeFileSync(path.join(root, 'app.dmg'), Buffer.alloc(30));
  symlinkSync(path.join(root, 'app', 'deep'), path.join(root, 'app', 'again'));
  assert.equal(bytesOf(path.join(root, 'app.dmg')), 30);
  assert.equal(bytesOf(path.join(root, 'app')), 1000);

  const json = path.join(root, 'size.json');
  const command = (...args: string[]) => spawnSync(process.execPath, [path.join(import.meta.dirname, 'ship-size.ts'), ...args], { encoding: 'utf8' });
  assert.equal(command(json, `base:download=${root}/app.dmg+${root}/app`, `branch:download=${root}/app.dmg`).status, 0);
  const result = JSON.parse(readFileSync(json, 'utf8'));
  assert.deepEqual([result.base, result.branch], [{ download: 1030 }, { download: 30 }]);
  // a file left out would flatter the side it belongs to
  assert.notEqual(command(json, `base:download=${root}/missing`).status, 0);
  assert.equal(JSON.parse(readFileSync(json, 'utf8')).base.download, 1030);
});
