import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import { callRpc } from './rpc.ts';

const base = mkdtempSync(path.join(tmpdir(), 'agent-rpc-'));
after(() => rmSync(base, { recursive: true, force: true }));
const root = path.join(base, 'root');
const outside = path.join(base, 'outside');
mkdirSync(path.join(root, 'project'), { recursive: true });
mkdirSync(outside);
const resolveDir = (folder: string) => callRpc('resolveDir', { path: folder, roots: [root] }, () => null);

test('resolveDir gives the real path of a folder inside a root, and nothing outside of them', async () => {
  assert.equal(await resolveDir(path.join(root, 'project')), realpathSync(path.join(root, 'project')));
  assert.equal(await resolveDir(outside), null);
  assert.equal(await resolveDir(path.join(root, 'project', '..', '..', 'outside')), null);
});

test('resolveDir refuses a link inside a root that leads out of it', async () => {
  // a junction needs no privilege on Windows
  symlinkSync(outside, path.join(root, 'escape'), process.platform === 'win32' ? 'junction' : 'dir');
  assert.equal(await resolveDir(path.join(root, 'escape')), null);
});
