import assert from 'node:assert/strict';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { seedChanges } from './changes.ts';

// the stand-in git is a shell script
test('the made up repository is made by the git of the PATH: Windows has none in /usr/bin', { skip: process.platform === 'win32' }, (t) => {
  const root = mkdtempSync(path.join(os.tmpdir(), 'changes-'));
  const before = process.env.PATH;
  t.after(() => {
    process.env.PATH = before;
    rmSync(root, { recursive: true, force: true });
  });
  const bin = path.join(root, 'bin'), asked = path.join(root, 'asked');
  mkdirSync(bin);
  writeFileSync(path.join(bin, 'git'), `#!/bin/sh\necho "$@" >> '${asked}'\nexec /usr/bin/git "$@"\n`);
  chmodSync(path.join(bin, 'git'), 0o755);
  process.env.PATH = `${bin}${path.delimiter}${before}`;

  seedChanges(root, path.join(root, 'work'), 'made-up', false);

  assert.match(existsSync(asked) ? readFileSync(asked, 'utf8') : '', /commit -qm Start/);
});
