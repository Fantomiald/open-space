import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, it } from 'node:test';
import { nodeFolder, satisfies, versionOf } from './project-node.ts';
import type { Run } from './simulators.ts';

const root = mkdtempSync(path.join(os.tmpdir(), 'project-node-'));
after(() => rmSync(root, { recursive: true, force: true, maxRetries: 10 }));
const RANGE = '^20.19.4 || ^22.13.0 || ^24.3.0 || >= 25.0.0';
const running = (version: string): Run => async () => ({ code: 0, stdout: Buffer.from(`${version}\n`), stderr: '' });
const installed = ['16.18.0', '20.19.0', '22.23.1', '25.1.0'].map((version) => ({ folder: version, version: versionOf(version)! }));

it('reads the versions a package asks for', () => {
  for (const [version, fits] of [['14.18.2', false], ['20.19.0', false], ['20.19.4', true], ['21.0.0', false], ['22.23.1', true], ['26.0.0', true]] as const) assert.equal(satisfies(versionOf(version)!, RANGE), fits, version);
  assert.ok(satisfies([22, 1, 0], '22'));
  assert.ok(satisfies([22, 1, 0], '22.x'));
  assert.ok(!satisfies([22, 1, 0], '>=18 <22'));
  assert.ok(!satisfies([22, 1, 0], '~22.2'));
});

it('keeps the Node of the shell when it suits, else takes one installed that does', { skip: process.platform === 'win32' }, async () => {
  mkdirSync(path.join(root, 'node_modules/react-native'), { recursive: true });
  writeFileSync(path.join(root, 'node_modules/react-native/package.json'), JSON.stringify({ engines: { node: RANGE } }));
  assert.equal(await nodeFolder(root, running('v22.13.0'), installed), null);
  assert.equal(await nodeFolder(root, running('v14.18.2'), installed), '22.23.1');
  assert.equal(await nodeFolder(root, running('v14.18.2'), []), null);
});
