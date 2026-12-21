import assert from 'node:assert/strict';
import { chmodSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { findNode } from './run.ts';

describe('the Node that runs codex-acp', { skip: process.platform === 'win32' }, () => {
  const place = (folder: string, version: string) => {
    mkdirSync(folder, { recursive: true });
    const file = path.join(folder, 'node');
    writeFileSync(file, `#!/bin/sh\necho v${version}\n`);
    chmodSync(file, 0o755);
    return file;
  };
  const newHome = () => mkdtempSync(path.join(os.tmpdir(), 'open-space-node-'));
  const nvm = (home: string, version: string) => place(path.join(home, '.nvm', 'versions', 'node', `v${version}`, 'bin'), version);

  it('skips an old one on the PATH for the newest a version manager installed', async () => {
    const home = newHome();
    const old = nvm(home, '14.18.2');
    nvm(home, '9.11.2');
    nvm(home, '18.19.0');
    const newest = nvm(home, '22.23.1');
    assert.equal(await findNode({ PATH: path.dirname(old) }, home, []), newest);
  });

  it('keeps the one on the PATH when it is recent enough', async () => {
    const home = newHome();
    const chosen = nvm(home, '20.19.4');
    nvm(home, '24.18.0');
    assert.equal(await findNode({ PATH: path.dirname(chosen) }, home, []), chosen);
  });

  it('finds none when they are all too old', async () => {
    const home = newHome();
    assert.equal(await findNode({ PATH: path.dirname(nvm(home, '14.18.2')) }, home, []), null);
  });
});
