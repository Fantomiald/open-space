import assert from 'node:assert/strict';
import { chmodSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { agentFile, agentProgram, readVersion, updateAgent } from './agent-updates.ts';

const ENV = { PATH: '/usr/bin:/bin' };

describe('the version of an agent and its update', { skip: process.platform === 'win32' }, () => {
  const place = (name: string) => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'atrium-agent-'));
    const file = path.join(folder, name);
    writeFileSync(file, `#!/bin/sh\nif [ "$1" = --version ]; then echo "${name}-cli 1.2.3"; else echo "$@" > "${folder}/ran"; cat >> "${folder}/ran"; fi\n`);
    chmodSync(file, 0o755);
    return { file, ran: () => readFileSync(path.join(folder, 'ran'), 'utf8').trim() };
  };

  it('reads the version whatever is written around it', () => {
    assert.equal(readVersion('codex-cli 0.144.6'), '0.144.6');
    assert.equal(readVersion('v2.0.0-beta.1 (build)'), '2.0.0-beta.1');
    assert.equal(readVersion('unknown'), undefined);
  });

  it('runs the update command of an agent it knows, without waiting for an answer', async () => {
    const { file, ran } = place('kimi');
    assert.deepEqual(await agentProgram(file, ENV), { version: '1.2.3', updates: true });
    await updateAgent(file, ENV);
    assert.equal(ran(), 'upgrade -y');
  });

  it('never updates a program it does not know, nor looks at a command of the user’s own', async () => {
    const { file, ran } = place('mine');
    assert.deepEqual(await agentProgram(file, ENV), { version: '1.2.3', updates: false });
    await updateAgent(file, ENV);
    assert.throws(ran);
    assert.equal(await agentFile('acp-own-1', [{ id: 'acp-own-1', name: 'Mine', command: file, on: true, model: '' }], ENV), null);
  });
});
