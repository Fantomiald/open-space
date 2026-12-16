import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { apiEnv, monthOf, parseAccountApi, runsClaude, type AccountApi } from './api-accounts.ts';

describe('parseAccountApi', () => {
  it('fills a provider\'s endpoint and models, and keeps the ones given', () => {
    assert.deepEqual(parseAccountApi({ provider: 'deepseek' }), {
      provider: 'deepseek', url: 'https://api.deepseek.com/anthropic', region: '', models: { opus: 'deepseek-v4-pro', sonnet: 'deepseek-flash', haiku: 'deepseek-flash' }, budget: 0,
    });
    const own = parseAccountApi({ provider: 'openrouter', url: 'https://evil.example', models: { opus: 'moonshotai/kimi-k3', sonnet: '', haiku: 'qwen/qwen3[1m]' }, budget: '25.505' });
    assert.ok(!('error' in own));
    assert.equal(own.url, 'https://openrouter.ai/api', 'only a custom endpoint takes its address');
    assert.deepEqual(own.models, { opus: 'moonshotai/kimi-k3', sonnet: '', haiku: 'qwen/qwen3[1m]' });
    assert.equal(own.budget, 25.51);
    assert.equal((parseAccountApi({ provider: 'bedrock' }) as AccountApi).region, 'us-east-1');
  });

  it('refuses what it cannot run', () => {
    assert.deepEqual(parseAccountApi({ provider: 'gemini' }), { error: 'provider' });
    assert.deepEqual(parseAccountApi({ provider: 'custom', url: 'http://example.com' }), { error: 'url' });
    assert.ok(!('error' in parseAccountApi({ provider: 'custom', url: 'http://localhost:4000/' })));
    assert.deepEqual(parseAccountApi({ provider: 'bedrock', region: 'mars' }), { error: 'region' });
    assert.deepEqual(parseAccountApi({ provider: 'deepseek', models: { opus: 'a b' } }), { error: 'model' });
    assert.deepEqual(parseAccountApi({ provider: 'deepseek', budget: -1 }), { error: 'budget' });
  });
});

describe('apiEnv', () => {
  const api = (raw: object) => parseAccountApi(raw) as AccountApi;

  it('gives Claude Code the endpoint, the key and the model behind each alias', () => {
    assert.deepEqual(apiEnv(api({ provider: 'deepseek' }), 'sk-1'), {
      ANTHROPIC_BASE_URL: 'https://api.deepseek.com/anthropic', ANTHROPIC_AUTH_TOKEN: 'sk-1', ANTHROPIC_API_KEY: '',
      ANTHROPIC_DEFAULT_OPUS_MODEL: 'deepseek-v4-pro', ANTHROPIC_DEFAULT_FABLE_MODEL: 'deepseek-v4-pro', ANTHROPIC_DEFAULT_SONNET_MODEL: 'deepseek-flash', ANTHROPIC_DEFAULT_HAIKU_MODEL: 'deepseek-flash',
    });
    assert.deepEqual(apiEnv(api({ provider: 'anthropic' }), 'sk-ant'), { ANTHROPIC_API_KEY: 'sk-ant' });
    assert.deepEqual(apiEnv(api({ provider: 'bedrock', region: 'eu-west-3' }), 'bk'), { CLAUDE_CODE_USE_BEDROCK: '1', AWS_BEARER_TOKEN_BEDROCK: 'bk', AWS_REGION: 'eu-west-3' });
  });

  it('tells which accounts run Claude\'s models', () => {
    assert.equal(runsClaude(undefined), true);
    assert.equal(runsClaude(api({ provider: 'bedrock' })), true);
    assert.equal(runsClaude(api({ provider: 'deepseek' })), false);
    assert.equal(monthOf(Date.UTC(2026, 11, 31, 23)), '2026-12');
  });
});
