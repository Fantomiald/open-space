import assert from 'node:assert/strict';
import { mkdtemp, readFile, stat, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { ModelMemory } from './worker-models.ts';

const dir = () => mkdtemp(path.join(os.tmpdir(), 'open-space-models-'));
const big = { id: 'acme/big', name: 'Big' };

describe('the models each agent last offered', () => {
  it('keeps a list across a restart, in a private file, and a new list replaces it', async () => {
    const file = path.join(await dir(), 'worker-models.json');
    const first = new ModelMemory(file);
    await first.load(['opencode', 'codex']);
    first.set('opencode', [big]);
    await first.flush();
    if (process.platform !== 'win32') assert.equal((await stat(file)).mode & 0o777, 0o600);
    const second = new ModelMemory(file);
    assert.deepEqual(await second.load(['opencode']), { opencode: [big] });
    second.set('opencode', [{ id: 'acme/small', name: 'Small' }]);
    await second.flush();
    assert.deepEqual(JSON.parse(await readFile(file, 'utf8')), { opencode: [{ id: 'acme/small', name: 'Small' }] });
  });

  it('drops an agent no longer found, and survives a missing or broken file', async () => {
    const file = path.join(await dir(), 'worker-models.json');
    await writeFile(file, JSON.stringify({ opencode: [big], codex: [big], nobody: [big], custom: 'x', gemini: [{ id: 3 }] }));
    const memory = new ModelMemory(file);
    assert.deepEqual(await memory.load(['opencode', 'gemini']), { opencode: [big] });
    await writeFile(file, '{ not json');
    assert.deepEqual(await new ModelMemory(file).load(['opencode']), {});
    assert.deepEqual(await new ModelMemory(path.join(await dir(), 'none.json')).load(['opencode']), {});
  });

  it('forgets an agent on request and ignores an empty list', async () => {
    const file = path.join(await dir(), 'worker-models.json');
    const memory = new ModelMemory(file);
    memory.set('opencode', [big]);
    memory.set('opencode', []);
    memory.set('custom', [big]);
    memory.forget('custom');
    await memory.flush();
    assert.deepEqual(JSON.parse(await readFile(file, 'utf8')), { opencode: [big] });
  });
});
