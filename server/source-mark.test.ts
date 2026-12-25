import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, it } from 'node:test';
import { runIn } from './simulators.ts';
import { sourceMark } from './source-mark.ts';

const root = mkdtempSync(path.join(os.tmpdir(), 'mark-'));
after(() => rmSync(root, { recursive: true, force: true, maxRetries: 10 }));

it('changes with the code of a folder, not with what a build writes', async () => {
  for (const folder of ['src', 'node_modules/x', 'ios/Pods', '.expo']) mkdirSync(path.join(root, folder), { recursive: true });
  writeFileSync(path.join(root, 'src/App.tsx'), 'a');
  const before = await sourceMark(root);
  for (const file of ['node_modules/x/i.js', 'ios/Pods/p.m', '.expo/state.json', 'metro.log']) writeFileSync(path.join(root, file), 'b');
  assert.equal(await sourceMark(root), before);
  writeFileSync(path.join(root, 'src/App.tsx'), 'ab');
  assert.notEqual(await sourceMark(root), before);
});

it('runs a project’s tools without the server’s environment', async () => {
  process.env.FAKE_TOKEN = 'abc123';
  after(() => { delete process.env.FAKE_TOKEN; });
  const { stdout } = await runIn({ PATH: process.env.PATH })(process.execPath, ['-p', 'String(process.env.FAKE_TOKEN)']);
  assert.equal(stdout.toString().trim(), 'undefined');
});
