import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { IMAGE_AGENTS, imageOrder, type WorkerCli } from './providers.ts';

const ALL: WorkerCli[] = ['codex', 'gemini', 'kimi', 'opencode', 'custom'];

describe('imageOrder', () => {
  it('has nobody draw when the setting is off, whoever is there', () => {
    assert.deepEqual(imageOrder({ imageAgent: 'off', imageRelay: true, providerFallbackOrder: ['gemini'] }, ALL), []);
  });

  it('in automatic, the agents that draw in the order of who takes over, then the others that draw', () => {
    assert.deepEqual(imageOrder({ imageAgent: 'auto', providerFallbackOrder: ['kimi', 'gemini'] }, ALL), ['gemini', 'codex', 'opencode']);
    assert.deepEqual(imageOrder({ imageAgent: 'auto', providerFallbackOrder: ['claude', 'opencode', 'codex'] }, ALL), ['opencode', 'codex', 'gemini'], 'Claude, in that order since 2.3.1, never draws');
    assert.deepEqual(imageOrder({}, ALL), [...IMAGE_AGENTS]);
    assert.deepEqual(imageOrder({ imageAgent: 'auto' }, ['kimi', 'custom']), [], 'Kimi and the custom agent never draw');
  });

  it('a chosen agent first, then the others when it may hand over, alone when it may not', () => {
    const order: WorkerCli[] = ['codex', 'gemini', 'opencode'];
    assert.deepEqual(imageOrder({ imageAgent: 'gemini', imageRelay: true, providerFallbackOrder: order }, ALL), ['gemini', 'codex', 'opencode']);
    assert.deepEqual(imageOrder({ imageAgent: 'gemini', imageRelay: false, providerFallbackOrder: order }, ALL), ['gemini']);
  });

  it('a chosen agent that is not available counts as automatic, relay or not', () => {
    assert.deepEqual(imageOrder({ imageAgent: 'opencode', imageRelay: false, providerFallbackOrder: ['gemini'] }, ['codex', 'gemini']), ['gemini', 'codex']);
  });
});
