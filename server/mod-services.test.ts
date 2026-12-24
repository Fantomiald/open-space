import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ModInfo } from '../shared/mods.ts';
import { callService, type ServiceDeps } from './mod-services.ts';

const mod = (extra: Partial<ModInfo>): ModInfo => ({
  id: 'x', name: 'x', description: '', icon: 'puzzle', logo: null, width: 380, height: 320, draft: false, refresh: 0, env: [], trigger: null, pipeline: null, refreshTrigger: null, catalog: null,
  connection: 'jira', folder: '/mods/x', url: '', version: 0, unread: false, dataAt: null, addedAt: 0, opened: false, envSet: [], uses: null, connected: true, ...extra,
});
const deps: ServiceDeps = { envOf: () => ({}), tools: { names: async () => new Set(), takes: async () => true, call: async () => ({}), forget: () => {} }, gh: async () => ({ code: 1, stdout: '', stderr: 'no' }) };
const reasonOf = async (target: ModInfo | undefined, operation: string) => {
  const answer = await callService(target, operation, {}, deps);
  return answer.ok ? 'ok' : answer.reason;
};

describe('a mod’s call to its service', () => {
  it('goes nowhere until the user connected the mod', async () => {
    assert.equal(await reasonOf(undefined, 'pulls'), 'disconnected');
    assert.equal(await reasonOf(mod({ connected: false }), 'pulls'), 'disconnected');
    assert.equal(await reasonOf(mod({ connection: null }), 'pulls'), 'disconnected');
    assert.equal(await reasonOf(mod({ connection: 'sentry' }), 'pulls'), 'disconnected', 'one the server does not speak to');
  });

  it('reads GitHub only for a mod the user allowed to, not one given another account', async () => {
    assert.equal(await reasonOf(mod({ connection: 'github', uses: 'a'.repeat(16) }), 'pulls'), 'disconnected');
    assert.equal(await reasonOf(mod({ connection: 'github', uses: 'gh' }), 'pulls'), 'failed', 'gh said no');
  });

  it('knows only the named operations', async () => {
    for (const name of ['nope', 'constructor', 'toString', '__proto__']) assert.equal(await reasonOf(mod({}), name), 'failed', name);
  });
});
