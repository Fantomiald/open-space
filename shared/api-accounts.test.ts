import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { apiEnv, apiKeyFor, isFreeApi, isLocalApi, monthOf, parseAccountApi, runsClaude, type AccountApi } from './api-accounts.ts';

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

describe('local models (Ollama, LM Studio, an endpoint on localhost)', () => {
  it('points Claude Code at the local server with its placeholder token, one model name serving the three aliases', () => {
    const ollama = parseAccountApi({ provider: 'ollama', url: 'https://evil.example', models: { opus: 'qwen3-coder', sonnet: '', haiku: 'qwen3:4b' }, budget: 50 }) as AccountApi;
    assert.deepEqual(ollama, { provider: 'ollama', url: 'http://localhost:11434', region: '', models: { opus: 'qwen3-coder', sonnet: 'qwen3-coder', haiku: 'qwen3:4b' }, budget: 0 });
    assert.deepEqual(apiEnv(ollama, apiKeyFor(ollama, '')), {
      ANTHROPIC_BASE_URL: 'http://localhost:11434', ANTHROPIC_AUTH_TOKEN: 'ollama', ANTHROPIC_API_KEY: '',
      ANTHROPIC_DEFAULT_OPUS_MODEL: 'qwen3-coder', ANTHROPIC_DEFAULT_FABLE_MODEL: 'qwen3-coder', ANTHROPIC_DEFAULT_SONNET_MODEL: 'qwen3-coder', ANTHROPIC_DEFAULT_HAIKU_MODEL: 'qwen3:4b',
    });
    const lmstudio = parseAccountApi({ provider: 'lmstudio', models: { sonnet: 'qwen/qwen3-coder-30b' } }) as AccountApi;
    assert.equal(lmstudio.url, 'http://localhost:1234');
    assert.equal(apiKeyFor(lmstudio, ''), 'lmstudio');
    assert.equal(runsClaude(lmstudio), false);
  });

  it('needs a model name, since there is no default to fall back on', () => {
    assert.deepEqual(parseAccountApi({ provider: 'ollama' }), { error: 'model' });
    assert.deepEqual(parseAccountApi({ provider: 'lmstudio', models: { opus: ' ' } }), { error: 'model' });
  });

  it('asks no key for a local endpoint, a typed one still wins, and a remote one still needs its own', () => {
    const local = parseAccountApi({ provider: 'custom', url: 'http://localhost:4000/' }) as AccountApi;
    assert.deepEqual([isLocalApi(local), apiKeyFor(local, ''), apiKeyFor(local, ' sk-1 ')], [true, 'local', 'sk-1']);
    const remote = parseAccountApi({ provider: 'custom', url: 'https://llm.example.org' }) as AccountApi;
    assert.deepEqual([isLocalApi(remote), apiKeyFor(remote, '')], [false, '']);
    assert.equal(apiKeyFor(parseAccountApi({ provider: 'deepseek' }) as AccountApi, ''), '');
    assert.equal(isLocalApi(undefined), false);
  });

  it('has no budget on a local model preset, which never runs out; a custom endpoint on this computer keeps its own', () => {
    assert.equal((parseAccountApi({ provider: 'ollama', models: { opus: 'qwen3-coder' }, budget: 30 }) as AccountApi).budget, 0);
    assert.equal((parseAccountApi({ provider: 'lmstudio', models: { opus: 'qwen3-coder' }, budget: 30 }) as AccountApi).budget, 0);
    // a proxy on localhost may stand in for a paid API: it needs no key, but it is paid for
    const proxy = parseAccountApi({ provider: 'custom', url: 'http://127.0.0.1:8080', budget: 30 }) as AccountApi;
    assert.equal(proxy.budget, 30);
    assert.deepEqual([isLocalApi(proxy), isFreeApi(proxy)], [true, false]);
    assert.deepEqual([isFreeApi({ provider: 'ollama' }), isFreeApi({ provider: 'lmstudio' }), isFreeApi(undefined)], [true, true, false]);
  });
});
