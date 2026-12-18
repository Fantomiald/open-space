import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { newSessionProvider, PROVIDER_NAMES, providerName, WORKER_CLIS } from './providers.ts';

describe('providerName', () => {
  it('names the custom agent as its owner did, and falls back to its plain name', () => {
    assert.equal(providerName('custom', { customName: '  Goose ' }), 'Goose');
    assert.equal(providerName('custom', { customName: '   ' }), 'Custom');
    assert.equal(providerName('custom'), 'Custom');
    for (const cli of ['claude', ...WORKER_CLIS.filter((each) => each !== 'custom')] as const) assert.equal(providerName(cli, { customName: 'Goose' }), PROVIDER_NAMES[cli]);
  });
});

describe('newSessionProvider', () => {
  it('starts on the default agent when it is ready, else on Claude', () => {
    assert.equal(newSessionProvider({ defaultProvider: 'opencode' }, ['opencode', 'codex'], true), 'opencode');
    assert.equal(newSessionProvider({ defaultProvider: 'opencode' }, ['codex'], true), 'claude');
    assert.equal(newSessionProvider({}, ['codex'], true), 'claude');
    assert.equal(newSessionProvider({ defaultProvider: 'claude' }, ['codex'], true), 'claude');
  });

  it('without Claude Code, takes the first ready agent of the fallback order, the unlisted ones last', () => {
    assert.equal(newSessionProvider({ providerFallbackOrder: ['gemini', 'codex'] }, ['codex', 'gemini'], false), 'gemini');
    assert.equal(newSessionProvider({ providerFallbackOrder: ['gemini'] }, ['kimi'], false), 'kimi');
    assert.equal(newSessionProvider({ defaultProvider: 'codex', providerFallbackOrder: ['gemini'] }, ['codex', 'gemini'], false), 'codex');
    assert.equal(newSessionProvider({}, [], false), 'claude', 'no agent at all: today’s message');
  });
});
