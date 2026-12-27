// The speed test measures a branch against its base, whose server may still be the TypeScript one.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { chmodSync, mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { chromeOf, programOf, startServer } from './server.ts';
import { throwaway } from './throwaway.ts';

test('a checkout from before the server in Rust is started with Node on its server/index.ts', { skip: process.platform === 'win32' }, async (t) => {
  const here = throwaway();
  t.after(() => here.remove());
  const project = path.join(here.root, 'base');
  mkdirSync(path.join(project, 'server'), { recursive: true });
  writeFileSync(path.join(project, 'package.json'), '{"type":"module"}');
  writeFileSync(path.join(project, 'server', 'index.ts'), 'console.log(`http://127.0.0.1:${process.env.PORT}/pair?secret=made-up`); setInterval(() => {}, 1000);\n');

  assert.equal(programOf(project), null);
  const server = await startServer(here, project, { office: here.root, roots: here.root } as Parameters<typeof startServer>[2]);
  assert.equal(server.pair, `http://127.0.0.1:${server.port}/pair?secret=made-up`);
});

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
