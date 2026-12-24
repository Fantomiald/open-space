// The speed test measures a branch against its base, whose server may still be the TypeScript one.
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { programOf, startServer } from './server.ts';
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
