import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { chmodSync, mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { chromeOf } from './server.ts';
import { throwaway } from './throwaway.ts';

test('the Chrome of a throwaway server leaves the keychain alone and keeps the arguments it is given', { skip: process.platform !== 'darwin' }, async (t) => {
  const here = throwaway();
  t.after(() => here.remove());
  const folder = path.join(here.root, "Someone's apps");
  mkdirSync(folder);
  const chrome = path.join(folder, 'Chrome');
  writeFileSync(chrome, '#!/bin/sh\nprintf "%s\\n" "$@"\n');
  chmodSync(chrome, 0o755);
  const { OFFICE_CHROME } = chromeOf(here.root, { OFFICE_CHROME: chrome });
  assert.deepEqual(execFileSync(OFFICE_CHROME!, ['--user-data-dir=/a b', 'about:blank'], { encoding: 'utf8' }).split('\n'), ['--use-mock-keychain', '--user-data-dir=/a b', 'about:blank', '']);
});

test('without a Chrome, the server is left to say so', () => {
  assert.deepEqual(chromeOf('/nowhere', { OFFICE_CHROME: '/nowhere/chrome' }), {});
});
