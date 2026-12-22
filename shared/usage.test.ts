import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { MODEL_PRICES } from './model-prices-data.ts';
import { cacheSavingsOf, costOf, costParts, isClaudeModel, isDeepSeekPeak, isPriced, modelName } from './usage.ts';

const MILLION = { input: 0, output: 0, cacheWrite5m: 0, cacheWrite1h: 0, cacheRead: 0 };

describe('usage prices', () => {
  it('prices each kind of token at the model\'s list price', () => {
    assert.equal(costOf('claude-opus-5-5', { ...MILLION, input: 1_000_000 }), 4);
    assert.equal(costOf('claude-opus-5-5', { ...MILLION, cacheWrite1h: 1_000_000 }), 8);
    assert.equal(costOf('claude-opus-5-5', { ...MILLION, cacheWrite5m: 1_000_000 }), 5);
    assert.equal(costOf('claude-opus-5-5', { ...MILLION, input: 1_000_000 }, true), 8, 'fast mode doubles');
    assert.equal(costOf('claude-opus-5', { ...MILLION, input: 1_000_000 }), 5, 'longer prefixes win');
    assert.equal(costOf('claude-opus-5-6', { ...MILLION, input: 1_000_000 }), 4, 'Opus 5.6 kept the price of 5.5');
    assert.equal(costOf('claude-opus-5-6', { ...MILLION, cacheRead: 1_000_000 }), 0.2);
    assert.equal(costOf('claude-sonnet-5-6', { ...MILLION, output: 1_000_000 }), 10, 'Sonnet 5.6 as Sonnet 5');
    assert.equal(costOf('claude-unknown-9', { ...MILLION, input: 1_000_000 }), 0);
    assert.equal(costOf('deepseek-flash', { ...MILLION, input: 1_000_000, cacheRead: 1_000_000, output: 1_000_000 }), 0.15 + 0.003 + 0.6, 'another provider at its own list price');
  });

  it('prices a Claude model whatever the endpoint names it, and DeepSeek at its peak hours', () => {
    for (const model of ['us.anthropic.claude-opus-5-5', 'global.anthropic.claude-opus-5-5-v1:0', 'claude-opus-5-5@20261001', 'anthropic/claude-opus-5.5']) {
      assert.equal(costOf(model, { ...MILLION, input: 1_000_000 }), 4, model);
      assert.equal(isClaudeModel(model), true, model);
    }
    assert.equal(isClaudeModel('deepseek-v4-pro'), false);
    assert.equal(costOf('deepseek-v4-pro', { ...MILLION, output: 1_000_000 }, false, Date.UTC(2026, 11, 16, 7)), 3.96);
    assert.equal(costOf('deepseek-v4-pro', { ...MILLION, output: 1_000_000 }, false, Date.UTC(2026, 11, 19, 7)), 1.98, 'a Saturday');
    assert.equal(isDeepSeekPeak(Date.UTC(2026, 11, 16, 4)), false);
  });

  it('prices a Claude model whatever the endpoint names it, and DeepSeek at its peak hours', () => {
    for (const model of ['us.anthropic.claude-opus-5-5', 'global.anthropic.claude-opus-5-5-v1:0', 'claude-opus-5-5@20261001', 'anthropic/claude-opus-5.5']) {
      assert.equal(costOf(model, { ...MILLION, input: 1_000_000 }), 4, model);
      assert.equal(isClaudeModel(model), true, model);
    }
    assert.equal(isClaudeModel('deepseek-v4-pro'), false);
    const peak = Date.UTC(2026, 11, 16, 7);
    const weekend = Date.UTC(2026, 11, 19, 7);
    assert.equal(costOf('deepseek-v4-pro', { ...MILLION, output: 1_000_000 }, false, peak), 3.96);
    assert.equal(costOf('deepseek-v4-pro', { ...MILLION, output: 1_000_000 }, false, weekend), 1.98);
    assert.equal(isDeepSeekPeak(Date.UTC(2026, 11, 16, 4)), false);
  });

  it('adds up a day of deepseek-flash, peak and off-peak hours, to what DeepSeek bills', () => {
    const peak = { ...MILLION, input: 137_562, cacheRead: 1_340_928, output: 6104 };
    const off = { ...MILLION, input: 225_700, cacheRead: 151_040, output: 276 };
    const dollars = costOf('deepseek-flash', peak, false, Date.UTC(2026, 11, 16, 7)) + costOf('deepseek-flash', off, false, Date.UTC(2026, 11, 16, 12));
    assert.ok(Math.abs(dollars - 0.091112688) < 1e-9, String(dollars));
  });

  it('prices the Mistral models of OpenRouter, a dated name alike', () => {
    const flash = { ...MILLION, input: 81_262, cacheRead: 630_784, output: 3202 };
    const nano = { ...MILLION, input: 85_493, cacheRead: 912_384, output: 7413 };
    for (const [model, tokens, dollars] of [['mistralai/mistral-5-flash', flash, 0.034756], ['mistralai/mistral-5-nano', nano, 0.022605]] as const) {
      assert.ok(Math.abs(costOf(model, tokens) - dollars) < 1e-6, model);
      assert.equal(costOf(`${model}-20261217`, tokens), costOf(model, tokens), model);
    }
  });

  it('prices any model of the shipped list, whatever names it: an effort, a date, a route', () => {
    const [input] = MODEL_PRICES['gpt-6-astra'];
    for (const model of ['gpt-6-astra', 'gpt-6-astra[high]', 'openai/gpt-6-astra', 'openai/gpt-6-astra-20260901', 'openai/gpt-6-astra:nitro']) {
      assert.equal(costOf(model, { ...MILLION, input: 1_000_000 }), input, model);
    }
    assert.equal(costOf('gemini-4-neon-high', { ...MILLION, input: 1_000_000 }), MODEL_PRICES['gemini-4-neon'][0]);
    assert.equal(costOf('z-ai/glm-5.3:free', { ...MILLION, input: 1_000_000 }), 0);
    assert.equal(isPriced('z-ai/glm-5.3:free'), true, 'free, not unknown');
    assert.equal(isPriced('gpt-6-astra-unheard'), false, 'a longer name is another model');
    assert.equal(isPriced('constructor'), false);
  });

  it('prices the latest Claude models at Anthropic\'s list', () => {
    assert.deepEqual(costParts('claude-fable-5-2', { ...MILLION, input: 1_000_000, output: 1_000_000, cacheRead: 1_000_000 }), { input: 8, cacheWrite: 0, cacheRead: 0.2, output: 40 });
    assert.equal(costOf('claude-sonnet-5-6', { ...MILLION, cacheRead: 1_000_000 }), 0.1);
    assert.equal(costOf('claude-sonnet-5', { ...MILLION, cacheRead: 1_000_000 }), 0.2);
  });

  it('splits the cost by kind of tokens, cache writes of both lengths together', () => {
    const each = { input: 1_000_000, output: 1_000_000, cacheWrite5m: 1_000_000, cacheWrite1h: 1_000_000, cacheRead: 1_000_000 };
    assert.deepEqual(costParts('claude-opus-5-5', each), { input: 4, cacheWrite: 4 * 1.25 + 4 * 2, cacheRead: 0.2, output: 20 });
    assert.deepEqual(costParts('claude-opus-5-5', { ...MILLION, output: 1_000_000 }, true), { input: 0, cacheWrite: 0, cacheRead: 0, output: 40 }, 'fast mode doubles');
    assert.deepEqual(costParts('claude-unknown-9', each), { input: 0, cacheWrite: 0, cacheRead: 0, output: 0 });
  });

  it('counts what the cache saved: cache reads that would have been paid as plain input', () => {
    const read = { ...MILLION, cacheRead: 1_000_000, input: 1_000_000 };
    assert.ok(Math.abs(cacheSavingsOf('claude-opus-5-5', read) - (4 - 0.2)) < 1e-9);
    assert.ok(Math.abs(cacheSavingsOf('claude-opus-5-5', read, true) - 2 * (4 - 0.2)) < 1e-9, 'fast mode doubles');
    assert.equal(cacheSavingsOf('claude-unknown-9', read), 0);
    const written = { ...read, cacheWrite5m: 1_000_000 };
    assert.ok(Math.abs(cacheSavingsOf('claude-opus-5-5', written) - (4 - 0.2 - 4 * 0.25)) < 1e-9, 'writes cost more than plain input');
    assert.equal(cacheSavingsOf('claude-opus-5-5', { ...MILLION, cacheWrite1h: 1_000_000 }), 0, 'never below zero');
  });

  it('names models the way people say them', () => {
    assert.equal(modelName('claude-opus-5-5'), 'Opus 5.5');
    assert.equal(modelName('claude-haiku-4-5-20251001'), 'Haiku 4.5');
    assert.equal(modelName('claude-3-5-sonnet-20241022'), 'Sonnet 3.5');
    assert.equal(modelName('gpt-x'), 'gpt-x');
  });
});
