import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';

// the page is for phones and browsers: nothing in it may wait on the Electron app that used to hold it
const ELECTRON_ONLY = /openSpaceDesktop|<webview|createElement\('webview'|-webkit-app-region|\/Electron\/|data-titlebar|cp-titlebar/;

test('the page holds nothing only the Electron app used', () => {
  const root = import.meta.dirname;
  const left = readdirSync(root, { recursive: true, encoding: 'utf8' })
    .filter((file) => /\.(ts|tsx|css)$/.test(file) && !file.endsWith('.test.ts'))
    .filter((file) => ELECTRON_ONLY.test(readFileSync(join(root, file), 'utf8')))
    .map((file) => relative(root, join(root, file)));
  assert.deepEqual(left, []);
});
