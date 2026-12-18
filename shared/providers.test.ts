import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { PROVIDERS, providerCan, type ProviderCapability } from './providers.ts';

const ALL: ProviderCapability[] = ['effort', 'fastMode', 'ultracode', 'account', 'remote', 'duplicate', 'aside', 'views', 'suggestions', 'cacheTimer', 'compact', 'chrome', 'testers', 'resumeList', 'roles', 'restrict', 'slashCommands'];

describe('providerCan', () => {
  it('gives Claude Code every capability, with or without a provider named', () => {
    for (const capability of ALL) {
      assert.equal(providerCan(undefined, capability), true, capability);
      assert.equal(providerCan('claude', capability), true, capability);
    }
  });

  it('gives no agent of the registry any of them', () => {
    for (const cli of Object.keys(PROVIDERS)) for (const capability of ALL) assert.equal(providerCan(cli, capability), false, `${cli} ${capability}`);
  });
});
